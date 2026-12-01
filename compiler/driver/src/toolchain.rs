//! Locating and validating `clang` (ADR-0026).
//!
//! The search is a function of the command line, the environment, the
//! files that exist and the output of `clang --version`, each of which
//! [`find_clang_with`] receives, so that it is tested without a real
//! `clang`. [`find_clang`] gives it the process's own. Nothing runs
//! through a shell, nothing is downloaded and nothing is remembered.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use pinguer_diagnostics::{Diagnostic, codes};

use crate::Os;

/// The oldest LLVM release whose `clang` builds Pinguer programs: it
/// reads opaque pointers and has `-fms-runtime-lib`.
pub const MIN_VERSION: u32 = 16;

/// The oldest Apple clang, whose version numbers differ from LLVM's: Apple
/// clang 15, of Xcode 15, is based on LLVM 16.
pub const MIN_APPLE_VERSION: u32 = 15;

/// The newest release whose versioned name, `clang-N`, the search tries on
/// Linux.
const MAX_VERSION: u32 = 40;

/// The version of a `clang`, from the first line of `clang --version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    /// The major version.
    pub major: u32,
    /// The minor version.
    pub minor: u32,
    /// The patch level.
    pub patch: u32,
    /// Whether it is Apple clang, which numbers its versions itself.
    pub apple: bool,
}

impl Version {
    /// Reads the version from the output of `clang --version`, whose first
    /// line contains `clang version ` and the version: `clang version
    /// 18.1.3`, `Ubuntu clang version 18.1.3 (1ubuntu1)`, `Apple clang
    /// version 16.0.0 (clang-1600.0.26.6)`.
    #[must_use]
    pub fn parse(output: &str) -> Option<Version> {
        let line = output.lines().next()?;
        let (before, after) = line.split_once("clang version ")?;
        let number = after.split_whitespace().next()?;
        let mut parts = number.split('.').map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().ok()
        });
        let major = parts.next()??;
        let minor = parts.next().flatten().unwrap_or(0);
        let patch = parts.next().flatten().unwrap_or(0);
        Some(Version {
            major,
            minor,
            patch,
            apple: before.trim_end().ends_with("Apple"),
        })
    }

    /// Returns `true` if this version can build Pinguer programs.
    #[must_use]
    pub fn is_supported(self) -> bool {
        let min = if self.apple {
            MIN_APPLE_VERSION
        } else {
            MIN_VERSION
        };
        self.major >= min
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = if self.apple { "Apple clang" } else { "clang" };
        write!(f, "{name} {}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Where a candidate comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The command line.
    Option,
    /// The environment variable `PINGUER_CLANG`.
    Variable,
    /// The `PATH`.
    Path,
    /// A default location of the platform.
    Default,
}

/// A program that may be `clang`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The program.
    pub path: PathBuf,
    /// Where it comes from.
    pub origin: Origin,
}

impl Candidate {
    fn describe(&self) -> String {
        let origin = match self.origin {
            Origin::Option => " (given with `--clang`)",
            Origin::Variable => " (named by `PINGUER_CLANG`)",
            Origin::Path => " (found through `PATH`)",
            Origin::Default => "",
        };
        format!("`{}`{origin}", self.path.display())
    }
}

/// What the search for `clang` looks at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    /// The program named on the command line.
    pub option: Option<OsString>,
    /// The program named by `PINGUER_CLANG`, if set and not empty.
    pub variable: Option<OsString>,
    /// The `PATH`.
    pub path: Option<OsString>,
    /// `%ProgramFiles%`, on Windows.
    pub program_files: Option<OsString>,
}

impl Search {
    /// The search for the process's environment, with `option` from the
    /// command line.
    #[must_use]
    pub fn from_env(option: Option<OsString>) -> Search {
        Search {
            option,
            variable: std::env::var_os("PINGUER_CLANG").filter(|value| !value.is_empty()),
            path: std::env::var_os("PATH"),
            program_files: std::env::var_os("ProgramFiles"),
        }
    }

