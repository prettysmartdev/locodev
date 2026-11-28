#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Git {
        action: String,
        group: String,
        input: String,
    },
    Cancel {
        operation: i64,
    },
    Validate,
    Preview,
    Apply {
        generation: String,
    },
    Up,
    Down,
    Status,
    Plan,
    Doctor,
    Probe,
    Pull,
    Test,
    Logs {
        repo: Option<String>,
    },
    Urls,
    Open {
        repo: String,
        name: String,
    },
}
pub struct CommandInfo {
    pub name: &'static str,
    pub arguments: &'static [&'static str],
}
pub const CATALOGUE: &[CommandInfo] = &[
    CommandInfo {
        name: "git",
        arguments: &["action", "group/repo", "input"],
    },
    CommandInfo {
        name: "preview",
        arguments: &[],
    },
    CommandInfo {
        name: "apply",
        arguments: &["generation"],
    },
    CommandInfo {
        name: "validate",
        arguments: &[],
    },
    CommandInfo {
        name: "up",
        arguments: &[],
    },
    CommandInfo {
        name: "down",
        arguments: &[],
    },
    CommandInfo {
        name: "status",
        arguments: &[],
    },
    CommandInfo {
        name: "plan",
        arguments: &[],
    },
    CommandInfo {
        name: "doctor",
        arguments: &[],
    },
    CommandInfo {
        name: "probe",
        arguments: &[],
    },
    CommandInfo {
        name: "pull",
        arguments: &[],
    },
    CommandInfo {
        name: "test",
        arguments: &[],
    },
    CommandInfo {
        name: "logs",
        arguments: &["repo?", "follow?", "cursor?", "print-cursor?"],
    },
    CommandInfo {
        name: "urls",
        arguments: &[],
    },
    CommandInfo {
        name: "open",
        arguments: &["repo", "name"],
    },
    CommandInfo {
        name: "cancel",
        arguments: &["operation"],
    },
];
impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Git { .. } => "git",
            Self::Cancel { .. } => "cancel",
            Self::Preview => "preview",
            Self::Apply { .. } => "apply",
            Self::Validate => "validate",
            Self::Up => "up",
            Self::Down => "down",
            Self::Status => "status",
            Self::Plan => "plan",
            Self::Doctor => "doctor",
            Self::Probe => "probe",
            Self::Pull => "pull",
            Self::Test => "test",
            Self::Logs { .. } => "logs",
            Self::Urls => "urls",
            Self::Open { .. } => "open",
        }
    }
}

impl Command {
    /// Palette/script adapters use the same typed command constructor. Log observer
    /// controls (follow/cursor) remain separate from the application request.
    pub fn from_arguments(name: &str, args: &[String]) -> anyhow::Result<Self> {
        use anyhow::{bail, ensure};
        let required = match name {
            "git" => 3,
            "open" => 2,
            "apply" | "cancel" => 1,
            "logs" => 0,
            _ => 0,
        };
        ensure!(
            args.len() >= required && args.len() <= if name == "logs" { 1 } else { required },
            "{name}: invalid arguments"
        );
        Ok(match name {
            "git" => Self::Git {
                action: args[0].clone(),
                group: args[1].clone(),
                input: args[2].clone(),
            },
            "cancel" => Self::Cancel {
                operation: args[0].parse()?,
            },
            "validate" => Self::Validate,
            "preview" => Self::Preview,
            "apply" => Self::Apply {
                generation: args[0].clone(),
            },
            "up" => Self::Up,
            "down" => Self::Down,
            "status" => Self::Status,
            "plan" => Self::Plan,
            "doctor" => Self::Doctor,
            "probe" => Self::Probe,
            "pull" => Self::Pull,
            "test" => Self::Test,
            "urls" => Self::Urls,
            "logs" => Self::Logs {
                repo: args.first().filter(|s| !s.is_empty()).cloned(),
            },
            "open" => Self::Open {
                repo: args[0].clone(),
                name: args[1].clone(),
            },
            _ => bail!("unknown command {name}"),
        })
    }
}

impl Command {
    /// Stable, versioned identity without persisting authored text or argument values.
    /// Length framing distinguishes arbitrary UTF-8 (including separators and NULs).
    pub(crate) fn request_fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut digest = Sha256::new();
        digest.update(b"lcd-request-v1");
        let mut field = |value: &str| {
            digest.update((value.len() as u64).to_be_bytes());
            digest.update(value.as_bytes());
        };
        field(self.name());
        match self {
            Self::Git {
                action,
                group,
                input,
            } => {
                field(action);
                field(group);
                field(input);
            }
            Self::Cancel { operation } => field(&operation.to_string()),
            Self::Apply { generation } => field(generation),
            Self::Open { repo, name } => {
                field(repo);
                field(name);
            }
            Self::Logs { repo } => {
                field(if repo.is_some() { "some" } else { "none" });
                if let Some(repo) = repo {
                    field(repo);
                }
            }
            Self::Validate
            | Self::Preview
            | Self::Up
            | Self::Down
            | Self::Status
            | Self::Plan
            | Self::Doctor
            | Self::Probe
            | Self::Pull
            | Self::Test
            | Self::Urls => {}
        }
        format!("v1:{:x}", digest.finalize())
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn fingerprints_are_unambiguous_and_cover_every_command() {
        // A persisted v1 fingerprint must remain readable across application upgrades.
        assert_eq!(
            Command::Open {
                repo: "api".into(),
                name: "web".into()
            }
            .request_fingerprint(),
            "v1:557366b1f8c9f9ed6d8e811a8a17e98e173755f7931235632ad1b30d01ab19f4"
        );
        let mut identities = std::collections::BTreeSet::new();
        for info in CATALOGUE {
            let args = match info.name {
                "git" => vec!["show".into(), "group".into(), "".into()],
                "open" => vec!["api".into(), "web".into()],
                "apply" => vec!["review".into()],
                "cancel" => vec!["1".into()],
                _ => vec![],
            };
            let command = Command::from_arguments(info.name, &args).unwrap();
            assert!(identities.insert(command.request_fingerprint()));
        }
        for command in [
            Command::Git {
                action: "commit".into(),
                group: "group".into(),
                input: "1".into(),
            },
            Command::Git {
                action: "commit".into(),
                group: "group".into(),
                input: "2".into(),
            },
            Command::Git {
                action: "push".into(),
                group: "group".into(),
                input: "1".into(),
            },
            Command::Git {
                action: "commit".into(),
                group: "other".into(),
                input: "1".into(),
            },
            Command::Open {
                repo: "a:b".into(),
                name: "c\n\0".into(),
            },
            Command::Open {
                repo: "a".into(),
                name: "b:c\n\0".into(),
            },
            Command::Open {
                repo: "web".into(),
                name: "api".into(),
            },
            Command::Logs {
                repo: Some(String::new()),
            },
            Command::Logs {
                repo: Some("api".into()),
            },
        ] {
            assert!(identities.insert(command.request_fingerprint()));
        }
    }
}
