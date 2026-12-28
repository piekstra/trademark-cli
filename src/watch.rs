//! `watch run`: what is new about each name and filing since the last run.

use std::collections::BTreeMap;

use pk_cli_core::dates::{add_days, days_between, fmt_iso, parse_iso, Civil};
use pk_cli_core::CliError;
use serde::Serialize;

use crate::check::{self, Hit};
use crate::http::Office;
use crate::index::{self, Life, Record, Wanted};
use crate::rules::{self, Deadline};
use crate::status::{self, Case};
use crate::store::{FilingState, NameState, Seen, State, WatchList};

/// A deadline is announced once at each of these many days before it, and once when it passed.
const ANNOUNCE: [i64; 6] = [90, 30, 14, 7, 1, -1];
/// After an entry changed, an older mark it now finds is news only if filed this recently.
const LATE_FILINGS: i64 = 60;
/// An index whose newest filing is older than this has stopped being filled.
const STALE_DAYS: i64 = 21;

#[derive(Debug, Serialize)]
pub struct MarkNews {
    pub watched: String,
    /// `new`, `published`, `registered`, `dead` or `live again`.
    pub event: &'static str,
    /// Last day to oppose, for a published mark.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oppose_by: Option<String>,
    #[serde(flatten)]
    pub hit: Hit,
}

#[derive(Debug, Serialize)]
pub struct FilingNews {
    pub serial: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub mark: String,
    pub status: String,
    pub status_changed: bool,
    /// New entries in the office's history.
    pub events: Vec<String>,
    /// Deadlines that came near or passed.
    pub deadlines: Vec<Deadline>,
    pub link: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub marks: Vec<MarkNews>,
    pub filings: Vec<FilingNews>,
    /// Entries looked at for the first time: what they found is the start, not news.
    pub started: Vec<String>,
    pub notes: Vec<String>,
}

impl Outcome {
    pub fn has_news(&self) -> bool {
        !self.marks.is_empty() || !self.filings.is_empty()
    }
}

fn seen(r: &Record) -> Seen {
    Seen {
        live: r.live,
        published: r.published.clone(),
        registered: r.registered.clone(),
    }
}

/// What a mark's change since last time is called, if it is one worth a word.
fn change(before: &Seen, now: &Seen) -> Option<&'static str> {
    if before.live != now.live {
        Some(if now.live { "live again" } else { "dead" })
    } else if !now.live {
        None
    } else if before.registered.is_none() && now.registered.is_some() {
        Some("registered")
    } else if now.published.is_some() && before.published != now.published {
        Some("published")
    } else {
        None
    }
}

/// Compare one name's hits with its last state. Returns its news and the state to keep.
fn compare_name(
    wanted: &Wanted,
    hits: Vec<Hit>,
    old: Option<&NameState>,
    today: Civil,
) -> (Vec<MarkNews>, NameState) {
    let mut marks: BTreeMap<String, Seen> = old.map(|o| o.marks.clone()).unwrap_or_default();
    let mut news = Vec::new();
    // With a changed entry, or after a long gap in runs, only late filings are news.
    let since = old.filter(|o| o.wanted != *wanted).map(|o| {
        let last = parse_iso(&o.last_run).unwrap_or(today);
        fmt_iso(add_days(last, -LATE_FILINGS))
    });
    for hit in hits {
        let now = seen(&hit.record);
        let event = match (old, marks.get(&hit.record.serial)) {
            (None, _) => None,
            (Some(_), Some(before)) => change(before, &now),
            (Some(_), None) if !now.live => None,
            (Some(_), None) => match &since {
                Some(day) if hit.record.filed.as_ref().is_some_and(|f| f < day) => None,
                _ => Some("new"),
            },
        };
        marks.insert(hit.record.serial.clone(), now);
        if let Some(event) = event {
            let oppose_by = hit
                .record
                .published
                .as_deref()
                .filter(|_| hit.record.registered.is_none())
                .and_then(|p| parse_iso(p).ok())
                .map(|p| add_days(p, 30))
                .filter(|d| *d >= today && matches!(event, "published" | "new"))
                .map(fmt_iso);
            news.push(MarkNews {
                watched: wanted.name.clone(),
                event,
                oppose_by,
                hit,
            });
        }
    }
    let state = NameState {
        wanted: wanted.clone(),
        last_run: fmt_iso(today),
        marks,
    };
    (news, state)
}