    /// The program named explicitly, by the option or else by the
    /// variable. If there is one, it is the only candidate.
    #[must_use]
    pub fn explicit(&self) -> Option<Candidate> {
        let (path, origin) = match (&self.option, &self.variable) {
            (Some(path), _) => (path, Origin::Option),
            (None, Some(path)) => (path, Origin::Variable),
            (None, None) => return None,
        };
        Some(Candidate {
            path: PathBuf::from(path),
            origin,
        })
    }

    /// The candidates when no program is named explicitly, in the order of
    /// ADR-0026, among the files that `exists` reports: `clang` through
    /// the `PATH`, then the defaults of `os`, `xcrun` giving the one of
    /// Xcode on macOS.
    #[must_use]
    pub fn candidates(
        &self,
        os: Os,
        exists: &dyn Fn(&Path) -> bool,
        xcrun: &dyn Fn() -> Option<PathBuf>,
    ) -> Vec<Candidate> {
        let dirs: Vec<PathBuf> = self
            .path
            .as_ref()
            .map(|path| std::env::split_paths(path).collect())
            .unwrap_or_default();
        let name = if os == Os::Windows {
            "clang.exe"
        } else {
            "clang"
        };
        let mut found = Vec::new();
        let mut add = |path: PathBuf, origin| {
            if exists(&path) && !found.iter().any(|c: &Candidate| c.path == path) {
                found.push(Candidate { path, origin });
            }
        };
        for dir in &dirs {
            add(dir.join(name), Origin::Path);
        }
        match os {
            Os::Windows => {
                if let Some(program_files) = &self.program_files {
                    add(
                        Path::new(program_files).join(r"LLVM\bin\clang.exe"),
                        Origin::Default,
                    );
                }
            }
            Os::MacOs => {
                if let Some(path) = xcrun() {
                    add(path, Origin::Default);
                }
                for prefix in ["/opt/homebrew/opt/llvm", "/usr/local/opt/llvm"] {
                    add(Path::new(prefix).join("bin/clang"), Origin::Default);
                }
            }
            Os::Linux => {
                for version in (MIN_VERSION..=MAX_VERSION).rev() {
                    for dir in &dirs {
                        add(dir.join(format!("clang-{version}")), Origin::Default);
                    }
                }
            }
        }
        found
    }
}

/// A `clang` that can build Pinguer programs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clang {
    /// The program.
    pub path: PathBuf,
    /// Its version.
    pub version: Version,
}

/// Why a candidate is not a usable `clang`.
#[derive(Debug)]
enum Rejection {
    /// It could not be started.
    NotStarted(io::Error),
    /// `--version` did not report a version.
    Unrecognized,
    /// Its version is too old.
    TooOld(Version),
}

