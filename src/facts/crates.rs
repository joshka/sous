//! Per-crate manifest facts: features, dependencies and workspace inheritance for each member.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use toml::{Table, Value};

use super::{get, re};
use crate::tree::Tree;

/// One crate in the repo (the root package or a workspace member).
#[derive(Debug, Default, Serialize)]
pub struct Crate {
    /// Directory relative to the repo root (`""` for the root).
    pub dir: String,

    /// Package name.
    pub name: String,

    /// Has a library target.
    pub lib: bool,

    /// Will be published (no `publish = false`).
    pub publish: bool,

    /// `[features]` names (excluding `default`).
    pub features: Vec<String>,

    /// Optional deps never referenced as `dep:name` (so they create implicit features).
    pub implicit_optional: Vec<String>,

    /// Deps whose requirement pins a patch version (`"1.4.2"`, not `"1.4"` or `"=1.4.2"`).
    pub patch_pins: Vec<String>,

    /// Git deps, or path deps without a version (block publishing).
    pub unpublishable_deps: Vec<String>,

    /// Package fields set locally although `[workspace.package]` defines them.
    pub uninherited: Vec<String>,

    /// Non-workspace dependency names (for spotting deps shared across members).
    pub local_deps: Vec<String>,

    /// Has `[package.metadata.docs.rs]`.
    pub docs_rs: bool,

    /// Depends on `document-features`.
    pub document_features: bool,
}

/// Collects facts for every crate in the repo.
pub fn crates(tree: &Tree) -> Vec<Crate> {
    let Some(root) = manifest(tree, "Cargo.toml") else {
        return Vec::new();
    };
    let ws_pkg = root
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(Value::as_table);
    crate_dirs(tree, &root)
        .into_iter()
        .filter_map(|dir| {
            let m = if dir.is_empty() {
                root.clone()
            } else {
                manifest(tree, &join(&dir, "Cargo.toml"))?
            };
            one_crate(tree, dir, &m, ws_pkg)
        })
        .collect()
}

/// Facts for the crate whose manifest is `m`, or `None` if it has no `[package]`.
fn one_crate(tree: &Tree, dir: String, m: &Table, ws_pkg: Option<&Table>) -> Option<Crate> {
    let pkg = m.get("package")?.as_table()?;
    let mut c = Crate {
        name: pkg
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        lib: tree.is_file(&join(&dir, "src/lib.rs")) || m.contains_key("lib"),
        publish: pkg.get("publish").and_then(Value::as_bool) != Some(false),
        docs_rs: get(pkg, &["metadata", "docs", "rs"]).is_some(),
        features: feature_names(m),
        uninherited: uninherited(pkg, ws_pkg),
        dir,
        ..Crate::default()
    };
    let feature_text = m
        .get("features")
        .map(ToString::to_string)
        .unwrap_or_default();
    for (name, spec) in dep_tables(m).into_iter().flatten() {
        record_dep(&mut c, name, spec, &feature_text);
    }
    Some(c)
}

/// `[features]` names, excluding `default`.
fn feature_names(m: &Table) -> Vec<String> {
    m.get("features")
        .and_then(Value::as_table)
        .map(|f| f.keys().filter(|k| *k != "default").cloned().collect())
        .unwrap_or_default()
}

/// Package fields set locally even though `[workspace.package]` provides them.
pub(super) fn uninherited(pkg: &Table, ws_pkg: Option<&Table>) -> Vec<String> {
    let Some(ws_pkg) = ws_pkg else {
        return Vec::new();
    };
    ["edition", "rust-version", "license", "repository"]
        .into_iter()
        .filter(|key| ws_pkg.contains_key(*key) && pkg.get(*key).is_some_and(|v| !v.is_table()))
        .map(str::to_owned)
        .collect()
}

