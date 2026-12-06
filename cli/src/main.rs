//! The `pinguer` command-line interface.
//!
//! In version 0.1.0-dev only the commands backed by real functionality are
//! available. Every planned command is recognised and reports that it is not
//! available yet, instead of pretending to work.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pinguer_diagnostics::{Diagnostic, Diagnostics, codes, human, json};
use pinguer_source::{FileId, SourceError, SourceMap};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The number of diagnostics one invocation reports.
///
/// One hundred is enough to fix many independent problems in one run (it is
/// also the default of `javac -Xmaxerrs`), while bounding the output and the
/// memory spent on diagnostics when an input produces millions of them.
/// Further diagnostics are counted, included in the error count and
/// summarized by one `P0004` note.
const DIAGNOSTIC_LIMIT: usize = 100;

/// Process exit statuses. Documented in `docs/architecture/CLI.md`.
mod status {
    /// The command succeeded.
    pub(crate) const SUCCESS: u8 = 0;
    /// The input contained errors, which were reported as diagnostics.
    pub(crate) const COMPILE_ERROR: u8 = 1;
    /// The command line was invalid.
    pub(crate) const USAGE_ERROR: u8 = 2;
    /// The command exists in the roadmap but is not implemented yet.
    pub(crate) const UNAVAILABLE: u8 = 3;
    /// The program has no errors, but could not be built: `clang`, the
    /// runtime library or a file of the build failed.
    pub(crate) const BUILD_FAILED: u8 = 4;
}

/// Commands that are part of the planned CLI but not implemented yet.
const PLANNED_COMMANDS: &[&str] = &["new", "init", "test", "fmt", "lint", "doc", "add", "remove"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiagnosticFormat {
    Human,
    Json,
}

/// Where command output goes. Abstracted so that output errors such as a
/// closed pipe are handled in one place.
///
/// Output is written as it is produced instead of being assembled in memory
/// first, so memory use does not grow with the size of the output.
struct Output {
    stdout: io::BufWriter<io::StdoutLock<'static>>,
    stderr: io::StderrLock<'static>,
    /// Set when writing to standard output failed, for example because it is
    /// a closed pipe (`pinguer debug tokens x | head`). That is not an error
    /// worth reporting, but there is no point in producing more output.
    stdout_closed: bool,
    /// The format of every diagnostic this invocation prints, including
    /// command-line errors. See [`requested_format`].
    format: DiagnosticFormat,
    /// The exit status of the program that `run` ran, which `pinguer`
    /// exits with, even when it does not fit in a byte.
    program_status: Option<i32>,
}

impl Output {
    fn out(&mut self, text: &str) {
        self.out_fmt(format_args!("{text}"));
    }

    fn out_fmt(&mut self, args: fmt::Arguments<'_>) {
        if !self.stdout_closed && self.stdout.write_fmt(args).is_err() {
            self.stdout_closed = true;
        }
    }

    fn err(&mut self, text: &str) {
        let _ = self.stderr.write_all(text.as_bytes());
    }

    /// Writes the retained diagnostics, then the suppression notice if there
    /// is one, rendering one diagnostic at a time.
    fn diagnostics(&mut self, map: &SourceMap, diagnostics: &Diagnostics) {
        if diagnostics.is_empty() {
            return;
        }
        // Keep the order of a terminal that shows both streams: everything
        // printed to standard output so far comes before the diagnostics.
        if !self.stdout_closed && self.stdout.flush().is_err() {
            self.stdout_closed = true;
        }
        let notice = diagnostics.suppression_notice();
        for (index, diagnostic) in diagnostics.iter().chain(notice.as_ref()).enumerate() {
            if index > 0 && self.format == DiagnosticFormat::Human {
                self.err("\n");
            }
            self.diagnostic(map, diagnostic);
        }
        let errors = diagnostics.error_count();
        if self.format == DiagnosticFormat::Human && errors > 0 {
            let plural = if errors == 1 { "" } else { "s" };
            self.err(&format!(
                "\nerror: aborting due to {errors} previous error{plural}\n"
            ));
        }
    }

    fn diagnostic(&mut self, map: &SourceMap, diagnostic: &Diagnostic) {
        match self.format {
            DiagnosticFormat::Human => self.err(&human::render(map, diagnostic)),
            DiagnosticFormat::Json => {
                self.err(&json::render(map, diagnostic));
                self.err("\n");
            }
        }
    }

    fn usage_error(&mut self, message: &str) -> u8 {
        let diagnostic = Diagnostic::error(message).with_note("run `pinguer help` for usage");
        self.diagnostic(&SourceMap::new(), &diagnostic);
        status::USAGE_ERROR
    }
}

/// Returns the diagnostic format requested on the command line, so that
/// errors found while the command line is parsed can already use it.
///
/// Every `--diagnostic-format` option counts, wherever it is and whether or
/// not the command accepts it, up to the first one whose value is missing or
/// invalid: that is where parsing would report the error, so the format in
/// effect there is the last well-formed one before it. Without such an
/// option the format is human.
fn requested_format(args: &[OsString]) -> DiagnosticFormat {
    let mut format = DiagnosticFormat::Human;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = match arg.to_str() {
            Some("--diagnostic-format") => args.next().map(OsString::as_os_str),
            Some(text) => match text.strip_prefix("--diagnostic-format=") {
                Some(value) => Some(OsStr::new(value)),
                None => continue,
            },
            None => continue,
        };
        format = match value.and_then(OsStr::to_str) {
            Some("human") => DiagnosticFormat::Human,
            Some("json") => DiagnosticFormat::Json,
            _ => break,
        };
    }
    format
}

