//! Checks on lint configuration, including how `unsafe` and suppressions are policed.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                                    | Passes when                                                                                       |
//! |----------------------------------------------------------|---------------------------------------------------------------------------------------------------|
//! | [`lints.declared`](lints_declared())                     | A `[lints]` or `[workspace.lints]` table exists                                                   |
//! | [`lints.inherited`](lints_inherited())                   | Every workspace member sets `lints.workspace = true`                                              |
//! | [`lints.pedantic`](lints_pedantic())                     | `clippy::pedantic` is enabled                                                                     |
//! | [`lints.unsafe-forbid`](lints_unsafe_forbid())           | Crates without `unsafe` code forbid it with `unsafe_code`                                         |
//! | [`unsafe.safety-comments`](unsafe_safety_comments())     | Every `unsafe` block has a `// SAFETY:` comment, enforced by `clippy::undocumented_unsafe_blocks` |
//! | [`unsafe.safety-docs`](unsafe_safety_docs())             | `clippy::missing_safety_doc` is not turned off                                                    |
//! | [`lints.expect-not-allow`](lints_expect_not_allow())     | Suppressions use `#[expect]`, enforced by `clippy::allow_attributes`                              |
//! | [`lints.suppression-reason`](lints_suppression_reason()) | Suppressions carry `reason = "..."`, enforced by `clippy::allow_attributes_without_reason`        |
//! | [`lints.missing-debug`](lints_missing_debug())           | Libraries enable `missing_debug_implementations`                                                  |
//! | [`lints.docs-sections`](lints_docs_sections())           | Pedantic's `missing_errors_doc` and `missing_panics_doc` aren't turned off                        |
//! | [`lints.missing-docs`](lints_missing_docs())             | Libraries warn on `missing_docs`                                                                  |

use macro_rules_attribute::apply;

use super::{Status, check, enabled, fail, info, level, pass, skip, warn};
use crate::facts::{Facts, LintsScope};

/// A `[lints]` or `[workspace.lints]` table exists.
///
/// Lints in the manifest apply to every build, editor and CI run alike, unlike flags passed on one
/// command line, and they are where the other lint checks look.
///
/// Warns when neither table exists.
#[apply(check!)]
#[id = "lints.declared"]
pub(super) fn lints_declared(f: &Facts) -> (Status, String) {
    match &f.cargo.lints {
        Some(_) => pass(),
        None => warn("no [lints]"),
    }
}

/// Every workspace member sets `lints.workspace = true`.
///
/// Workspace lints don't apply to a member that doesn't opt in, so a missing line quietly turns all
/// of them off for that crate. Lints on the root `[package]` reach no member at all.
///
/// Fails with the number of members that miss out; skips repos without members or without lints.
#[apply(check!)]
#[id = "lints.inherited"]
pub(super) fn lints_inherited(f: &Facts) -> (Status, String) {
    if f.cargo.members == 0 {
        return skip("no members");
    }
    if f.cargo.lints.is_none() {
        return skip("no lints declared");
    }
    let n = f.cargo.members_inheriting_lints + f.cargo.members_with_lints;
    if f.cargo.lints == Some(LintsScope::Package) {
        return fail(format!(
            "lints on root package only; {}/{} members inherit nothing",
            f.cargo.members - n,
            f.cargo.members
        ));
    }
    if f.cargo.members_inheriting_lints == f.cargo.members {
        pass()
    } else {
        fail(format!(
            "{}/{} members inherit workspace lints",
            f.cargo.members_inheriting_lints, f.cargo.members
        ))
    }
}

/// `clippy::pedantic` is enabled.
///
/// Pedantic catches API and documentation problems (missing `# Errors` sections, needless pass by
/// value) that the default set leaves alone; enabling the group and opting out of specific lints
/// keeps the decisions visible.
///
/// Reports as info when lints exist without pedantic; skips repos without lints.
#[apply(check!)]
#[id = "lints.pedantic"]
pub(super) fn lints_pedantic(f: &Facts) -> (Status, String) {
    if f.cargo.lint_names.iter().any(|l| l == "clippy:pedantic") {
        pass()
    } else if f.cargo.lints.is_none() {
        skip("no lints declared")
    } else {
        info("clippy::pedantic not enabled")
    }
}

/// Crates without `unsafe` code forbid it with `unsafe_code`.
///
/// Forbidding it makes the absence of `unsafe` a checked fact rather than an observation, so new
/// `unsafe` needs a deliberate manifest change that a reviewer will see.
///
/// Warns when there is no `unsafe` code but the lint isn't set; reports the count as info when the
/// code uses `unsafe` and the lint is unrestricted.
#[apply(check!)]
#[id = "lints.unsafe-forbid"]
pub(super) fn lints_unsafe_forbid(f: &Facts) -> (Status, String) {
    match (f.code.unsafe_count, level(f, "rust:unsafe_code")) {
        (_, Some("forbid" | "deny")) => pass(),
        (0, _) => warn("no unsafe code, but unsafe_code isn't forbidden"),
        (n, _) => info(format!("{n} unsafe sites; unsafe_code not restricted")),
    }
}

