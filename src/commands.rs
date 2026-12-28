//! What each command does. Arguments are checked before anything is read or asked.

use std::path::PathBuf;
use std::time::Duration;

use clap::CommandFactory;
use pk_cli_core::dates::{fmt_rfc3339, today_local};
use pk_cli_core::info::{AuthInfo, CliInfo};
use pk_cli_core::{lock_file, output, private_file, CliError};
use pk_cli_selfupdate::Updater;
use serde::Serialize;
use serde_json::{json, Value};

use crate::cli::{self, CaseArgs, Cli, Command, FilingsCommand, ListFile, WatchCommand};
use crate::http::{now, Office};
use crate::store::{self, Filing, State, WatchList};
use crate::{check, index, rules, status, text, watch};

/// `watch run` found something new. Outside the family's 0 to 6, which are all failures or 0.
pub const NEWS: i32 = 10;

const HALF_DAY: Duration = Duration::from_secs(12 * 3600);
const HOUR: Duration = Duration::from_secs(3600);
/// A watch run repeated at once, after a failure further on, does not ask everything again.
const RERUN: Duration = Duration::from_secs(1800);
const REPO: &str = "piekstra/trademark-cli";

fn value(v: &impl Serialize) -> Result<Value, CliError> {
    serde_json::to_value(v).map_err(|e| CliError::Other(e.to_string()))
}

pub fn run(cli: Cli) -> Result<i32, CliError> {
    let json = cli.common.json;
    let verbose = cli.common.verbose;
    let quiet = cli.common.quiet;
    match cli.command {
        Command::Check(a) => {
            let wanted = a.name.wanted()?;
            let office = Office::new(if a.fresh { Duration::ZERO } else { HALF_DAY }, verbose)?;
            let report = check::report(&office, wanted, a.life, a.reading.min, a.reading.pages)?;
            output::emit(json, "trademark-check", value(&report)?, |_| {
                print!("{}", text::check(&report, a.limit))
            });
        }
        Command::Watch(c) => return watching(c, json, verbose, quiet),
        Command::Filings(c) => filings(c, json, quiet)?,
        Command::Status(a) => {
            let cases = cases(&a.cases, verbose)?;
            let items = cases.iter().map(value).collect::<Result<Vec<_>, _>>()?;
            output::emit(
                json,
                "trademark-status-list",
                json!({"items": items}),
                |_| {
                    for c in &cases {
                        print!("{}", text::case(c, a.history));
                    }
                },
            );
        }
        Command::Deadlines(a) => {
            let today = today_local();
            let list: Vec<_> = cases(&a.cases, verbose)?
                .into_iter()
                .map(|c| {
                    let next = rules::deadlines(&c, today);
                    (c, next)
                })
                .collect();
            let items: Vec<Value> = list
                .iter()
                .map(|(c, next)| {
                    json!({
                        "serial": c.serial, "mark": c.mark, "live": c.live, "status": c.status,
                        "deadlines": next, "link": c.link, "source": c.source, "read_at": c.read_at,
                    })
                })
                .collect();
            let dto = json!({
                "items": items, "rules_read": rules::RULES_READ, "notice": text::DATES_NOTICE,
            });
            output::emit(json, "trademark-deadline-list", dto, |_| {
                print!("{}", text::deadlines(&list))
            });
        }
        Command::Info => {
            let info = CliInfo::new(
                "trademark",
                env!("CARGO_PKG_VERSION"),
                &format!("https://github.com/{REPO}"),
                AuthInfo {
                    required: false,
                    method: "none".into(),
                    login_hint: None,
                },
                &["check", "watch", "filings", "status", "deadlines"],
            )
            .with_build(pk_cli_core::build_info!());
            output::json(&value(&info)?);
        }
        Command::Completions { shell } => {
            clap_complete::generate(
                shell,
                &mut Cli::command(),
                "trademark",
                &mut std::io::stdout(),
            );
        }
        Command::SelfUpdate(args) => Updater {
            repo: REPO.into(),
            binary: "trademark".into(),
            target: env!("BUILD_TARGET").into(),
            current: env!("CARGO_PKG_VERSION").into(),
        }
        .run(&args, json, quiet)?,
    }
    Ok(0)
}

