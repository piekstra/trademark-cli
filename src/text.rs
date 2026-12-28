//! The reports a person reads. `--json` has the same content.

use std::fmt::Write;
use std::path::Path;

use pk_cli_core::dates::fmt_iso;

use crate::check::{Hit, Report, NOTICE};
use crate::rules::{Deadline, RULES_READ};
use crate::status::Case;
use crate::store::WatchList;
use crate::watch::Outcome;

pub const DATES_NOTICE: &str = "Worked out from the office's dates and general rules; not legal \
advice. The office's own notice decides.";

/// Text from the office goes to a terminal: control characters are dropped.
fn tidy(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn cut(text: &str, most: usize) -> String {
    let text = tidy(text);
    if text.chars().count() <= most {
        return text;
    }
    let short: String = text.chars().take(most).collect();
    format!("{}...", short.trim_end())
}

macro_rules! line {
    ($out:expr) => { $out.push('\n') };
    // Writing to a String cannot fail.
    ($out:expr, $($arg:tt)*) => {{ let _ = writeln!($out, $($arg)*); }};
}

fn hit(out: &mut String, h: &Hit, lead: &str) {
    let r = &h.record;
    let goods = h
        .goods_score
        .map_or(String::new(), |g| format!(", goods {g}"));
    line!(out, "{lead}{}", cut(&r.mark, 120));
    line!(
        out,
        "    closeness: name {}{goods} ({})",
        h.name_score,
        h.why
    );
    let classes: Vec<&str> = r
        .goods
        .iter()
        .filter(|g| !g.class.is_empty() && (g.active || !r.live))
        .map(|g| g.class.as_str())
        .collect();
    line!(
        out,
        "    {} | serial {}{} | class {} | {}",
        if r.live { "LIVE" } else { "DEAD" },
        r.serial,
        r.registration
            .as_ref()
            .map_or(String::new(), |n| format!(", registration {n}")),
        if classes.is_empty() {
            "none given".into()
        } else {
            classes.join(", ")
        },
        if r.owner.is_empty() {
            "no owner given".into()
        } else {
            cut(&r.owner, 80)
        },
    );
    let mut dates = Vec::new();
    for (name, date) in [
        ("filed", &r.filed),
        ("published", &r.published),
        ("registered", &r.registered),
        ("ended", &r.ended),
    ] {
        if let Some(d) = date {
            dates.push(format!("{name} {d}"));
        }
    }
    line!(
        out,
        "    {}; {}",
        cut(&r.status.to_lowercase(), 90),
        dates.join(", ")
    );
    for g in r
        .goods
        .iter()
        .filter(|g| !g.text.is_empty() && (g.active || !r.live))
        .take(3)
    {
        line!(out, "    goods {}: {}", g.class, cut(&g.text, 160));
    }
    if !r.translation.is_empty() {
        line!(out, "    translation: {}", cut(&r.translation, 160));
    }
    line!(out, "    {}", r.link);
}

/// Records of one mark and one owner read as one entry: owners file the same mark many times.
fn section(out: &mut String, hits: &[&Hit], limit: usize) {
    let mut groups: Vec<Vec<&Hit>> = Vec::new();
    for h in hits {
        let key = |x: &Hit| (x.record.mark.to_lowercase(), x.record.owner.to_lowercase());
        match groups.iter_mut().find(|g| key(g[0]) == key(h)) {
            Some(g) => g.push(h),
            None => groups.push(vec![h]),
        }
    }
    for (i, g) in groups.iter().take(limit).enumerate() {
        hit(out, g[0], &format!("{}. ", i + 1));
        if g.len() > 1 {
            let more: Vec<&str> = g[1..]
                .iter()
                .take(8)
                .map(|h| h.record.serial.as_str())
                .collect();
            let rest = g.len() - 1 - more.len();
            let rest = if rest > 0 {
                format!(" and {rest} more")
            } else {
                String::new()
            };
            line!(
                out,
                "    the same owner has it also as {}{rest}",
                more.join(", ")
            );
        }
    }
    if groups.len() > limit {
        line!(
            out,
            "{} more entries; --limit shows them.",
            groups.len() - limit
        );
    }
}

pub fn check(r: &Report, limit: usize) -> String {
    let mut out = String::new();
    let w = &r.wanted;
    let classes = if w.classes.is_empty() {
        "all".into()
    } else {
        w.classes.join(", ")
    };
    line!(out, "Trademark search: {}", w.name);
    line!(
        out,
        "Searched {} | classes: {classes} | records: {}",
        r.searched_at,
        match r.life {
            crate::index::Life::Live => "live",
            crate::index::Life::Dead => "dead",
            crate::index::Life::All => "live and dead",
        }
    );
    if !w.goods.is_empty() {
        line!(out, "Goods: {}", w.goods);
    }
    line!(
        out,
        "Closest first. Scores (0 to 100) only order the list.\n"
    );
    if r.hits.is_empty() {
        line!(
            out,
            "No record found with a name this close (at least {}).",
            r.min
        );
    }
    let (live, dead): (Vec<&Hit>, Vec<&Hit>) = r.hits.iter().partition(|h| h.record.live);
    for (title, hits) in [("Live records", live), ("Dead records", dead)] {
        if !hits.is_empty() {
            line!(out, "{title} ({}):", hits.len());
            section(&mut out, &hits, limit);
            line!(out);
        }
    }
    if !r.other_classes.is_empty() {
        line!(out, "The same or nearly the same name in other classes:");
        section(&mut out, &r.other_classes.iter().collect::<Vec<_>>(), limit);
    }
    if r.other_classes_hidden > 0 {
        line!(
            out,
            "\n{} marks in other classes are less close and not listed; leave out --class to see them.",
            r.other_classes_hidden
        );
    }
    if r.less_close > 0 {
        line!(
            out,
            "\n{} records read have a less close name (below {}).",
            r.less_close,
            r.min
        );
    }
    line!(
        out,
        "\nWhat was searched (federal applications and registrations):"
    );
    for a in &r.searched {
        line!(
            out,
            "- {}: {} ({} found, {} read)",
            a.kind,
            a.text,
            a.found,
            a.read
        );
    }
    line!(out, "\nWhat was not searched:");
    for n in &r.not_searched {
        line!(out, "- {n}");
    }
    line!(out, "\n{}", r.notice);
    out
}

pub fn case(c: &Case, whole: bool) -> String {
    let mut out = String::new();
    line!(out, "{} (serial {})", cut(&c.mark, 120), c.serial);
    line!(out, "  {}: {}", c.stage, tidy(&c.status));
    let mut fact = |name: &str, value: String| {
        if !value.is_empty() {
            line!(out, "  {name}: {value}");
        }
    };
    let day = |d: Option<_>| d.map(fmt_iso).unwrap_or_default();
    fact("Status since", day(c.status_date));
    fact("Owner", tidy(&c.owner));
    fact("Classes", c.classes.join(", "));
    fact("Filed", day(c.filed));
    fact("Published", day(c.published));
    fact("Notice of allowance", day(c.allowed));
    fact("Registered", day(c.registered));
    fact("Registration number", c.registration.clone());
    fact("Abandoned", day(c.abandoned));
    line!(out, "  History, newest first:");
    let show = if whole { c.history.len() } else { 5 };
    for e in c.history.iter().take(show) {
        line!(out, "    {} {}", fmt_iso(e.date), tidy(&e.description));
    }
    if c.history.len() > show {
        line!(
            out,
            "    {} older entries; --history shows them",
            c.history.len() - show
        );
    }
    line!(out, "  {}", c.link);
    line!(out, "  Read {} from the {}\n", c.read_at, c.source);
    out
}

fn deadline(out: &mut String, d: &Deadline) {
    let when = match (&d.due, &d.opens) {
        (Some(due), _) => format!("{due}{}", if d.due_passed { " (PASSED)" } else { "" }),
        (None, Some(opens)) => format!("from {opens}, optional"),
        (None, None) => "no date".into(),
    };
    line!(out, "  {when}: {}", d.what);
    if let (Some(opens), Some(_)) = (&d.opens, &d.due) {
        line!(out, "    opens {opens}");
    }
    if let Some(latest) = &d.latest {
        let how = if d.latest_needs_extension {
            "with every extension, each asked for in time and paid"
        } else {
            "at the latest, with a fee"
        };
        let gone = if d.overdue { " (PASSED)" } else { "" };
        line!(out, "    {how}: {latest}{gone}");
    }
    line!(out, "    counted from: {}", tidy(&d.from));
    line!(out, "    rule: {}", d.rule);
    line!(out, "    source: {}", d.source);
    for n in &d.notes {
        line!(out, "    note: {}", tidy(n));
    }
}

pub fn deadlines(list: &[(Case, Vec<Deadline>)]) -> String {
    let mut out = String::new();
    for (c, next) in list {
        line!(
            out,
            "{} (serial {}): {}",
            cut(&c.mark, 120),
            c.serial,
            tidy(&c.status)
        );
        if next.is_empty() {
            line!(out, "  No date found that waits on the owner.");
        }
        for d in next {
            deadline(&mut out, d);
        }
        line!(out, "  {} (read {})\n", c.link, c.read_at);
    }
    line!(out, "Rules read on {RULES_READ}. {DATES_NOTICE}");
    out
}

pub fn list(l: &WatchList, path: &Path) -> String {
    let mut out = String::new();
    line!(out, "{}", path.display());
    for w in &l.names {
        let mut more = Vec::new();
        if !w.classes.is_empty() {
            more.push(format!("class {}", w.classes.join(", ")));
        }
        if !w.goods.is_empty() {
            more.push(format!("goods: {}", w.goods));
        }
        more.extend(w.variants.iter().map(|v| format!("variant: {v}")));
        more.extend(w.parts.iter().map(|p| format!("part: {p}")));
        more.extend(
            w.synonyms
                .iter()
                .map(|(k, v)| format!("{k} = {}", v.join(", "))),
        );
        line!(
            out,
            "- {}{}",
            w.name,
            if more.is_empty() {
                String::new()
            } else {
                format!(" | {}", more.join(" | "))
            }
        );
    }
    for f in &l.filings {
        line!(out, "- filing {} {}", f.serial, f.label);
    }
    out
}

pub fn watch(o: &Outcome) -> String {
    let mut out = String::new();
    if !o.has_news() {
        line!(out, "Nothing new.");
    }
    for n in &o.marks {
        line!(out, "{} ({}):", n.watched, n.event);
        hit(&mut out, &n.hit, "  ");
        if let Some(day) = &n.oppose_by {
            line!(out, "    others can oppose it until {day}");
        }
        line!(out);
    }
    for f in &o.filings {
        line!(
            out,
            "Filing {} {} (serial {})",
            cut(&f.mark, 120),
            f.label,
            f.serial
        );
        if f.status_changed {
            line!(out, "  status is now: {}", tidy(&f.status));
        }
        for e in &f.events {
            line!(out, "  new: {}", tidy(e));
        }
        for d in &f.deadlines {
            deadline(&mut out, d);
        }
        line!(out, "  {}\n", f.link);
    }
    if !o.started.is_empty() {
        line!(
            out,
            "First look, later runs report what changes: {}",
            o.started.join(", ")
        );
    }
    for n in &o.notes {
        line!(out, "Note: {n}");
    }
    if o.has_news() {
        line!(out, "{NOTICE}");
    }
    out
}
