//! Finding which local checkouts are repos Josh owns.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result};
use regex::Regex;
use serde::Deserialize;

use crate::tree::{Tree, git_dir, sh};

/// GitHub owners to include, with extra `gh repo list` flags for each.
const OWNERS: &[(&str, &[&str])] = &[("joshka", &["--language", "Rust"]), ("ratatui", &[])];

/// One repo to scan.
#[derive(Debug, Clone)]
pub struct Target {
    /// Local checkout path.
    pub path: PathBuf,

    /// GitHub `owner/name`, lowercased.
    pub slug: String,

    /// Remote whose default branch is read.
    pub remote: String,

    /// An explicit revision to read instead of the default branch (`@` in a jj repo).
    pub rev: Option<String>,
}

/// One entry of `gh repo list --json name,primaryLanguage`.
#[derive(Deserialize)]
struct GhRepo {
    /// Repo name without the owner.
    name: String,
    #[serde(rename = "primaryLanguage")]

    /// GitHub's detected main language, if any.
    primary_language: Option<GhLang>,
}

/// A language as `gh` reports it.
#[derive(Deserialize)]
struct GhLang {
    /// Language name, e.g. `Rust`.
    name: String,
}

/// Refreshes the repo list from `gh` and local checkouts, writing `cache/owned.tsv`.
pub fn refresh(cache: &Path, home: &Path) -> Result<Vec<Target>> {
    fs_err::create_dir_all(cache)?;
    let mut owned = BTreeSet::new();
    for (owner, extra) in OWNERS {
        owned.extend(owned_rust_repos(cache, owner, extra)?);
    }
    let best = best_checkouts(&owned, home);
    let missing: Vec<_> = owned.iter().filter(|s| !best.contains_key(*s)).collect();
    eprintln!(
        "{} repos; on GitHub but not matched locally: {missing:?}",
        best.len()
    );
    let targets: Vec<Target> = best
        .into_iter()
        .map(|(slug, checkout)| Target {
            path: checkout.path,
            slug,
            remote: checkout.remote,
            rev: None,
        })
        .collect();
    write_cache(cache, &targets)?;
    Ok(targets)
}

/// Writes `cache/owned.tsv`: path, slug and remote, one repo per line.
fn write_cache(cache: &Path, targets: &[Target]) -> Result<()> {
    let lines: Vec<String> = targets
        .iter()
        .map(|t| format!("{}\t{}\t{}\n", t.path.display(), t.slug, t.remote))
        .collect();
    fs_err::write(cache.join("owned.tsv"), lines.concat())?;
    Ok(())
}

/// Lowercased `owner/name` slugs of `owner`'s non-archived, non-fork Rust repos.
///
/// The raw `gh` output is kept in `cache/` so a surprising result can be inspected.
fn owned_rust_repos(cache: &Path, owner: &str, extra: &[&str]) -> Result<Vec<String>> {
    let mut args = vec![
        "repo",
        "list",
        owner,
        "--source",
        "--no-archived",
        "--limit",
        "300",
    ];
    args.extend_from_slice(extra);
    args.extend_from_slice(&["--json", "name,primaryLanguage"]);
    let out = sh("gh", &args).with_context(|| format!("gh repo list {owner}"))?;
    fs_err::write(cache.join(format!("gh-{owner}.json")), &out)?;
    Ok(serde_json::from_str::<Vec<GhRepo>>(&out)?
        .into_iter()
        .filter(|repo| {
            repo.primary_language
                .as_ref()
                .is_some_and(|l| l.name == "Rust")
        })
        .map(|repo| format!("{owner}/{}", repo.name).to_lowercase())
        .collect())
}

/// A local checkout of an owned repo.
struct Checkout {
    /// Commit date of the ref sous would read, used to pick between checkouts.
    date: String,

    /// Checkout directory.
    path: PathBuf,

    /// Remote whose ref was read.
    remote: String,
}

/// For each owned slug, the local checkout whose ref has the newest commit.
///
/// The same repo is often cloned more than once (old clones, jj workspaces); the freshest one
/// gives the most current audit.
fn best_checkouts(owned: &BTreeSet<String>, home: &Path) -> BTreeMap<String, Checkout> {
    let mut best: BTreeMap<String, Checkout> = BTreeMap::new();
    for dir in candidate_dirs(home) {
        let Some((slug, checkout)) = owned_checkout(&dir, owned) else {
            continue;
        };
        if best.get(&slug).is_none_or(|cur| checkout.date > cur.date) {
            best.insert(slug, checkout);
        }
    }
    best
}

/// Every directory directly under `~/local` and `~`, where checkouts live.
fn candidate_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [home.join("local"), home.to_owned()]
        .iter()
        .filter_map(|d| fs_err::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

/// The owned repo that `dir` checks out, judged by its first remote pointing at an owned
/// GitHub repo, if that remote's ref has a `Cargo.toml`.
fn owned_checkout(dir: &Path, owned: &BTreeSet<String>) -> Option<(String, Checkout)> {
    let gd = git_dir(dir)?;
    let remotes = sh(
        "git",
        &[&format!("--git-dir={}", gd.display()), "remote", "-v"],
    )?;
    let (remote, slug) = remotes.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let (remote, url) = (parts.next()?, parts.next()?);
        let slug = GITHUB_URL.captures(url)?[1].to_lowercase();
        owned.contains(&slug).then(|| (remote.to_owned(), slug))
    })?;
    let tree = Tree::open(dir, &remote).ok()?;
    if !tree.is_file("Cargo.toml") {
        return None;
    }
    let date = tree
        .git(&["log", "-1", "--format=%cI", tree.commit()])
        .unwrap_or_default();
    let path = dir.to_owned();
    Some((slug, Checkout { date, path, remote }))
}

/// `owner/name` from an HTTPS or SSH GitHub remote URL.
static GITHUB_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"github\.com[:/]([^/]+/[^/\s]+?)(\.git)?$").expect("valid regex"));

/// Loads the cached repo list.
pub fn load(cache: &Path) -> Result<Vec<Target>> {
    let file = cache.join("owned.tsv");
    let text = fs_err::read_to_string(&file)
        .with_context(|| format!("{} missing; run `sous repos`", file.display()))?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            Some(Target {
                path: f.next()?.into(),
                slug: f.next()?.to_owned(),
                remote: f.next().unwrap_or("origin").to_owned(),
                rev: None,
            })
        })
        .collect())
}
