//! `check`: every question about one name, its answers merged, ranked and reported.

use std::collections::BTreeMap;

use pk_cli_core::dates::fmt_rfc3339;
use pk_cli_core::CliError;
use serde::Serialize;

use crate::goods;
use crate::http::Office;
use crate::index::{self, Life, Record, Wanted};
use crate::names::{compare, content_words, without_disclaimed};

/// A mark outside the caller's classes is shown from this closeness of name on.
const NEAR_IDENTICAL: u32 = 85;

pub const NOTICE: &str = "This is a search of federal records, not legal advice. It does not say \
whether a name may be used or registered.";

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    /// Name closeness, lowered by up to half where the goods differ. Orders the list.
    pub rank: u32,
    pub name_score: u32,
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goods_score: Option<u32>,
    pub in_classes: bool,
    /// Close to the whole name or a variant, and not only to a part of it. Listed first.
    pub whole_name: bool,
    #[serde(flatten)]
    pub record: Record,
}

#[derive(Debug, Clone, Serialize)]
pub struct Asked {
    pub kind: &'static str,
    pub text: String,
    pub found: u64,
    pub read: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    #[serde(flatten)]
    pub wanted: Wanted,
    pub life: Life,
    /// When the office gave the oldest answer used.
    pub searched_at: String,
    pub newest_filing_in_index: String,
    pub searched: Vec<Asked>,
    pub hits: Vec<Hit>,
    pub other_classes: Vec<Hit>,
    /// Marks in other classes that are close, and not close enough for that list.
    pub other_classes_hidden: usize,
    /// Records read whose name is less close than the least asked for.
    pub less_close: usize,
    pub min: u32,
    pub not_searched: Vec<String>,
    pub notice: &'static str,
}

/// Check a caller's entry and put its parts in one form.
pub fn clean(mut w: Wanted) -> Result<Wanted, CliError> {
    w.name = w.name.trim().to_string();
    for text in std::iter::once(&w.name).chain(&w.variants).chain(&w.parts) {
        if content_words(text).is_empty() {
            return Err(CliError::Usage(format!(
                "\"{text}\" has no letters or digits to search"
            )));
        }
    }
    for class in &mut w.classes {
        let n: u32 = class.trim().trim_start_matches('0').parse().unwrap_or(0);
        if !(1..=45).contains(&n) {
            return Err(CliError::Usage(format!(
                "\"{class}\" is no class: classes are 1 to 45 (see https://www.uspto.gov/trademarks/basics/goods-and-services)"
            )));
        }
        *class = n.to_string();
    }
    let name = content_words(&w.name);
    for (word, list) in &mut w.synonyms {
        *word = content_words(word).join(" ");
        if !name.contains(word) {
            return Err(CliError::Usage(format!(
                "a synonym is given for \"{word}\", which is not one of the name's words ({})",
                name.join(", ")
            )));
        }
        list.retain(|s| !s.trim().is_empty());
        if list.is_empty() {
            return Err(CliError::Usage(format!("no synonym given for \"{word}\"")));
        }
    }
    Ok(w)
}

/// A mark's closeness to one text, with and without the words its owner disclaimed.
fn closest(text: &str, record: &Record, synonyms: &[(String, Vec<String>)]) -> (u32, String) {
    let whole = compare(text, &record.mark, synonyms);
    let core = without_disclaimed(&record.mark, &record.disclaimed)
        .map(|m| compare(text, &m, synonyms))
        .filter(|c| c.score.min(95) > whole.score);
    match core {
        Some(c) => (
            c.score.min(95),
            format!("{}, leaving out disclaimed words", c.why),
        ),
        None => (whole.score, whole.why.to_string()),
    }
}

