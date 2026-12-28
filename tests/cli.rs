//! The built binary against a local stand-in for the office. Nothing leaves this machine.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    First,
    Later,
    Partial,
    Challenge,
    Stale,
    UnknownKey,
}

struct Request {
    line: String,
    head: String,
    body: String,
}

struct Office {
    base: String,
    home: PathBuf,
    mood: Arc<Mutex<Mood>>,
    seen: Arc<Mutex<Vec<Request>>>,
}

fn answer(mood: Mood, line: &str, body: &str) -> (u16, String) {
    let today = pk_cli_core::dates::fmt_iso(pk_cli_core::dates::today_local());
    if line.starts_with("POST") {
        return match mood {
            Mood::Challenge => (403, "<html>challenge</html>".into()),
            Mood::Partial => (
                200,
                fixture("search.json").replace("\"shardsFailed\": 0", "\"shardsFailed\": 2"),
            ),
            _ if body.contains("\"size\":1,") => {
                let day = if mood == Mood::Stale {
                    "2020-01-01"
                } else {
                    &today
                };
                (200, fixture("search-newest.json").replace("@TODAY@", day))
            }
            _ if !body.contains("\"fuzziness\":\"AUTO\"") => (200, fixture("search-none.json")),
            Mood::Later => (
                200,
                fixture("search-later.json").replace("2026-01-15", &today),
            ),
            _ => (200, fixture("search.json")),
        };
    }
    if mood == Mood::UnknownKey && line.contains("/ts/cd/") {
        return (404, "BACKEND RESPONSE STATUS: 404".into());
    }
    if line.contains("sn90000001") {
        (200, fixture("status-registered.html"))
    } else if line.contains("sn90000002") {
        (200, fixture("status-action.html"))
    } else {
        (503, fixture("status-unknown.html"))
    }
}

impl Office {
    fn start() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "trademark-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&home).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mood = Arc::new(Mutex::new(Mood::First));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (m, s) = (mood.clone(), seen.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    let lower = h.to_lowercase();
                    if let Some(v) = lower.strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                    head.push_str(&lower);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let (code, text) = answer(*m.lock().unwrap(), &line, &body);
                s.lock().unwrap().push(Request { line, head, body });
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        Self {
            base,
            home,
            mood,
            seen,
        }
    }

    fn set(&self, mood: Mood) {
        *self.mood.lock().unwrap() = mood;
    }

    /// Kept answers would hide the office's next one.
    fn forget(&self) {
        let _ = std::fs::remove_dir_all(self.home.join("cache"));
    }

    fn requests(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_trademark"));
        c.env_clear()
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("XDG_CACHE_HOME", self.home.join("cache"))
            .env("XDG_STATE_HOME", self.home.join("state"))
            .env("TRADEMARK_TEST_BASE", &self.base);
        c
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = self.command().args(args).output().unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let mut all = args.to_vec();
        all.push("--json");
        let (code, out, err) = self.run(&all);
        let v = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}{err}"));
        (code, v)
    }
}

