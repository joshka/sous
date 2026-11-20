//! Checks on README, rustdoc and doc builds.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                                    | Passes when                                                                                            |
//! |----------------------------------------------------------|--------------------------------------------------------------------------------------------------------|
//! | [`docs.doctests-run`](docs_doctests_run())               | Doctests run in CI                                                                                     |
//! | [`docs.rustdoc-warnings`](docs_rustdoc_warnings())       | The docs job denies rustdoc warnings                                                                   |
//! | [`docs.features-documented`](docs_features_documented()) | Published libraries with features document them, with `document-features` or a README Features section |
//! | [`docs.no-local-paths`](docs_no_local_paths())           | Committed Markdown has no machine-local paths such as `/Users/...` or `~/`                             |
//! | [`docs.readme`](docs_readme())                           | The repo has a README                                                                                  |
//! | [`docs.crate-docs`](docs_crate_docs())                   | Every `lib.rs` has crate-level `//!` docs                                                              |
//! | [`docs.rdme-checked`](docs_rdme_checked())               | The cargo-rdme README sync is checked in CI                                                            |

use macro_rules_attribute::apply;

use super::{Status, check, fail, has_ci, pass, skip, warn};
use crate::facts::Facts;

/// Doctests run in CI.
///
/// nextest doesn't run doctests, so a repo that tests only with nextest never checks its examples,
/// and broken examples ship to docs.rs.
///
/// Fails when CI uses nextest and nothing runs `cargo test --doc` or a plain `cargo test`; skips
/// repos without CI or a library.
#[apply(check!)]
#[id = "docs.doctests-run"]
pub(super) fn docs_doctests_run(f: &Facts) -> (Status, String) {
    if !has_ci(f) || !f.cargo.has_lib {
        skip("no CI or no library")
    } else if !f.ci.nextest || f.ci.doctests {
        pass()
    } else {
        fail("tests run with nextest only; doctests never run")
    }
}

/// The docs job denies rustdoc warnings.
///
/// Broken intra-doc links and malformed docs are only warnings, so a docs build that allows them
/// passes while the published docs are wrong.
///
/// Warns when the docs job doesn't set `RUSTDOCFLAGS=-D warnings` or use `cargo docs-rs`; skips
/// repos without a docs job.
#[apply(check!)]
#[id = "docs.rustdoc-warnings"]
pub(super) fn docs_rustdoc_warnings(f: &Facts) -> (Status, String) {
    if !f.ci.jobs.contains("docs") {
        skip("no docs job")
    } else if f.ci.rustdoc_deny_warnings {
        pass()
    } else {
        warn("docs build doesn't set RUSTDOCFLAGS=-D warnings")
    }
}

/// Published libraries with features document them, with `document-features` or a README Features
/// section.
///
/// Features are part of the API, but `Cargo.toml` is the only place their meaning would otherwise
/// be written down, and docs.rs doesn't show it.
///
/// Warns naming crates whose features are undocumented; skips repos without such a crate.
#[apply(check!)]
#[id = "docs.features-documented"]
pub(super) fn docs_features_documented(f: &Facts) -> (Status, String) {
    let with: Vec<&crate::facts::Crate> = f
        .crates
        .iter()
        .filter(|c| c.lib && c.publish && !c.features.is_empty())
        .collect();
    if with.is_empty() {
        return skip("no published lib with features");
    }
    let section = f
        .docs
        .headings
        .iter()
        .any(|h| h.to_lowercase().contains("feature"));
    let missing: Vec<&str> = with
        .iter()
        .filter(|c| !c.document_features && !section)
        .map(|c| c.name.as_str())
        .collect();
    if missing.is_empty() {
        pass()
    } else {
        warn(format!("undocumented features in {}", missing.join(", ")))
    }
}

/// Committed Markdown has no machine-local paths such as `/Users/...` or `~/`.
///
/// A path on the author's machine means nothing to anyone else and leaks a username; it usually
/// means a note meant for one person was committed.
///
/// Warns listing the files.
#[apply(check!)]
#[id = "docs.no-local-paths"]
pub(super) fn docs_no_local_paths(f: &Facts) -> (Status, String) {
    if f.code.md_local_paths.is_empty() {
        pass()
    } else {
        warn(f.code.md_local_paths.join(", "))
    }
}

/// The repo has a README.
///
/// GitHub and crates.io both show the README as the front page; without one a visitor sees only a
/// file list.
///
/// Warns when there is none.
#[apply(check!)]
#[id = "docs.readme"]
pub(super) fn docs_readme(f: &Facts) -> (Status, String) {
    if f.docs.readme.is_some() {
        pass()
    } else {
        warn("no README")
    }
}

/// Every `lib.rs` has crate-level `//!` docs.
///
/// The crate docs are the landing page on docs.rs; without them it shows only a list of items.
///
/// Warns with how many `lib.rs` files have docs; skips repos without a library.
#[apply(check!)]
#[id = "docs.crate-docs"]
pub(super) fn docs_crate_docs(f: &Facts) -> (Status, String) {
    match (f.docs.libs, f.docs.crate_docs) {
        (0, _) => skip("no library"),
        (n, d) if n == d => pass(),
        (n, d) => warn(format!("{d}/{n} lib.rs have //! docs")),
    }
}

/// The cargo-rdme README sync is checked in CI.
///
/// cargo-rdme copies crate docs into the README; unchecked, the two drift apart and crates.io shows
/// the stale copy.
///
/// Warns when a README has cargo-rdme markers but CI never runs it; skips repos without the
/// markers.
#[apply(check!)]
#[id = "docs.rdme-checked"]
pub(super) fn docs_rdme_checked(f: &Facts) -> (Status, String) {
    match (f.docs.rdme, f.ci.jobs.contains("rdme")) {
        (false, _) => skip("no cargo-rdme"),
        (true, true) => pass(),
        (true, false) => warn("cargo-rdme markers but no CI check"),
    }
}
