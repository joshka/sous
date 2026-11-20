//! Audit checks: judgments over [`Facts`], each with a stable id.
//!
//! Opt out per repo with `.config/sous.toml` in the repo, or centrally in sous's own
//! `config/allow.toml` (keyed by `owner/name`), as `check-id = "reason"`.
//!
//! A check is a plain function from [`Facts`] to a status and a one-line detail. Checks do no
//! I/O, so they are cheap to add and every judgment is in one table. Ids are stable because opt-out
//! files refer to them; rename one only together with every `allow` entry that uses it.

mod ci;
mod docs;
mod lints;
mod manifest;
mod repo;
mod source;

use std::collections::BTreeMap;

use serde::Serialize;

use crate::facts::Facts;

/// Result severity, ordered from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, strum::Display)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Status {
    /// The check passed.
    Pass,

    /// The check does not apply to this repo.
    Skip,

    /// Allowed via an opt-out.
    ///
    /// Ranked above `Skip` and below `Info` so an opt-out only ever downgrades a finding: a
    /// passing or skipped check keeps its status even if it is listed in an `allow` table.
    Allowed,

    /// Informational finding.
    Info,

    /// Should be fixed.
    Warn,

    /// Broken or clearly wrong. Shown in capitals so it stands out in plain-text output.
    #[strum(serialize = "FAIL")]
    Fail,
}

/// One check's outcome for one repo.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    /// Check id.
    pub id: &'static str,

    /// Result.
    pub status: Status,

    /// Explanation, empty on pass.
    pub detail: String,
}

/// A registered check.
pub struct Check {
    /// Stable id, `area.name`.
    pub id: &'static str,

    /// The check function's doc comment, one line per doc line; see [`Check::summary`].
    summary: &'static str,

    /// Judges one repo's facts.
    run: fn(&Facts) -> (Status, String),
}

impl Check {
    /// What the check wants: the first paragraph of its doc comment, as one line without the
    /// trailing period. The rest of the doc explains why and when it warns.
    pub fn summary(&self) -> String {
        let paragraph = self.summary.split("\n\n").next().unwrap_or_default();
        let line = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
        line.strip_suffix('.').map(str::to_owned).unwrap_or(line)
    }

    /// The whole doc comment, one line per paragraph: what the check wants, why, and when it
    /// warns or fails.
    pub fn explanation(&self) -> String {
        let paragraphs: Vec<String> = self
            .summary
            .split("\n\n")
            .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|p| !p.is_empty())
            .collect();
        paragraphs.join("\n\n")
    }
}

