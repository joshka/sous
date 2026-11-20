//! GitHub Actions facts: which jobs run, how actions are pinned, and CI settings.
//!
//! The text judged includes reusable workflows from local checkouts and task-runner recipes that CI
//! calls, since that is where many repos actually define their steps.

mod actions;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

pub use self::actions::PinKind;
use super::{JUSTFILES, re};
use crate::tree::{Tree, git_dir};

/// CI workflow facts.
#[derive(Debug, Default, Serialize)]
pub struct Ci {
    /// Workflow file names.
    pub workflows: Vec<String>,

    /// Reusable workflows called from other repos.
    pub reusable: Vec<String>,

    /// Detected job kinds (fmt, clippy, test, ...).
    pub jobs: BTreeSet<String>,

    /// Pin kind -> count of `uses:` refs.
    pub pins: BTreeMap<PinKind, usize>,

    /// `.github/workflows/actions.lock` exists.
    pub actions_lock: bool,

    /// Cache mechanism used.
    pub cache: Option<String>,

    /// OSes tested.
    pub os: BTreeSet<String>,

    /// Deprecated or unmaintained actions in use.
    pub deprecated: BTreeSet<String>,

    /// Actions pinned to a branch (excluding ones designed for that).
    pub branch_pinned: BTreeSet<String>,

    /// Every `action@ref` (refs shown as `sha` when pinned to a commit).
    pub actions: BTreeSet<String>,

    /// A top-level `permissions:` block exists.
    pub permissions: bool,

    /// A top-level `concurrency:` block exists.
    pub concurrency: bool,

    /// Uses `merge_group` triggers.
    pub merge_group: bool,

    /// Calls `release-plz`.
    pub release_plz: bool,

    /// Tests run with nextest.
    pub nextest: bool,

    /// Doctests run explicitly (`cargo test --doc` or plain `cargo test`).
    pub doctests: bool,

    /// Docs build denies rustdoc warnings.
    pub rustdoc_deny_warnings: bool,

    /// Runs a feature matrix (cargo-hack, --each-feature, --no-default-features).
    pub feature_matrix: bool,

    /// The CI job or task-runner recipe that runs fmt uses nightly.
    pub fmt_nightly: bool,

    /// Dependabot cargo `versioning-strategy`.
    pub dependabot_strategy: Option<String>,
}

/// CI facts from the repo's workflows and the sources they call.
pub(super) fn ci(tree: &Tree, home: &Path) -> Ci {
    let workflows = workflow_files(tree);
    let own_text = workflows
        .iter()
        .filter_map(|f| tree.read(f))
        .collect::<Vec<_>>()
        .join("\n");
    let reusable = reusable_workflows(&own_text);
    let mut text = own_text.clone();
    text.push_str(&reusable_sources(&own_text, home));
    text.push_str(&runner_sources(tree, &own_text));
    let mut ci = Ci {
        workflows: workflows.iter().map(|w| file_name(w).to_owned()).collect(),
        reusable,
        actions_lock: tree.is_file(".github/workflows/actions.lock"),
        cache: (!workflows.is_empty()).then(|| cache_tool(&text)).flatten(),
        dependabot_strategy: dependabot_strategy(tree),
        ..own_workflow_settings(&own_text)
    };
    add_what_ci_runs(&mut ci, &text);
    actions::add_actions(&mut ci, &own_text);
    ci
}

/// Top-level `.yml`/`.yaml` files in `.github/workflows/` (GitHub ignores subdirectories).
fn workflow_files(tree: &Tree) -> Vec<String> {
    tree.files()
        .filter(|f| {
            f.starts_with(".github/workflows/")
                && f.matches('/').count() == 2
                && Path::new(f).extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("yml") || e.eq_ignore_ascii_case("yaml")
                })
        })
        .map(str::to_owned)
        .collect()
}

/// The last path segment.
pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Matches a call to another repo's reusable workflow: owner, repo, and workflow path.
static REUSABLE: LazyLock<Regex> =
    LazyLock::new(|| re(r"uses:\s*([\w.-]+)/([\w.-]+)/(\.github/workflows/[\w.-]+)@"));

/// `owner/repo/workflow.yml` for each reusable workflow called from another repo.
fn reusable_workflows(own_text: &str) -> Vec<String> {
    let mut reusable: Vec<String> = REUSABLE
        .captures_iter(own_text)
        .map(|c| format!("{}/{}/{}", &c[1], &c[2], file_name(&c[3])))
        .collect();
    reusable.sort();
    reusable.dedup();
    reusable
}

/// The text of called reusable workflows, read from a local checkout under `~/local` when one
/// exists, so jobs defined there count as this repo's CI.
fn reusable_sources(own_text: &str, home: &Path) -> String {
    let mut text = String::new();
    for c in REUSABLE.captures_iter(own_text) {
        let local = home.join("local").join(&c[2]);
        if git_dir(&local).is_some()
            && let Ok(other) = Tree::open(&local, "origin")
            && let Some(t) = other.read(&c[3])
        {
            text.push('\n');
            text.push_str(&t);
        }
    }
    text
}

/// Task-runner sources (just, mise) when CI calls them, so recipe bodies count as CI steps.
fn runner_sources(tree: &Tree, own_text: &str) -> String {
    let mut text = String::new();
    if re(r"\bjust\s+[\w-]").is_match(own_text)
        && let Some(src) = tree.first(JUSTFILES).and_then(|f| tree.read(&f))
    {
        text.push('\n');
        text.push_str(&src);
    }
    if re(r"\bmise\s+(run\s+)?[\w-]").is_match(own_text) {
        for f in tree.files().filter(|f| is_mise_task_file(f)) {
            text.push('\n');
            text.push_str(&tree.read(f).unwrap_or_default());
        }
    }
    text
}