fn main() -> ExitCode {
    // `args_os`, not `args`: an argument that is not valid Unicode, such as a
    // file name on Linux, must not make the process panic.
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut output = Output {
        stdout: io::BufWriter::with_capacity(64 * 1024, io::stdout().lock()),
        stderr: io::stderr().lock(),
        stdout_closed: false,
        format: requested_format(&args),
        program_status: None,
    };
    let code = run(&args, &mut output);
    let _ = output.stdout.flush();
    if let Some(status) = output.program_status {
        std::process::exit(status);
    }
    ExitCode::from(code)
}

fn run(args: &[OsString], output: &mut Output) -> u8 {
    let Some(command) = args.first() else {
        output.out(&help_text());
        return status::SUCCESS;
    };
    let Some(command) = command.to_str() else {
        return output.usage_error(&format!("unknown command `{}`", command.display()));
    };
    let rest = &args[1..];
    let takes_no_arguments = matches!(
        command,
        "-h" | "--help" | "help" | "-V" | "--version" | "version"
    );
    if takes_no_arguments && let Some(extra) = rest.first() {
        return output.usage_error(&format!(
            "unexpected argument `{}`; `{command}` takes no arguments",
            extra.display()
        ));
    }
    match command {
        "-h" | "--help" | "help" => {
            output.out(&help_text());
            status::SUCCESS
        }
        "-V" | "--version" | "version" => {
            output.out(&format!("pinguer {VERSION}\n"));
            status::SUCCESS
        }
        "check" => check(rest, output),
        "build" => build(rest, output),
        "run" => run_program(rest, output),
        "debug" => debug(rest, output),
        planned if PLANNED_COMMANDS.contains(&planned) => {
            let diagnostic = Diagnostic::error(format!(
                "`pinguer {planned}` is not available in Pinguer {VERSION}"
            ))
            .with_note("see ROADMAP.md for when this command is planned");
            output.diagnostic(&SourceMap::new(), &diagnostic);
            status::UNAVAILABLE
        }
        unknown => output.usage_error(&format!("unknown command `{unknown}`")),
    }
}

