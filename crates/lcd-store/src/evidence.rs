#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    Success,
    Failure,
    Timeout,
    Unavailable,
    OwnershipUnknown,
    Malformed,
    Unknown,
    Stale,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Readiness,
    Liveness,
    Prerequisite,
    Repository,
    State,
    Presence,
    Build,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Observation {
    pub kind: Kind,
    pub subject: String,
    pub generation: String,
    pub timestamp: u64,
    pub outcome: Outcome,
    pub diagnostic: String,
}
impl Observation {
    pub fn fresh_outcome(&self, now: u64, max_age: u64) -> Outcome {
        if now < self.timestamp || now - self.timestamp > max_age {
            Outcome::Stale
        } else {
            self.outcome
        }
    }
}
