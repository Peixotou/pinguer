//! Building an executable: LLVM IR from a checked program, compiled and
//! linked with the runtime library by `clang` (ADR-0026, ADR-0037,
//! ADR-0039).

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::SourceMap;

use crate::toolchain::blocked;
use crate::{Clang, Os, Program, Target};

/// A temporary directory of its own, removed with what it holds when
/// dropped. Only its owner can read it on Unix-like systems.
pub struct TempDir(PathBuf);

impl TempDir {
    /// Creates a new directory in the system's temporary directory, with a
    /// name that no other directory has.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic of the failure (P6007).
    pub fn new() -> Result<TempDir, Diagnostic> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let base = std::env::temp_dir();
        let mut last = None;
        for _ in 0..16 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |time| time.subsec_nanos());
            let name = format!(
                "pinguer-{}-{nanos}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let path = base.join(name);
            match create_private_dir(&path) {
                Ok(()) => return Ok(TempDir(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    last = Some(error);
                    break;
                }
            }
        }
        let error = last.unwrap_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists));
        Err(io_error(
            format!(
                "cannot create a temporary directory in `{}`",
                base.display()
            ),
            &error,
        ))
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn create_private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

/// Finds the runtime library for `target`: the file named by
/// `variable` (`PINGUER_RUNTIME`) if it is set, and otherwise the file of
/// the target's name in `exe_dir`, the directory of the compiler, where
/// the runtime is installed with it.
///
/// # Errors
///
/// Returns the diagnostic of a library that is not there (P6006).
pub fn find_runtime(
    target: Target,
    variable: Option<OsString>,
    exe_dir: Option<&Path>,
) -> Result<PathBuf, Diagnostic> {
    let (path, how) = match (variable, exe_dir) {
        (Some(path), _) => (PathBuf::from(path), " (named by `PINGUER_RUNTIME`)"),
        (None, Some(dir)) => (dir.join(target.runtime_library()), ""),
        (None, None) => {
            return Err(
                runtime_not_found(target).with_note("the directory of the compiler is unknown")
            );
        }
    };
    if path.is_file() {
        return Ok(path);
    }
    Err(runtime_not_found(target).with_note(format!("looked for `{}`{how}", path.display())))
}

fn runtime_not_found(target: Target) -> Diagnostic {
    Diagnostic::error(format!(
        "the runtime library `{}` was not found",
        target.runtime_library()
    ))
    .with_code(codes::RUNTIME_NOT_FOUND)
    .with_help(
        "set `PINGUER_RUNTIME` to its path; in a source checkout, `cargo build -p pinguer_runtime` builds it next to the compiler",
    )
}

/// The arguments that link the libraries Rust's standard library needs on
/// `os`, which the runtime library uses: those that `rustc --print
/// native-static-libs` lists for it, and on Windows the dynamic C runtime
/// that it was compiled for.
fn native_libraries(os: Os) -> &'static [&'static str] {
    match os {
        Os::Windows => &[
            "-fms-runtime-lib=dll",
            "-lkernel32",
            "-lntdll",
            "-luserenv",
            "-lws2_32",
            "-ldbghelp",
            "-lsynchronization",
        ],
        Os::Linux => &[
            "-lgcc_s",
            "-lutil",
            "-lrt",
            "-lpthread",
            "-lm",
            "-ldl",
            "-lc",
        ],
        Os::MacOs => &["-lSystem", "-lc", "-lm"],
    }
}

/// The arguments of `clang` that compile `module` for `target` and link it
/// with `runtime` into `output`: explicit, independent of the working
/// directory, with deterministic output from the Windows linker.
#[must_use]
pub fn clang_args(target: Target, module: &Path, runtime: &Path, output: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        format!("--target={}", target.triple()).into(),
        "-O2".into(),
        // `clang` completes the triple of the module with versions.
        "-Wno-override-module".into(),
        "-x".into(),
        "ir".into(),
        module.into(),
        "-x".into(),
        "none".into(),
        runtime.into(),
        "-o".into(),
        output.into(),
    ];
    args.extend(native_libraries(target.os).iter().map(OsString::from));
    if target.os == Os::Windows {
        args.push("-Wl,/Brepro".into());
    }
    args
}