fn help_text() -> String {
    format!(
        "\
pinguer {VERSION}

Usage: pinguer <command> [options]

Commands:
  help                  Print this help message
  version               Print version information
  check <file>          Report the errors in a source file
  build <file>          Compile a program into a native executable
  run <file>            Build a program and run it
  debug tokens <file>   Print the token stream of a source file
  debug ast <file>      Print the syntax tree of a source file
  debug pir <file>      Print the PIR of a program free of errors
  debug llvm <file>     Print the LLVM IR of a program free of errors

Planned commands (not available in {VERSION}):
  {planned}

Options:
  -h, --help            Print this help message
  -V, --version         Print version information

Options for `check`, `build`, `run` and the `debug` commands:
  --diagnostic-format <human|json>
                        How to print diagnostics (default: human). Errors in
                        any command line that contains it are printed in the
                        same format.

Options for `build` and `run`:
  --debug               Compile without optimization (-O0; default: -O2)
  -o <path>             Where `build` writes the executable (default: the
                        name of the source file in the current directory)
  --clang <path>        The clang to compile with (default: PINGUER_CLANG,
                        then clang through PATH, then where LLVM installs it)

The `debug` commands exist for compiler development; their output format is
not stable.
",
        planned = PLANNED_COMMANDS.join(", ")
    )
}

fn debug(args: &[OsString], output: &mut Output) -> u8 {
    match args.first() {
        Some(command) if command == "tokens" => debug_tokens(&args[1..], output),
        Some(command) if command == "ast" => debug_ast(&args[1..], output),
        Some(command) if command == "pir" => debug_pir(&args[1..], output),
        Some(command) if command == "llvm" => debug_llvm(&args[1..], output),
        Some(other) => output.usage_error(&format!("unknown debug command `{}`", other.display())),
        None => output.usage_error(
            "missing debug command; the available ones are `tokens`, `ast`, `pir` and `llvm`",
        ),
    }
}

/// Parses the arguments of `command`, which takes one source file and
/// `--diagnostic-format`, and returns the file, or the status of the usage
/// error it reported.
fn source_path<'a>(
    command: &str,
    args: &'a [OsString],
    output: &mut Output,
) -> Result<&'a OsStr, u8> {
    parse_args(command, args, &[], &[], output).map(|parsed| parsed.path)
}

/// The arguments of a command that takes one source file.
struct Parsed<'a> {
    /// The source file.
    path: &'a OsStr,
    /// The value of each option of the command that was given.
    values: Vec<(&'static str, &'a OsStr)>,
    /// Options that take no value.
    flags: Vec<&'static str>,
}

impl<'a> Parsed<'a> {
    /// The value of `option`, if it was given.
    fn value(&self, option: &str) -> Option<&'a OsStr> {
        self.values
            .iter()
            .find(|(name, _)| *name == option)
            .map(|(_, value)| *value)
    }

    fn optimization(&self) -> pinguer_driver::Optimization {
        if self.flags.contains(&"--debug") {
            pinguer_driver::Optimization::Debug
        } else {
            pinguer_driver::Optimization::Release
        }
    }
}

