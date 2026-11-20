//! Workspace-level `Cargo.toml` facts: layout, package metadata and lint configuration.
//!
//! Fields are resolved the way cargo would, following `field.workspace = true`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use toml::{Table, Value};

use super::crates::member_patterns;
use super::{get, toml_table, value_str};
use crate::tree::Tree;

/// How the root `Cargo.toml` is organized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, strum::Display)]
pub enum Layout {
    /// One package, no `[workspace]`.
    #[default]
    #[serde(rename = "single")]
    #[strum(serialize = "single")]
    Single,

    /// `[workspace]` with no root package.
    #[serde(rename = "virtual-ws")]
    #[strum(serialize = "virtual-ws")]
    VirtualWorkspace,

    /// `[workspace]` plus a root `[package]`.
    #[serde(rename = "ws+root")]
    #[strum(serialize = "ws+root")]
    WorkspaceWithRoot,
}

impl Layout {
    /// The layout implied by whether the root has `[workspace]` and `[package]` tables.
    pub(super) fn of(workspace: Option<&Table>, root_package: Option<&Table>) -> Self {
        match (workspace.is_some(), root_package.is_some()) {
            (false, _) => Self::Single,
            (true, false) => Self::VirtualWorkspace,
            (true, true) => Self::WorkspaceWithRoot,
        }
    }
}

/// Which table declares lints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, strum::Display)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum LintsScope {
    /// `[workspace.lints]`, which members opt into with `lints.workspace = true`.
    Workspace,

    /// `[lints]` on the root package, which members don't inherit.
    Package,
}

/// Cargo manifest facts.
#[derive(Debug, Default, Serialize)]
pub struct Cargo {
    /// Parse error, if the root manifest didn't parse.
    pub error: Option<String>,

    /// Whether the repo is one crate or a workspace, and if so whether the root is a package.
    pub layout: Layout,

    /// Number of workspace members (excluding the root package).
    pub members: usize,

    /// Edition (defaults to 2015 when unset).
    pub edition: String,

    /// `rust-version`, if set.
    pub rust_version: Option<String>,

    /// Workspace resolver.
    pub resolver: Option<String>,

    /// Where lints are declared, if anywhere.
    pub lints: Option<LintsScope>,

    /// `tool:lint` names configured.
    pub lint_names: Vec<String>,

    /// `tool:lint` -> level.
    pub lint_levels: BTreeMap<String, String>,

    /// Members (of `members`) with `lints.workspace = true`.
    pub members_inheriting_lints: usize,

    /// Members that declare their own `[lints]` table instead of inheriting.
    pub members_with_lints: usize,

    /// `[profile.*]` names.
    pub profiles: Vec<String>,

    /// `[workspace.dependencies]` is used.
    pub workspace_deps: bool,

    /// `license` value.
    pub license: Option<String>,

    /// `repository` is set.
    pub repository: bool,

    /// `description` is set.
    pub description: bool,

    /// `keywords` is set.
    pub keywords: bool,

    /// `categories` is set.
    pub categories: bool,

    /// `publish = false`.
    pub publish_false: bool,

    /// Has a library target (`src/lib.rs` in any crate).
    pub has_lib: bool,
}

/// Manifest facts for the repo as a whole, resolved the way cargo would for the root crate.
///
/// In a virtual workspace there is no root package, so package fields come from the first
/// member; that is a stand-in for "the main crate" and is good enough for edition and MSRV.
pub(super) fn cargo(tree: &Tree) -> Cargo {
    match toml_table(tree, "Cargo.toml") {
        Ok(root) => cargo_from_root(tree, &root),
        Err(e) => Cargo {
            error: Some(e),
            ..Cargo::default()
        },
    }
}