/// Score a record. `found_by` is what the index matched it for: it also reads translations, so
/// a mark can match without showing the words.
pub fn judge(w: &Wanted, record: Record, found_by: &[&str]) -> Hit {
    let own = closest(&w.name, &record, &w.synonyms);
    let variants = w.variants.iter().map(|v| {
        let (s, text) = closest(v, &record, &[]);
        (s.min(97), format!("variant \"{v}\": {text}"))
    });
    let elsewhere = |kind: &str, floor: u32, what: &str| {
        found_by.contains(&kind).then(|| {
            let why = format!("{what} is in the record's translation or other text");
            (floor, why)
        })
    };
    let best = |all: Vec<(u32, String)>| {
        // The first of equals: the plainest reason.
        all.into_iter()
            .rev()
            .max_by_key(|(s, _)| *s)
            .unwrap_or_default()
    };
    let whole = best(
        std::iter::once(own)
            .chain(variants)
            .chain(elsewhere(index::EXACT, 80, "the whole name"))
            .chain(elsewhere(index::ALL_WORDS, 70, "every word of the name"))
            .collect(),
    );
    let whole_name = whole.0 >= 80 || found_by.contains(&index::ALL_WORDS);
    let parts = w.parts.iter().map(|p| {
        let (s, text) = closest(p, &record, &[]);
        (s * 4 / 5, format!("part \"{p}\": {text}"))
    });
    let (score, why) = best(
        std::iter::once(whole)
            .chain(parts)
            .chain(elsewhere(index::PART, 65, "the part given"))
            .collect(),
    );
    // A live record's struck-out classes no longer count; a dead one has only such classes.
    let current: Vec<_> = record
        .goods
        .iter()
        .filter(|g| g.active || !record.live)
        .cloned()
        .collect();
    let goods_score = goods::score(&w.goods, &w.classes, &current);
    let rank = goods_score.map_or(f64::from(score), |g| {
        f64::from(score) * (0.5 + 0.5 * f64::from(g) / 100.0)
    });
    Hit {
        rank: rank.round() as u32,
        name_score: score,
        why,
        goods_score,
        whole_name,
        in_classes: w.classes.is_empty() || current.iter().any(|g| w.classes.contains(&g.class)),
        record,
    }
}

pub struct Search {
    pub asked: Vec<Asked>,
    /// Best first.
    pub hits: Vec<Hit>,
    pub at: u64,
}

/// Ask everything about a name and rank what comes back.
pub fn search(
    office: &Office,
    w: &Wanted,
    life: Life,
    newest_first: bool,
    pages: u64,
) -> Result<Search, CliError> {
    let mut all: BTreeMap<String, (Record, Vec<&str>)> = BTreeMap::new();
    let mut asked = Vec::new();
    let mut at = u64::MAX;
    for q in index::plan(w) {
        let found = index::run(office, &q, w, life, newest_first, pages)?;
        at = at.min(found.at);
        asked.push(Asked {
            kind: q.kind,
            text: q.text,
            found: found.total,
            read: found.records.len() as u64,
        });
        for r in found.records {
            all.entry(r.serial.clone())
                .or_insert_with(|| (r, Vec::new()))
                .1
                .push(q.kind);
        }
    }
    let mut hits: Vec<Hit> = all
        .into_values()
        .map(|(r, kinds)| judge(w, r, &kinds))
        .collect();
    hits.sort_by(|a, b| {
        let key = |h: &Hit| {
            (
                h.record.live,
                h.whole_name,
                h.rank,
                h.name_score,
                h.record.filed.clone(),
            )
        };
        key(b).cmp(&key(a))
    });
    Ok(Search { asked, hits, at })
}

pub fn report(
    office: &Office,
    w: Wanted,
    life: Life,
    min: u32,
    pages: u64,
) -> Result<Report, CliError> {
    let newest = index::newest_filing(office)?;
    let found = search(office, &w, life, false, pages)?;
    let total = found.hits.len();
    let near: Vec<Hit> = found
        .hits
        .into_iter()
        .filter(|h| h.name_score >= min)
        .collect();
    let less_close = total - near.len();
    let (hits, outside): (Vec<Hit>, Vec<Hit>) = near.into_iter().partition(|h| h.in_classes);
    let (other_classes, hidden): (Vec<Hit>, Vec<Hit>) = outside
        .into_iter()
        .partition(|h| h.name_score >= NEAR_IDENTICAL);
    Ok(Report {
        not_searched: not_searched(&w, life, &newest, &found.asked),
        wanted: w,
        life,
        searched_at: fmt_rfc3339(found.at as i64),
        newest_filing_in_index: newest,
        searched: found.asked,
        hits,
        other_classes,
        other_classes_hidden: hidden.len(),
        less_close,
        min,
        notice: NOTICE,
    })
}

