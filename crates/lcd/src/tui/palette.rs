//! Small, deterministic subsequence search, ranked by contiguous and early matches.
pub fn matches(query: &str) -> Vec<&'static str> {
    let query = query.to_lowercase();
    let mut matches: Vec<_> = super::palette_names()
        .into_iter()
        .filter_map(|name| {
            let mut rest = name;
            let mut score = 0;
            for c in query.chars().filter(|c| !c.is_whitespace()) {
                let pos = rest.find(c)?;
                score += pos;
                rest = &rest[pos + c.len_utf8()..];
            }
            Some((score, name))
        })
        .collect();
    matches.sort_by_key(|(score, _)| *score);
    matches.into_iter().map(|(_, name)| name).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fuzzy_search_and_empty_results() {
        assert!(matches("vrnt").contains(&"variant"));
        assert_eq!(matches("APLY"), vec!["apply"]);
        assert!(matches("zzzz").is_empty());
        assert_eq!(matches("").len(), super::super::palette_names().len());
    }
}
