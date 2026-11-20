//! Repo housekeeping files: licenses, `.gitignore`, dependency bots, contributor docs.

use serde::Serialize;

use super::re;
use crate::tree::Tree;

/// Repo hygiene files.
#[derive(Debug, Default, Serialize)]
pub struct Hygiene {
    /// License texts at the root (`LICENSE*`, `COPYING*`).
    pub license_files: Vec<String>,

    /// `ok`, or `ignores Cargo.lock` when the lockfile is ignored.
    pub gitignore: Option<String>,

    /// `Cargo.lock` is committed.
    pub cargo_lock: bool,

    /// Dependabot or Renovate config.
    pub deps_bot: Option<String>,

    /// Dependabot also updates GitHub Actions.
    pub deps_bot_actions: bool,

    /// `CONTRIBUTING.md`.
    pub contributing: Option<String>,

    /// Has `.github/ISSUE_TEMPLATE/`.
    pub issue_templates: bool,

    /// Pull request template.
    pub pr_template: Option<String>,

    /// `SECURITY.md`.
    pub security: Option<String>,

    /// `AGENTS.md`.
    pub agents_md: Option<String>,

    /// `CLAUDE.md`.
    pub claude_md: Option<String>,
}

/// Repo housekeeping files: licenses, dependency bot, contributor and agent docs.
pub(super) fn hygiene(tree: &Tree) -> Hygiene {
    let dependabot = tree.first(&[".github/dependabot.yml", ".github/dependabot.yaml"]);
    Hygiene {
        license_files: tree
            .files()
            .filter(|f| !f.contains('/') && (f.starts_with("LICENSE") || f.starts_with("COPYING")))
            .map(str::to_owned)
            .collect(),
        gitignore: tree
            .read(".gitignore")
            .map(|g| gitignore_status(&g).to_owned()),
        cargo_lock: tree.is_file("Cargo.lock"),
        deps_bot_actions: dependabot
            .as_deref()
            .and_then(|d| tree.read(d))
            .is_some_and(|t| t.contains("github-actions")),
        deps_bot: dependabot.or_else(|| tree.first(RENOVATE_CONFIGS)),
        contributing: tree.first(&["CONTRIBUTING.md", ".github/CONTRIBUTING.md"]),
        issue_templates: tree.is_dir(".github/ISSUE_TEMPLATE"),
        pr_template: tree.first(PR_TEMPLATES),
        security: tree.first(&["SECURITY.md", ".github/SECURITY.md"]),
        agents_md: tree.first(&["AGENTS.md"]),
        claude_md: tree.first(&["CLAUDE.md", ".claude/CLAUDE.md"]),
    }
}

/// Whether `.gitignore` ignores `Cargo.lock`, which should be committed.
fn gitignore_status(gitignore: &str) -> &'static str {
    if re(r"(?m)^/?Cargo\.lock").is_match(gitignore) {
        "ignores Cargo.lock"
    } else {
        "ok"
    }
}

/// Where Renovate looks for its config.
const RENOVATE_CONFIGS: &[&str] = &[
    "renovate.json",
    ".github/renovate.json",
    "renovate.json5",
    ".renovaterc.json",
];

/// Where GitHub looks for a pull request template.
const PR_TEMPLATES: &[&str] = &[
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
];