fn compare_filing(
    case: &Case,
    label: &str,
    old: Option<&FilingState>,
    today: Civil,
) -> (Option<FilingNews>, FilingState) {
    let events: Vec<String> = case
        .history
        .iter()
        .map(|e| format!("{} {}", fmt_iso(e.date), e.description))
        .collect();
    // Counted, since the office can log the same words twice on one day.
    let mut known: BTreeMap<&str, usize> = BTreeMap::new();
    for e in old.iter().flat_map(|o| &o.events) {
        *known.entry(e).or_default() += 1;
    }
    let fresh: Vec<String> = events
        .iter()
        .filter(|e| match known.get_mut(e.as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => old.is_some(),
        })
        .cloned()
        .collect();
    let mut announced = BTreeMap::new();
    let mut near = Vec::new();
    for d in rules::deadlines(case, today) {
        let Some(due) = d.due.as_deref().and_then(|x| parse_iso(x).ok()) else {
            continue;
        };
        let left = days_between(today, due);
        let Some(step) = ANNOUNCE.iter().rev().copied().find(|s| left <= *s) else {
            continue;
        };
        let key = format!("{} {}", d.what, fmt_iso(due));
        let told = old.and_then(|o| o.announced.get(&key)).copied();
        // A first run says at once what is near: that is no change, and it cannot wait.
        if told.is_none_or(|t| step < t) {
            near.push(d);
        }
        announced.insert(key, told.map_or(step, |t| t.min(step)));
    }
    let status_changed = old.is_some_and(|o| o.status != case.status);
    let state = FilingState {
        status: case.status.clone(),
        events,
        announced,
    };
    let news = (status_changed || !fresh.is_empty() || !near.is_empty()).then(|| FilingNews {
        serial: case.serial.clone(),
        label: label.to_string(),
        mark: case.mark.clone(),
        status: case.status.clone(),
        status_changed,
        events: fresh,
        deadlines: near,
        link: case.link.clone(),
    });
    (news, state)
}

