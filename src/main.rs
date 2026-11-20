//! sous: a mise en place for Rust projects.
//!
//! - `sous repos` refreshes the list of owned repos (via `gh`) into `cache/owned.tsv`.
//! - `sous scan` collects facts for each repo into `reports/scan.json`.
//! - `sous explain <id>` prints what a check wants, why, and when it warns.
//! - `sous audit` runs the checks and writes `reports/audit.md`, or prints one repo's results.
//!
//! Everything is read-only: repos are read from git objects at `<remote>/main`.
//!
//! The pipeline is discover ([`repos`]) → observe ([`facts`]) → judge ([`checks`]) →
//! render ([`report`]). Each stage only consumes the previous stage's output, so `scan` can stop
//! after observing and `audit` reruns the whole thing from fresh facts.

mod checks;
mod facts;
mod report;
mod repos;
mod tree;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use crate::repos::Target;

/// Command-line arguments.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// What to do.
    #[command(subcommand)]
    command: Command,
}

/// The subcommands.
#[derive(Subcommand)]
enum Command {
    /// Refresh the repo list from GitHub and local checkouts.
    Repos,

    /// Collect facts for every repo (or the given checkouts) into reports/scan.json.
    Scan(Select),

    /// Run audit checks. With paths, prints per-repo results; otherwise writes reports/audit.md.
    Audit(Select),

    /// List the available checks.
    Checks,

    /// Explain a check: what it wants, why, and when it warns or fails.
    Explain {
        /// Check id, as listed by `sous checks`.
        id: String,
    },
}

/// Which repos a command reads.
#[derive(clap::Args)]
struct Select {
    /// Checkouts to read (default: every repo in cache/owned.tsv).
    paths: Vec<PathBuf>,

    /// Remote to read `main` from, for explicit paths.
    #[arg(long, default_value = "origin")]
    remote: String,

    /// Revision to read instead of the default branch, for explicit paths. In a jj repo `@` is the
    /// working copy, uncommitted edits included.
    #[arg(long, requires = "paths")]
    rev: Option<String>,

    /// Include repos whose last commit is before this date (default excludes stale ones).
    #[arg(long, default_value = "2025-06-01")]
    since: String,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let sous = Sous::new()?;
    match cli.command {
        Command::Repos => sous.refresh_repos(),
        Command::Scan(select) => sous.scan(&select),
        Command::Audit(select) => sous.audit(&select),
        Command::Checks => {
            list_checks();
            Ok(())
        }
        Command::Explain { id } => explain(&id),
    }
}

/// Where sous keeps its state, resolved once at startup.
///
/// sous reads and writes only inside its own checkout (`cache/`, `config/`, `reports/`);
/// `home` is passed through for repo discovery and resolving shared CI config.
struct Sous {
    /// The user's home directory.
    home: PathBuf,

    /// `cache/`: the owned-repo list from `sous repos`.
    cache: PathBuf,

    /// `config/`: central opt-outs.
    config: PathBuf,

    /// `reports/`: scan and audit output.
    reports: PathBuf,
}