/// Every `unsafe` block has a `// SAFETY:` comment, enforced by
/// `clippy::undocumented_unsafe_blocks`.
///
/// The comment records why the block upholds the invariants the compiler can't check, which is what
/// a reviewer or later editor needs to keep it sound.
///
/// Fails when there are fewer `SAFETY` comments than blocks; reports as info when the comments
/// exist but the lint doesn't keep them; skips code without `unsafe` blocks.
#[apply(check!)]
#[id = "unsafe.safety-comments"]
pub(super) fn unsafe_safety_comments(f: &Facts) -> (Status, String) {
    let n = f.code.unsafe_blocks;
    if n == 0 {
        skip("no unsafe blocks")
    } else if enabled(f, "clippy:undocumented_unsafe_blocks") {
        pass()
    } else if f.code.safety_comments >= n {
        info("SAFETY comments present; enable clippy::undocumented_unsafe_blocks to keep it so")
    } else {
        fail(format!(
            "{} SAFETY comments for {n} unsafe blocks",
            f.code.safety_comments
        ))
    }
}

/// `clippy::missing_safety_doc` is not turned off.
///
/// A public `unsafe fn` without a `# Safety` section leaves callers to guess the contract they must
/// uphold.
///
/// Fails when the lint is set to `allow`; skips code without `unsafe`.
#[apply(check!)]
#[id = "unsafe.safety-docs"]
pub(super) fn unsafe_safety_docs(f: &Facts) -> (Status, String) {
    match (f.code.unsafe_count, level(f, "clippy:missing_safety_doc")) {
        (0, _) => skip("no unsafe"),
        (_, Some("allow")) => fail("missing_safety_doc allowed"),
        _ => pass(),
    }
}

/// Suppressions use `#[expect]`, enforced by `clippy::allow_attributes`.
///
/// `#[expect]` warns once the suppressed lint no longer fires, so stale suppressions get removed
/// instead of piling up.
///
/// Warns with the number of `#[allow]` attributes; reports as info when there are none but the lint
/// isn't on to keep it that way.
#[apply(check!)]
#[id = "lints.expect-not-allow"]
pub(super) fn lints_expect_not_allow(f: &Facts) -> (Status, String) {
    match (f.code.allow_attrs, enabled(f, "clippy:allow_attributes")) {
        (_, true) => pass(),
        (0, false) => info("no #[allow] today; enable clippy::allow_attributes to keep it so"),
        (n, false) => warn(format!("{n} #[allow] attributes")),
    }
}

/// Suppressions carry `reason = "..."`, enforced by `clippy::allow_attributes_without_reason`.
///
/// The reason is the only record of why the lint was wrong for that item, and it shows up in
/// compiler output.
///
/// Reports the number of suppressions without a reason as info. The count is a single-line
/// heuristic.
#[apply(check!)]
#[id = "lints.suppression-reason"]
pub(super) fn lints_suppression_reason(f: &Facts) -> (Status, String) {
    match (
        f.code.suppressions_without_reason,
        enabled(f, "clippy:allow_attributes_without_reason"),
    ) {
        (_, true) | (0, false) => pass(),
        (n, false) => info(format!("{n} allow/expect without a reason")),
    }
}

/// Libraries enable `missing_debug_implementations`.
///
/// Users can't `{:?}` or `dbg!` a type, or derive `Debug` on their own types that contain it,
/// unless the library implements `Debug`.
///
/// Reports as info when the lint is off; skips repos without a library.
#[apply(check!)]
#[id = "lints.missing-debug"]
pub(super) fn lints_missing_debug(f: &Facts) -> (Status, String) {
    if !f.cargo.has_lib {
        skip("no library")
    } else if enabled(f, "rust:missing_debug_implementations") {
        pass()
    } else {
        info("missing_debug_implementations not enabled")
    }
}

/// Pedantic's `missing_errors_doc` and `missing_panics_doc` aren't turned off.
///
/// These two lints are most of what pedantic adds for API docs: they make each fallible or
/// panicking public function say when it fails.
///
/// Reports the disabled lints as info; skips repos without pedantic.
#[apply(check!)]
#[id = "lints.docs-sections"]
pub(super) fn lints_docs_sections(f: &Facts) -> (Status, String) {
    if !f.cargo.lint_names.iter().any(|l| l == "clippy:pedantic") {
        return skip("pedantic not enabled");
    }
    let off: Vec<&str> = ["clippy:missing_errors_doc", "clippy:missing_panics_doc"]
        .into_iter()
        .filter(|l| level(f, l) == Some("allow"))
        .collect();
    if off.is_empty() {
        pass()
    } else {
        info(format!("allowed: {}", off.join(", ")))
    }
}

/// Libraries warn on `missing_docs`.
///
/// Every public item is API someone will read on docs.rs; the lint keeps new items from shipping
/// undocumented.
///
/// Warns when the lint isn't configured; skips repos without a library.
#[apply(check!)]
#[id = "lints.missing-docs"]
pub(super) fn lints_missing_docs(f: &Facts) -> (Status, String) {
    if !f.cargo.has_lib {
        skip("no library")
    } else if f.cargo.lint_names.iter().any(|l| l == "rust:missing_docs") {
        pass()
    } else {
        warn("missing_docs not configured")
    }
}
