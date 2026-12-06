//! Building an executable: LLVM IR from a checked program, compiled and
//! linked with the runtime library by `clang` (ADR-0026, ADR-0037,
//! ADR-0039).

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::SourceMap;

use crate::toolchain::blocked;
use crate::{Clang, Os, Program, Target};

/// The optimization mode of generated Pinguer code, independent of the
/// Rust profile used to build the compiler itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Optimization {
    /// Unoptimized code for debugging (`clang -O0`).
    Debug,
    /// The default production mode (`clang -O2`).
    #[default]
    Release,
}

impl Optimization {
    fn flag(self) -> &'static str {
        match self {
            Self::Debug => "-O0",
            Self::Release => "-O2",
        }
    }
}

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
        Self::new_in(&std::env::temp_dir())
    }

    /// Creates an exclusively owned staging directory on `base`'s file
    /// system. Creating the directory reserves every path inside it before
    /// a linker is allowed to write there.
    fn new_in(base: &Path) -> Result<TempDir, Diagnostic> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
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
    clang_args_with_optimization(target, module, runtime, output, Optimization::Release)
}

/// The compile and link arguments for an explicit optimization mode.
#[must_use]
pub fn clang_args_with_optimization(
    target: Target,
    module: &Path,
    runtime: &Path,
    output: &Path,
    optimization: Optimization,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        format!("--target={}", target.triple()).into(),
        optimization.flag().into(),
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
/// temporary directory; the executable is linked inside a new, exclusively
/// owned directory next to `output` and renamed over it, so that a failed
/// build leaves existing files as they were.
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
    build_with_optimization(
        program,
        map,
        target,
        clang,
        runtime,
        output,
        Optimization::Release,
    )
}

/// Builds an executable with the requested optimization mode. Artifact
/// isolation and error handling are the same as [`build`].
///
/// # Errors
///
/// Returns the same build diagnostics as [`build`].
pub fn build_with_optimization(
    program: Program<'_>,
    map: &SourceMap,
    target: Target,
    clang: &Clang,
    runtime: &Path,
    output: &Path,
    optimization: Optimization,
) -> Result<(), Diagnostic> {
    let module = program.llvm(map, target);
    let dir = TempDir::new()?;
    let module_path = dir.path().join("program.ll");
    fs::write(&module_path, module)
        .map_err(|error| io_error(format!("cannot write `{}`", module_path.display()), &error))?;
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = TempDir::new_in(parent)?;
    let partial = staging
        .path()
        .join(format!("program{}", target.executable_extension()));
    let args = clang_args_with_optimization(target, &module_path, runtime, &partial, optimization);
    run_clang(clang, &args)?;
    if let Err(error) = fs::rename(&partial, output) {
        return Err(io_error(
            format!("cannot write `{}`", output.display()),
            &error,
        ));
    }
    Ok(())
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
    fn debug_mode_only_changes_the_requested_optimization_level() {
        for target in Target::ALL {
            let args = |mode| {
                clang_args_with_optimization(
                    target,
                    Path::new("program.ll"),
                    Path::new("runtime.a"),
                    Path::new("program.exe"),
                    mode,
                )
            };
            let release = args(Optimization::Release);
            let mut debug = args(Optimization::Debug);
            assert_eq!(debug[1], "-O0");
            assert_eq!(release[1], "-O2");
            debug[1] = "-O2".into();
            assert_eq!(debug, release);
        }
        assert_eq!(Optimization::default(), Optimization::Release);
    }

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
    fn staging_directories_reserve_distinct_files_on_the_output_file_system() {
        let dir = TempDir::new().unwrap();
        let first = TempDir::new_in(dir.path()).unwrap();
        let second = TempDir::new_in(dir.path()).unwrap();
        assert_eq!(first.path().parent(), Some(dir.path()));
        assert_eq!(second.path().parent(), Some(dir.path()));
        assert_ne!(first.path(), second.path());
        let first_file = first.path().join("program.exe");
        let second_file = second.path().join("program.exe");
        fs::write(&first_file, "first").unwrap();
        fs::write(&second_file, "second").unwrap();
        drop(first);
        assert!(!first_file.exists());
        assert_eq!(fs::read_to_string(second_file).unwrap(), "second");
    }

    #[cfg(unix)]
    #[test]
    fn staging_directories_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let staging = TempDir::new_in(dir.path()).unwrap();
        assert_eq!(
            staging.path().metadata().unwrap().permissions().mode() & 0o777,
            0o700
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

    #[test]
    fn a_failed_build_preserves_files_at_the_old_partial_path() {
        let dir = TempDir::new().unwrap();
        let output = dir.path().join("program.exe");
        // This was also the linker's predictable temporary output. The
        // source must survive even when it happens to have that name.
        let source = dir
            .path()
            .join(format!(".program.exe.{}.partial", std::process::id()));
        let text = "func main() {\n}\n";
        fs::write(&source, text).unwrap();
        let mut map = SourceMap::new();
        let file = map.load(&source).unwrap();
        let mut diagnostics = pinguer_diagnostics::Diagnostics::new();
        let frontend = crate::frontend(&map, file, &mut diagnostics);
        let program = frontend.program().unwrap();
        let clang = Clang {
            path: dir.path().join("missing-clang"),
            version: crate::Version::parse("clang version 23.0.0").unwrap(),
        };
        let error = build(
            program,
            &map,
            Target::host().unwrap(),
            &clang,
            Path::new("unused-runtime"),
            &output,
        )
        .unwrap_err();
        assert_eq!(error.code, Some(codes::CLANG_NOT_STARTED));
        assert_eq!(fs::read_to_string(&source).unwrap(), text);
        assert!(!output.exists());
    }
}