/// The cases asked for, or those on the list when none is named.
fn cases(a: &CaseArgs, verbose: bool) -> Result<Vec<status::Case>, CliError> {
    let parse = if a.registration {
        cli::registration
    } else {
        cli::serial
    };
    let mut numbers = a
        .numbers
        .iter()
        .map(|n| parse(n))
        .collect::<Result<Vec<_>, _>>()?;
    if numbers.is_empty() {
        let path = store::list_path(a.file.list.as_deref())?;
        let list: WatchList = store::load(&path)?;
        numbers = list.filings.into_iter().map(|f| f.serial).collect();
        if numbers.is_empty() {
            return Err(CliError::Usage(format!(
                "name a serial number, or add your filings with `trademark filings add` ({} has none)",
                path.display()
            )));
        }
    }
    let office = Office::new(if a.fresh { Duration::ZERO } else { HOUR }, verbose)?;
    numbers
        .iter()
        .map(|n| {
            if a.registration {
                status::fetch(&office, &index::serial_of_registration(&office, n)?)
            } else {
                status::fetch(&office, n)
            }
        })
        .collect()
}

/// Change the list under a lock, so two sessions adding at once both keep their entry.
fn edit(
    file: &ListFile,
    change: impl FnOnce(&mut WatchList) -> Result<(), CliError>,
) -> Result<PathBuf, CliError> {
    let path = store::list_path(file.list.as_deref())?;
    let _lock = lock(&store::state_path(&path)?.with_extension("list.lock"))?;
    let mut list: WatchList = store::load(&path)?;
    change(&mut list)?;
    store::save(&path, &list)?;
    Ok(path)
}

fn lock(path: &std::path::Path) -> Result<lock_file::Held, CliError> {
    if let Some(dir) = path.parent() {
        private_file::create_dir_all(dir)
            .map_err(|e| CliError::Other(format!("creating {}: {e}", dir.display())))?;
    }
    lock_file::acquire(
        path,
        Duration::from_secs(10),
        Duration::from_millis(100),
        || {},
    )
    .map_err(|e| match e {
        lock_file::Refused::Held => {
            CliError::Upstream("another run is using this watch list; try again later".into())
        }
        lock_file::Refused::Broken { step, error } => {
            CliError::Other(format!("{step} {}: {error}", path.display()))
        }
    })
}

/// Refuse a list that is named but not there: a mistyped path must not read as "nothing new".
fn existing(file: &ListFile) -> Result<(PathBuf, WatchList), CliError> {
    let path = store::list_path(file.list.as_deref())?;
    if file.list.is_some() && !path.exists() {
        return Err(CliError::Usage(format!(
            "there is no watch list at {}",
            path.display()
        )));
    }
    let list = store::load(&path)?;
    Ok((path, list))
}

fn done(json: bool, quiet: bool, action: &str, what: &str, path: &std::path::Path) {
    let dto = json!({"action": action, "entry": what, "list": path.display().to_string()});
    output::emit(json, "trademark-list-change", dto, |_| {
        if !quiet {
            eprintln!("{action} {what} in {}", path.display());
        }
    });
}