/// Parses the arguments of `command`, which takes one source file,
/// `--diagnostic-format` and the options in `options`, each at most once
/// and with a value: `-o <value>`, or `--name <value>` and
/// `--name=<value>`. Returns them, or the status of the usage error it
/// reported. Options are compared as text; an argument that is not valid
/// Unicode can only be a file name or a value, which are passed to the
/// operating system unchanged. `--diagnostic-format` is only validated
/// here; [`requested_format`] has already applied it.
fn parse_args<'a>(
    command: &str,
    args: &'a [OsString],
    options: &[&'static str],
    flags: &[&'static str],
    output: &mut Output,
) -> Result<Parsed<'a>, u8> {
    let mut path: Option<&OsStr> = None;
    let mut values: Vec<(&'static str, &'a OsStr)> = Vec::new();
    let mut selected_flags = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_os_str();
        let text = arg.to_str();
        if let Some(flag) = flags.iter().copied().find(|flag| Some(*flag) == text) {
            if selected_flags.contains(&flag) {
                return Err(output.usage_error(&format!("`{flag}` given more than once")));
            }
            selected_flags.push(flag);
            index += 1;
            continue;
        }
        let option = text.and_then(|text| {
            options.iter().copied().find_map(|option| {
                if text == option {
                    Some((option, None))
                } else if option.starts_with("--") {
                    text.strip_prefix(option)
                        .and_then(|rest| rest.strip_prefix('='))
                        .map(|value| (option, Some(OsStr::new(value))))
                } else {
                    None
                }
            })
        });
        if let Some((option, inline)) = option {
            let value = match inline {
                Some(value) => value,
                None => {
                    index += 1;
                    match args.get(index) {
                        Some(value) => value.as_os_str(),
                        None => {
                            return Err(output.usage_error(&format!("`{option}` requires a value")));
                        }
                    }
                }
            };
            if values.iter().any(|(name, _)| *name == option) {
                return Err(output.usage_error(&format!("`{option}` given more than once")));
            }
            values.push((option, value));
            index += 1;
            continue;
        }
        let value = if let Some(value) = text.and_then(|t| t.strip_prefix("--diagnostic-format=")) {
            Some(OsStr::new(value))
        } else if text == Some("--diagnostic-format") {
            index += 1;
            match args.get(index) {
                Some(value) => Some(value.as_os_str()),
                None => return Err(output.usage_error("`--diagnostic-format` requires a value")),
            }
        } else {
            None
        };
        if let Some(value) = value {
            if !matches!(value.to_str(), Some("human" | "json")) {
                return Err(output.usage_error(&format!(
                    "invalid diagnostic format `{}`; expected `human` or `json`",
                    value.display()
                )));
            }
        } else if arg.as_encoded_bytes().starts_with(b"-") {
            // Reading from standard input (`-`) is not supported, and file
            // names starting with `-` must be written as `./-name`.
            return Err(output.usage_error(&format!("unknown option `{}`", arg.display())));
        } else if path.is_some() {
            return Err(output.usage_error(&format!("`{command}` accepts exactly one file")));
        } else {
            path = Some(arg);
        }
        index += 1;
    }
    let path =
        path.ok_or_else(|| output.usage_error(&format!("missing source file for `{command}`")))?;
    Ok(Parsed {
        path,
        values,
        flags: selected_flags,
    })
}

/// Loads the source file at `path` into `map`. If it cannot be loaded, the
/// error is reported and `None` returned.
fn load_source(
    map: &mut SourceMap,
    path: &OsStr,
    diagnostics: &mut Diagnostics,
    output: &mut Output,
) -> Option<FileId> {
    let path = Path::new(path);
    match map.load(path) {
        Ok(file) => Some(file),
        Err(error) => {
            diagnostics.push(load_error(path, &error));
            output.diagnostics(map, diagnostics);
            None
        }
    }
}

/// `check <file>`: reports the errors in a source file without generating
/// code, running the driver's front end, which analyses only a file free of
/// lexical and syntax errors (ADR-0037).
fn check(args: &[OsString], output: &mut Output) -> u8 {
    let path = match source_path("check", args, output) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };

    let _frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    output.diagnostics(&map, &diagnostics);
    finish(&diagnostics)
}

/// `build <file> [-o <path>] [--clang <path>]`: compiles a program free of
/// errors into a native executable for the platform the compiler runs on,
/// at `-o` or else in the current directory under the name of the source
/// file (ADR-0037).
fn build(args: &[OsString], output: &mut Output) -> u8 {
    let parsed = match parse_args("build", args, &["-o", "--clang"], &["--debug"], output) {
        Ok(parsed) => parsed,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, parsed.path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };
    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    let Some(program) = frontend.program() else {
        output.diagnostics(&map, &diagnostics);
        return finish(&diagnostics);
    };
    let source = Path::new(parsed.path);
    let executable = match parsed.value("-o") {
        Some(path) => Ok(PathBuf::from(path)),
        None => pinguer_driver::Target::host()
            .ok_or_else(unsupported_host)
            .and_then(|target| {
                pinguer_driver::executable_name(source, &target)
                    .map(PathBuf::from)
                    .ok_or_else(|| invalid_output(source, pinguer_driver::OutputError::NoFileName))
            }),
    };
    let result = executable.and_then(|executable| {
        pinguer_driver::check_output(&executable, source)
            .map_err(|error| invalid_output(&executable, error))?;
        compile(
            program,
            &map,
            parsed.value("--clang"),
            &executable,
            parsed.optimization(),
        )
    });
    finish_build(result, &map, &mut diagnostics, output)
}

