//! Requests to the office: one at a time across every process, with a pause and a cache, and no
//! second try once it refuses this client.

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pk_cli_core::lock_file::{self, Refused};
use pk_cli_core::private_file::{self, Replace};
use pk_cli_core::{CliError, Reason};
use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};

/// The least time between a request and the one before it, from any process of this user.
const PAUSE: Duration = Duration::from_millis(1500);
/// The public status page refused (403) requests closer together than about two seconds.
const STATUS_PAUSE: Duration = Duration::from_secs(5);
/// How long a refusal keeps every process from asking again.
const REFUSED_FOR: Duration = Duration::from_secs(3600);
const LIMITED_FOR: Duration = Duration::from_secs(600);
/// Test only: a loopback server that stands in for every office host.
const TEST_BASE: &str = "TRADEMARK_TEST_BASE";
/// The office's key for its status API, when the caller has one.
const KEY_VAR: &str = "TSDR_API_KEY";

pub const RATE_LIMITED: Reason = Reason::Provider("rate_limited");

const SEARCH_HOST: &str = "https://tmsearch.uspto.gov";
const STATUS_HOST: &str = "https://tsdr.uspto.gov";
const STATUS_API_HOST: &str = "https://tsdrapi.uspto.gov";

#[derive(Serialize, Deserialize)]
struct Cached {
    request: String,
    at: u64,
    body: String,
}

/// An answer, and when the office gave it.
pub struct Answer {
    pub body: String,
    /// Unix seconds.
    pub at: u64,
}

pub struct Office {
    client: Client,
    dir: PathBuf,
    max_age: Duration,
    base: Option<String>,
    key: Option<String>,
    /// The API answered 404 in this run, so the public page is asked instead.
    key_failed: Cell<bool>,
    verbose: bool,
    sent: Cell<u32>,
}

fn since_epoch() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

pub fn now() -> u64 {
    since_epoch().as_secs()
}

fn io(what: &str, e: impl std::fmt::Display) -> CliError {
    CliError::Other(format!("{what}: {e}"))
}

impl Office {
    /// `max_age`: how old a kept answer may be and still be used.
    pub fn new(max_age: Duration, verbose: bool) -> Result<Self, CliError> {
        let base = std::env::var(TEST_BASE).ok().filter(|b| !b.is_empty());
        if base
            .as_ref()
            .is_some_and(|b| !b.starts_with("http://127.0.0.1:"))
        {
            return Err(CliError::Usage(format!(
                "{TEST_BASE} is for tests and takes only http://127.0.0.1:<port>"
            )));
        }
        let dir = crate::store::dir("XDG_CACHE_HOME", ".cache")?;
        private_file::create_dir_all(&dir).map_err(|e| io("creating the cache folder", e))?;
        Ok(Self {
            // No redirects: the key goes to the office's API host and nowhere else.
            client: pk_cli_http::builder("trademark", env!("CARGO_PKG_VERSION"))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            dir,
            max_age,
            base,
            key: std::env::var(KEY_VAR).ok().filter(|k| !k.trim().is_empty()),
            key_failed: Cell::new(false),
            verbose,
            sent: Cell::new(0),
        })
    }

    /// Requests that went out, cached answers not counted.
    pub fn sent(&self) -> u32 {
        self.sent.get()
    }

    fn url(&self, host: &str, path: &str) -> String {
        format!("{}{path}", self.base.as_deref().unwrap_or(host))
    }

    /// One query to the index behind the office's public search page.
    pub fn search(&self, body: &serde_json::Value) -> Result<Answer, CliError> {
        let url = self.url(SEARCH_HOST, "/prod-stage-v1-0-0/tmsearch");
        let text = body.to_string();
        self.cached("search", &format!("POST {url} {text}"), |c| {
            c.post(&url)
                .header("Content-Type", "application/json")
                .body(text.clone())
        })
    }

    /// One case's status page: from the office's API with a key, else its public page.
    ///
    /// The API answers 404 to a key it does not know, as for a missing case, so its 404 decides
    /// nothing and the public page is asked.
    pub fn status(&self, serial: &str) -> Result<(Answer, &'static str), CliError> {
        if let Some(key) = self.key.as_ref().filter(|_| !self.key_failed.get()) {
            let url = self.url(
                STATUS_API_HOST,
                &format!("/ts/cd/casestatus/sn{serial}/content.html"),
            );
            let got = self.cached("status-api", &format!("GET {url}"), |c| {
                c.get(&url).header("USPTO-API-KEY", key.trim())
            });
            match got {
                Err(e) if matches!(e.base(), CliError::NotFound(_)) => {
                    self.key_failed.set(true);
                    eprintln!(
                        "note: the TSDR API answered 404, which it also does for a key it does not \
                         know; using the public status page. {KEY_VAR} takes a key from \
                         https://account.uspto.gov/profile/api-manager, not from data.uspto.gov"
                    );
                }
                got => return Ok((got?, "TSDR API")),
            }
        }
        let url = self.url(STATUS_HOST, &format!("/statusview/sn{serial}"));
        let got = self.cached("status", &format!("GET {url}"), |c| c.get(&url))?;
        Ok((got, "TSDR public status page"))
    }

