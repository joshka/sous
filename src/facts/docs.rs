//! README shape and crate-level rustdoc.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use super::re;
use crate::tree::Tree;

/// README and rustdoc facts.
#[derive(Debug, Default, Serialize)]
pub struct Docs {
    /// README file.
    pub readme: Option<String>,

    /// README length in lines.
    pub readme_lines: usize,

    /// Badge images in the README.
    pub badges: usize,

    /// The README's first 12 `##` headings, to compare structure across repos.
    pub headings: Vec<String>,

    /// `lib.rs` files with crate-level docs.
    pub crate_docs: usize,

    /// Total `lib.rs` files.
    pub libs: usize,

    /// A README uses cargo-rdme markers.
    pub rdme: bool,
}

/// README shape and crate-level docs.
///
/// `lib.rs` and README lookups stop a few directories deep so vendored code and examples
/// don't count as the repo's own crates.
pub(super) fn docs(tree: &Tree) -> Docs {
    let readme = tree.first(&["README.md", "README"]);
    let text = readme
        .as_deref()
        .and_then(|r| tree.read(r))
        .unwrap_or_default();
    let libs = files_near_root(tree, "src/lib.rs", 3);
    let crate_doc = re(r"(?m)^\s*//!|#!\[doc\s*=\s*include_str");
    Docs {
        readme_lines: text.lines().count(),
        badges: BADGE.find_iter(&text).count(),
        headings: re(r"(?m)^##\s+(.+)$")
            .captures_iter(&text)
            .map(|c| c[1].trim().to_owned())
            .take(12)
            .collect(),
        crate_docs: libs
            .iter()
            .filter(|l| tree.read(l).is_some_and(|t| crate_doc.is_match(&t)))
            .count(),
        libs: libs.len(),
        rdme: files_near_root(tree, "README.md", 2)
            .iter()
            .any(|r| tree.read(r).is_some_and(|t| t.contains("cargo-rdme start"))),
        readme,
    }
}

/// README badge images from the common badge services.
static BADGE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"img\.shields\.io|badge\.svg|/badge/|badgen\.net|deps\.rs/.*/status|codecov\.io/.*/graph")
});

/// `name` at the root, or at `<dirs>/name` with at most `max_slashes` slashes in the path.
fn files_near_root<'a>(tree: &'a Tree, name: &str, max_slashes: usize) -> Vec<&'a str> {
    let nested = format!("/{name}");
    tree.files()
        .filter(|f| *f == name || (f.ends_with(&nested) && f.matches('/').count() <= max_slashes))
        .collect()
}