/// `run <file> [--clang <path>]`: builds a program free of errors into a
/// new temporary directory and runs it, with the standard streams of
/// `pinguer`, which then exits with its status.
fn run_program(args: &[OsString], output: &mut Output) -> u8 {
    let parsed = match parse_args("run", args, &["--clang"], &["--debug"], output) {
        Ok(parsed) => parsed,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, parsed.path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };
    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    let Some(program) = frontend.program() else {
        output.diagnostics(&map, &diagnostics);
        return finish(&diagnostics);
    };
    let built = pinguer_driver::TempDir::new().and_then(|dir| {
        let target = pinguer_driver::Target::host().ok_or_else(unsupported_host)?;
        let name = pinguer_driver::executable_name(Path::new(parsed.path), &target)
            .unwrap_or_else(|| OsString::from("program"));
        let executable = dir.path().join(name);
        compile(
            program,
            &map,
            parsed.value("--clang"),
            &executable,
            parsed.optimization(),
        )?;
        Ok((dir, executable))
    });
    let (dir, executable) = match built {
        Ok(built) => built,
        Err(diagnostic) => return finish_build(Err(diagnostic), &map, &mut diagnostics, output),
    };
    // Warnings come before the program's own output.
    output.diagnostics(&map, &diagnostics);
    let _ = output.stdout.flush();
    let status = std::process::Command::new(&executable).status();
    drop(dir);
    match status {
        Ok(status) => {
            output.program_status = Some(exit_status(status));
            status::SUCCESS
        }
        Err(error) => {
            output.diagnostic(&map, &program_not_started(&executable, &error));
            status::BUILD_FAILED
        }
    }
}

/// The status that `pinguer run` exits with for a program that exited with
/// `status`: its own, or 128 plus the number of the signal that ended it,
/// as shells report.
fn exit_status(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status::BUILD_FAILED.into()
}

/// Builds `program` into `executable` for the platform the compiler runs
/// on, with the `clang` of `--clang` or of the search, and the runtime
/// library of `PINGUER_RUNTIME` or next to the compiler.
fn compile(
    program: pinguer_driver::Program<'_>,
    map: &SourceMap,
    clang: Option<&OsStr>,
    executable: &Path,
    optimization: pinguer_driver::Optimization,
) -> Result<(), Diagnostic> {
    let target = pinguer_driver::Target::host().ok_or_else(unsupported_host)?;
    let clang = pinguer_driver::find_clang(clang.map(OsStr::to_owned), target.os)?;
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned));
    let runtime = pinguer_driver::find_runtime(
        target,
        std::env::var_os("PINGUER_RUNTIME").filter(|value| !value.is_empty()),
        exe_dir.as_deref(),
    )?;
    pinguer_driver::build_with_optimization(
        program,
        map,
        target,
        &clang,
        &runtime,
        executable,
        optimization,
    )
}

/// Reports the diagnostics of a build, and the one that ended it, and
/// returns the status of the command.
fn finish_build(
    result: Result<(), Diagnostic>,
    map: &SourceMap,
    diagnostics: &mut Diagnostics,
    output: &mut Output,
) -> u8 {
    let failed = result.is_err();
    if let Err(diagnostic) = result {
        diagnostics.push(diagnostic);
    }
    output.diagnostics(map, diagnostics);
    if failed {
        status::BUILD_FAILED
    } else {
        status::SUCCESS
    }
}