/// Records what one dependency entry says about the crate.
fn record_dep(c: &mut Crate, name: &str, spec: &Value, feature_text: &str) {
    if name == "document-features" {
        c.document_features = true;
    }
    let (req, table) = version_and_table(spec);
    let workspace = table.is_some_and(|t| t.contains_key("workspace"));
    if !workspace {
        c.local_deps.push(name.to_owned());
    }
    if let Some(r) = req.filter(|r| PATCH_PIN.is_match(r)) {
        c.patch_pins.push(format!("{name} = \"{r}\""));
    }
    let Some(t) = table else {
        return;
    };
    let path_only = t.contains_key("path") && req.is_none() && !workspace;
    if t.contains_key("git") || path_only {
        c.unpublishable_deps.push(name.to_owned());
    }
    let optional = t.get("optional").and_then(Value::as_bool) == Some(true);
    if optional && !feature_text.contains(&format!("dep:{name}")) {
        c.implicit_optional.push(name.to_owned());
    }
}

/// A dependency's version requirement and, for the `{ ... }` form, its table.
fn version_and_table(spec: &Value) -> (Option<&str>, Option<&Table>) {
    match spec {
        Value::String(s) => (Some(s.as_str()), None),
        Value::Table(t) => (t.get("version").and_then(Value::as_str), Some(t)),
        Value::Integer(_)
        | Value::Float(_)
        | Value::Boolean(_)
        | Value::Datetime(_)
        | Value::Array(_) => (None, None),
    }
}

/// Dependency names declared locally (not via `workspace = true`) in two or more crates.
pub fn shared_local_deps(crates: &[Crate]) -> Vec<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for c in crates {
        for d in &c.local_deps {
            *counts.entry(d).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, n)| *n >= 2)
        .map(|(d, _)| d.to_owned())
        .collect()
}

/// Reads and parses a member manifest; an unreadable member is skipped rather than failing the
/// repo.
pub(super) fn manifest(tree: &Tree, path: &str) -> Option<Table> {
    tree.read(path)?.parse().ok()
}

/// Directories of every crate: the root package (if any) plus workspace members.
pub fn crate_dirs(tree: &Tree, root: &Table) -> Vec<String> {
    let ws = root.get("workspace").and_then(Value::as_table);
    let excludes: BTreeSet<String> = string_array(ws, "exclude")
        .into_iter()
        .flat_map(|p| tree.glob(p))
        .collect();
    let members = member_patterns(ws)
        .into_iter()
        .flat_map(|pat| tree.glob(pat))
        .filter(|dir| !excludes.contains(dir) && tree.is_file(&format!("{dir}/Cargo.toml")));
    let root_dir = root.contains_key("package").then(String::new);
    let dirs: BTreeSet<String> = root_dir.into_iter().chain(members).collect();
    dirs.into_iter().collect()
}

/// `[workspace] members` patterns, without `.` (the root, handled separately) or trailing `/`.
pub fn member_patterns(ws: Option<&Table>) -> Vec<&str> {
    string_array(ws, "members")
        .into_iter()
        .filter(|p| *p != "." && !p.is_empty())
        .collect()
}

/// The strings in `table.key`, with trailing `/` trimmed so they match tree paths.
fn string_array<'a>(table: Option<&'a Table>, key: &str) -> Vec<&'a str> {
    table
        .and_then(|t| t.get(key))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|p| p.trim_end_matches('/'))
        .collect()
}

/// Joins a crate dir and a relative path, where `""` is the repo root.
///
/// Paths in a [`Tree`] are git paths, not filesystem paths, so this avoids `Path` and its
/// platform separators.
pub(super) fn join(dir: &str, rel: &str) -> String {
    if dir.is_empty() {
        rel.to_owned()
    } else {
        format!("{dir}/{rel}")
    }
}

/// Every dependency table that ends up in a published crate's requirements: normal, build and
/// per-target. Dev-dependencies are left out because they don't affect users.
fn dep_tables(m: &Table) -> Vec<&Table> {
    let mut out = Vec::new();
    for key in ["dependencies", "build-dependencies"] {
        if let Some(t) = m.get(key).and_then(Value::as_table) {
            out.push(t);
        }
    }
    if let Some(targets) = m.get("target").and_then(Value::as_table) {
        for t in targets.values().filter_map(Value::as_table) {
            if let Some(d) = t.get("dependencies").and_then(Value::as_table) {
                out.push(d);
            }
        }
    }
    out
}

/// A dependency requirement that names a patch version, like `"1.4.2"` or `"^1.4.2"`.
static PATCH_PIN: LazyLock<Regex> = LazyLock::new(|| re(r"^\^?\d+\.\d+\.\d+"));
