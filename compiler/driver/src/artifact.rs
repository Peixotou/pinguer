//! The paths of a build's artifacts (ADR-0037).

use std::ffi::OsString;
use std::fmt;
use std::path::Path;

use crate::Target;

/// Why an output path cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputError {
    /// The path has no file name, such as `..` or a root.
    NoFileName,
    /// The path names the source file.
    IsSource,
    /// The path names a directory.
    IsDirectory,
    /// The directory of the path does not exist.
    NoDirectory,
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            OutputError::NoFileName => "the output path has no file name",
            OutputError::IsSource => "the output path is the source file",
            OutputError::IsDirectory => "the output path is a directory",
            OutputError::NoDirectory => "the directory of the output path does not exist",
        })
    }
}

/// The file name of the executable built from `source` for `target`: the
/// source file's name without its extension, followed by the target's
/// executable extension. `None` if `source` has no file name.
#[must_use]
pub fn executable_name(source: &Path, target: &Target) -> Option<OsString> {
    let mut name = source.file_stem()?.to_owned();
    name.push(target.executable_extension());
    Some(name)
}

/// Checks that an artifact can be written at `output` without destroying
/// the source file `source` or a directory. Another existing file may be
/// replaced, as by other compilers.
///
/// # Errors
///
/// Returns why the path cannot be written.
pub fn check_output(output: &Path, source: &Path) -> Result<(), OutputError> {
    if output.file_name().is_none() {
        return Err(OutputError::NoFileName);
    }
    if output.is_dir() {
        return Err(OutputError::IsDirectory);
    }
    if let Some(directory) = output.parent()
        && !directory.as_os_str().is_empty()
        && !directory.is_dir()
    {
        return Err(OutputError::NoDirectory);
    }
    if same_file(output, source) {
        return Err(OutputError::IsSource);
    }
    Ok(())
}

/// Returns `true` if `a` and `b` name the same existing file. On Unix-like
/// systems they are compared by device and inode, which detects every
/// spelling, symbolic link and hard link; elsewhere by their canonical
/// paths, which do not reveal hard links (ADR-0037).
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (a.metadata(), b.metadata()) {
            return a.dev() == b.dev() && a.ino() == b.ino();
        }
        false
    }
    #[cfg(not(unix))]
    {
        matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }
}