/// An output path that the executable cannot be written to.
fn invalid_output(path: &Path, error: pinguer_driver::OutputError) -> Diagnostic {
    Diagnostic::error(format!(
        "cannot write the executable to `{}`: {error}",
        path.display()
    ))
    .with_code(codes::INVALID_OUTPUT)
}

/// A built program that could not be started.
fn program_not_started(path: &Path, error: &io::Error) -> Diagnostic {
    let diagnostic = Diagnostic::error(format!(
        "the program `{}` could not be started",
        path.display()
    ))
    .with_code(codes::PROGRAM_NOT_STARTED)
    .with_note(format!("the operating system reported: {error}"));
    if cfg!(windows) && error.raw_os_error() == Some(4551) {
        diagnostic.with_note(
            "application control, such as Windows Smart App Control, blocked the program",
        )
    } else {
        diagnostic
    }
}

/// `debug tokens <file>`: prints the token stream of a source file.
fn debug_tokens(args: &[OsString], output: &mut Output) -> u8 {
    let path = match source_path("debug tokens", args, output) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };

    let source = map.file(file);
    let tokens = pinguer_lexer::tokenize(file, source.text(), &mut diagnostics);
    for token in &tokens {
        if output.stdout_closed {
            break;
        }
        let start = source.line_col(token.span.start);
        let text = map.snippet(token.span);
        output.out_fmt(format_args!("{start}\t{:?}\t{text:?}\n", token.kind));
    }
    output.diagnostics(&map, &diagnostics);
    finish(&diagnostics)
}

/// `debug ast <file>`: prints the syntax tree of a source file in the
/// format of [`pinguer_ast::render`]. As with `debug tokens`, the output is
/// printed even when the file has errors, so that recovery can be
/// inspected.
fn debug_ast(args: &[OsString], output: &mut Output) -> u8 {
    let path = match source_path("debug ast", args, output) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };

    let source = map.file(file);
    let tokens = pinguer_lexer::tokenize(file, source.text(), &mut diagnostics);
    let tree = pinguer_parser::parse(file, source.text(), tokens, &mut diagnostics);
    // An error here means that standard output was closed, which `Output`
    // records; there is nothing else to report.
    let _ = pinguer_ast::render(&mut Stdout(output), &tree, source);
    output.diagnostics(&map, &diagnostics);
    finish(&diagnostics)
}

/// `debug pir <file>`: prints the PIR (ADR-0038) of a program, which the
/// driver lowers only when the front end reported no error. A file with
/// errors has no PIR: only its diagnostics are printed.
fn debug_pir(args: &[OsString], output: &mut Output) -> u8 {
    let path = match source_path("debug pir", args, output) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };

    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    if let Some(program) = frontend.program() {
        output.out_fmt(format_args!("{}", program.lower(&map)));
    }
    output.diagnostics(&map, &diagnostics);
    finish(&diagnostics)
}

/// `debug llvm <file>`: prints the LLVM IR module (ADR-0039) that the
/// driver generates for the platform the compiler runs on, which must be
/// a target, from a program free of errors. A file with errors prints
/// only its diagnostics.
fn debug_llvm(args: &[OsString], output: &mut Output) -> u8 {
    let path = match source_path("debug llvm", args, output) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut map = SourceMap::new();
    let mut diagnostics = Diagnostics::with_limit(DIAGNOSTIC_LIMIT);
    let Some(file) = load_source(&mut map, path, &mut diagnostics, output) else {
        return status::COMPILE_ERROR;
    };

    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    if let Some(program) = frontend.program() {
        match pinguer_driver::Target::host() {
            Some(target) => output.out(&program.llvm(&map, target)),
            None => diagnostics.push(unsupported_host()),
        }
    }
    output.diagnostics(&map, &diagnostics);
    finish(&diagnostics)
}

/// The compiler runs on a platform that is not one of its targets, and
/// cannot generate code for it.
fn unsupported_host() -> Diagnostic {
    Diagnostic::error(format!(
        "this platform is not a target of Pinguer {VERSION}"
    ))
    .with_code(codes::UNSUPPORTED_HOST)
    .with_note("the targets are Windows (MSVC), Linux (GNU) and macOS, on x86-64 and AArch64")
}