/// Files that can define mise tasks.
fn is_mise_task_file(f: &str) -> bool {
    matches!(f, "mise.toml" | ".mise.toml" | ".config/mise.toml")
        || f.starts_with(".mise/tasks/")
        || f.starts_with("mise-tasks/")
        || f.starts_with(".config/mise/")
}

/// Settings that only make sense in the repo's own workflow files, not in called ones.
fn own_workflow_settings(own_text: &str) -> Ci {
    Ci {
        permissions: re(r"(?m)^permissions:").is_match(own_text),
        concurrency: re(r"(?m)^concurrency:").is_match(own_text),
        merge_group: own_text.contains("merge_group"),
        release_plz: own_text.contains("release-plz"),
        ..Ci::default()
    }
}

/// The first known build cache found in the CI text.
fn cache_tool(text: &str) -> Option<String> {
    [
        ("Swatinem/rust-cache", "rust-cache"),
        ("swatinem/rust-cache", "rust-cache"),
        (
            "actions-rust-lang/setup-rust-toolchain",
            "setup-rust-toolchain",
        ),
        ("sccache", "sccache"),
        ("actions/cache", "actions/cache"),
    ]
    .iter()
    .find(|(needle, _)| text.contains(needle))
    .map(|(_, name)| (*name).to_owned())
}

/// Dependabot's cargo `versioning-strategy`, if set.
pub(super) fn dependabot_strategy(tree: &Tree) -> Option<String> {
    let config = tree
        .read(".github/dependabot.yml")
        .or_else(|| tree.read(".github/dependabot.yaml"))?;
    re(r"versioning-strategy:\s*([\w-]+)")
        .captures(&config)
        .map(|c| c[1].to_owned())
}

/// What CI actually runs, judged from workflows plus the reusable and task-runner sources.
fn add_what_ci_runs(ci: &mut Ci, text: &str) {
    ci.nextest = text.contains("nextest");
    ci.doctests = runs_doctests(text);
    ci.rustdoc_deny_warnings =
        re(r"RUSTDOCFLAGS[^\n]*-D\s*warnings|cargo[- ]docs-rs").is_match(text);
    ci.feature_matrix =
        re(r"cargo[- ]hack|--each-feature|feature-powerset|--no-default-features").is_match(text);
    ci.fmt_nightly = fmt_uses_nightly(text);
    ci.jobs = JOBS
        .iter()
        .filter(|(_, pat)| re(&format!("(?im){pat}")).is_match(text))
        .map(|(name, _)| (*name).to_owned())
        .collect();
    ci.os = ["ubuntu", "macos", "windows"]
        .into_iter()
        .filter(|os| re(&format!(r"\b{os}-")).is_match(text))
        .map(str::to_owned)
        .collect();
}

/// Doctests run via `cargo test --doc`, or a plain `cargo test` not limited to non-doc targets.
fn runs_doctests(text: &str) -> bool {
    let cargo_test = re(r#"cargo\s+(["']?\+\S+\s+)?test\b"#);
    let non_doc = ["--lib", "--bins", "--tests", "--all-targets"];
    text.lines().any(|l| {
        cargo_test.is_match(l) && (l.contains("--doc") || !non_doc.iter().any(|x| l.contains(x)))
    })
}

/// Whether the job or recipe that formats also mentions nightly.
///
/// Splits workflows into jobs (2-space keys) and task runners into recipes (unindented lines),
/// so a nightly toolchain elsewhere in the file doesn't count.
fn fmt_uses_nightly(text: &str) -> bool {
    let fmt = re(r"cargo\s+(\+\S+\s+)?fmt|rustfmt");
    re(r"(?m)^(  [\w-]+:\s*$|\S)")
        .split(text)
        .any(|chunk| fmt.is_match(chunk) && chunk.contains("nightly"))
}

/// Job kinds detected by regex over workflow text (plus inlined task-runner sources).
const JOBS: &[(&str, &str)] = &[
    (
        "fmt",
        r#"cargo\s+(["']?\+\S+\s+)?fmt|rustfmt|cargo xtask (lint-)?format|fmt-check"#,
    ),
    ("clippy", r"clippy"),
    (
        "test",
        r#"cargo\s+(["']?\+\S+\s+)?(test|nextest|hack\s.*\btest|llvm-cov)\b|cargo xtask test|just test"#,
    ),
    (
        "docs",
        r#"cargo\s+(["']?\+\S+\s+)?(doc\b|docs-rs|rdoc)|RUSTDOCFLAGS|cargo-docs-rs|just docs"#,
    ),
    (
        "msrv",
        r#"msrv|rust-version|cargo-msrv|(toolchain|rust):\s*\[?\s*['"]?1\.\d+|dtolnay/rust-toolchain@1\.\d+"#,
    ),
    ("coverage", r"llvm-cov|tarpaulin|codecov|coveralls|grcov"),
    ("semver", r"semver-checks"),
    (
        "deny",
        r"cargo-deny|cargo deny|EmbarkStudios/cargo-deny-action",
    ),
    ("typos", r"crate-ci/typos|\btypos\b"),
    (
        "audit",
        r"cargo-audit|rustsec/audit-check|actions-rust-lang/audit",
    ),
    ("unused-deps", r"machete|cargo-udeps|cargo-shear"),
    ("minimal-versions", r"minimal-versions"),
    ("zizmor", r"zizmor"),
    ("rdme", r"cargo-rdme|cargo rdme"),
    ("markdown", r"markdownlint|rumdl"),
    ("taplo", r"taplo"),
];
