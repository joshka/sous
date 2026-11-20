//! Checks on GitHub Actions workflows: which jobs run, and how actions are pinned.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                              | Passes when                                                                 |
//! |----------------------------------------------------|-----------------------------------------------------------------------------|
//! | [`test.feature-matrix`](test_feature_matrix())     | Crates with features test feature combinations, for example with cargo-hack |
//! | [`fmt.nightly-options`](fmt_nightly_options())     | Nightly-only rustfmt options are enforced with nightly rustfmt in CI        |
//! | [`ci.present`](ci_present())                       | The repo has GitHub Actions workflows                                       |
//! | [`ci.core-jobs`](ci_core_jobs())                   | CI runs fmt, clippy and tests                                               |
//! | [`ci.msrv`](ci_msrv())                             | CI builds or tests with the declared `rust-version`                         |
//! | [`ci.docs`](ci_docs())                             | CI builds the docs                                                          |
//! | [`ci.cache`](ci_cache())                           | CI caches cargo builds                                                      |
//! | [`ci.permissions`](ci_permissions())               | Workflows set top-level `permissions:`                                      |
//! | [`ci.concurrency`](ci_concurrency())               | Workflows cancel superseded runs with a `concurrency:` group                |
//! | [`ci.zizmor`](ci_zizmor())                         | Workflows are audited with zizmor                                           |
//! | [`ci.actions-lock`](ci_actions_lock())             | Actions are locked with `.github/workflows/actions.lock`                    |
//! | [`ci.deprecated-actions`](ci_deprecated_actions()) | No deprecated or superseded actions                                         |
//! | [`ci.branch-pins`](ci_branch_pins())               | No actions pinned to a branch                                               |
//! | [`ci.os-matrix`](ci_os_matrix())                   | CI tests on Linux, macOS and Windows                                        |

use macro_rules_attribute::apply;

use super::{Status, check, fail, has_ci, info, pass, skip, warn};
use crate::facts::{Facts, PinKind};

/// Crates with features test feature combinations, for example with cargo-hack.
///
/// Testing only default or all features misses code that fails to compile with a feature off, which
/// users hit as soon as they turn off default features.
///
/// Warns when CI never varies features; skips repos without CI or features.
#[apply(check!)]
#[id = "test.feature-matrix"]
pub(super) fn test_feature_matrix(f: &Facts) -> (Status, String) {
    if !has_ci(f) || f.crates.iter().all(|c| c.features.is_empty()) {
        skip("no CI or no features")
    } else if f.ci.feature_matrix {
        pass()
    } else {
        warn("features never tested in isolation")
    }
}

/// Nightly-only rustfmt options are enforced with nightly rustfmt in CI.
///
/// Stable rustfmt ignores unstable options with only a warning, so a stable `fmt --check` passes on
/// code that nightly would reformat, and the config isn't actually enforced.
///
/// Fails naming the ignored options; skips repos without nightly options or a fmt job.
#[apply(check!)]
#[id = "fmt.nightly-options"]
pub(super) fn fmt_nightly_options(f: &Facts) -> (Status, String) {
    if f.tools.rustfmt_unstable.is_empty() {
        skip("no nightly options")
    } else if !f.ci.jobs.contains("fmt") {
        skip("no fmt job")
    } else if f.ci.fmt_nightly {
        pass()
    } else {
        fail(format!(
            "stable fmt ignores {}",
            f.tools.rustfmt_unstable.join(", ")
        ))
    }
}

/// The repo has GitHub Actions workflows.
///
/// Without CI, nothing checks a change before it merges, and the other CI checks have nothing to
/// judge.
///
/// Warns when there are no workflows.
#[apply(check!)]
#[id = "ci.present"]
pub(super) fn ci_present(f: &Facts) -> (Status, String) {
    if has_ci(f) {
        pass()
    } else {
        warn("no workflows")
    }
}

/// CI runs fmt, clippy and tests.
///
/// These three are the minimum that keeps a change from breaking the build, the lint baseline or
/// formatting for everyone after it.
///
/// Fails listing the missing jobs; skips repos without CI.
#[apply(check!)]
#[id = "ci.core-jobs"]
pub(super) fn ci_core_jobs(f: &Facts) -> (Status, String) {
    if !has_ci(f) {
        return skip("no CI");
    }
    let missing: Vec<&str> = ["fmt", "clippy", "test"]
        .into_iter()
        .filter(|j| !f.ci.jobs.contains(*j))
        .collect();
    if missing.is_empty() {
        pass()
    } else {
        fail(format!("missing {}", missing.join(", ")))
    }
}

/// CI builds or tests with the declared `rust-version`.
///
/// An untested MSRV is a guess; it breaks unnoticed when code or a dependency starts using newer
/// features.
///
/// Warns with the untested version; skips repos without CI or `rust-version`.
#[apply(check!)]
#[id = "ci.msrv"]
pub(super) fn ci_msrv(f: &Facts) -> (Status, String) {
    match (&f.cargo.rust_version, has_ci(f)) {
        (_, false) => skip("no CI"),
        (None, _) => skip("no rust-version"),
        (Some(_), _) if f.ci.jobs.contains("msrv") => pass(),
        (Some(v), _) => warn(format!("rust-version {v} is never tested")),
    }
}