/// Workspace and package facts from a parsed root manifest.
fn cargo_from_root(tree: &Tree, root: &Table) -> Cargo {
    let ws = root.get("workspace").and_then(Value::as_table);
    let root_pkg = root.get("package").and_then(Value::as_table);
    let members = member_manifests(tree, ws);
    let first_member_pkg = members
        .first()
        .and_then(|m| m.get("package"))
        .and_then(Value::as_table);
    let ws_pkg = ws.and_then(|w| w.get("package")).and_then(Value::as_table);
    let mut cargo = Cargo {
        layout: Layout::of(ws, root_pkg),
        members: members.len(),
        resolver: ws
            .and_then(|w| w.get("resolver"))
            .or_else(|| root_pkg.and_then(|p| p.get("resolver")))
            .map(value_str),
        workspace_deps: ws.is_some_and(|w| w.contains_key("dependencies")),
        has_lib: tree
            .files()
            .any(|f| f == "src/lib.rs" || f.ends_with("/src/lib.rs")),
        ..package_fields(root, root_pkg.or(first_member_pkg), ws_pkg)
    };
    add_lints(&mut cargo, root, ws, &members);
    cargo
}

/// Parsed manifests of every workspace member, each read once.
fn member_manifests(tree: &Tree, ws: Option<&Table>) -> Vec<Table> {
    let mut seen = BTreeSet::new();
    member_patterns(ws)
        .into_iter()
        .flat_map(|pat| tree.glob(pat))
        .map(|dir| format!("{dir}/Cargo.toml"))
        .filter(|manifest| seen.insert(manifest.clone()))
        .filter_map(|manifest| toml_table(tree, &manifest).ok())
        .collect()
}

/// Package metadata, following workspace inheritance, plus the root's profiles.
fn package_fields(root: &Table, pkg: Option<&Table>, ws_pkg: Option<&Table>) -> Cargo {
    let field = |key| inherited(pkg, ws_pkg, key);
    Cargo {
        edition: field("edition").map_or_else(|| "2015".to_owned(), value_str),
        rust_version: field("rust-version").map(value_str),
        license: field("license").map(value_str),
        repository: field("repository").is_some(),
        description: pkg.is_some_and(|p| p.contains_key("description")),
        keywords: field("keywords").is_some(),
        categories: field("categories").is_some(),
        publish_false: get(root, &["package", "publish"]).and_then(Value::as_bool) == Some(false),
        profiles: root
            .get("profile")
            .and_then(Value::as_table)
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default(),
        ..Cargo::default()
    }
}

/// Where lints are declared, each lint's level, and how members pick them up.
fn add_lints(cargo: &mut Cargo, root: &Table, ws: Option<&Table>, members: &[Table]) {
    cargo.lints = if ws.is_some_and(|w| w.contains_key("lints")) {
        Some(LintsScope::Workspace)
    } else if root.contains_key("lints") {
        Some(LintsScope::Package)
    } else {
        None
    };
    let table = ws
        .and_then(|w| w.get("lints"))
        .or_else(|| root.get("lints"))
        .and_then(Value::as_table);
    cargo.lint_levels = lint_levels(table);
    cargo.lint_names = cargo.lint_levels.keys().cloned().collect();
    let member_lints: Vec<&Value> = members.iter().filter_map(|m| m.get("lints")).collect();
    cargo.members_inheriting_lints = member_lints
        .iter()
        .filter(|l| l.get("workspace").and_then(Value::as_bool) == Some(true))
        .count();
    cargo.members_with_lints = member_lints
        .iter()
        .filter(|l| l.get("workspace").is_none())
        .count();
}

/// `tool:lint` -> level, from a `[lints]` table whose entries are a level or `{ level = .. }`.
pub(super) fn lint_levels(table: Option<&Table>) -> BTreeMap<String, String> {
    let mut levels = BTreeMap::new();
    for (tool, lints) in table.into_iter().flatten() {
        for (name, v) in lints.as_table().into_iter().flatten() {
            let level = if let Value::Table(t) = v {
                t.get("level").map(value_str).unwrap_or_default()
            } else {
                value_str(v)
            };
            levels.insert(format!("{tool}:{name}"), level);
        }
    }
    levels
}

/// Resolves a package field, following `field.workspace = true` to `[workspace.package]`.
pub(super) fn inherited<'a>(
    pkg: Option<&'a Table>,
    ws_pkg: Option<&'a Table>,
    key: &str,
) -> Option<&'a Value> {
    match pkg.and_then(|p| p.get(key)) {
        Some(Value::Table(t)) if t.get("workspace").and_then(Value::as_bool) == Some(true) => {
            ws_pkg?.get(key)
        }
        Some(v) => Some(v),
        None => ws_pkg?.get(key),
    }
}
