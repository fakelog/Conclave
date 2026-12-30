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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_lowercase_ascii_source_sha_is_displayed() {
        let valid = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(valid_source_sha(valid), Some(valid));
        for invalid in [
            "",
            "0123456789abcdef0123456789abcdef0123456",
            "0123456789abcdef0123456789abcdef012345678",
            "0123456789ABCDEF0123456789abcdef01234567",
            "g123456789abcdef0123456789abcdef01234567",
            " 123456789abcdef0123456789abcdef01234567",
            "0123456789abcdef0123456789abcdef0123456\n",
            "0123456789abcdef0123456789abcdef0123456\0",
            "é123456789abcdef0123456789abcdef01234567",
        ] {
            assert_eq!(valid_source_sha(invalid), None);
        }
        assert_eq!(
            BuildIdentity {
                version: "1.2.3",
                source: None
            }
            .line("fixture"),
            "fixture 1.2.3 (build source: unrecorded)"
        );
        assert_eq!(
            BuildIdentity {
                version: "1.2.3",
                source: valid_source_sha(valid)
            }
            .line("fixture"),
            format!("fixture 1.2.3 (build source: {valid})")
        );
        let compiled = BuildIdentity::compiled();
        assert_eq!(compiled.version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(
            compiled.source_sha(),
            valid_source_sha(env!("CONCLAVE_RECORDED_BUILD_SOURCE_SHA"))
        );
    }

    #[test]
    fn standalone_flags_distinguish_cli_help_and_positional_text() {
        let flag = |args: &[&str], cli| {
            standalone_flag(&args.iter().map(OsString::from).collect::<Vec<_>>(), cli)
        };
        for name in ["--version", "-V"] {
            assert_eq!(flag(&[name], true), Some(StandaloneFlag::Version));
            assert_eq!(flag(&[name], false), Some(StandaloneFlag::Version));
            assert_eq!(flag(&[name, "extra"], true), Some(StandaloneFlag::Invalid));
            assert_eq!(flag(&[name, "extra"], false), Some(StandaloneFlag::Invalid));
        }
        for name in ["--help", "-h", "help"] {
            assert_eq!(flag(&[name], true), Some(StandaloneFlag::Help));
            assert_eq!(flag(&[name, "extra"], true), Some(StandaloneFlag::Invalid));
            assert_eq!(flag(&[name], false), None);
        }
        assert_eq!(flag(&[], true), Some(StandaloneFlag::Help));
        assert_eq!(flag(&[], false), None);
        for args in [
            vec!["send", "synthetic", "--version"],
            vec!["search", "--help"],
            vec!["providers"],
            vec!["status"],
            vec!["--version=1"],
            vec!["--internal-pdf-worker"],
        ] {
            assert_eq!(flag(&args, true), None);
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let invalid = OsString::from_vec(vec![0xff]);
            for first in ["--help", "--version"] {
                let args = [OsString::from(first), invalid.clone()];
                assert_eq!(standalone_flag(&args, true), Some(StandaloneFlag::Invalid));
            }
        }
    }
}