/// CI builds the docs.
///
/// A docs build catches broken intra-doc links and doc examples that don't compile before docs.rs
/// does.
///
/// Warns when no job builds docs; skips repos without CI or a library.
#[apply(check!)]
#[id = "ci.docs"]
pub(super) fn ci_docs(f: &Facts) -> (Status, String) {
    match (has_ci(f), f.cargo.has_lib) {
        (false, _) => skip("no CI"),
        (_, false) => skip("no library"),
        _ if f.ci.jobs.contains("docs") => pass(),
        _ => warn("no docs job"),
    }
}

/// CI caches cargo builds.
///
/// Rust builds are slow from scratch; caching cuts minutes from every run and the wait on each PR.
///
/// Warns when no known cache action or tool appears; skips repos without CI.
#[apply(check!)]
#[id = "ci.cache"]
pub(super) fn ci_cache(f: &Facts) -> (Status, String) {
    match (&f.ci.cache, has_ci(f)) {
        (_, false) => skip("no CI"),
        (Some(_), _) => pass(),
        (None, _) => warn("no cache"),
    }
}

/// Workflows set top-level `permissions:`.
///
/// The default token can be read-write; declaring permissions limits what a compromised step or
/// action could do with it.
///
/// Warns when no workflow has a top-level block; skips repos without CI.
#[apply(check!)]
#[id = "ci.permissions"]
pub(super) fn ci_permissions(f: &Facts) -> (Status, String) {
    match (f.ci.permissions, has_ci(f)) {
        (_, false) => skip("no CI"),
        (true, _) => pass(),
        (false, _) => warn("no top-level permissions:"),
    }
}

/// Workflows cancel superseded runs with a `concurrency:` group.
///
/// Without it, every push to a PR keeps the earlier runs going, wasting runner time and delaying
/// the result that matters.
///
/// Reports as info when no group is set; skips repos without CI.
#[apply(check!)]
#[id = "ci.concurrency"]
pub(super) fn ci_concurrency(f: &Facts) -> (Status, String) {
    match (f.ci.concurrency, has_ci(f)) {
        (_, false) => skip("no CI"),
        (true, _) => pass(),
        (false, _) => info("no concurrency group"),
    }
}

/// Workflows are audited with zizmor.
///
/// zizmor finds workflow security problems, such as template injection and over-broad tokens, that
/// review easily misses.
///
/// Reports as info when no zizmor job exists; skips repos without CI.
#[apply(check!)]
#[id = "ci.zizmor"]
pub(super) fn ci_zizmor(f: &Facts) -> (Status, String) {
    match (f.ci.jobs.contains("zizmor"), has_ci(f)) {
        (_, false) => skip("no CI"),
        (true, _) => pass(),
        (false, _) => info("no zizmor"),
    }
}

/// Actions are locked with `.github/workflows/actions.lock`.
///
/// A tag can be moved to different code after the fact; locking pins each action to a reviewed
/// commit while keeping readable tags in the workflow.
///
/// Warns with the pin kinds in use; reports as info when every action is already pinned by SHA;
/// skips repos without CI.
#[apply(check!)]
#[id = "ci.actions-lock"]
pub(super) fn ci_actions_lock(f: &Facts) -> (Status, String) {
    if !has_ci(f) {
        skip("no CI")
    } else if f.ci.actions_lock {
        pass()
    } else if f.ci.pins.keys().all(|k| *k == PinKind::Sha) {
        info("SHA-pinned without actions.lock")
    } else {
        let pins: Vec<String> = f.ci.pins.iter().map(|(k, n)| format!("{k}: {n}")).collect();
        warn(format!("pins: {}", pins.join(", ")))
    }
}

/// No deprecated or superseded actions.
///
/// Deprecated actions stop getting fixes and eventually stop running when GitHub retires the
/// runtime they use, failing CI without any change in the repo.
///
/// Fails listing each deprecated action and its replacement.
#[apply(check!)]
#[id = "ci.deprecated-actions"]
pub(super) fn ci_deprecated_actions(f: &Facts) -> (Status, String) {
    if f.ci.deprecated.is_empty() {
        pass()
    } else {
        fail(
            f.ci.deprecated
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

/// No actions pinned to a branch.
///
/// A branch moves with every push, so the workflow runs whatever code the action's owner pushed
/// last. Actions designed to be used from a branch are exempt.
///
/// Warns listing the branch-pinned actions.
#[apply(check!)]
#[id = "ci.branch-pins"]
pub(super) fn ci_branch_pins(f: &Facts) -> (Status, String) {
    if f.ci.branch_pinned.is_empty() {
        pass()
    } else {
        warn(
            f.ci.branch_pinned
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        )
    }
}

/// CI tests on Linux, macOS and Windows.
///
/// Paths, line endings and terminal behavior differ by OS, and users find those bugs first when CI
/// runs on one platform only.
///
/// Reports the OSes found as info when one is missing; skips repos without CI.
#[apply(check!)]
#[id = "ci.os-matrix"]
pub(super) fn ci_os_matrix(f: &Facts) -> (Status, String) {
    if !has_ci(f) {
        skip("no CI")
    } else if f.ci.os.len() == 3 {
        pass()
    } else {
        info(format!(
            "os: {}",
            f.ci.os.iter().cloned().collect::<Vec<_>>().join(",")
        ))
    }
}
