//! Asking jj which commit to read, for repos that jj manages.
//!
//! jj already knows a repo's default branch (`trunk()`, which honors a user's own alias), and in jj
//! the working copy is a commit (`@`), so uncommitted work can be read like any other revision.
//! The objects live in the backing git store either way, so [`super::Tree`] still reads them with
//! git; jj only picks the commit.

use std::path::Path;

use crate::tree::sh;

/// A commit chosen by jj, with a name for reports.
pub(super) struct Resolved {
    /// The full commit id.
    pub(super) commit: String,

    /// How reports show it, e.g. `origin/main` (git spelling, so jj and git repos read the same).
    pub(super) name: String,
}

/// Whether jj manages the checkout at `path`.
pub(super) fn is_jj(path: &Path) -> bool {
    path.join(".jj").is_dir()
}

/// `trunk()`, when it is a bookmark on `remote`.
///
/// Returns `None` when trunk is the root commit (no remote default branch) or lives on another
/// remote, so the caller falls back to the plain git refs for `remote`.
pub(super) fn trunk(path: &Path, remote: &str) -> Option<Resolved> {
    let template =
        r#"commit_id ++ "\t" ++ remote_bookmarks.map(|b| b.remote() ++ "/" ++ b.name()).join(" ")"#;
    let out = jj(
        path,
        &[
            "--ignore-working-copy",
            "log",
            "-r",
            "trunk()",
            "-T",
            template,
        ],
    )?;
    let (commit, names) = out.split_once('\t')?;
    if commit.bytes().all(|b| b == b'0') {
        return None;
    }

    let prefix = format!("{remote}/");
    let name = names.split(' ').find(|n| n.starts_with(&prefix))?;
    Some(Resolved {
        commit: commit.to_owned(),
        name: name.to_owned(),
    })
}

/// The commit id of any revision, such as `@` or `main`.
///
/// This lets jj snapshot the working copy first, so `@` includes uncommitted edits. Only run it on
/// a checkout the user pointed at; snapshotting another agent's workspace would record its
/// half-finished work.
pub(super) fn revision(path: &Path, rev: &str) -> Option<String> {
    jj(path, &["log", "-r", rev, "-T", "commit_id"])
}

/// Runs jj against the repo at `path`, without a pager or graph.
fn jj(path: &Path, args: &[&str]) -> Option<String> {
    let repo = path.to_str()?;
    let mut all = vec!["-R", repo, "--no-pager", "--color=never"];
    all.extend_from_slice(args);
    all.push("--no-graph");
    sh("jj", &all).filter(|out| !out.is_empty())
}
