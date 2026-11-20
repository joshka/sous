//! Release tooling: release-plz, cargo-dist, changelogs, trusted publishing.

use serde::Serialize;

use super::ci::Ci;
use super::{config_path, re};
use crate::tree::Tree;

/// Release tooling.
#[derive(Debug, Default, Serialize)]
pub struct Release {
    /// release-plz config, or `workflow` when only CI calls it.
    pub release_plz: Option<String>,

    /// cargo-dist config, or where its setup was found.
    pub cargo_dist: Option<String>,

    /// Changelog file.
    pub changelog: Option<String>,

    /// git-cliff config.
    pub git_cliff: Option<String>,

    /// Uses crates.io trusted publishing.
    pub trusted_publishing: bool,
}

/// How the repo releases: release-plz, cargo-dist, changelog tooling, trusted publishing.
///
/// Each tool is detected by its config file first and by its workflow as a fallback, since
/// some are set up only in CI.
pub(super) fn release(tree: &Tree, ci: &Ci) -> Release {
    let manifest = tree.read("Cargo.toml").unwrap_or_default();
    let workflow_text: String = tree
        .files()
        .filter(|f| f.starts_with(".github/workflows/"))
        .filter_map(|f| tree.read(f))
        .collect();
    Release {
        release_plz: config_path(tree, &["release-plz.toml", ".release-plz.toml"])
            .or_else(|| ci.release_plz.then(|| "workflow".to_owned())),
        cargo_dist: tree
            .first(&["dist-workspace.toml", "dist.toml"])
            .or_else(|| {
                manifest
                    .contains("metadata.dist")
                    .then(|| "Cargo.toml".to_owned())
            })
            .or_else(|| {
                re(r"axodotdev|cargo[- ]dist\b|dist-manifest")
                    .is_match(&workflow_text)
                    .then(|| "workflow".to_owned())
            }),
        changelog: tree.first(&["CHANGELOG.md", "CHANGES.md"]),
        git_cliff: config_path(tree, &["cliff.toml", ".cliff.toml"]),
        trusted_publishing: workflow_text.contains("crates-io-auth-action"),
    }
}