/// Look at the whole list. Any failure ends the run with nothing recorded, so the next run
/// reports what this one would have.
pub fn run(
    office: &Office,
    list: &WatchList,
    old: &State,
    today: Civil,
    min: u32,
    pages: u64,
) -> Result<(Outcome, State), CliError> {
    let mut out = Outcome::default();
    let mut state = State {
        last_news: old.last_news.clone(),
        ..State::default()
    };
    if !list.names.is_empty() {
        let newest = index::newest_filing(office)?;
        let age = days_between(parse_iso(&newest)?, today);
        if age > STALE_DAYS {
            return Err(CliError::Upstream(format!(
                "the search index has no filing newer than {newest}: new applications would be missed"
            )));
        }
        out.notes
            .push(format!("newest filing date in the index: {newest}"));
    }
    for entry in &list.names {
        let w = check::clean(entry.clone())?;
        let found = check::search(office, &w, Life::All, true, pages)?;
        for a in found.asked.iter().filter(|a| a.read < a.found) {
            out.notes.push(format!(
                "{}: only the {} newest of {} records were read for \"{}\"",
                w.name, a.read, a.found, a.kind
            ));
        }
        let hits = found
            .hits
            .into_iter()
            .filter(|h| h.name_score >= if h.in_classes { min } else { min.max(85) })
            .collect();
        let before = old.names.get(&w.name);
        if before.is_none() {
            out.started.push(w.name.clone());
        }
        let (news, next) = compare_name(&w, hits, before, today);
        out.marks.extend(news);
        state.names.insert(w.name.clone(), next);
    }
    for f in &list.filings {
        let case = status::fetch(office, &f.serial)?;
        let before = old.filings.get(&f.serial);
        if before.is_none() {
            out.started.push(format!("filing {}", f.serial));
        }
        let (news, next) = compare_filing(&case, &f.label, before, today);
        out.filings.extend(news);
        state.filings.insert(f.serial.clone(), next);
    }
    Ok((out, state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::Event;

    const TODAY: Civil = (2026, 12, 28);

    fn wanted() -> Wanted {
        Wanted {
            name: "Purple Teapot".into(),
            ..Wanted::default()
        }
    }

    fn hit(serial: &str, filed: &str, live: bool) -> Hit {
        let record = Record {
            serial: serial.into(),
            mark: "PURPLE TEAPOT".into(),
            owner: String::new(),
            live,
            status: String::new(),
            filed: Some(filed.into()),
            published: None,
            registered: None,
            registration: None,
            ended: None,
            goods: Vec::new(),
            disclaimed: String::new(),
            translation: String::new(),
            link: String::new(),
        };
        check::judge(&wanted(), record, &[])
    }

    fn events(news: &[MarkNews]) -> Vec<(&str, &str)> {
        news.iter()
            .map(|n| (n.hit.record.serial.as_str(), n.event))
            .collect()
    }

    #[test]
    fn a_first_run_only_records() {
        let (news, state) =
            compare_name(&wanted(), vec![hit("1", "2026-12-01", true)], None, TODAY);
        assert!(news.is_empty());
        assert_eq!(state.marks.len(), 1);
    }

    #[test]
    fn only_new_and_changed_marks_are_news_once() {
        let first = vec![hit("1", "2020-01-01", true), hit("2", "2020-01-01", true)];
        let (_, state) = compare_name(&wanted(), first.clone(), None, TODAY);
        let mut published = hit("1", "2020-01-01", true);
        published.record.published = Some("2026-12-22".into());
        let second = vec![
            published,
            hit("2", "2020-01-01", false),
            hit("3", "2026-12-20", true),
            hit("4", "2026-12-20", false),
        ];
        let (news, state) = compare_name(&wanted(), second.clone(), Some(&state), TODAY);
        assert_eq!(
            events(&news),
            [("1", "published"), ("2", "dead"), ("3", "new")]
        );
        assert_eq!(news[0].oppose_by.as_deref(), Some("2027-01-21"));
        assert!(compare_name(&wanted(), second, Some(&state), TODAY)
            .0
            .is_empty());
    }

    #[test]
    fn a_mark_that_was_not_read_this_time_is_kept() {
        let (_, state) = compare_name(&wanted(), vec![hit("1", "2020-01-01", true)], None, TODAY);
        let (_, state) = compare_name(&wanted(), Vec::new(), Some(&state), TODAY);
        assert!(state.marks.contains_key("1"));
    }

    #[test]
    fn a_changed_entry_does_not_report_old_marks() {
        let (_, state) = compare_name(&wanted(), Vec::new(), None, TODAY);
        let wider = Wanted {
            parts: vec!["teapot".into()],
            ..wanted()
        };
        let hits = vec![hit("1", "2019-01-01", true), hit("2", "2026-12-20", true)];
        let (news, _) = compare_name(&wider, hits, Some(&state), TODAY);
        assert_eq!(events(&news), [("2", "new")]);
    }

    fn case() -> Case {
        Case {
            serial: "90000000".into(),
            live: true,
            status: "Waiting".into(),
            history: vec![Event {
                date: (2026, 10, 10),
                description: "NON-FINAL ACTION E-MAILED".into(),
            }],
            ..Case::default()
        }
    }

    #[test]
    fn a_deadline_is_announced_once_for_each_step() {
        let (news, state) = compare_filing(&case(), "", None, TODAY);
        assert_eq!(news.expect("13 days left").deadlines.len(), 1);
        let (news, state) = compare_filing(&case(), "", Some(&state), (2026, 12, 29));
        assert!(news.is_none());
        let (news, state) = compare_filing(&case(), "", Some(&state), (2027, 1, 3));
        assert_eq!(news.expect("7 days left").deadlines.len(), 1);
        let (news, _) = compare_filing(&case(), "", Some(&state), (2027, 1, 4));
        assert!(news.is_none());
    }

    #[test]
    fn a_new_history_entry_is_news_even_with_the_same_words() {
        let (_, state) = compare_filing(&case(), "", None, TODAY);
        let mut c = case();
        let again = c.history[0].clone();
        c.history.insert(0, again);
        let (news, _) = compare_filing(&c, "", Some(&state), TODAY);
        assert_eq!(news.expect("a second entry").events.len(), 1);
    }
}
