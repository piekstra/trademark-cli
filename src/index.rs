//! The index behind the office's public search page: queries out, records in.
//!
//! The office documents no search API; `docs/api.md` has what this relies on.

use pk_cli_core::CliError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::goods::{self, ClassGoods};
use crate::http::Office;
use crate::names::{content_words, sound_pattern, stem};

const PAGE: u64 = 100;
/// Only what a report shows. Attorneys and addresses are never asked for.
const FIELDS: [&str; 18] = [
    "wordmark",
    "ownerName",
    "goodsAndServices",
    "alive",
    "statusCode",
    "statusDescription",
    "filedDate",
    "publishForOppositionDate",
    "registrationDate",
    "registrationId",
    "abandonDate",
    "cancelDate",
    "registrationType",
    "currentBasis",
    "translate",
    "transliteration",
    "disclaimer",
    "internationalClass",
];

#[derive(Debug, Clone, Serialize)]
pub struct Record {
    pub serial: String,
    pub mark: String,
    pub owner: String,
    pub live: bool,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    pub goods: Vec<ClassGoods>,
    /// Words the owner claims no right in by themselves.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub disclaimed: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub translation: String,
    pub link: String,
}

pub fn link(serial: &str) -> String {
    format!(
        "https://tsdr.uspto.gov/#caseNumber={serial}&caseSearchType=US_APPLICATION&caseType=DEFAULT&searchType=statusSearch"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Life {
    Live,
    Dead,
    All,
}

/// One question to the index, and what it is called in the report.
#[derive(Debug, Clone)]
pub struct Query {
    pub kind: &'static str,
    pub text: String,
    clause: Value,
    /// Whether the caller's classes narrow it. The exact name is looked up in every class.
    narrow: bool,
}

pub const EXACT: &str = "exact phrase";
pub const ALL_WORDS: &str = "all words, any order";
pub const LIKE_GOODS: &str = "all but one word, for like goods";
pub const PART: &str = "part given";

/// A name and what the caller added to it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Wanted {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goods: String,
    /// Other spellings or sound-alikes of the whole name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    /// A shorter part that people would remember.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// A word and the words that mean the same.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synonyms: Vec<(String, Vec<String>)>,
}

fn all_words(text: &str) -> Value {
    json!({"match": {"WM": {"query": content_words(text).join(" "), "operator": "and"}}})
}

/// Words that start with this one's stem: the index does not join "leap" with "leaping".
fn word_forms(word: &str) -> Option<Value> {
    let stem = stem(&word.to_lowercase());
    (stem.chars().count() >= 4 && !stem.contains(char::is_whitespace))
        .then(|| json!({"prefix": {"WM": stem}}))
}

/// The questions one name makes.
pub fn plan(w: &Wanted) -> Vec<Query> {
    let words = content_words(&w.name);
    let mut out = vec![Query {
        kind: EXACT,
        text: w.name.clone(),
        clause: json!({"match_phrase": {"WM": w.name}}),
        narrow: false,
    }];
    let mut add = |kind, text: String, clause, narrow| {
        out.push(Query {
            kind,
            text,
            clause,
            narrow,
        });
    };
    if words.len() > 1 {
        add(ALL_WORDS, words.join(" "), all_words(&w.name), false);
        let joined = words.concat();
        add(
            "written as one word",
            joined.clone(),
            json!({"match": {"WM": {"query": joined, "fuzziness": 1}}}),
            false,
        );
    }
    add(
        "spelling variants",
        words.join(" "),
        json!({"match": {"WM": {"query": words.join(" "), "operator": "and", "fuzziness": "AUTO", "max_expansions": 200}}}),
        true,
    );
    let sounds: Vec<Value> = words
        .iter()
        .map(|word| {
            let pattern = sound_pattern(word);
            let mut any = vec![
                json!({"regexp": {"WM": pattern}}),
                json!({"match": {"WM": word}}),
            ];
            any.extend(word_forms(word));
            json!({"bool": {"should": any, "minimum_should_match": 1}})
        })
        .collect();
    add(
        "sound-alikes and word forms",
        words.join(" "),
        json!({"bool": {"must": sounds}}),
        true,
    );
    let goods = goods::search_words(&w.goods);
    if words.len() > 1 && !goods.is_empty() {
        add(
            LIKE_GOODS,
            words.join(" "),
            json!({"bool": {
                "should": sounds,
                "minimum_should_match": words.len() - 1,
                "must": [{"match": {"GS": {"query": goods.join(" "), "operator": "or"}}}],
            }}),
            true,
        );
    }
    for v in &w.variants {
        add("variant given", v.clone(), all_words(v), true);
    }
    if !w.synonyms.is_empty() {
        let clauses: Vec<Value> = words
            .iter()
            .map(|word| {
                let mut any = vec![json!({"match": {"WM": word}})];
                for (_, list) in w.synonyms.iter().filter(|(k, _)| k == word) {
                    for s in list {
                        any.push(json!({"match_phrase": {"WM": s}}));
                        any.extend(word_forms(s));
                    }
                }
                json!({"bool": {"should": any, "minimum_should_match": 1}})
            })
            .collect();
        let text = w
            .synonyms
            .iter()
            .map(|(k, l)| format!("{k} = {}", l.join(", ")))
            .collect::<Vec<_>>()
            .join("; ");
        add(
            "synonyms given",
            text,
            json!({"bool": {"must": clauses}}),
            true,
        );
    }
    for p in &w.parts {
        add(PART, p.clone(), all_words(p), true);
    }
    out
}

/// The body sent for a query's page.
fn body(q: &Query, w: &Wanted, life: Life, newest_first: bool, from: u64) -> Value {
    let mut filter = Vec::new();
    match life {
        Life::Live => filter.push(json!({"term": {"LD": "true"}})),
        Life::Dead => filter.push(json!({"term": {"LD": "false"}})),
        Life::All => {}
    }
    if q.narrow && !w.classes.is_empty() {
        let any: Vec<Value> = w
            .classes
            .iter()
            .map(|c| json!({"match": {"IC": format!("{c:0>3}")}}))
            .collect();
        filter.push(json!({"bool": {"should": any, "minimum_should_match": 1}}));
    }
    let mut body = json!({
        "query": {"bool": {"must": [q.clause], "filter": filter}},
        "size": PAGE,
        "from": from,
        "track_total_hits": true,
        "_source": FIELDS,
    });
    if newest_first {
        body["sort"] = json!([{"filedDate": "desc"}]);
    }
    body
}

/// What a query found: how many there are, and those that were read.
pub struct Found {
    pub total: u64,
    pub records: Vec<Record>,
    /// When the office gave the oldest of the answers used.
    pub at: u64,
}

pub fn run(
    office: &Office,
    q: &Query,
    w: &Wanted,
    life: Life,
    newest_first: bool,
    pages: u64,
) -> Result<Found, CliError> {
    let mut out = Found {
        total: 0,
        records: Vec::new(),
        at: u64::MAX,
    };
    for page in 0..pages {
        let answer = office.search(&body(q, w, life, newest_first, page * PAGE))?;
        let (total, records) = parse(&answer.body)?;
        out.at = out.at.min(answer.at);
        out.total = total;
        let got = records.len() as u64;
        out.records.extend(records);
        if got == 0 || out.records.len() as u64 >= total {
            break;
        }
    }
    Ok(out)
}

/// The filing date of the newest record: how far the index has come.
pub fn newest_filing(office: &Office) -> Result<String, CliError> {
    let today = pk_cli_core::dates::fmt_iso(pk_cli_core::dates::today_local());
    let answer = office.search(&json!({
        "query": {"range": {"FD": {"lte": today}}},
        "size": 1,
        "sort": [{"filedDate": "desc"}],
        "_source": ["filedDate"],
    }))?;
    let root = whole(&answer.body)?;
    date(&root["hits"]["hits"][0]["source"]["filedDate"]).ok_or_else(|| changed("no filing date"))
}

/// The serial number a registration number belongs to.
pub fn serial_of_registration(office: &Office, number: &str) -> Result<String, CliError> {
    let answer = office.search(&json!({
        "query": {"term": {"RN": number}}, "size": 2, "_source": ["registrationId"],
    }))?;
    let root = whole(&answer.body)?;
    root["hits"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|h| h["source"]["registrationId"].as_str() == Some(number))
        .and_then(|h| h["id"].as_str())
        .map(str::to_string)
        .ok_or_else(|| CliError::NotFound(format!("no record with registration number {number}")))
}

fn changed(what: &str) -> CliError {
    CliError::Upstream(format!(
        "the search index answered in a form this version does not know ({what})"
    ))
}

/// An answer that covers the whole index, or an error: a part must not read as "nothing found".
fn whole(text: &str) -> Result<Value, CliError> {
    let root: Value = serde_json::from_str(text).map_err(|_| changed("not JSON"))?;
    if root["timedOut"] != json!(false) || root["shardsFailed"] != json!(0) {
        return Err(CliError::Upstream(
            "the search index answered only in part; try again later".into(),
        ));
    }
    if !root["hits"]["hits"].is_array() {
        return Err(changed("no hits"));
    }
    Ok(root)
}

pub fn parse(text: &str) -> Result<(u64, Vec<Record>), CliError> {
    let root = whole(text)?;
    let total = root["hits"]["totalValue"]
        .as_u64()
        .ok_or_else(|| changed("no total"))?;
    let hits = root["hits"]["hits"].as_array().into_iter().flatten();
    let records = hits.map(record).collect::<Result<_, _>>()?;
    Ok((total, records))
}

fn texts(v: &Value) -> Vec<&str> {
    match v {
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        Value::String(s) => vec![s],
        _ => Vec::new(),
    }
}

fn date(v: &Value) -> Option<String> {
    v.as_str().and_then(|s| s.get(..10)).map(str::to_string)
}

fn record(hit: &Value) -> Result<Record, CliError> {
    let s = &hit["source"];
    let serial = hit["id"]
        .as_str()
        .ok_or_else(|| changed("a hit without a number"))?;
    let live = s["alive"]
        .as_bool()
        .ok_or_else(|| changed("a hit without live or dead"))?;
    let mut goods: Vec<ClassGoods> = texts(&s["goodsAndServices"])
        .into_iter()
        .map(goods::parse)
        .collect();
    if goods.is_empty() {
        goods = texts(&s["internationalClass"])
            .into_iter()
            .map(|c| goods::parse(&format!("{c}:")))
            .collect();
    }
    let owner = texts(&s["ownerName"])
        .last()
        .map(|o| o.split(" (").next().unwrap_or(o).trim().to_string())
        .unwrap_or_default();
    Ok(Record {
        serial: serial.to_string(),
        mark: s["wordmark"].as_str().unwrap_or("(no words)").to_string(),
        owner,
        live,
        status: s["statusDescription"].as_str().unwrap_or("").to_string(),
        filed: date(&s["filedDate"]),
        published: date(&s["publishForOppositionDate"]),
        registered: date(&s["registrationDate"]),
        registration: s["registrationId"]
            .as_str()
            .filter(|r| r.chars().any(|c| c != '0'))
            .map(str::to_string),
        ended: date(&s["cancelDate"]).or_else(|| date(&s["abandonDate"])),
        goods,
        disclaimed: texts(&s["disclaimer"]).join(" "),
        translation: [texts(&s["translate"]), texts(&s["transliteration"])]
            .concat()
            .join(" "),
        link: link(serial),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted() -> Wanted {
        Wanted {
            name: "The Purple Teapot".into(),
            classes: vec!["9".into()],
            goods: "printed books".into(),
            synonyms: vec![("teapot".into(), vec!["kettle".into()])],
            parts: vec!["teapot".into()],
            variants: vec!["Purpel Teepot".into()],
        }
    }

    #[test]
    fn a_plan_asks_every_kind_once() {
        let kinds: Vec<_> = plan(&wanted()).iter().map(|q| q.kind).collect();
        assert_eq!(
            kinds,
            [
                "exact phrase",
                "all words, any order",
                "written as one word",
                "spelling variants",
                "sound-alikes and word forms",
                "all but one word, for like goods",
                "variant given",
                "synonyms given",
                "part given"
            ]
        );
    }

    #[test]
    fn classes_narrow_all_but_the_exact_name() {
        let w = wanted();
        let q = plan(&w);
        let text = |i: usize| body(&q[i], &w, Life::Live, false, 0).to_string();
        assert!(!text(0).contains("\"IC\""));
        assert!(text(3).contains(r#"{"match":{"IC":"009"}}"#));
        assert!(text(0).contains(r#"{"LD":"true"}"#));
        assert!(!body(&q[0], &w, Life::All, false, 0)
            .to_string()
            .contains("LD"));
    }

    #[test]
    fn a_partial_or_unknown_answer_is_an_error() {
        let ok = r#"{"timedOut":false,"shardsFailed":0,"hits":{"totalValue":0,"hits":[]}}"#;
        assert_eq!(parse(ok).unwrap().0, 0);
        for bad in [
            ok.replace("false", "true"),
            ok.replace("\"shardsFailed\":0", "\"shardsFailed\":1"),
            ok.replace("totalValue", "total"),
            ok.replace("\"hits\":[]", "\"rows\":[]"),
            "<html></html>".into(),
        ] {
            assert_eq!(parse(&bad).unwrap_err().exit_code(), 5, "{bad}");
        }
    }
}