/// Builds the executable of `program` for `target` at `output`, with the
/// runtime library `runtime` and `clang`. The module is written to a new
/// temporary directory; the executable is linked into a new file next to
/// `output` and renamed over it, so that a failed build leaves `output`
/// as it was.
///
/// # Errors
///
/// Returns the diagnostic of the failure: P6003 if `clang` could not be
/// started, P6005 if it failed, including when the linker cannot write
/// the executable, and P6007 if the temporary directory or the module could
/// not be written or the executable could not be renamed over `output`.
pub fn build(
    program: Program<'_>,
    map: &SourceMap,
    target: Target,
    clang: &Clang,
    runtime: &Path,
    output: &Path,
) -> Result<(), Diagnostic> {
    let module = program.llvm(map, target);
    let dir = TempDir::new()?;
    let module_path = dir.path().join("program.ll");
    fs::write(&module_path, module)
        .map_err(|error| io_error(format!("cannot write `{}`", module_path.display()), &error))?;
    let partial = partial_path(output);
    let args = clang_args(target, &module_path, runtime, &partial);
    let result = run_clang(clang, &args);
    if let Err(diagnostic) = result {
        let _ = fs::remove_file(&partial);
        return Err(diagnostic);
    }
    if let Err(error) = fs::rename(&partial, output) {
        let _ = fs::remove_file(&partial);
        return Err(io_error(
            format!("cannot write `{}`", output.display()),
            &error,
        ));
    }
    Ok(())
}

/// A new file next to `output`, for the executable before it replaces
/// `output`: in its directory, so that renaming it does not cross file
/// systems.
fn partial_path(output: &Path) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(output.file_name().unwrap_or_else(|| OsStr::new("program")));
    name.push(format!(".{}.partial", std::process::id()));
    output.with_file_name(name)
}

/// Runs `clang` with `args`, without a shell.
fn run_clang(clang: &Clang, args: &[OsString]) -> Result<(), Diagnostic> {
    let result = Command::new(&clang.path).args(args).output();
    let output = match result {
        Ok(output) => output,
        Err(error) => {
            let diagnostic =
                Diagnostic::error(format!("`{}` could not be started", clang.path.display()))
                    .with_code(codes::CLANG_NOT_STARTED)
                    .with_note(format!("the operating system reported: {error}"));
            return Err(if blocked(&error) {
                diagnostic.with_note(
                    "application control, such as Windows Smart App Control, blocked the program",
                )
            } else {
                diagnostic
            });
        }
    };
    if output.status.success() {
        return Ok(());
    }
    let mut diagnostic = Diagnostic::error(format!(
        "`{}` failed to compile or link the program",
        clang.path.display()
    ))
    .with_code(codes::CLANG_FAILED)
    .with_note(format!("{} exited with {}", clang.version, output.status));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim_end();
    if !stderr.is_empty() {
        diagnostic = diagnostic.with_note(format!("its standard error:\n{stderr}"));
    }
    if blocked_output(&output.stderr) {
        diagnostic = diagnostic.with_note(
            "the linker may have been blocked by application control, such as Windows Smart App Control",
        );
    }
    Err(diagnostic)
}

/// Returns `true` if the standard error of `clang` mentions the error of
/// application control, which it reports for a linker it cannot start.
fn blocked_output(stderr: &[u8]) -> bool {
    cfg!(windows) && String::from_utf8_lossy(stderr).contains("4551")
}

