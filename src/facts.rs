//! Collecting raw facts about a repo. Facts are neutral observations; judgments live in
//! [`crate::checks`].
//!
//! Keeping the two apart means `reports/scan.json` describes repos without opinions mixed in, so
//! it can answer questions no check asks yet ("which repos use git-cliff?"). A fact records what
//! is there, such as the path of the file it came from, rather than whether that is good.
//!
//! Collection never fails for a single missing or malformed file: a repo with a broken
//! `Cargo.toml` still gets CI, docs and hygiene facts, and the error is kept as a fact itself.

mod agents;
mod cargo;
mod ci;
mod crates;
mod docs;
mod hygiene;
mod release;
mod source;
mod tools;

use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;
use serde::Serialize;
use toml::{Table, Value};

pub use self::agents::Agents;
pub use self::cargo::{Cargo, Layout, LintsScope};
pub use self::ci::{Ci, PinKind};
pub use self::crates::{Crate, shared_local_deps};
pub use self::docs::Docs;
pub use self::hygiene::Hygiene;
pub use self::release::Release;
pub use self::source::Code;
pub use self::tools::Tools;
use crate::repos::Target;
use crate::tree::Tree;

/// Everything sous knows about one repo.
#[derive(Debug, Serialize)]
pub struct Facts {
    /// GitHub repo name.
    pub name: String,

    /// GitHub `owner/name`.
    pub slug: String,

    /// Local checkout path.
    pub path: String,

    /// Ref that was read.
    pub git_ref: String,

    /// Date of the last commit on that ref.
    pub last_commit: String,

    /// Cargo manifest facts.
    pub cargo: Cargo,

    /// Tool config files present.
    pub tools: Tools,

    /// CI workflow facts.
    pub ci: Ci,

    /// Release tooling.
    pub release: Release,

    /// README and rustdoc facts.
    pub docs: Docs,

    /// Repo hygiene files.
    pub hygiene: Hygiene,

    /// Per-crate manifest facts.
    pub crates: Vec<Crate>,

    /// Source-text facts.
    pub code: Code,

    /// Agent-instruction facts.
    pub agents: Agents,

    /// Audit opt-outs from `.config/sous.toml` / `sous.toml`: check id -> reason.
    pub allow: BTreeMap<String, String>,
}

/// Collects all facts for one target.
pub fn collect(target: &Target, home: &Path) -> anyhow::Result<Facts> {
    let tree = match &target.rev {
        Some(rev) => Tree::open_at(&target.path, rev)?,
        None => Tree::open(&target.path, &target.remote)?,
    };
    let ci = ci::ci(&tree, home);
    let crates = crates::crates(&tree);
    Ok(Facts {
        name: repo_name(target),
        slug: target.slug.clone(),
        path: target.path.display().to_string(),
        last_commit: tree.last_commit(),
        git_ref: tree.git_ref.clone(),
        cargo: cargo::cargo(&tree),
        tools: tools::tools(&tree),
        release: release::release(&tree, &ci),
        ci,
        docs: docs::docs(&tree),
        hygiene: hygiene::hygiene(&tree),
        code: source::code(&tree, &crates),
        crates,
        agents: agents::agents(&tree),
        allow: allow(&tree),
    })
}

/// The repo's short name: from its GitHub slug, else its checkout folder.
fn repo_name(target: &Target) -> String {
    match target.slug.rsplit_once('/') {
        Some((_, name)) if !name.is_empty() => name.to_owned(),
        _ => target
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    }
}

/// Reads and parses a TOML file, keeping the error as text so it can be stored as a fact.
fn toml_table(tree: &Tree, path: &str) -> Result<Table, String> {
    let text = tree.read(path).ok_or_else(|| format!("{path} missing"))?;
    text.parse::<Table>().map_err(|e| e.to_string())
}

/// Looks up a nested key such as `["workspace", "package", "edition"]`.
fn get<'a>(table: &'a Table, path: &[&str]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut v = table.get(*first)?;
    for key in rest {
        v = v.as_table()?.get(*key)?;
    }
    Some(v)
}

/// A TOML value as plain text: strings without quotes, anything else as TOML.
fn value_str(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

/// The names `just` looks for.
const JUSTFILES: &[&str] = &["justfile", "Justfile", ".justfile"];

/// Finds a tool config at the root or under `.config/`, the two places tools look.
///
/// Under `.config/` a tool may expect the name with or without its leading `.`/`_`, so both
/// spellings are tried.
fn config_path(tree: &Tree, names: &[&str]) -> Option<String> {
    let mut all: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    all.extend(
        names
            .iter()
            .map(|n| format!(".config/{}", n.trim_start_matches(['.', '_']))),
    );
    all.extend(names.iter().map(|n| format!(".config/{n}")));
    let refs: Vec<&str> = all.iter().map(String::as_str).collect();
    tree.first(&refs)
}

/// Reads audit opt-outs: `[allow]` table of `check-id = "reason"`.
fn allow(tree: &Tree) -> BTreeMap<String, String> {
    tree.first(&[".config/sous.toml", "sous.toml"])
        .and_then(|f| toml_table(tree, &f).ok())
        .and_then(|t| t.get("allow").and_then(Value::as_table).cloned())
        .map(|t| t.into_iter().map(|(k, v)| (k, value_str(&v))).collect())
        .unwrap_or_default()
}

/// Compiles a pattern known at compile time; a bad one is a bug, so it panics.
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}
