//! Naming and checking artifact paths.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use pinguer_driver::{Arch, Os, OutputError, Target, check_output, executable_name};

const WINDOWS: Target = Target::new(Arch::X86_64, Os::Windows);
const LINUX: Target = Target::new(Arch::Aarch64, Os::Linux);
const MACOS: Target = Target::new(Arch::Aarch64, Os::MacOs);

/// A temporary directory, unique to one test, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pinguer-driver-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, "func main() {\n}\n").unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn name(source: &str, target: &Target) -> Option<OsString> {
    executable_name(Path::new(source), target)
}

#[test]
fn executables_are_named_after_the_source_file() {
    assert_eq!(name("hello.pgr", &WINDOWS), Some("hello.exe".into()));
    assert_eq!(name("hello.pgr", &LINUX), Some("hello".into()));
    assert_eq!(name("hello.pgr", &MACOS), Some("hello".into()));
    assert_eq!(name("src/app.v1.pgr", &WINDOWS), Some("app.v1.exe".into()));
    assert_eq!(name("noextension", &LINUX), Some("noextension".into()));
    assert_eq!(
        name("m\u{ed}dia \u{1F427}.pgr", &WINDOWS),
        Some("m\u{ed}dia \u{1F427}.exe".into())
    );
    assert_eq!(name("..", &LINUX), None);
    assert_eq!(name("", &LINUX), None);
}

#[cfg(unix)]
#[test]
fn names_that_are_not_unicode_are_kept() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let source = std::ffi::OsStr::from_bytes(b"caf\xE9.pgr");
    let expected = OsString::from_vec(b"caf\xE9".to_vec());
    assert_eq!(executable_name(Path::new(source), &LINUX), Some(expected));
}

#[cfg(windows)]
#[test]
fn names_that_are_not_unicode_are_kept() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    // An unpaired surrogate, which no `str` can hold.
    let source = OsString::from_wide(&[
        0xD800,
        u16::from(b'.'),
        u16::from(b'p'),
        u16::from(b'g'),
        u16::from(b'r'),
    ]);
    let name = executable_name(Path::new(&source), &WINDOWS).unwrap();
    let wide: Vec<u16> = name.encode_wide().collect();
    assert_eq!(
        wide,
        [
            0xD800,
            u16::from(b'.'),
            u16::from(b'e'),
            u16::from(b'x'),
            u16::from(b'e')
        ]
    );
}

#[test]
fn outputs_that_would_destroy_something_are_rejected() {
    let dir = TempDir::new("outputs");
    let source = dir.file("prog.pgr");
    assert_eq!(check_output(&source, &source), Err(OutputError::IsSource));
    // The same file under another spelling.
    let spelled = dir.0.join(".").join("prog.pgr");
    assert_eq!(check_output(&spelled, &source), Err(OutputError::IsSource));
    assert_eq!(check_output(&dir.0, &source), Err(OutputError::IsDirectory));
    let missing = dir.0.join("missing").join("prog");
    assert_eq!(
        check_output(&missing, &source),
        Err(OutputError::NoDirectory)
    );
    assert_eq!(
        check_output(Path::new(".."), &source),
        Err(OutputError::NoFileName)
    );
}

#[cfg(unix)]
#[test]
fn hard_and_symbolic_links_to_the_source_are_rejected() {
    let dir = TempDir::new("links");
    let source = dir.file("prog.pgr");
    let hard = dir.0.join("hard.pgr");
    std::fs::hard_link(&source, &hard).unwrap();
    assert_eq!(check_output(&hard, &source), Err(OutputError::IsSource));
    let symbolic = dir.0.join("symbolic.pgr");
    std::os::unix::fs::symlink(&source, &symbolic).unwrap();
    assert_eq!(check_output(&symbolic, &source), Err(OutputError::IsSource));
}

#[test]
fn other_outputs_are_accepted() {
    let dir = TempDir::new("accepted");
    let source = dir.file("prog.pgr");
    // A new file, an existing one to replace, and a Unicode name.
    for output in [
        dir.0.join("prog.exe"),
        dir.file("old"),
        dir.0.join("m\u{ed}dia \u{1F427}"),
    ] {
        assert_eq!(
            check_output(&output, &source),
            Ok(()),
            "{}",
            output.display()
        );
    }
    // A bare file name is in the current directory, which exists.
    assert_eq!(check_output(Path::new("prog-output"), &source), Ok(()));
}

#[test]
fn errors_are_described_in_english() {
    let messages: Vec<String> = [
        OutputError::NoFileName,
        OutputError::IsSource,
        OutputError::IsDirectory,
        OutputError::NoDirectory,
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(
        messages,
        [
            "the output path has no file name",
            "the output path is the source file",
            "the output path is a directory",
            "the directory of the output path does not exist",
        ]
    );
}
