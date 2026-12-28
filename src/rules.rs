//! Next dates of a filing, from the office's own dates and its published rules.
//!
//! Each rule carries the office's page it was read from. A date here is the last safe day: the
//! office takes some filings on the next business day, and that is said beside it, not added.

use pk_cli_core::dates::{fmt_iso, Civil};
use serde::Serialize;

use crate::dates::{add_months, weekend};
use crate::status::{Case, Event};

/// When the rules were last read against the office's pages.
pub const RULES_READ: &str = "2026-12-28";

const ANSWERS: &str = "https://www.uspto.gov/trademarks/maintain/responding-office-actions";
const USE: &str = "https://www.uspto.gov/trademarks/apply/intent-use-itu-forms";
const KEEP: &str = "https://www.uspto.gov/trademarks/maintain/keeping-your-registration-alive";
const FORMS: &str = "https://www.uspto.gov/trademarks/maintain";
const REVIVE: &str = "https://www.uspto.gov/trademarks/apply/reviving-abandoned-application";
const OPPOSE: &str = "https://www.uspto.gov/trademarks/ttab/initiating-new-proceeding";

/// Actions issued before this day had six months for an answer.
const THREE_MONTHS_FROM: Civil = (2022, 12, 3);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Deadline {
    pub what: String,
    /// First day it can be filed, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opens: Option<String>,
    /// Last day. Absent for an optional filing without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// Last day with a fee: a grace period or a paid extension.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    /// `latest` holds only with an extension asked for before `due`.
    pub latest_needs_extension: bool,
    /// The due date is past. `latest` can still be ahead.
    pub due_passed: bool,
    /// Every date is past.
    pub overdue: bool,
    pub optional: bool,
    /// The office's date it is counted from.
    pub from: String,
    pub rule: String,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

struct Draft {
    what: String,
    opens: Option<Civil>,
    due: Option<Civil>,
    latest: Option<Civil>,
    needs_extension: bool,
    from: String,
    rule: String,
    source: &'static str,
    notes: Vec<String>,
}

/// Whether `due` is past, with a weekend carried to Monday. Holidays are not known here.
fn passed(due: Civil, today: Civil) -> bool {
    let mut last = due;
    while weekend(last).is_some() {
        last = pk_cli_core::dates::add_days(last, 1);
    }
    last < today
}

impl Draft {
    fn finish(mut self, today: Civil) -> Deadline {
        let last = self.latest.or(self.due);
        if let Some(day) = self.due.and_then(weekend) {
            self.notes.push(format!(
                "the due date is a {day}: the office takes a filing on the next business day"
            ));
        }
        let due_passed = self.due.is_some_and(|d| passed(d, today));
        if due_passed && self.needs_extension && self.latest.is_some() {
            self.notes.push(
                "the first date has passed: the later one holds only if an extension was asked for in time; none is counted here"
                    .into(),
            );
        }
        Deadline {
            opens: self.opens.map(fmt_iso),
            due: self.due.map(fmt_iso),
            latest: self.latest.map(fmt_iso),
            latest_needs_extension: self.latest.is_some() && self.needs_extension,
            due_passed,
            overdue: last.is_some_and(|d| passed(d, today)),
            optional: self.due.is_none(),
            what: self.what,
            from: self.from,
            rule: self.rule,
            source: self.source,
            notes: self.notes,
        }
    }
}

/// An event's place in time: the list is newest first, so a later index is earlier on one day.
fn place(case: &Case, i: usize) -> (Civil, isize) {
    (case.history[i].date, -(i as isize))
}

fn find(case: &Case, wanted: impl Fn(&str) -> bool) -> Vec<usize> {
    let mut found: Vec<usize> = (0..case.history.len())
        .filter(|&i| wanted(&case.history[i].description.to_uppercase()))
        .collect();
    found.sort_by_key(|&i| std::cmp::Reverse(place(case, i)));
    found
}

fn on(e: &Event) -> String {
    format!("{} on {}", e.description, fmt_iso(e.date))
}

/// Everything still to come, the soonest first.
pub fn deadlines(case: &Case, today: Civil) -> Vec<Deadline> {
    let mut out: Vec<Draft> = Vec::new();
    if !case.live {
        out.extend(revival(case, today));
    } else if let Some(registered) = case.registered {
        out.extend(post_registration_action(case));
        out.extend(maintenance(case, registered, today));
    } else {
        out.extend(office_action(case));
        out.extend(statement_of_use(case));
        out.extend(opposition(case, today));
    }
    out.sort_by_key(|d| (d.due.is_none(), d.due, d.opens));
    out.into_iter().map(|d| d.finish(today)).collect()
}

fn sent(d: &str) -> bool {
    d.contains("MAILED") || d.contains("ISSUED")
}

/// The first day of the newest run of matching notices: the office logs one action as several
/// entries over a day or two, and the period starts with the first.
fn issued(case: &Case, found: &[usize]) -> Option<usize> {
    let mut at = *found.first()?;
    for &i in &found[1..] {
        let gap = pk_cli_core::dates::days_between(case.history[i].date, case.history[at].date);
        if gap > 3 {
            break;
        }
        at = i;
    }
    Some(at)
}

fn office_action(case: &Case) -> Option<Draft> {
    let found = find(case, |d| {
        let action = d.contains("NON-FINAL ACTION")
            || d.contains("FINAL REFUSAL")
            || d.contains("FINAL ACTION")
            || d.contains("PRIORITY ACTION")
            || d.contains("SUSPENSION INQUIRY")
            || d.contains("ITU OFFICE ACTION");
        action && sent(d)
    });
    let newest = *found.first()?;
    let name = case.history[newest].description.to_uppercase();
    let start = issued(case, &found)?;
    let event = &case.history[start];
    let after = |i: usize| place(case, i) > place(case, newest);
    let later = |test: &dyn Fn(&str) -> bool| find(case, test).into_iter().find(|&i| after(i));
    let settled = later(&|d| {
        d.contains("APPROVED FOR PUB")
            || d.contains("PUBLISHED FOR OPPOSITION")
            || d.contains("ALLOWED PRINCIPAL")
            || d.contains("ALLOWED SUPPLEMENTAL")
            || d.contains("SUSPENSION LETTER")
            || d.contains("LETTER OF SUSPENSION")
            || (d.contains("APPEAL") && !d.contains("TERMINATED"))
    });
    if settled.is_some() {
        return None;
    }
    let answer = later(&|d| {
        (d.contains("RESPONSE") && (d.contains("RECEIVED") || d.contains("ENTERED")))
            && !d.contains("NON-RESPONSIVE")
            && !d.contains("EXTENSION")
            || d.contains("RECONSIDERATION")
    });
    let last_word = name.contains("FINAL") && !name.contains("NON-FINAL");
    if answer.is_some() && !last_word {
        return None;
    }
    let mut notes = vec!["read the action itself: some set a shorter period".to_string()];
    if let Some(i) = answer {
        notes.push(format!(
            "{}; an answer to a final action does not by itself make an appeal, which has this same date",
            on(&case.history[i])
        ));
    }
    if name.contains("ITU OFFICE ACTION") {
        return Some(Draft {
            what: "Answer the intent-to-use unit's office action".into(),
            opens: None,
            due: Some(pk_cli_core::dates::add_days(event.date, 30)),
            latest: None,
            needs_extension: false,
            from: on(event),
            rule: "30 days from issue, or until the statement of use period ends".into(),
            source: USE,
            notes,
        });
    }
    let long = case.madrid || event.date < THREE_MONTHS_FROM;
    let extended = later(&|d| d.contains("EXTENSION") && d.contains("RESPON"));
    let six = add_months(event.date, 6);
    let (due, latest) = if long {
        (six, None)
    } else if let Some(i) = extended {
        notes.push(format!(
            "{}: counted as granted; check that it was",
            on(&case.history[i])
        ));
        (six, None)
    } else {
        (add_months(event.date, 3), Some(six))
    };
    Some(Draft {
        what: format!(
            "Answer the {} office action",
            if last_word {
                "final"
            } else {
                "nonfinal or other"
            }
        ),
        opens: None,
        due: Some(due),
        latest,
        needs_extension: true,
        from: on(event),
        rule: if case.madrid {
            "six months from issue for a Madrid application; no extension".into()
        } else if long {
            "six months from issue, for actions before 2022-12-03".into()
        } else {
            "three months from issue; one three-month extension for a fee, asked for before the first date"
                .into()
        },
        source: ANSWERS,
        notes,
    })
}

fn extension_number(d: &str) -> Option<i64> {
    let rest = d.split("EXTENSION ").nth(1)?;
    let (n, tail) = rest.split_once(' ')?;
    tail.starts_with("GRANTED").then(|| n.parse().ok())?
}

fn statement_of_use(case: &Case) -> Option<Draft> {
    let allowed = case.allowed?;
    let filed = find(case, |d| {
        d.contains("STATEMENT OF USE RECEIVED") || d.contains("USE AMENDMENT FILED")
    });
    if filed.iter().any(|&i| case.history[i].date >= allowed) {
        return None;
    }
    let since: Vec<String> = case
        .history
        .iter()
        .filter(|e| e.date >= allowed)
        .map(|e| e.description.to_uppercase())
        .collect();
    let granted = since
        .iter()
        .filter_map(|d| extension_number(d))
        .max()
        .unwrap_or(0)
        .clamp(0, 5);
    let asked = since
        .iter()
        .filter(|d| d.contains("EXTENSION") && d.contains("FILED"))
        .count() as i64;
    let mut notes = vec![format!("extensions granted: {granted} of 5")];
    if asked > granted {
        notes.push(
            "a further extension request is filed and not yet granted; it is not counted here"
                .into(),
        );
    }
    Some(Draft {
        what: "File a statement of use or ask for an extension".into(),
        opens: None,
        due: Some(add_months(allowed, 6 * (granted + 1))),
        latest: (granted < 5).then(|| add_months(allowed, 36)),
        needs_extension: true,
        from: format!("notice of allowance on {}", fmt_iso(allowed)),
        rule: "six months from the notice of allowance, and six more for each of up to five extensions, each asked for before the current period ends; use must be shown within three years of the notice"
            .into(),
        source: USE,
        notes,
    })
}

fn opposition(case: &Case, today: Civil) -> Option<Draft> {
    let published = case.published?;
    let ends = pk_cli_core::dates::add_days(published, 30);
    (ends >= today).then(|| Draft {
        what: "Opposition period ends (for others to oppose this mark)".into(),
        opens: Some(published),
        due: Some(ends),
        latest: None,
        needs_extension: false,
        from: format!("publication on {}", fmt_iso(published)),
        rule:
            "a notice of opposition, or a request for more time, within 30 days after publication"
                .into(),
        source: OPPOSE,
        notes: Vec::new(),
    })
}

fn revival(case: &Case, today: Civil) -> Option<Draft> {
    if case.registered.is_some() {
        return None;
    }
    let abandoned = case.abandoned?;
    let notice = find(case, |d| d.contains("ABANDONMENT NOTICE") && sent(d))
        .into_iter()
        .map(|i| &case.history[i])
        .find(|e| e.date >= abandoned);
    let (day, from) = match notice {
        Some(e) => (e.date, on(e)),
        None => (abandoned, format!("abandonment on {}", fmt_iso(abandoned))),
    };
    let due = add_months(day, 2);
    (add_months(due, 1) >= today).then(|| Draft {
        what: "Petition to revive the abandoned application".into(),
        opens: None,
        due: Some(due),
        latest: None,
        needs_extension: false,
        from,
        rule: "two months from the issue date of the notice of abandonment, if the delay was unintentional"
            .into(),
        source: REVIVE,
        notes: vec!["without the notice: two months from learning of it, at most six months after abandonment".into()],
    })
}

fn post_registration_action(case: &Case) -> Option<Draft> {
    let found = find(case, |d| d.contains("POST REGISTRATION ACTION") && sent(d));
    let newest = *found.first()?;
    let event = &case.history[issued(case, &found)?];
    let answered = find(case, |d| {
        d.contains("RESPONSE") && d.contains("RECEIVED")
            || d.contains("ACCEPTED")
            || d.contains("SEC. 9 GRANTED")
    });
    if answered
        .iter()
        .any(|&i| place(case, i) > place(case, newest))
    {
        return None;
    }
    Some(Draft {
        what: "Answer the post-registration office action".into(),
        opens: None,
        due: Some(add_months(event.date, 6)),
        latest: None,
        needs_extension: false,
        from: on(event),
        rule: "six months from issue".into(),
        source: FORMS,
        notes: vec![
            "read the action itself: expungement and reexamination have their own period".into(),
        ],
    })
}

fn accepted(case: &Case, section: &[&str], since: Civil) -> bool {
    case.history.iter().any(|e| {
        let d = e.description.to_uppercase();
        e.date >= since
            && section.iter().any(|s| d.contains(s))
            && (d.contains("ACCEPTED") || d.contains("ACK") || d.contains("GRANTED"))
    })
}

fn maintenance(case: &Case, registered: Civil, today: Civil) -> Vec<Draft> {
    let years = |n: i64| add_months(registered, 12 * n);
    let use_section: &[&str] = if case.madrid {
        &["SEC. 71", "SECTION 71"]
    } else {
        &["SEC. 8", "SECTION 8"]
    };
    let from = format!("registration on {}", fmt_iso(registered));
    let mut out = Vec::new();
    let mut end = 6;
    loop {
        let opens = years(end - 1);
        let grace = add_months(years(end), 6);
        let done = accepted(case, use_section, opens);
        if grace >= today && !done {
            let received = case.history.iter().find(|e| {
                let d = e.description.to_uppercase();
                e.date >= opens
                    && use_section.iter().any(|s| d.contains(s))
                    && d.contains("RECEIVED")
            });
            let (what, rule) = match (case.madrid, end == 6) {
                (true, _) => (
                    "Declaration of use (section 71)",
                    "between the fifth and sixth year after registration, then between the ninth and tenth and every ten years; six months' grace for a fee",
                ),
                (false, true) => (
                    "Declaration of use (section 8)",
                    "between the fifth and sixth year after registration; six months' grace for a fee",
                ),
                (false, false) => (
                    "Declaration of use and renewal (sections 8 and 9)",
                    "between the ninth and tenth year after registration and every ten years; six months' grace for a fee",
                ),
            };
            let mut notes = Vec::new();
            if let Some(e) = received {
                notes.push(format!("{}; not yet accepted", on(e)));
            }
            if case.madrid {
                notes.push("the international registration is renewed with WIPO, not here".into());
            }
            out.push(Draft {
                what: what.into(),
                opens: Some(opens),
                due: Some(years(end)),
                latest: Some(grace),
                needs_extension: false,
                from: from.clone(),
                rule: rule.into(),
                source: KEEP,
                notes,
            });
            break;
        }
        end = if end == 6 { 10 } else { end + 10 };
    }
    let fifth = years(5);
    if case.register.eq_ignore_ascii_case("principal")
        && !accepted(case, &["SEC. 15", "SECTION 15", "& 15"], fifth)
    {
        out.push(Draft {
            what: "Declaration of incontestability (section 15)".into(),
            opens: Some(fifth),
            due: None,
            latest: None,
            needs_extension: false,
            from,
            rule: "optional; after five years in a row of use since registration, on the Principal Register".into(),
            source: KEEP,
            notes: vec!["can be filed together with section 8 between the fifth and sixth year".into()],
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(events: &[(Civil, &str)]) -> Case {
        Case {
            serial: "90000000".into(),
            live: true,
            register: "Principal".into(),
            history: events
                .iter()
                .map(|(date, d)| Event {
                    date: *date,
                    description: d.to_string(),
                })
                .collect(),
            ..Case::default()
        }
    }

    fn due(c: &Case, today: Civil) -> Vec<(String, Option<String>, Option<String>)> {
        deadlines(c, today)
            .into_iter()
            .map(|d| (d.what, d.due, d.latest))
            .collect()
    }

    const ACTION: &str = "NOTIFICATION OF NON-FINAL ACTION E-MAILED";
    const TODAY: Civil = (2026, 12, 28);

    #[test]
    fn an_office_action_has_three_months_and_a_paid_extension() {
        let mut c = case(&[
            ((2026, 11, 3), ACTION),
            ((2026, 11, 2), "NON-FINAL ACTION E-MAILED"),
            ((2026, 11, 2), "NON-FINAL ACTION WRITTEN"),
        ]);
        let d = &deadlines(&c, TODAY)[0];
        assert_eq!(d.due.as_deref(), Some("2027-02-02"));
        assert_eq!(d.latest.as_deref(), Some("2027-05-02"));
        assert!(!d.overdue);
        c.madrid = true;
        assert_eq!(due(&c, TODAY)[0].1.as_deref(), Some("2027-05-02"));
        assert_eq!(due(&c, TODAY)[0].2, None);
    }

    #[test]
    fn a_passed_date_says_that_the_extension_had_to_be_asked_for() {
        // Due 2026-11-21, a Saturday, so the office takes it until Monday the 23rd.
        let c = case(&[((2026, 8, 21), "FINAL REFUSAL E-MAILED")]);
        let on_time = &deadlines(&c, (2026, 11, 23))[0];
        assert!(!on_time.due_passed && !on_time.overdue);
        let late = &deadlines(&c, (2026, 11, 24))[0];
        assert!(late.due_passed && late.latest_needs_extension && !late.overdue);
        assert!(late.notes.iter().any(|n| n.contains("asked for in time")));
        assert!(deadlines(&c, (2027, 3, 1))[0].overdue);
    }

    #[test]
    fn a_grace_period_needs_no_extension() {
        let mut c = case(&[((2020, 12, 1), "REGISTERED-PRINCIPAL REGISTER")]);
        c.registered = Some((2020, 12, 1));
        let d = &deadlines(&c, TODAY)[0];
        assert!(d.due_passed && !d.overdue && !d.latest_needs_extension);
        assert!(!d.notes.iter().any(|n| n.contains("extension")));
    }

    #[test]
    fn an_answer_closes_a_nonfinal_action_and_not_a_final_one() {
        let answer = ((2026, 12, 1), "TEAS RESPONSE TO OFFICE ACTION RECEIVED");
        assert!(due(&case(&[answer, ((2026, 11, 2), ACTION)]), TODAY).is_empty());
        let last = ((2026, 11, 2), "FINAL REFUSAL E-MAILED");
        let c = case(&[answer, last]);
        let d = &deadlines(&c, TODAY)[0];
        assert!(d.what.contains("final") && d.notes.iter().any(|n| n.contains("appeal")));
        let appeal = ((2026, 12, 2), "EXPARTE APPEAL RECEIVED AT TTAB");
        assert!(due(&case(&[appeal, answer, last]), TODAY).is_empty());
    }

    #[test]
    fn an_address_change_is_no_answer() {
        let c = case(&[
            (
                (2026, 12, 1),
                "APPLICANT/CORRESPONDENCE CHANGES (NON-RESPONSIVE) ENTERED",
            ),
            ((2026, 11, 2), ACTION),
        ]);
        assert_eq!(due(&c, TODAY).len(), 1);
    }

    #[test]
    fn an_older_answer_does_not_close_a_newer_action() {
        let c = case(&[
            ((2026, 11, 2), ACTION),
            ((2026, 10, 1), "TEAS RESPONSE TO OFFICE ACTION RECEIVED"),
            ((2026, 7, 1), ACTION),
        ]);
        assert_eq!(due(&c, TODAY)[0].1.as_deref(), Some("2027-02-02"));
    }

    #[test]
    fn an_extension_to_answer_gives_six_months() {
        let c = case(&[
            (
                (2026, 12, 1),
                "TEAS REQUEST FOR EXTENSION OF TIME TO FILE A RESPONSE RECEIVED",
            ),
            ((2026, 11, 2), ACTION),
        ]);
        assert_eq!(due(&c, TODAY)[0].1.as_deref(), Some("2027-05-02"));
    }

    #[test]
    fn a_statement_of_use_counts_from_the_notice() {
        let mut c = case(&[
            ((2026, 12, 20), "SOU EXTENSION 2 FILED"),
            ((2026, 7, 1), "SOU EXTENSION 1 GRANTED"),
            ((2026, 6, 30), "SOU EXTENSION 1 FILED"),
        ]);
        c.allowed = Some((2026, 1, 6));
        let d = &deadlines(&c, TODAY)[0];
        assert_eq!(d.due.as_deref(), Some("2027-01-06"));
        assert_eq!(d.latest.as_deref(), Some("2029-01-06"));
        assert!(d.notes.iter().any(|n| n.contains("not yet granted")));
        c.history.insert(
            0,
            Event {
                date: (2026, 12, 21),
                description: "TEAS STATEMENT OF USE RECEIVED".into(),
            },
        );
        assert!(deadlines(&c, TODAY).is_empty());
    }

    #[test]
    fn a_registration_goes_from_section_8_to_renewal() {
        let mut c = case(&[((2021, 3, 2), "REGISTERED-PRINCIPAL REGISTER")]);
        c.registered = Some((2021, 3, 2));
        let d = deadlines(&c, TODAY);
        assert!(d[0].what.contains("section 8"));
        assert_eq!(d[0].opens.as_deref(), Some("2026-03-02"));
        assert_eq!(d[0].due.as_deref(), Some("2027-03-02"));
        assert_eq!(d[0].latest.as_deref(), Some("2027-09-02"));
        assert!(d[1].optional && d[1].what.contains("section 15"));
        let done = Event {
            date: (2026, 12, 1),
            description: "REGISTERED - SEC. 8 (6-YR) ACCEPTED & SEC. 15 ACK.".into(),
        };
        c.history.insert(0, done);
        let d = deadlines(&c, TODAY);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].due.as_deref(), Some("2031-03-02"));
    }

    #[test]
    fn a_reminder_is_no_acceptance_and_grace_still_shows() {
        let mut c = case(&[((2025, 7, 1), "COURTESY REMINDER - SEC. 8 (6-YR) E-MAILED")]);
        c.registered = Some((2020, 9, 1));
        let d = deadlines(&c, TODAY);
        assert_eq!(d[0].due.as_deref(), Some("2026-09-01"));
        assert_eq!(d[0].latest.as_deref(), Some("2027-03-01"));
        assert!(!d[0].overdue);
    }

    #[test]
    fn a_dead_application_can_be_revived_for_a_while() {
        let mut c = case(&[(
            (2026, 12, 1),
            "ABANDONMENT NOTICE E-MAILED - FAILURE TO RESPOND",
        )]);
        c.live = false;
        c.abandoned = Some((2026, 11, 3));
        assert_eq!(due(&c, TODAY)[0].1.as_deref(), Some("2027-02-01"));
        assert!(due(&c, (2027, 6, 1)).is_empty());
    }

    #[test]
    fn publication_opens_thirty_days_for_others() {
        let mut c = case(&[((2026, 12, 8), "PUBLISHED FOR OPPOSITION")]);
        c.published = Some((2026, 12, 8));
        assert_eq!(due(&c, TODAY)[0].1.as_deref(), Some("2027-01-07"));
    }
}
