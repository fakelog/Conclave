//! Offline identity declared at build time. It is not a signature, binary
//! checksum, provenance verification, or a request to open any workspace.
use std::ffi::{OsStr, OsString};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildIdentity {
    version: &'static str,
    source: Option<&'static str>,
}

fn valid_source_sha(value: &str) -> Option<&str> {
    (value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(value)
}

impl BuildIdentity {
    /// No runtime environment, Git command, workspace, provider or clock.
    /// A build without an explicitly recorded valid SHA is unrecorded.
    pub fn compiled() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            source: valid_source_sha(env!("CONCLAVE_RECORDED_BUILD_SOURCE_SHA")),
        }
    }

    pub fn version(self) -> &'static str {
        self.version
    }

    pub fn source_sha(self) -> Option<&'static str> {
        self.source
    }

    /// Suitable for CLI/GUI support diagnostics; no workspace data.
    pub fn line(self, program: &str) -> String {
        format!(
            "{program} {} (build source: {})",
            self.version(),
            self.source_sha().unwrap_or("unrecorded")
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandaloneFlag {
    Version,
    Help,
    Invalid,
}

/// Recognize only an exact standalone first flag. Reject extra arguments
/// before opening the workspace, rather than silently ignoring them. Flags
/// in other commands' positional text retain their existing interpretation.
pub fn standalone_flag(args: &[OsString], allow_help: bool) -> Option<StandaloneFlag> {
    let Some(first) = args.first().map(OsString::as_os_str) else {
        // The existing CLI no-argument command only prints usage.
        return allow_help.then_some(StandaloneFlag::Help);
    };
    let flag = if first == OsStr::new("--version") || first == OsStr::new("-V") {
        StandaloneFlag::Version
    } else if allow_help
        && (first == OsStr::new("--help")
            || first == OsStr::new("-h")
            || first == OsStr::new("help"))
    {
        StandaloneFlag::Help
    } else {
        return None;
    };
    Some(if args.len() == 1 {
        flag
    } else {
        StandaloneFlag::Invalid
    })
}
