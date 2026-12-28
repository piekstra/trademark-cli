//! The watch list (the owner's, private) and what earlier runs have seen.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use pk_cli_core::private_file::{self, Replace};
use pk_cli_core::CliError;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::index::Wanted;

/// `$VAR/trademark`, or `~/<fallback>/trademark`.
pub fn dir(var: &str, fallback: &str) -> Result<PathBuf, CliError> {
    let set = |v: &str| {
        std::env::var_os(v)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    set(var)
        .or_else(|| {
            set("HOME")
                .or_else(|| set("USERPROFILE"))
                .map(|h| h.join(fallback))
        })
        .map(|d| d.join("trademark"))
        .ok_or_else(|| CliError::Other("no home folder: set HOME".into()))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchList {
    #[serde(default)]
    pub names: Vec<Wanted>,
    #[serde(default)]
    pub filings: Vec<Filing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filing {
    pub serial: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// What was known of a mark when it was last seen.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Seen {
    pub live: bool,
    pub published: Option<String>,
    pub registered: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct NameState {
    /// The entry as it was searched; a changed one finds old marks it did not look for before.
    pub wanted: Wanted,
    pub last_run: String,
    pub marks: BTreeMap<String, Seen>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FilingState {
    pub status: String,
    pub events: Vec<String>,
    /// Days before a due date that were already announced, by deadline.
    #[serde(default)]
    pub announced: BTreeMap<String, i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub names: BTreeMap<String, NameState>,
    #[serde(default)]
    pub filings: BTreeMap<String, FilingState>,
    /// The last report that had news, kept in case its reader failed.
    #[serde(default)]
    pub last_news: Option<serde_json::Value>,
}

pub fn list_path(given: Option<&Path>) -> Result<PathBuf, CliError> {
    match given {
        Some(p) => Ok(p.to_path_buf()),
        None => Ok(dir("XDG_CONFIG_HOME", ".config")?.join("watch.json")),
    }
}

/// Each list has its own state, found by the list's full path.
pub fn state_path(list: &Path) -> Result<PathBuf, CliError> {
    let full = fs::canonicalize(list).unwrap_or_else(|_| list.to_path_buf());
    let name: String = full
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let tail = name.len().saturating_sub(180);
    Ok(dir("XDG_STATE_HOME", ".local/state")?.join(format!("{}.json", &name[tail..])))
}

/// The file's content, or the default when there is no file. A damaged file is an error: reading
/// it as empty would report everything as new.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T, CliError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| CliError::Other(format!("{} does not read: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(CliError::Other(format!("{}: {e}", path.display()))),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), CliError> {
    let fail = |e: String| CliError::Other(format!("writing {}: {e}", path.display()));
    let target = private_file::resolve_links(path).map_err(|e| fail(e.to_string()))?;
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        private_file::create_dir_all(parent).map_err(|e| fail(e.to_string()))?;
    }
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| fail(e.to_string()))?;
    bytes.push(b'\n');
    private_file::write(&target, &bytes, Replace::Always).map_err(|e| fail(e.to_string()))
}
