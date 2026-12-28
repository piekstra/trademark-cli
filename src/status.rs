//! One case, read from the office's status page.

use pk_cli_core::dates::{fmt_iso, Civil};
use pk_cli_core::CliError;
use pk_cli_scrape as scrape;
use serde::Serialize;

use crate::dates::parse_page_date;
use crate::http::Office;

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    #[serde(serialize_with = "iso")]
    pub date: Civil,
    pub description: String,
}

fn iso<S: serde::Serializer>(d: &Civil, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&fmt_iso(*d))
}

fn iso_opt<S: serde::Serializer>(d: &Option<Civil>, s: S) -> Result<S::Ok, S::Error> {
    match d {
        Some(d) => iso(d, s),
        None => s.serialize_none(),
    }
}

/// What the page says, without attorneys, addresses and correspondents.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Case {
    pub serial: String,
    pub mark: String,
    pub owner: String,
    pub live: bool,
    pub stage: String,
    pub status: String,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub status_date: Option<Civil>,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub filed: Option<Civil>,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub published: Option<Civil>,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Civil>,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub registered: Option<Civil>,
    #[serde(serialize_with = "iso_opt", skip_serializing_if = "Option::is_none")]
    pub abandoned: Option<Civil>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub registration: String,
    pub register: String,
    /// Protected through the Madrid system (section 66(a)).
    pub madrid: bool,
    pub classes: Vec<String>,
    /// Newest first, as the office lists them.
    pub history: Vec<Event>,
    pub link: String,
    pub source: &'static str,
    pub read_at: String,
}

pub fn fetch(office: &Office, serial: &str) -> Result<Case, CliError> {
    let (answer, source) = office.status(serial).map_err(|e| match e.base() {
        // The page answers 503 for a number it does not have, in the words of an outage.
        CliError::Upstream(m) if m.contains("HTTP 503") => CliError::Upstream(format!(
            "the office's status page is down, or it has no serial number {serial} (it answers both the same way)"
        )),
        _ => e,
    })?;
    let mut case = parse(&answer.body)?;
    if case.serial != serial {
        return Err(CliError::Upstream(format!(
            "asked for serial number {serial}, the office answered with {}",
            case.serial
        )));
    }
    case.source = source;
    case.read_at = pk_cli_core::dates::fmt_rfc3339(answer.at as i64);
    Ok(case)
}

/// Every label on the page with its values, in order.
fn pairs(page: &str) -> Vec<(String, Vec<String>)> {
    page.split("<div class=\"key\"")
        .skip(1)
        .map(|chunk| {
            let (key, rest) = chunk.split_once("</div>").unwrap_or((chunk, ""));
            let key = key.split_once('>').map_or("", |(_, k)| k);
            let values = rest
                .split("<div class=\"value")
                .skip(1)
                .filter_map(|v| v.split_once('>'))
                .map(|(_, v)| scrape::strip_tags(v.split("</div>").next().unwrap_or(v)))
                .collect();
            let key = scrape::strip_tags(key)
                .trim_end_matches(':')
                .trim()
                .to_string();
            (key, values)
        })
        .collect()
}

pub fn parse(page: &str) -> Result<Case, CliError> {
    let pairs = pairs(page);
    let all = |key: &str| -> Vec<&str> {
        pairs
            .iter()
            .filter(|(k, _)| k == key)
            .flat_map(|(_, v)| v.iter().map(String::as_str))
            .filter(|v| !v.is_empty())
            .collect()
    };
    let first = |key: &str| all(key).first().map(|v| v.to_string()).unwrap_or_default();
    let missing = |what: &str| {
        CliError::Upstream(format!(
            "the status page has no {what}; its form may have changed"
        ))
    };
    let day = |key: &str| -> Result<Option<Civil>, CliError> {
        let text = first(key);
        if text.is_empty() {
            return Ok(None);
        }
        // A date that is there and does not read must not become "no deadline".
        parse_page_date(&text)
            .map(Some)
            .ok_or_else(|| missing(&format!("readable \"{key}\" (\"{text}\")")))
    };
    let serial = first("US Serial Number");
    if serial.is_empty() {
        return Err(missing("serial number"));
    }
    let stage = all("TM5 Common Status Descriptor").join(" ");
    if !stage.starts_with("LIVE") && !stage.starts_with("DEAD") {
        return Err(missing("live or dead status"));
    }
    let history: Vec<Event> = scrape::table_rows(page)
        .iter()
        .map(|row| scrape::cells(row))
        .filter(|cells| cells.len() >= 2)
        .filter_map(|cells| {
            Some(Event {
                date: parse_page_date(&cells[0])?,
                description: cells[1].clone(),
            })
        })
        .collect();
    if history.is_empty() {
        return Err(missing("history"));
    }
    let mut classes: Vec<String> = all("International Class(es)")
        .iter()
        .flat_map(|v| v.split([',', ' ', '-']))
        .filter(|c| !c.is_empty() && c.chars().all(|c| c.is_ascii_digit()))
        .map(|c| c.trim_start_matches('0').to_string())
        .collect();
    classes.dedup();
    Ok(Case {
        madrid: serial.starts_with("79") || first("Currently 66A") == "Yes",
        link: crate::index::link(&serial),
        serial,
        mark: Some(first("Mark Literal Elements"))
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| first("Mark")),
        owner: first("Owner Name"),
        live: stage.starts_with("LIVE"),
        stage: stage.split_whitespace().next().unwrap_or("").to_string(),
        status: first("Status")
            .split(" To view all documents")
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        status_date: day("Status Date")?,
        filed: day("Application Filing Date")?,
        published: day("Publication Date")?,
        allowed: day("Notice of Allowance Date")?,
        registered: day("Registration Date")?,
        abandoned: day("Date Abandoned")?,
        registration: first("US Registration Number"),
        register: first("Register"),
        classes,
        history,
        source: "",
        read_at: String::new(),
    })
}