/// Registers a check function: `#[apply(check!)]` plus `#[id = "area.name"]` above a documented
/// `fn(&Facts) -> (Status, String)`.
///
/// The doc comment becomes the summary, so each check is described once, beside its code. The
/// macro adds a module of the same name holding the [`Check`], which the [`CHECKS`] table lists;
/// functions and modules live in separate namespaces, so the names don't clash.
macro_rules! check {
    (
        $(#[doc = $doc:literal])+
        #[id = $id:literal]
        $vis:vis fn $name:ident($f:ident: &Facts) -> (Status, String) $body:block
    ) => {
        $(#[doc = $doc])+
        $vis fn $name($f: &Facts) -> (Status, String) $body

        #[doc = concat!("Registration of [`", stringify!($name), "()`] as `", $id, "`.")]
        #[doc(hidden)]
        $vis mod $name {
            #[doc = concat!("The `", $id, "` check.")]
            pub(in crate::checks) const CHECK: crate::checks::Check = crate::checks::Check {
                id: $id,
                summary: concat!($($doc, "\n"),+),
                run: super::$name,
            };
        }
    };
}

use check;

/// Runs every check against `facts`, applying opt-outs from the repo and from `central`.
pub fn run(facts: &Facts, central: &BTreeMap<String, String>) -> Vec<Outcome> {
    CHECKS
        .iter()
        .map(|check| {
            let (mut status, mut detail) = (check.run)(facts);
            let reason = facts.allow.get(check.id).or_else(|| central.get(check.id));
            if let Some(reason) = reason
                && status > Status::Allowed
            {
                detail = format!("{detail} (allowed: {reason})");
                status = Status::Allowed;
            }
            Outcome {
                id: check.id,
                status,
                detail,
            }
        })
        .collect()
}

/// All checks, in report order.
pub const CHECKS: &[Check] = &[
    manifest::cargo_edition::CHECK,
    manifest::cargo_rust_version::CHECK,
    manifest::cargo_rust_version_format::CHECK,
    manifest::cargo_resolver::CHECK,
    manifest::cargo_metadata::CHECK,
    lints::lints_declared::CHECK,
    lints::lints_inherited::CHECK,
    lints::lints_pedantic::CHECK,
    lints::lints_unsafe_forbid::CHECK,
    lints::unsafe_safety_comments::CHECK,
    lints::unsafe_safety_docs::CHECK,
    lints::lints_expect_not_allow::CHECK,
    lints::lints_suppression_reason::CHECK,
    lints::lints_missing_debug::CHECK,
    lints::lints_docs_sections::CHECK,
    source::layout_mod_rs::CHECK,
    source::layout_no_path_attr::CHECK,
    source::layout_inline_modules::CHECK,
    source::layout_glob_reexports::CHECK,
    docs::docs_doctests_run::CHECK,
    docs::docs_rustdoc_warnings::CHECK,
    docs::docs_features_documented::CHECK,
    manifest::meta_docs_rs_config::CHECK,
    manifest::feat_names::CHECK,
    manifest::deps_optional_dep_syntax::CHECK,
    ci::test_feature_matrix::CHECK,
    manifest::meta_workspace_inheritance::CHECK,
    manifest::meta_workspace_deps::CHECK,
    manifest::deps_no_patch_pins::CHECK,
    manifest::deps_publishable_sources::CHECK,
    repo::deps_dependabot_strategy::CHECK,
    source::log_no_print_in_lib::CHECK,
    source::log_no_global_subscriber_in_lib::CHECK,
    source::panic_unwrap_inventory::CHECK,
    ci::fmt_nightly_options::CHECK,
    docs::docs_no_local_paths::CHECK,
    lints::lints_missing_docs::CHECK,
    manifest::license_files_match::CHECK,
    ci::ci_present::CHECK,
    ci::ci_core_jobs::CHECK,
    ci::ci_msrv::CHECK,
    ci::ci_docs::CHECK,
    ci::ci_cache::CHECK,
    ci::ci_permissions::CHECK,
    ci::ci_concurrency::CHECK,
    ci::ci_zizmor::CHECK,
    ci::ci_actions_lock::CHECK,
    ci::ci_deprecated_actions::CHECK,
    ci::ci_branch_pins::CHECK,
    ci::ci_os_matrix::CHECK,
    repo::deps_bot::CHECK,
    repo::hygiene_cargo_lock::CHECK,
    repo::tools_config_dir::CHECK,
    repo::release_legacy_dist::CHECK,
    docs::docs_readme::CHECK,
    docs::docs_crate_docs::CHECK,
    docs::docs_rdme_checked::CHECK,
    repo::agents_agents_md::CHECK,
    repo::agents_map_style::CHECK,
    repo::agents_claude_md::CHECK,
];

/// A passing check. These constructors let each check read as `warn("...")`, not a tuple.
fn pass() -> (Status, String) {
    (Status::Pass, String::new())
}

/// A check that doesn't apply, with why.
fn skip(why: &str) -> (Status, String) {
    (Status::Skip, why.to_owned())
}

/// A finding that should be fixed.
fn warn(why: impl Into<String>) -> (Status, String) {
    (Status::Warn, why.into())
}

/// A finding that is broken or clearly wrong.
fn fail(why: impl Into<String>) -> (Status, String) {
    (Status::Fail, why.into())
}

/// A finding worth knowing, not necessarily a problem.
fn info(why: impl Into<String>) -> (Status, String) {
    (Status::Info, why.into())
}

/// Whether the repo has any GitHub Actions workflow; CI checks skip without one.
fn has_ci(f: &Facts) -> bool {
    !f.ci.workflows.is_empty()
}

/// The configured level of `tool:lint` (e.g. `clippy:pedantic`), if the lint is listed.
fn level<'a>(f: &'a Facts, lint: &str) -> Option<&'a str> {
    f.cargo.lint_levels.get(lint).map(String::as_str)
}

/// Whether a lint is turned on at any level that reports (warn, deny or forbid).
fn enabled(f: &Facts, lint: &str) -> bool {
    matches!(level(f, lint), Some("warn" | "deny" | "forbid"))
}

/// Whether the crate uses the Rust ecosystem's usual `MIT OR Apache-2.0` license.
fn is_dual(f: &Facts) -> bool {
    f.cargo.license.as_deref() == Some("MIT OR Apache-2.0")
}

#[cfg(test)]
mod tests {
    use super::CHECKS;

    /// Each area module's doc lists its checks in a table; this keeps the tables complete and their
    /// summaries in step with each check's doc.
    #[test]
    fn module_tables_match_check_docs() {
        let docs = [
            include_str!("checks/ci.rs"),
            include_str!("checks/docs.rs"),
            include_str!("checks/lints.rs"),
            include_str!("checks/manifest.rs"),
            include_str!("checks/repo.rs"),
            include_str!("checks/source.rs"),
        ]
        .concat();
        let rows: Vec<String> = docs
            .lines()
            .filter_map(|l| l.strip_prefix("//! | [`"))
            .map(|row| row.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let stale: Vec<&str> = CHECKS
            .iter()
            .filter(|c| !rows.contains(&expected_row(c.id, &c.summary())))
            .map(|c| c.id)
            .collect();
        assert!(
            stale.is_empty(),
            "module tables missing or stale for {stale:?}"
        );
    }

    /// A table row as the test reads it: the text after the opening link bracket, whitespace
    /// collapsed. Check functions are named after their id.
    fn expected_row(id: &str, summary: &str) -> String {
        let function = id.replace(['.', '-'], "_");
        format!("{id}`]({function}()) | {summary} |")
    }
}