fn watching(c: WatchCommand, json: bool, verbose: bool, quiet: bool) -> Result<i32, CliError> {
    match c {
        WatchCommand::Add { name, file } => {
            let wanted = name.wanted()?;
            let what = wanted.name.clone();
            let path = edit(&file, |list| {
                match list
                    .names
                    .iter_mut()
                    .find(|n| n.name.eq_ignore_ascii_case(&wanted.name))
                {
                    Some(old) => *old = wanted,
                    None => list.names.push(wanted),
                }
                Ok(())
            })?;
            done(json, quiet, "saved", &what, &path);
        }
        WatchCommand::Remove { name, file } => {
            let path = edit(&file, |list| {
                let before = list.names.len();
                list.names
                    .retain(|n| !n.name.eq_ignore_ascii_case(name.trim()));
                if list.names.len() == before {
                    return Err(CliError::NotFound(format!("\"{name}\" is not on the list")));
                }
                Ok(())
            })?;
            done(json, quiet, "removed", &name, &path);
        }
        WatchCommand::List { file } => {
            let (path, list) = existing(&file)?;
            let mut dto = value(&list)?;
            dto["list"] = path.display().to_string().into();
            output::emit(json, "trademark-watch-list", dto, |_| {
                print!("{}", text::list(&list, &path))
            });
        }
        WatchCommand::Last { file } => {
            let (path, _) = existing(&file)?;
            let state: State = store::load(&store::state_path(&path)?)?;
            let last = state
                .last_news
                .ok_or_else(|| CliError::NotFound("no run of this list has had news yet".into()))?;
            output::emit(json, "trademark-watch-run", last, |v| {
                print!("{}", v["text"].as_str().unwrap_or_default())
            });
        }
        WatchCommand::Run {
            file,
            reading,
            dry_run,
        } => {
            let (path, list) = existing(&file)?;
            if list.names.is_empty() && list.filings.is_empty() {
                return Err(CliError::Usage(format!(
                    "{} has no names and no filings: add one with `trademark watch add`",
                    path.display()
                )));
            }
            let state_path = store::state_path(&path)?;
            let _lock = lock(&state_path.with_extension("run.lock"))?;
            let old: State = store::load(&state_path)?;
            let office = Office::new(RERUN, verbose)?;
            let (outcome, mut state) = watch::run(
                &office,
                &list,
                &old,
                today_local(),
                reading.min,
                reading.pages,
            )?;
            let news = outcome.has_news();
            let report = text::watch(&outcome);
            let mut dto = value(&outcome)?;
            dto["news"] = news.into();
            dto["run_at"] = fmt_rfc3339(now() as i64).into();
            dto["notice"] = check::NOTICE.into();
            dto["text"] = report.clone().into();
            if news {
                state.last_news = Some(dto.clone());
            }
            // Recorded before it is printed: a reader that fails has `watch last`.
            if !dry_run {
                store::save(&state_path, &state)?;
            }
            output::emit(json, "trademark-watch-run", dto, |_| print!("{report}"));
            return Ok(if news { NEWS } else { 0 });
        }
    }
    Ok(0)
}

fn filings(c: FilingsCommand, json: bool, quiet: bool) -> Result<(), CliError> {
    match c {
        FilingsCommand::Add {
            serial,
            label,
            file,
        } => {
            let serial = cli::serial(&serial)?;
            let entry = Filing {
                serial: serial.clone(),
                label,
            };
            let path = edit(&file, |list| {
                match list.filings.iter_mut().find(|f| f.serial == entry.serial) {
                    Some(old) => *old = entry,
                    None => list.filings.push(entry),
                }
                Ok(())
            })?;
            done(json, quiet, "saved", &serial, &path);
        }
        FilingsCommand::Remove { serial, file } => {
            let serial = cli::serial(&serial)?;
            let path = edit(&file, |list| {
                let before = list.filings.len();
                list.filings.retain(|f| f.serial != serial);
                if list.filings.len() == before {
                    return Err(CliError::NotFound(format!("{serial} is not on the list")));
                }
                Ok(())
            })?;
            done(json, quiet, "removed", &serial, &path);
        }
        FilingsCommand::List { file } => {
            let (_, list) = existing(&file)?;
            let items = list
                .filings
                .iter()
                .map(value)
                .collect::<Result<Vec<_>, _>>()?;
            output::emit_list(json, "trademark-filing", items, &["serial", "label"]);
        }
    }
    Ok(())
}
