use lcd_store::evidence::Observation;
pub(crate) fn display(e: &Observation, now: u64) -> String {
    format!(
        "{} {:?}: {:?} — {} (retry: lcd probe / lcd doctor)\n",
        e.subject,
        e.kind,
        e.fresh_outcome(now, 30),
        e.diagnostic
    )
}