/// Finds a usable `clang` for `os` with the process's environment and file
/// system, and with `option` from the command line.
///
/// # Errors
///
/// Returns the diagnostic that explains why none was found.
pub fn find_clang(option: Option<OsString>, os: Os) -> Result<Clang, Diagnostic> {
    let xcrun = || {
        let output = Command::new("xcrun")
            .args(["--find", "clang"])
            .output()
            .ok()?;
        let path = String::from_utf8(output.stdout).ok()?;
        let path = path.trim();
        (output.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
    };
    let version = |path: &Path| {
        let output = Command::new(path).arg("--version").output()?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    find_clang_with(
        &Search::from_env(option),
        os,
        &|path| path.is_file(),
        &xcrun,
        &version,
    )
}

/// Finds a usable `clang` for `os`: the program named explicitly if there
/// is one, which must be usable, or else the first candidate of the search
/// whose `--version` output, which `version` gives, reports a supported
/// version.
///
/// # Errors
///
/// Returns the diagnostic that explains why none was found: P6002 when the
/// search found none, P6003 when the program named explicitly could not be
/// started, P6004 when its version is unsupported or unrecognized.
pub fn find_clang_with(
    search: &Search,
    os: Os,
    exists: &dyn Fn(&Path) -> bool,
    xcrun: &dyn Fn() -> Option<PathBuf>,
    version: &dyn Fn(&Path) -> io::Result<String>,
) -> Result<Clang, Diagnostic> {
    let check = |candidate: &Candidate| -> Result<Clang, Rejection> {
        let output = version(&candidate.path).map_err(Rejection::NotStarted)?;
        let found = Version::parse(&output).ok_or(Rejection::Unrecognized)?;
        if !found.is_supported() {
            return Err(Rejection::TooOld(found));
        }
        Ok(Clang {
            path: candidate.path.clone(),
            version: found,
        })
    };
    if let Some(candidate) = search.explicit() {
        return check(&candidate).map_err(|rejection| explicit_error(&candidate, rejection));
    }
    let mut rejected = Vec::new();
    for candidate in search.candidates(os, exists, xcrun) {
        match check(&candidate) {
            Ok(clang) => return Ok(clang),
            Err(rejection) => rejected.push(format!(
                "{} was rejected: {}",
                candidate.describe(),
                reason(&rejection)
            )),
        }
    }
    let mut diagnostic = Diagnostic::error("no usable `clang` was found")
        .with_code(codes::NO_CLANG)
        .with_note(searched(os));
    for note in rejected {
        diagnostic = diagnostic.with_note(note);
    }
    Err(diagnostic.with_help(format!(
        "install LLVM {MIN_VERSION} or newer, or set `PINGUER_CLANG` to the path of `clang`"
    )))
}

/// The locations that the search tries on `os`, for the diagnostic.
fn searched(os: Os) -> String {
    let defaults = match os {
        Os::Windows => r"`%ProgramFiles%\LLVM\bin\clang.exe`",
        Os::MacOs => {
            "`xcrun --find clang`, `/opt/homebrew/opt/llvm/bin/clang` and `/usr/local/opt/llvm/bin/clang`"
        }
        Os::Linux => "`clang-N` through `PATH`, the newest version first",
    };
    format!("searched: `PINGUER_CLANG`, `clang` through `PATH`, then {defaults}")
}

fn reason(rejection: &Rejection) -> String {
    match rejection {
        Rejection::NotStarted(error) => format!("it could not be started ({error})"),
        Rejection::Unrecognized => "`--version` reported no clang version".into(),
        Rejection::TooOld(version) => format!("{version} is older than the oldest supported"),
    }
}

/// The diagnostic of a program named explicitly that is not usable.
fn explicit_error(candidate: &Candidate, rejection: Rejection) -> Diagnostic {
    let program = candidate.describe();
    match rejection {
        Rejection::NotStarted(error) => {
            let diagnostic = Diagnostic::error(format!("{program} could not be started"))
                .with_code(codes::CLANG_NOT_STARTED)
                .with_note(format!("the operating system reported: {error}"));
            if blocked(&error) {
                diagnostic.with_note(
                    "application control, such as Windows Smart App Control, blocked the program",
                )
            } else {
                diagnostic
            }
        }
        Rejection::Unrecognized => {
            Diagnostic::error(format!("{program} does not report a clang version"))
                .with_code(codes::CLANG_UNSUPPORTED)
                .with_note("`--version` printed no line containing `clang version`")
        }
        Rejection::TooOld(version) => Diagnostic::error(format!(
            "{program} is {version}, which cannot build Pinguer programs"
        ))
        .with_code(codes::CLANG_UNSUPPORTED)
        .with_note(format!(
            "the oldest supported versions are clang {MIN_VERSION} and Apple clang {MIN_APPLE_VERSION}"
        )),
    }
}

/// Returns `true` if `error` is Windows application control refusing to
/// start a program (`os error 4551`, `ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION`).
pub(crate) fn blocked(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(4551)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(major: u32, minor: u32, patch: u32, apple: bool) -> Version {
        Version {
            major,
            minor,
            patch,
            apple,
        }
    }

    #[test]
    fn versions_are_read_from_the_first_line() {
        let cases = [
            (
                "clang version 23.1.6 (https://github.com/llvm/llvm-project 5b10d2d)\nTarget: x86_64-pc-windows-msvc\n",
                version(23, 1, 6, false),
            ),
            (
                "Ubuntu clang version 18.1.3 (1ubuntu1)\n",
                version(18, 1, 3, false),
            ),
            (
                "Apple clang version 16.0.0 (clang-1600.0.26.6)\n",
                version(16, 0, 0, true),
            ),
            ("Homebrew clang version 19.1.7\n", version(19, 1, 7, false)),
            ("clang version 17.0.0rc2\n", version(17, 0, 0, false)),
            ("clang version 20\n", version(20, 0, 0, false)),
        ];
        for (output, expected) in cases {
            assert_eq!(Version::parse(output), Some(expected), "{output}");
        }
        for output in [
            "",
            "gcc (GCC) 13.2.0\n",
            "clang version \n",
            "x\nclang version 18.1.3\n",
        ] {
            assert_eq!(Version::parse(output), None, "{output}");
        }
    }

    #[test]
    fn apple_clang_has_its_own_minimum() {
        assert!(version(16, 0, 0, false).is_supported());
        assert!(!version(15, 0, 7, false).is_supported());
        assert!(version(15, 0, 0, true).is_supported());
        assert!(!version(14, 0, 3, true).is_supported());
        assert_eq!(version(16, 0, 0, true).to_string(), "Apple clang 16.0.0");
        assert_eq!(version(18, 1, 3, false).to_string(), "clang 18.1.3");
    }

    fn path_of(dirs: &[&str]) -> Option<OsString> {
        std::env::join_paths(dirs).ok()
    }

    #[test]
    fn the_option_comes_before_the_variable_and_either_is_the_only_candidate() {
        let mut search = Search {
            option: Some("a/clang".into()),
            variable: Some("b/clang".into()),
            ..Search::default()
        };
        let explicit = search.explicit().unwrap();
        assert_eq!(explicit.path, Path::new("a/clang"));
        assert_eq!(explicit.origin, Origin::Option);
        search.option = None;
        assert_eq!(search.explicit().unwrap().origin, Origin::Variable);
        search.variable = None;
        assert_eq!(search.explicit(), None);
    }

    #[test]
    fn the_path_comes_before_the_defaults_of_the_platform() {
        let search = Search {
            path: path_of(&["/one", "/two"]),
            program_files: Some(r"C:\Program Files".into()),
            ..Search::default()
        };
        let everything = |_: &Path| true;
        let paths = |os, xcrun: &dyn Fn() -> Option<PathBuf>| -> Vec<PathBuf> {
            search
                .candidates(os, &everything, xcrun)
                .into_iter()
                .map(|candidate| candidate.path)
                .collect()
        };
        let none = || None;
        let windows = paths(Os::Windows, &none);
        assert_eq!(windows[0], Path::new("/one").join("clang.exe"));
        assert_eq!(windows[1], Path::new("/two").join("clang.exe"));
        assert_eq!(
            windows[2],
            Path::new(r"C:\Program Files").join(r"LLVM\bin\clang.exe")
        );
        assert_eq!(windows.len(), 3);
        let xcrun = || Some(PathBuf::from("/xcode/clang"));
        let macos = paths(Os::MacOs, &xcrun);
        assert_eq!(macos[2], Path::new("/xcode/clang"));
        assert_eq!(
            macos[3],
            Path::new("/opt/homebrew/opt/llvm").join("bin/clang")
        );
        assert_eq!(macos.len(), 5);
        let linux = paths(Os::Linux, &none);
        assert_eq!(
            linux[2],
            Path::new("/one").join(format!("clang-{MAX_VERSION}"))
        );
        assert_eq!(
            linux[3],
            Path::new("/two").join(format!("clang-{MAX_VERSION}"))
        );
        assert_eq!(
            linux.last().unwrap(),
            &Path::new("/two").join(format!("clang-{MIN_VERSION}"))
        );
    }

    #[test]
    fn only_existing_files_are_candidates_and_each_once() {
        let search = Search {
            path: path_of(&["/bin", "/bin", "/usr/bin"]),
            ..Search::default()
        };
        let exists = |path: &Path| path == Path::new("/usr/bin").join("clang-18");
        let candidates = search.candidates(Os::Linux, &exists, &|| None);
        assert_eq!(
            candidates,
            [Candidate {
                path: Path::new("/usr/bin").join("clang-18"),
                origin: Origin::Default,
            }]
        );
    }

    fn report(major: u32) -> io::Result<String> {
        Ok(format!("clang version {major}.0.1\nTarget: x\n"))
    }

    #[test]
    fn the_first_supported_candidate_is_used() {
        let search = Search {
            path: path_of(&["/old", "/new"]),
            ..Search::default()
        };
        let version = |path: &Path| {
            if path.starts_with("/old") {
                report(14)
            } else {
                report(18)
            }
        };
        let clang =
            find_clang_with(&search, Os::Linux, &|_: &Path| true, &|| None, &version).unwrap();
        assert_eq!(clang.path, Path::new("/new").join("clang"));
        assert_eq!(clang.version, version_of(18));
    }

    fn version_of(major: u32) -> Version {
        version(major, 0, 1, false)
    }

    #[test]
    fn a_search_that_finds_nothing_usable_lists_what_it_tried() {
        let search = Search {
            path: path_of(&["/old"]),
            ..Search::default()
        };
        let exists = |path: &Path| path == Path::new("/old").join("clang");
        let error =
            find_clang_with(&search, Os::Linux, &exists, &|| None, &|_| report(14)).unwrap_err();
        assert_eq!(error.code, Some(codes::NO_CLANG));
        assert_eq!(error.message, "no usable `clang` was found");
        assert!(
            error.notes[0].starts_with("searched: `PINGUER_CLANG`"),
            "{error:?}"
        );
        assert!(
            error.notes[1]
                .ends_with("was rejected: clang 14.0.1 is older than the oldest supported"),
            "{error:?}"
        );
        assert!(error.help[0].contains("PINGUER_CLANG"), "{error:?}");
        let empty = find_clang_with(
            &Search::default(),
            Os::Windows,
            &|_: &Path| true,
            &|| None,
            &|_| report(18),
        )
        .unwrap_err();
        assert_eq!(empty.code, Some(codes::NO_CLANG));
        assert_eq!(empty.notes.len(), 1);
    }

    #[test]
    fn an_explicit_program_that_is_unusable_is_an_error_without_fallback() {
        let search = Search {
            variable: Some("/custom/clang".into()),
            path: path_of(&["/usr/bin"]),
            ..Search::default()
        };
        let everything = |_: &Path| true;
        let missing = |_: &Path| Err(io::Error::from(io::ErrorKind::NotFound));
        let error =
            find_clang_with(&search, Os::Linux, &everything, &|| None, &missing).unwrap_err();
        assert_eq!(error.code, Some(codes::CLANG_NOT_STARTED));
        assert_eq!(
            error.message,
            "`/custom/clang` (named by `PINGUER_CLANG`) could not be started"
        );
        let old = find_clang_with(&search, Os::Linux, &everything, &|| None, &|_| report(15))
            .unwrap_err();
        assert_eq!(old.code, Some(codes::CLANG_UNSUPPORTED));
        assert_eq!(
            old.message,
            "`/custom/clang` (named by `PINGUER_CLANG`) is clang 15.0.1, which cannot build Pinguer programs"
        );
        let other = find_clang_with(&search, Os::Linux, &everything, &|| None, &|_| {
            Ok("gcc 13\n".into())
        })
        .unwrap_err();
        assert_eq!(other.code, Some(codes::CLANG_UNSUPPORTED));
        let fine =
            find_clang_with(&search, Os::Linux, &everything, &|| None, &|_| report(19)).unwrap();
        assert_eq!(fine.path, Path::new("/custom/clang"));
    }

    #[test]
    fn a_blocked_program_is_recognized_on_windows_only() {
        let error = io::Error::from_raw_os_error(4551);
        assert_eq!(blocked(&error), cfg!(windows));
        assert!(!blocked(&io::Error::from(io::ErrorKind::NotFound)));
    }
}