impl Drop for Office {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

const NAME: [&str; 6] = [
    "Purple Teapot",
    "--class",
    "21",
    "--goods",
    "teapots",
    "--min=60",
];

#[test]
fn every_command_has_help_and_bad_input_asks_nothing() {
    let o = Office::start();
    for args in [
        vec!["check"],
        vec!["watch", "add"],
        vec!["watch", "remove"],
        vec!["watch", "list"],
        vec!["watch", "run"],
        vec!["watch", "last"],
        vec!["filings", "add"],
        vec!["status"],
        vec!["deadlines"],
        vec!["info"],
        vec!["completions"],
        vec!["self-update"],
    ] {
        let mut all = args.clone();
        all.push("--help");
        assert_eq!(o.run(&all).0, 0, "{args:?}");
    }
    for args in [
        vec!["check", "!!"],
        vec!["check", "Purple Teapot", "--class", "99"],
        vec!["check", "Purple Teapot", "--synonym", "teapot"],
        vec!["check", "Purple Teapot", "--synonym", "window=door"],
        vec!["status", "123"],
        vec!["status"],
        vec!["deadlines", "../../etc"],
        vec!["watch", "run"],
        vec!["watch", "run", "--list", "/nonexistent/watch.json"],
        vec!["filings", "add", "9000000"],
    ] {
        let (code, v) = o.json(&args);
        assert_eq!(code, 2, "{args:?}: {v}");
        assert!(v["error"].is_object(), "{args:?}: {v}");
    }
    assert_eq!(o.requests(), 0);
    let (code, info, _) = o.run(&["info"]);
    assert_eq!(code, 0);
    assert!(info.contains("\"trademark\""));
}

#[test]
fn a_check_ranks_and_says_what_it_did_not_search() {
    let o = Office::start();
    let mut args = vec!["check"];
    args.extend(NAME);
    let (code, v) = o.json(&args);
    assert_eq!(
        (code, v["schema"].as_str()),
        (0, Some("trademark-check/v1"))
    );
    let hits = v["hits"].as_array().unwrap();
    let first = &hits[0];
    assert_eq!(first["serial"], "90000001");
    assert_eq!(first["owner"], "EXAMPLE KITCHENS LLC");
    assert_eq!(first["name_score"], 100);
    assert_eq!(first["goods_score"], 100);
    assert_eq!(first["registered"], "2025-01-21");
    assert!(first["link"]
        .as_str()
        .unwrap()
        .contains("caseNumber=90000001"));
    // The same name for bicycles, and a class that was struck out, are outside class 21.
    let outside: Vec<_> = v["other_classes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| &h["serial"])
        .collect();
    assert_eq!(outside, ["90000003"]);
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(
        (&v["other_classes_hidden"], &v["less_close"]),
        (&1.into(), &1.into())
    );

    let (_, text, _) = o.run(&args);
    for part in [
        "1. PURPLE TEAPOT",
        "exact phrase",
        "What was not searched:",
        "State trademark registers",
        "not legal advice",
        "https://tsdr.uspto.gov/#caseNumber=90000001",
    ] {
        assert!(text.contains(part), "{part} missing in:\n{text}");
    }
    assert!(!text.to_lowercase().contains("you may use"));
}

#[test]
fn answers_are_kept_and_fresh_asks_again() {
    let o = Office::start();
    let args = ["check", "Purple Teapot"];
    o.run(&args);
    let first = o.requests();
    o.run(&args);
    assert_eq!(o.requests(), first);
    o.run(&["check", "Purple Teapot", "--fresh"]);
    assert_eq!(o.requests(), 2 * first);
}

#[test]
fn requests_name_the_tool_and_ask_for_no_person() {
    let o = Office::start();
    o.run(&["check", "Purple Teapot"]);
    let seen = o.seen.lock().unwrap();
    for r in seen.iter() {
        assert!(r.head.contains("user-agent: trademark/"), "{}", r.head);
        assert!(
            !r.head.contains('@') && !r.head.contains("mozilla"),
            "{}",
            r.head
        );
        for field in ["attorney", "ownerFullText", "ownerCity"] {
            assert!(!r.body.contains(field), "{field}");
        }
        assert!(r.line.starts_with("POST /prod-stage-v1-0-0/tmsearch "));
    }
}

#[test]
fn a_refusal_stops_every_later_request() {
    let o = Office::start();
    o.set(Mood::Challenge);
    let (code, v) = o.json(&["check", "Purple Teapot"]);
    assert_eq!(
        (code, v["error"]["reason"].as_str()),
        (5, Some("client_blocked"))
    );
    assert_eq!(o.requests(), 1);
    o.set(Mood::First);
    let (code, v) = o.json(&["check", "Purple Teapot"]);
    assert_eq!(
        (code, v["error"]["reason"].as_str()),
        (5, Some("client_blocked"))
    );
    assert_eq!(o.requests(), 1);
}

#[test]
fn a_watch_reports_only_what_is_new() {
    let o = Office::start();
    let mut add = vec!["watch", "add"];
    add.extend(&NAME[..5]);
    assert_eq!(o.run(&add).0, 0);
    let (code, v) = o.json(&["watch", "run"]);
    assert_eq!((code, &v["news"]), (0, &Value::Bool(false)));
    assert_eq!(v["started"][0], "Purple Teapot");
    assert_eq!(o.run(&["watch", "last"]).0, 4);

    o.set(Mood::Later);
    o.forget();
    assert_eq!(o.run(&["watch", "run", "--dry-run"]).0, 10);
    let (code, v) = o.json(&["watch", "run"]);
    assert_eq!(code, 10);
    assert_eq!(v["marks"].as_array().unwrap().len(), 1);
    assert_eq!(v["marks"][0]["event"], "new");
    assert_eq!(v["marks"][0]["serial"], "90000009");

    let (code, text, _) = o.run(&["watch", "run"]);
    assert_eq!(code, 0);
    assert!(text.starts_with("Nothing new."));
    let (code, text, _) = o.run(&["watch", "last"]);
    assert_eq!(code, 0);
    assert!(text.contains("THE PURPLE TEAPOTS"));
}

#[test]
fn a_run_that_fails_records_nothing() {
    let o = Office::start();
    o.run(&["watch", "add", "Purple Teapot"]);
    o.run(&["watch", "run"]);
    for (mood, wanted) in [(Mood::Partial, 5), (Mood::Stale, 5)] {
        o.set(mood);
        o.forget();
        assert_eq!(o.run(&["watch", "run"]).0, wanted);
    }
    // The office is back, and one filing cannot be read: the new mark must not be lost.
    o.set(Mood::Later);
    o.run(&["filings", "add", "90000099"]);
    o.forget();
    assert_eq!(o.run(&["watch", "run"]).0, 5);
    o.run(&["filings", "remove", "90000099"]);
    assert_eq!(o.run(&["watch", "run"]).0, 10);
}

#[test]
fn a_damaged_state_is_an_error_and_not_a_first_run() {
    let o = Office::start();
    o.run(&["watch", "add", "Purple Teapot"]);
    o.run(&["watch", "run"]);
    let dir = o.home.join("state/trademark");
    let state = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .unwrap();
    std::fs::write(&state, "{").unwrap();
    assert_eq!(o.run(&["watch", "run"]).0, 1);
}

#[test]
fn filings_show_status_and_dates_with_rule_and_source() {
    let o = Office::start();
    o.run(&["filings", "add", "90/000,002", "--label", "press"]);
    let (code, v) = o.json(&["deadlines"]);
    assert_eq!(code, 0);
    let d = &v["items"][0]["deadlines"][0];
    assert_eq!(d["due"], "2026-02-03");
    assert_eq!(d["latest"], "2026-05-03");
    assert!(d["source"]
        .as_str()
        .unwrap()
        .starts_with("https://www.uspto.gov/"));
    let (_, v) = o.json(&["deadlines", "90000001"]);
    let d = &v["items"][0]["deadlines"][0];
    assert_eq!(
        (d["opens"].as_str(), d["due"].as_str()),
        (Some("2030-01-21"), Some("2031-01-21"))
    );

    let (_, v) = o.json(&["status", "90000002"]);
    let c = &v["items"][0];
    assert_eq!(c["mark"], "PURPEL TEEPOT PRESS");
    assert_eq!(c["classes"][0], "21");
    assert_eq!(c["history"].as_array().unwrap().len(), 5);
    assert!(!v.to_string().contains("Example Street"));
    let (_, text, _) = o.run(&["status", "90000002"]);
    assert!(text.contains("A non-final Office action has been sent (issued) to the applicant.\n"));

    let (code, _, err) = o.run(&["status", "90000099"]);
    assert_eq!(code, 5);
    assert!(err.contains("no serial number 90000099"), "{err}");
}

#[test]
fn a_key_goes_in_a_header_and_is_never_shown() {
    let o = Office::start();
    let key = "example-key-value";
    let out = o
        .command()
        .env("TSDR_API_KEY", key)
        .args(["status", "90000002", "-v"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let shown = [out.stdout, out.stderr].concat();
    assert!(!String::from_utf8(shown).unwrap().contains(key));
    let seen = o.seen.lock().unwrap();
    assert!(seen[0]
        .line
        .starts_with("GET /ts/cd/casestatus/sn90000002/content.html "));
    assert!(seen[0].head.contains(&format!("uspto-api-key: {key}")));
}

#[test]
fn a_key_the_api_does_not_know_falls_back_to_the_public_page() {
    let o = Office::start();
    o.set(Mood::UnknownKey);
    let key = "example-key-value";
    let out = o
        .command()
        .env("TSDR_API_KEY", key)
        .args(["status", "90000001", "90000002", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(err.matches("TSDR API answered 404").count(), 1, "{err}");
    let seen = o.seen.lock().unwrap();
    let lines: Vec<_> = seen.iter().map(|r| r.line.as_str()).collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("GET /ts/cd/casestatus/sn90000001/"));
    assert!(lines[1].starts_with("GET /statusview/sn90000001 "));
    assert!(lines[2].starts_with("GET /statusview/sn90000002 "));
    assert!(seen[1..].iter().all(|r| !r.head.contains(key)));
}

#[test]
fn the_test_server_must_be_this_machine() {
    let o = Office::start();
    let out = o
        .command()
        .env("TRADEMARK_TEST_BASE", "http://example.com")
        .args(["status", "90000002"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