fn not_searched(w: &Wanted, life: Life, newest: &str, asked: &[Asked]) -> Vec<String> {
    let mut out: Vec<String> = [
        "State trademark registers.",
        "Unregistered use, which can also give rights: shops, books, apps, websites, social media, company and domain names.",
        "Other countries' registers.",
        "Pictures and logos without these words.",
    ]
    .map(String::from)
    .to_vec();
    out.push(format!(
        "Applications not yet in the index: the newest filing date in it is {newest}."
    ));
    match life {
        Life::Live => out.push("Dead records (--status all shows them).".into()),
        Life::Dead => out.push("Live records (--status all shows them).".into()),
        Life::All => {}
    }
    if w.parts.is_empty() && content_words(&w.name).len() > 1 {
        out.push(if w.goods.is_empty() {
            "Marks that share only part of the name (--goods or --part looks for them).".into()
        } else {
            "Marks for other goods that share only part of the name (--part looks for them).".into()
        });
    }
    if w.synonyms.is_empty() {
        out.push("Names with the same meaning in other words (--synonym adds them).".into());
    }
    if !w.classes.is_empty() {
        out.push(format!(
            "Spelling, sound, variant, synonym and part searches outside class {}.",
            w.classes.join(", ")
        ));
    }
    for a in asked.iter().filter(|a| a.read < a.found) {
        out.push(format!(
            "{} of the {} records found by \"{}\" ({}); --pages reads more.",
            a.found - a.read,
            a.found,
            a.kind,
            a.text
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goods::parse;

    fn record(mark: &str, goods: &str) -> Record {
        Record {
            serial: "90000000".into(),
            mark: mark.into(),
            owner: "Example Owner LLC".into(),
            live: true,
            status: String::new(),
            filed: None,
            published: None,
            registered: None,
            registration: None,
            ended: None,
            goods: vec![parse(goods)],
            disclaimed: String::new(),
            translation: String::new(),
            link: String::new(),
        }
    }

    fn wanted() -> Wanted {
        Wanted {
            name: "Purple Teapot".into(),
            classes: vec!["21".into()],
            goods: "teapots".into(),
            ..Wanted::default()
        }
    }

    #[test]
    fn like_goods_rank_above_other_goods() {
        let w = wanted();
        let near = judge(&w, record("PURPLE TEAPOTS", "IC 021: Teapots."), &[]);
        let far = judge(&w, record("PURPLE TEAPOT", "IC 012: Bicycles."), &[]);
        assert!(near.rank > far.rank && near.name_score < far.name_score);
        assert!(near.in_classes && !far.in_classes);
    }

    #[test]
    fn a_struck_class_of_a_live_record_does_not_count() {
        let h = judge(
            &wanted(),
            record("PURPLE TEAPOT", "(CANCELLED) IC 021: Teapots."),
            &[],
        );
        assert!(!h.in_classes);
        assert_eq!(h.goods_score, Some(0));
    }

    #[test]
    fn variants_and_parts_lift_a_mark() {
        let mut w = wanted();
        assert!(judge(&w, record("TEAPOT", "IC 021: Teapots."), &[]).name_score <= 70);
        w.parts = vec!["teapot".into()];
        let h = judge(&w, record("TEAPOT", "IC 021: Teapots."), &[]);
        assert_eq!(
            (h.name_score, h.why.as_str()),
            (80, "part \"teapot\": identical")
        );
        assert!(!h.whole_name);
        w.variants = vec!["Violet Kettle".into()];
        assert_eq!(
            judge(&w, record("VIOLET KETTLE", "IC 021: Teapots."), &[]).name_score,
            97
        );
    }

    #[test]
    fn disclaimed_words_do_not_hide_a_like_mark() {
        let mut r = record("TEAPOT BOOKS", "IC 021: Teapots.");
        let before = judge(&wanted(), r.clone(), &[]).name_score;
        r.disclaimed = "\"BOOKS\"".into();
        let h = judge(&wanted(), r, &[]);
        assert!(
            h.name_score > before && h.why.contains("disclaimed"),
            "{h:?}"
        );
    }

    #[test]
    fn a_match_in_a_translation_is_not_lost() {
        let r = record("THEIERE VIOLETTE", "IC 021: Teapots.");
        assert!(judge(&wanted(), r.clone(), &[]).name_score < 50);
        let h = judge(&wanted(), r, &[index::EXACT]);
        assert_eq!((h.name_score, h.whole_name), (80, true));
        assert!(h.why.contains("translation"));
    }

    #[test]
    fn entries_are_checked() {
        let bad = |f: &dyn Fn(&mut Wanted)| {
            let mut w = wanted();
            f(&mut w);
            assert_eq!(clean(w).unwrap_err().exit_code(), 2);
        };
        bad(&|w| w.name = " !? ".into());
        bad(&|w| w.classes = vec!["46".into()]);
        bad(&|w| w.classes = vec!["x".into()]);
        bad(&|w| w.synonyms = vec![("kettle".into(), vec!["pot".into()])]);
        bad(&|w| w.synonyms = vec![("teapot".into(), vec![" ".into()])]);
        let mut w = wanted();
        w.classes = vec!["009".into()];
        assert_eq!(clean(w).unwrap().classes, ["9"]);
    }
}
