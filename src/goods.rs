//! How close two lists of goods and services are.

use crate::names::{stem, words};
use std::collections::BTreeSet;

// Besides grammar, words that say how goods are delivered and not what they are.
const FILLER: [&str; 31] = [
    "the",
    "a",
    "an",
    "of",
    "and",
    "or",
    "for",
    "in",
    "on",
    "to",
    "with",
    "by",
    "from",
    "namely",
    "featuring",
    "including",
    "goods",
    "services",
    "nature",
    "field",
    "relating",
    "being",
    "all",
    "other",
    "electronic",
    "downloadable",
    "printed",
    "recorded",
    "online",
    "via",
    "use",
];

/// One class of a record: `IC 030: Tea...`, perhaps marked as no longer in force.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClassGoods {
    pub class: String,
    pub active: bool,
    pub text: String,
}

/// Read the index's `(ABANDONED) IC 030: Tea.` form.
pub fn parse(entry: &str) -> ClassGoods {
    let (head, text) = entry.split_once(':').unwrap_or(("", entry));
    let class = head
        .rsplit("IC ")
        .next()
        .map(|c| c.trim().trim_end_matches('.'))
        .filter(|c| !c.is_empty() && c.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or("");
    ClassGoods {
        class: class.trim_start_matches('0').to_string(),
        active: !head.trim_start().starts_with('('),
        text: if class.is_empty() {
            entry.trim().into()
        } else {
            text.trim().into()
        },
    }
}

/// The words that say what the goods are, stemmed.
pub fn terms(text: &str) -> BTreeSet<String> {
    words(text)
        .iter()
        .filter(|w| w.len() > 2 && !FILLER.contains(&w.as_str()))
        .map(|w| stem(w))
        .collect()
}

/// The same words as they are written and stemmed: the index does not join "book" and "books".
pub fn search_words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in words(text) {
        if w.len() > 2 && !FILLER.contains(&w.as_str()) {
            for form in [stem(&w), w] {
                if !out.contains(&form) {
                    out.push(form);
                }
            }
        }
    }
    out
}

/// 0 to 100, or `None` when the caller named neither goods nor classes. The caller's goods words
/// count 60 and a shared class 40; with only one of the two given, it counts 100. Each further
/// word found halves what is missing, so a long list of goods does not lower a match on one.
pub fn score(goods: &str, classes: &[String], record: &[ClassGoods]) -> Option<u32> {
    let wanted = terms(goods);
    let same_class = record.iter().any(|g| classes.contains(&g.class));
    let class_part = if same_class { 100.0 } else { 0.0 };
    let text_part = |wanted: &BTreeSet<String>| {
        let have: BTreeSet<String> = record.iter().flat_map(|g| terms(&g.text)).collect();
        let found = wanted.intersection(&have).count();
        let share = found as f64 / wanted.len() as f64;
        100.0 * share.max(1.0 - 0.5f64.powi(found as i32))
    };
    let value = match (wanted.is_empty(), classes.is_empty()) {
        (true, true) => return None,
        (true, false) => class_part,
        (false, true) => text_part(&wanted),
        (false, false) => 0.4 * class_part + 0.6 * text_part(&wanted),
    };
    Some(value.round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_entry_splits() {
        let g = parse("(ABANDONED) IC 030: Tea: black and green.");
        assert_eq!((g.class.as_str(), g.active), ("30", false));
        assert_eq!(g.text, "Tea: black and green.");
        let g = parse("IC 009: Software.");
        assert_eq!((g.class.as_str(), g.active), ("9", true));
        assert_eq!(parse("Loose text").text, "Loose text");
    }

    #[test]
    fn goods_and_class_both_count() {
        let record = [parse("IC 021: Teapots and tea cups.")];
        let class = ["21".to_string()];
        assert_eq!(score("", &[], &record), None);
        assert_eq!(score("teapots", &class, &record), Some(100));
        assert_eq!(score("teapots", &[], &record), Some(100));
        assert_eq!(score("bicycles", &class, &record), Some(40));
        assert_eq!(
            score("teapots, kettles, stories, toys, plush", &[], &record),
            Some(50)
        );
        assert_eq!(score("", &["9".to_string()], &record), Some(0));
    }
}
