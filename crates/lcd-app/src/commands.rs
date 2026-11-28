#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Validate,
    Preview,
    Apply { generation: String },
    Up,
    Down,
    Status,
    Plan,
    Doctor,
    Probe,
    Pull,
    Test,
    Logs { repo: Option<String> },
    Urls,
    Open { repo: String, name: String },
}
pub struct CommandInfo {
    pub name: &'static str,
    pub arguments: &'static [&'static str],
}
pub const CATALOGUE: &[CommandInfo] = &[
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
];
impl Command {
    pub fn name(&self) -> &'static str {
        match self {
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
            "open" => 2,
            "apply" => 1,
            "logs" => 0,
            _ => 0,
        };
        ensure!(
            args.len() >= required && args.len() <= if name == "logs" { 1 } else { required },
            "{name}: invalid arguments"
        );
        Ok(match name {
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
