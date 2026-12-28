//! The command line.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use pk_cli_core::{CliError, CommonArgs};
use pk_cli_selfupdate::SelfUpdateArgs;

use crate::index::{Life, Wanted};

/// Search US trademark records, watch names and follow filings. Read only.
///
/// Unofficial; not affiliated with the USPTO. A search is not legal advice.
#[derive(Parser)]
#[command(name = "trademark", version, long_version = pk_cli_core::version!())]
pub struct Cli {
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Look for marks close to a name, the closest first
    Check(CheckArgs),
    /// Keep a list of names and report only what is new about them
    #[command(subcommand)]
    Watch(WatchCommand),
    /// Keep a list of filings whose status and deadlines `watch run` follows
    #[command(subcommand)]
    Filings(FilingsCommand),
    /// Show where filings stand
    Status(StatusArgs),
    /// Work out filings' next dates, each with its rule and the office's page
    Deadlines(DeadlineArgs),
    /// Describe this tool for other programs
    Info,
    /// Print a shell completion script
    Completions { shell: clap_complete::Shell },
    /// Install the newest release
    SelfUpdate(SelfUpdateArgs),
}

#[derive(Args)]
pub struct NameArgs {
    /// The name to look for
    pub name: String,
    /// International classes, 1 to 45 (comma-separated or repeated)
    #[arg(long = "class", value_delimiter = ',')]
    pub classes: Vec<String>,
    /// Your goods or services in plain words; closer goods rank higher
    #[arg(long, default_value = "")]
    pub goods: String,
    /// Another spelling or sound-alike of the whole name (repeatable)
    #[arg(long = "variant", value_name = "NAME")]
    pub variants: Vec<String>,
    /// A shorter part of the name that people would remember (repeatable)
    #[arg(long = "part", value_name = "WORDS")]
    pub parts: Vec<String>,
    /// Words that mean the same as one of the name's words (repeatable)
    #[arg(long = "synonym", value_name = "WORD=OTHER,OTHER", value_parser = synonym)]
    pub synonyms: Vec<(String, Vec<String>)>,
}

fn synonym(text: &str) -> Result<(String, Vec<String>), String> {
    let (word, list) = text.split_once('=').ok_or("write it as word=other,other")?;
    Ok((
        word.trim().to_string(),
        list.split(',').map(|s| s.trim().to_string()).collect(),
    ))
}

impl NameArgs {
    pub fn wanted(&self) -> Result<Wanted, CliError> {
        crate::check::clean(Wanted {
            name: self.name.clone(),
            classes: self.classes.clone(),
            goods: self.goods.clone(),
            variants: self.variants.clone(),
            parts: self.parts.clone(),
            synonyms: self.synonyms.clone(),
        })
    }
}

#[derive(Args)]
pub struct Reading {
    /// Least closeness of name to show, 0 to 100
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(0..=100))]
    pub min: u32,
    /// Pages of 100 records to read for each question
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..=20))]
    pub pages: u64,
}

#[derive(Args)]
pub struct CheckArgs {
    #[command(flatten)]
    pub name: NameArgs,
    /// Which records to look at
    #[arg(long = "status", value_enum, default_value_t = Life::Live)]
    pub life: Life,
    #[command(flatten)]
    pub reading: Reading,
    /// Most entries in each section of the text report (--json has all)
    #[arg(long, default_value_t = 30)]
    pub limit: usize,
    /// Ask the office again instead of using answers from the last 12 hours
    #[arg(long)]
    pub fresh: bool,
}

#[derive(Args)]
pub struct ListFile {
    /// The watch list to use [default: ~/.config/trademark/watch.json]
    #[arg(long = "list", value_name = "FILE")]
    pub list: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum WatchCommand {
    /// Add a name, or replace its entry
    Add {
        #[command(flatten)]
        name: NameArgs,
        #[command(flatten)]
        file: ListFile,
    },
    /// Take a name off the list
    Remove {
        name: String,
        #[command(flatten)]
        file: ListFile,
    },
    /// Show the list
    List {
        #[command(flatten)]
        file: ListFile,
    },
    /// Report what is new since the last run
    ///
    /// Exit code 0: nothing new. 10: news. Any other: it could not run, and nothing was
    /// recorded, so the next run reports it.
    Run {
        #[command(flatten)]
        file: ListFile,
        #[command(flatten)]
        reading: Reading,
        /// Record nothing, so the next run reports the same again
        #[arg(long)]
        dry_run: bool,
    },
    /// Show the last report that had news again
    Last {
        #[command(flatten)]
        file: ListFile,
    },
}

#[derive(Subcommand)]
pub enum FilingsCommand {
    /// Follow a filing by its serial number
    Add {
        serial: String,
        /// Your own word for it
        #[arg(long, default_value = "")]
        label: String,
        #[command(flatten)]
        file: ListFile,
    },
    /// Stop following a filing
    Remove {
        serial: String,
        #[command(flatten)]
        file: ListFile,
    },
    /// Show the filings followed
    List {
        #[command(flatten)]
        file: ListFile,
    },
}

#[derive(Args)]
pub struct CaseArgs {
    /// Serial numbers (8 digits), or registration numbers with --registration
    pub numbers: Vec<String>,
    /// The numbers are registration numbers
    #[arg(long, requires = "numbers")]
    pub registration: bool,
    /// Ask the office again instead of using answers from the last hour
    #[arg(long)]
    pub fresh: bool,
    #[command(flatten)]
    pub file: ListFile,
}

#[derive(Args)]
pub struct StatusArgs {
    #[command(flatten)]
    pub cases: CaseArgs,
    /// Show the office's whole history, not the last five entries
    #[arg(long)]
    pub history: bool,
}

#[derive(Args)]
pub struct DeadlineArgs {
    #[command(flatten)]
    pub cases: CaseArgs,
}

/// A serial number as the office writes it: `90/000,123` is `90000123`.
pub fn serial(text: &str) -> Result<String, CliError> {
    let digits: String = text
        .chars()
        .filter(|c| !matches!(c, '/' | ',' | ' ' | '-'))
        .collect();
    if digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Ok(digits)
    } else {
        Err(CliError::Usage(format!(
            "\"{text}\" is no serial number: it has 8 digits (a registration number has 7; use --registration)"
        )))
    }
}

pub fn registration(text: &str) -> Result<String, CliError> {
    let digits: String = text.chars().filter(|c| !matches!(c, ',' | ' ')).collect();
    if (1..=7).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
        Ok(format!("{digits:0>7}"))
    } else {
        Err(CliError::Usage(format!(
            "\"{text}\" is no registration number: it has up to 7 digits"
        )))
    }
}