impl Sous {
    /// Resolves sous's own folders from its checkout, so it works from any current directory.
    fn new() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME not set")?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        Ok(Self {
            home,
            cache: root.join("cache"),
            config: root.join("config"),
            reports: root.join("reports"),
        })
    }

    /// `sous repos`: rediscovers owned repos and their local checkouts into `cache/`.
    fn refresh_repos(&self) -> Result<()> {
        repos::refresh(&self.cache, &self.home)?;
        Ok(())
    }

    /// `sous scan`: writes the raw facts, for questions no check asks yet.
    fn scan(&self, select: &Select) -> Result<()> {
        let facts = self.collect(select)?;
        let path = self.report_path("scan.json")?;
        fs_err::write(&path, serde_json::to_string_pretty(&facts)?)?;
        eprintln!("scanned {} -> {}", facts.len(), path.display());
        Ok(())
    }

    /// Collects facts for each target. One unreadable repo is reported and skipped so a fleet run
    /// still finishes.
    fn collect(&self, select: &Select) -> Result<Vec<facts::Facts>> {
        let mut out = Vec::new();
        for target in self.targets(select)? {
            match facts::collect(&target, &self.home) {
                Ok(f) => out.push(f),
                Err(e) => eprintln!("skipping {}: {e:#}", target.path.display()),
            }
        }
        Ok(out)
    }

    /// The repos to read: the given checkouts, or every cached owned repo.
    ///
    /// Explicit paths have no slug because they may not be on GitHub; central opt-outs, which are
    /// keyed by slug, then don't apply to them.
    fn targets(&self, select: &Select) -> Result<Vec<Target>> {
        if select.paths.is_empty() {
            return repos::load(&self.cache);
        }
        select
            .paths
            .iter()
            .map(|p| {
                Ok(Target {
                    path: p.canonicalize().with_context(|| p.display().to_string())?,
                    slug: String::new(),
                    remote: select.remote.clone(),
                    rev: select.rev.clone(),
                })
            })
            .collect()
    }

    /// Path to a report file, creating `reports/` if needed.
    fn report_path(&self, name: &str) -> Result<PathBuf> {
        fs_err::create_dir_all(&self.reports)?;
        Ok(self.reports.join(name))
    }

    /// `sous audit`: runs every check. With explicit paths it acts like a linter (print, exit
    /// code); without, it writes the fleet report.
    fn audit(&self, select: &Select) -> Result<()> {
        let facts = self.collect(select)?;
        let allow = self.central_allow()?;
        let empty = BTreeMap::new();
        let results: Vec<_> = facts
            .iter()
            .map(|f| {
                let central = allow.get(&f.slug).unwrap_or(&empty);
                (f, checks::run(f, central))
            })
            .collect();
        if select.paths.is_empty() {
            self.audit_fleet(results, &select.since)
        } else {
            audit_explicit(&results)
        }
    }

    /// Central opt-outs: `config/allow.toml` with `["owner/name"]` tables of
    /// `check-id = "reason"`.
    fn central_allow(&self) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
        let file = self.config.join("allow.toml");
        if !file.exists() {
            return Ok(BTreeMap::new());
        }
        Ok(toml::from_str(&fs_err::read_to_string(&file)?)?)
    }

    /// Writes `audit.md` and `audit.json` for repos active since `since`.
    fn audit_fleet(&self, results: Vec<report::RepoResult<'_>>, since: &str) -> Result<()> {
        let active: Vec<_> = results
            .into_iter()
            .filter(|(f, _)| f.last_commit.as_str() >= since)
            .collect();
        let md = self.report_path("audit.md")?;
        fs_err::write(&md, report::fleet(&active, since))?;
        let json: Vec<_> = active
            .iter()
            .map(|(f, o)| serde_json::json!({ "repo": f.slug, "outcomes": o }))
            .collect();
        fs_err::write(
            self.report_path("audit.json")?,
            serde_json::to_string_pretty(&json)?,
        )?;
        print!("{}", report::summary(&active));
        eprintln!("wrote {}", md.display());
        Ok(())
    }
}

/// Prints per-repo results and exits non-zero if any check failed.
fn audit_explicit(results: &[report::RepoResult<'_>]) -> ! {
    print!("{}", report::per_repo(results));
    let failed = results
        .iter()
        .any(|(_, o)| o.iter().any(|x| x.status == checks::Status::Fail));
    std::process::exit(i32::from(failed));
}

/// `sous explain`: prints one check's full doc.
fn explain(id: &str) -> Result<()> {
    let Some(check) = checks::CHECKS.iter().find(|c| c.id == id) else {
        anyhow::bail!("no check `{id}`; `sous checks` lists them");
    };
    println!("{}\n\n{}", check.id, check.explanation());
    Ok(())
}

/// `sous checks`: the ids to use in `allow` tables, with what each wants.
fn list_checks() {
    for c in checks::CHECKS {
        println!("{:28} {}", c.id, c.summary());
    }
}