/// The exit status of a command whose input produced `diagnostics`.
fn finish(diagnostics: &Diagnostics) -> u8 {
    if diagnostics.has_errors() {
        status::COMPILE_ERROR
    } else {
        status::SUCCESS
    }
}

/// Standard output as a [`fmt::Write`]. Writing fails once standard output
/// is closed, so that a renderer stops instead of producing output that
/// nobody reads.
struct Stdout<'a>(&'a mut Output);

impl fmt::Write for Stdout<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.out(text);
        if self.0.stdout_closed {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// Describes a file that could not be loaded. The message is the compiler's
/// own English text; an error reported by the operating system, whose text
/// may be localized, is quoted unchanged in a note, together with its code.
fn load_error(path: &Path, error: &SourceError) -> Diagnostic {
    let code = match error {
        SourceError::Io(_) | SourceError::IsDirectory(_) => codes::CANNOT_READ_FILE,
        SourceError::InvalidUtf8 { .. } => codes::INVALID_UTF8,
        SourceError::TooLarge { .. } => codes::FILE_TOO_LARGE,
    };
    let mut diagnostic =
        Diagnostic::error(format!("cannot load `{}`: {error}", path.display())).with_code(code);
    match error {
        SourceError::Io(os_error) | SourceError::IsDirectory(os_error)
            if os_error.raw_os_error().is_some() =>
        {
            diagnostic = diagnostic.with_note(format!("the operating system reported: {os_error}"));
        }
        SourceError::InvalidUtf8 { .. } => {
            diagnostic = diagnostic.with_note("Pinguer source files must be encoded in UTF-8");
        }
        _ => {}
    }
    diagnostic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_sources_are_reported_with_p0003() {
        for size in [None, Some(u64::from(u32::MAX) + 1)] {
            let diagnostic = load_error(Path::new("large.pgr"), &SourceError::TooLarge { size });
            assert_eq!(diagnostic.code, Some(codes::FILE_TOO_LARGE));
            assert!(
                diagnostic
                    .message
                    .starts_with("cannot load `large.pgr`: file ")
            );
            let rendered = json::render(&SourceMap::new(), &diagnostic);
            assert!(rendered.contains("\"code\":\"P0003\""), "{rendered}");
        }
    }

    /// The continuous integration platforms are all targets, so the
    /// diagnostic of a platform that is not one is checked here.
    #[test]
    fn an_unsupported_platform_is_reported_with_the_targets() {
        let diagnostic = unsupported_host();
        assert_eq!(diagnostic.code, Some(codes::UNSUPPORTED_HOST));
        assert_eq!(
            diagnostic.code.map(|code| code.to_string()).as_deref(),
            Some("P6001")
        );
        assert_eq!(
            diagnostic.message,
            "this platform is not a target of Pinguer 0.1.0-dev"
        );
        assert!(diagnostic.notes.iter().any(|note| note.contains("macOS")));
    }

    /// A program that `run` built but cannot start: CI's platforms start
    /// them, so the diagnostic is checked here, with and without the note
    /// of application control, which only Windows gives.
    #[test]
    fn a_program_that_cannot_be_started_is_reported() {
        let path = Path::new("dir").join("hello");
        let missing = program_not_started(&path, &io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(missing.code, Some(codes::PROGRAM_NOT_STARTED));
        assert_eq!(
            missing.code.map(|code| code.to_string()).as_deref(),
            Some("P6009")
        );
        assert_eq!(
            missing.message,
            format!("the program `{}` could not be started", path.display())
        );
        assert_eq!(missing.notes.len(), 1);
        assert!(missing.notes[0].starts_with("the operating system reported: "));
        let blocked = program_not_started(&path, &io::Error::from_raw_os_error(4551));
        let note = blocked
            .notes
            .iter()
            .any(|note| note.contains("Smart App Control"));
        assert_eq!(note, cfg!(windows));
    }
}