    fn cached(
        &self,
        host: &str,
        request: &str,
        build: impl Fn(&Client) -> reqwest::blocking::RequestBuilder,
    ) -> Result<Answer, CliError> {
        let path = self.dir.join(format!("{:016x}.json", fnv(request)));
        let kept = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Cached>(&b).ok())
            .filter(|c| c.request == request);
        if let Some(c) = kept {
            if now().saturating_sub(c.at) < self.max_age.as_secs() {
                return Ok(Answer {
                    body: c.body,
                    at: c.at,
                });
            }
        }
        let body = self.send(host, build)?;
        let at = now();
        let kept = Cached {
            request: request.into(),
            at,
            body,
        };
        let bytes = serde_json::to_vec(&kept).map_err(|e| io("keeping an answer", e))?;
        private_file::write(&path, &bytes, Replace::Always)
            .map_err(|e| io("keeping an answer", e))?;
        Ok(Answer {
            body: kept.body,
            at,
        })
    }

    /// Send, holding the lock that every process of this user takes.
    fn send(
        &self,
        host: &str,
        build: impl Fn(&Client) -> reqwest::blocking::RequestBuilder,
    ) -> Result<String, CliError> {
        let _lock = lock_file::acquire(
            &self.dir.join("requests.lock"),
            Duration::from_secs(120),
            Duration::from_millis(200),
            || {
                if self.verbose {
                    eprintln!("waiting for another trademark run");
                }
            },
        )
        .map_err(|e| match e {
            Refused::Held => {
                CliError::Upstream("another trademark run is still asking the office".into())
            }
            Refused::Broken { step, error } => io(&format!("{step} the request lock"), error),
        })?;
        let hold = self.dir.join(format!("{host}.hold"));
        let until = fs::read_to_string(&hold)
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if until > now() {
            return Err(CliError::Upstream(format!(
                "the office refused this tool a short while ago; nothing is sent to it for another {} minutes",
                (until - now()).div_ceil(60)
            ))
            .because(Reason::ClientBlocked));
        }
        let mut tries = 0;
        loop {
            tries += 1;
            self.pause(if host == "status" {
                STATUS_PAUSE
            } else {
                PAUSE
            });
            self.sent.set(self.sent.get() + 1);
            if self.verbose {
                eprintln!("request {} ({host})", self.sent.get());
            }
            let result = build(&self.client).send();
            self.mark()?;
            let retry = tries < 2;
            match result {
                Ok(r) if r.status().is_server_error() && retry => {}
                Err(e) if (e.is_timeout() || e.is_connect()) && retry => {}
                Ok(r) => {
                    return read(r).map_err(|(e, wait)| {
                        if let Some(wait) = wait {
                            // Best effort: without it the next run asks once and is refused again.
                            let _ = private_file::write(
                                &hold,
                                (now() + wait.as_secs()).to_string().as_bytes(),
                                Replace::Always,
                            );
                        }
                        e
                    });
                }
                Err(e) => {
                    return Err(CliError::Upstream(format!(
                        "the office did not answer: {}",
                        e.without_url()
                    )))
                }
            }
        }
    }

    /// When the last request of any process ended, kept beside the lock.
    fn stamp(&self) -> PathBuf {
        self.dir.join("last-request")
    }

    fn pause(&self, least: Duration) {
        if self.base.is_some() {
            return;
        }
        let last = fs::read_to_string(self.stamp())
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .map_or(Duration::ZERO, Duration::from_millis);
        let since = since_epoch().saturating_sub(last);
        if since < least {
            std::thread::sleep(least - since);
        }
    }

    /// Without the stamp the next request would not pause, so failing to write it is an error.
    fn mark(&self) -> Result<(), CliError> {
        let millis = since_epoch().as_millis().to_string();
        private_file::write(&self.stamp(), millis.as_bytes(), Replace::Always)
            .map_err(|e| io("noting the time of the request", e))
    }
}

/// The body, or the error and how long to ask nothing more.
fn read(r: Response) -> Result<String, (CliError, Option<Duration>)> {
    let status = r.status().as_u16();
    let challenged = r.headers().contains_key("x-amzn-waf-action");
    if status == 429 {
        let wait = pk_cli_http::retry_after(r.headers()).unwrap_or(LIMITED_FOR);
        let e = CliError::Upstream("the office says there were too many requests (429)".into());
        return Err((e.because(RATE_LIMITED), Some(wait.max(LIMITED_FOR))));
    }
    if status == 401 {
        return Err((
            CliError::Auth(format!("the office refused the key in {KEY_VAR}"))
                .because(Reason::CredentialRefused),
            None,
        ));
    }
    if challenged || matches!(status, 202 | 403 | 405) {
        let e = CliError::Upstream(format!(
            "the office refused this tool or asked for a bot check (HTTP {status}). It is not \
             worked around: use https://tmsearch.uspto.gov in a browser"
        ));
        return Err((e.because(Reason::ClientBlocked), Some(REFUSED_FOR)));
    }
    if status == 404 {
        return Err((
            CliError::NotFound("the office has no such record".into()),
            None,
        ));
    }
    if !(200..300).contains(&status) {
        return Err((
            CliError::Upstream(format!("the office answered HTTP {status}")),
            None,
        ));
    }
    r.text().map_err(|e| {
        let e = CliError::Upstream(format!("the answer broke off: {}", e.without_url()));
        (e, None)
    })
}

/// FNV-1a: a file name that stays the same across builds. The request is compared as well.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}
