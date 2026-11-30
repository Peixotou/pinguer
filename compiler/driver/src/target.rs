//! Compilation targets (COMPILATION_MODEL.md §4, ADR-0037).
//!
//! A target is a description. Which targets programs can be built for is
//! established by code generation and its tests (Phase 04B).

use std::fmt;

/// An instruction set architecture of a v0.1 target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arch {
    /// x86-64.
    X86_64,
    /// ARM64, also called AArch64.
    Aarch64,
}

/// An operating system of a v0.1 target, with its environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    /// Windows, with the MSVC environment.
    Windows,
    /// Linux, with the GNU C library.
    Linux,
    /// macOS.
    MacOs,
}

/// The order of the bytes of an integer in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ByteOrder {
    /// The least significant byte first: every v0.1 target (ABI.md §1).
    LittleEndian,
}

/// The file format of an executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExecutableFormat {
    /// Portable Executable, on Windows.
    Pe,
    /// Executable and Linkable Format, on Linux.
    Elf,
    /// Mach-O, on macOS.
    MachO,
}

/// A target: an architecture and an operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    /// The architecture.
    pub arch: Arch,
    /// The operating system.
    pub os: Os,
}

impl Target {
    /// The six targets of v0.1.
    pub const ALL: [Target; 6] = [
        Target::new(Arch::X86_64, Os::Windows),
        Target::new(Arch::Aarch64, Os::Windows),
        Target::new(Arch::X86_64, Os::Linux),
        Target::new(Arch::Aarch64, Os::Linux),
        Target::new(Arch::X86_64, Os::MacOs),
        Target::new(Arch::Aarch64, Os::MacOs),
    ];

    /// The target with this architecture and operating system.
    #[must_use]
    pub const fn new(arch: Arch, os: Os) -> Self {
        Self { arch, os }
    }

    /// The target the compiler was built for, if it is a v0.1 target.
    #[must_use]
    pub fn host() -> Option<Target> {
        let arch = if cfg!(target_arch = "x86_64") {
            Arch::X86_64
        } else if cfg!(target_arch = "aarch64") {
            Arch::Aarch64
        } else {
            return None;
        };
        let os = if cfg!(all(target_os = "windows", target_env = "msvc")) {
            Os::Windows
        } else if cfg!(all(target_os = "linux", target_env = "gnu")) {
            Os::Linux
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            return None;
        };
        Some(Target::new(arch, os))
    }

    /// The v0.1 target whose LLVM target triple is `triple`, if any.
    #[must_use]
    pub fn from_triple(triple: &str) -> Option<Target> {
        Target::ALL
            .into_iter()
            .find(|target| target.triple() == triple)
    }

    /// The LLVM target triple.
    #[must_use]
    pub fn triple(&self) -> &'static str {
        match (self.arch, self.os) {
            (Arch::X86_64, Os::Windows) => "x86_64-pc-windows-msvc",
            (Arch::Aarch64, Os::Windows) => "aarch64-pc-windows-msvc",
            (Arch::X86_64, Os::Linux) => "x86_64-unknown-linux-gnu",
            (Arch::Aarch64, Os::Linux) => "aarch64-unknown-linux-gnu",
            (Arch::X86_64, Os::MacOs) => "x86_64-apple-darwin",
            (Arch::Aarch64, Os::MacOs) => "aarch64-apple-darwin",
        }
    }

    /// The width of a pointer in bits: 64 on every v0.1 target.
    #[must_use]
    pub fn pointer_width(&self) -> u32 {
        64
    }

    /// The byte order.
    #[must_use]
    pub fn byte_order(&self) -> ByteOrder {
        ByteOrder::LittleEndian
    }

    /// The format of executables.
    #[must_use]
    pub fn executable_format(&self) -> ExecutableFormat {
        match self.os {
            Os::Windows => ExecutableFormat::Pe,
            Os::Linux => ExecutableFormat::Elf,
            Os::MacOs => ExecutableFormat::MachO,
        }
    }

    /// The extension of executable file names, with its dot, or nothing.
    #[must_use]
    pub fn executable_extension(&self) -> &'static str {
        match self.os {
            Os::Windows => ".exe",
            Os::Linux | Os::MacOs => "",
        }
    }

    /// The file name of the runtime library built for the target
    /// (ADR-0036), as Rust names static libraries there.
    #[must_use]
    pub fn runtime_library(&self) -> &'static str {
        match self.os {
            Os::Windows => "pinguer_runtime.lib",
            Os::Linux | Os::MacOs => "libpinguer_runtime.a",
        }
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.triple())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_the_target_the_compiler_was_built_for() {
        let host = Target::host();
        let expected = if cfg!(all(
            target_arch = "x86_64",
            target_os = "windows",
            target_env = "msvc"
        )) {
            Some("x86_64-pc-windows-msvc")
        } else if cfg!(all(target_arch = "aarch64", target_os = "macos")) {
            Some("aarch64-apple-darwin")
        } else if cfg!(all(
            target_arch = "x86_64",
            target_os = "linux",
            target_env = "gnu"
        )) {
            Some("x86_64-unknown-linux-gnu")
        } else {
            host.map(|host| host.triple())
        };
        assert_eq!(host.map(|host| host.triple()), expected);
        if let Some(host) = host {
            assert_eq!(host.pointer_width(), usize::BITS);
            assert_eq!(host.byte_order(), ByteOrder::LittleEndian);
            // The host stores the least significant byte first.
            assert_eq!(1u16.to_ne_bytes(), [1, 0]);
        }
    }

    #[test]
    fn every_target_has_a_triple_that_names_it() {
        for target in Target::ALL {
            assert_eq!(Target::from_triple(target.triple()), Some(target));
            assert_eq!(target.to_string(), target.triple());
        }
        let triples: std::collections::HashSet<_> =
            Target::ALL.iter().map(Target::triple).collect();
        assert_eq!(triples.len(), 6);
    }

    #[test]
    fn other_triples_are_not_v0_1_targets() {
        for triple in [
            "",
            "x86_64",
            "i686-pc-windows-msvc",
            "x86_64-pc-windows-gnu",
            "x86_64-unknown-linux-musl",
            "wasm32-unknown-unknown",
            "riscv64gc-unknown-linux-gnu",
            "X86_64-PC-WINDOWS-MSVC",
        ] {
            assert_eq!(Target::from_triple(triple), None, "{triple:?}");
        }
    }

    #[test]
    fn file_formats_and_names_follow_the_operating_system() {
        for target in Target::ALL {
            let (format, extension, runtime) = match target.os {
                Os::Windows => (ExecutableFormat::Pe, ".exe", "pinguer_runtime.lib"),
                Os::Linux => (ExecutableFormat::Elf, "", "libpinguer_runtime.a"),
                Os::MacOs => (ExecutableFormat::MachO, "", "libpinguer_runtime.a"),
            };
            assert_eq!(target.executable_format(), format);
            assert_eq!(target.executable_extension(), extension);
            assert_eq!(target.runtime_library(), runtime);
            assert_eq!(target.pointer_width(), 64);
        }
    }

    #[test]
    fn the_host_executable_extension_is_the_platforms() {
        if let Some(host) = Target::host() {
            let extension = std::env::consts::EXE_SUFFIX;
            assert_eq!(host.executable_extension(), extension);
        }
    }
}