/// The diagnostic of a file of the build that could not be written.
fn io_error(message: String, error: &io::Error) -> Diagnostic {
    Diagnostic::error(message)
        .with_code(codes::BUILD_FILE_ERROR)
        .with_note(format!("the operating system reported: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Arch;

    #[test]
    fn clang_compiles_the_module_and_links_the_runtime_and_native_libraries() {
        let windows = Target::new(Arch::X86_64, Os::Windows);
        let args = clang_args(
            windows,
            Path::new("t/program.ll"),
            Path::new("lib/pinguer_runtime.lib"),
            Path::new("out/.hello.exe.1.partial"),
        );
        let args: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "--target=x86_64-pc-windows-msvc",
                "-O2",
                "-Wno-override-module",
                "-x",
                "ir",
                "t/program.ll",
                "-x",
                "none",
                "lib/pinguer_runtime.lib",
                "-o",
                "out/.hello.exe.1.partial",
                "-fms-runtime-lib=dll",
                "-lkernel32",
                "-lntdll",
                "-luserenv",
                "-lws2_32",
                "-ldbghelp",
                "-lsynchronization",
                "-Wl,/Brepro",
            ]
        );
        let linux = Target::new(Arch::Aarch64, Os::Linux);
        let args = clang_args(linux, Path::new("a.ll"), Path::new("r.a"), Path::new("o"));
        assert_eq!(args[0], "--target=aarch64-unknown-linux-gnu");
        assert_eq!(args.last().unwrap(), "-lc");
        assert!(args.iter().any(|arg| arg == "-lgcc_s"));
        let macos = Target::new(Arch::Aarch64, Os::MacOs);
        let args = clang_args(macos, Path::new("a.ll"), Path::new("r.a"), Path::new("o"));
        assert!(args.iter().any(|arg| arg == "-lSystem"));
        assert!(!args.iter().any(|arg| arg == "-Wl,/Brepro"));
    }

    #[test]
    fn the_partial_executable_is_a_hidden_file_next_to_the_output() {
        let partial = partial_path(Path::new("out/hello.exe"));
        assert_eq!(partial.parent(), Some(Path::new("out")));
        let name = partial.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".hello.exe."), "{name}");
        assert!(name.ends_with(".partial"), "{name}");
        assert_eq!(
            partial_path(Path::new("hello")).parent(),
            Some(Path::new(""))
        );
    }

    #[test]
    fn temporary_directories_are_new_and_removed() {
        let first = TempDir::new().unwrap();
        let second = TempDir::new().unwrap();
        assert_ne!(first.path(), second.path());
        assert!(first.path().is_dir());
        let path = first.path().to_owned();
        fs::write(path.join("file"), "x").unwrap();
        drop(first);
        assert!(!path.exists());
    }

    #[test]
    fn the_runtime_is_named_by_the_variable_or_next_to_the_compiler() {
        let dir = TempDir::new().unwrap();
        let target = Target::new(Arch::X86_64, Os::Linux);
        let error = find_runtime(target, None, Some(dir.path())).unwrap_err();
        assert_eq!(error.code, Some(codes::RUNTIME_NOT_FOUND));
        assert_eq!(
            error.message,
            "the runtime library `libpinguer_runtime.a` was not found"
        );
        assert!(error.notes[0].starts_with("looked for `"), "{error:?}");
        let library = dir.path().join("libpinguer_runtime.a");
        fs::write(&library, "").unwrap();
        assert_eq!(
            find_runtime(target, None, Some(dir.path())).unwrap(),
            library
        );
        let named = dir.path().join("custom.a");
        let error = find_runtime(target, Some(named.clone().into()), Some(dir.path())).unwrap_err();
        assert!(
            error.notes[0].ends_with("(named by `PINGUER_RUNTIME`)"),
            "{error:?}"
        );
        fs::write(&named, "").unwrap();
        assert_eq!(
            find_runtime(target, Some(named.clone().into()), None).unwrap(),
            named
        );
        let unknown = find_runtime(target, None, None).unwrap_err();
        assert_eq!(unknown.code, Some(codes::RUNTIME_NOT_FOUND));
    }

    #[test]
    fn a_clang_that_cannot_start_or_fails_is_reported() {
        let missing = Clang {
            path: PathBuf::from("pinguer-test-no-such-clang"),
            version: crate::Version::parse("clang version 18.1.3").unwrap(),
        };
        let error = run_clang(&missing, &[]).unwrap_err();
        assert_eq!(error.code, Some(codes::CLANG_NOT_STARTED));
        assert_eq!(
            error.message,
            "`pinguer-test-no-such-clang` could not be started"
        );
        // The test executable rejects an option it does not know, as a
        // failing `clang` would exit with an error.
        let failing = Clang {
            path: std::env::current_exe().unwrap(),
            ..missing
        };
        let error = run_clang(&failing, &["--pinguer-unknown-option".into()]).unwrap_err();
        assert_eq!(error.code, Some(codes::CLANG_FAILED));
        assert!(
            error
                .message
                .ends_with("failed to compile or link the program")
        );
        assert!(
            error.notes[0].starts_with("clang 18.1.3 exited with "),
            "{error:?}"
        );
        assert!(
            error.notes[1].starts_with("its standard error:\n"),
            "{error:?}"
        );
        let error = io_error(
            "cannot write `x`".into(),
            &io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(error.code, Some(codes::BUILD_FILE_ERROR));
    }
}
