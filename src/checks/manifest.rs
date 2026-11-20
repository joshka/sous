//! Checks on `Cargo.toml`: edition, MSRV, metadata, features, dependencies, license.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                                        | Passes when                                                                                      |
//! |--------------------------------------------------------------|--------------------------------------------------------------------------------------------------|
//! | [`cargo.edition`](cargo_edition())                           | The crate uses edition 2024                                                                      |
//! | [`cargo.rust-version`](cargo_rust_version())                 | `rust-version` is set                                                                            |
//! | [`cargo.rust-version-format`](cargo_rust_version_format())   | `rust-version` uses the two-part form, `1.NN`                                                    |
//! | [`cargo.resolver`](cargo_resolver())                         | Workspaces use resolver 3, set explicitly or implied by edition 2024                             |
//! | [`cargo.metadata`](cargo_metadata())                         | Publishable crates set `license`, `repository` and `description`                                 |
//! | [`meta.docs-rs-config`](meta_docs_rs_config())               | Published libraries with features configure `[package.metadata.docs.rs]`                         |
//! | [`feat.names`](feat_names())                                 | Feature names are neither negative (`no-std`) nor placeholders (`use-x`, `with-x`)               |
//! | [`deps.optional-dep-syntax`](deps_optional_dep_syntax())     | Optional dependencies are enabled through `dep:name`                                             |
//! | [`meta.workspace-inheritance`](meta_workspace_inheritance()) | Members inherit `edition`, `rust-version`, `license` and `repository` from `[workspace.package]` |
//! | [`meta.workspace-deps`](meta_workspace_deps())               | Dependencies used by several members live in `[workspace.dependencies]`                          |
//! | [`deps.no-patch-pins`](deps_no_patch_pins())                 | Version requirements leave out the patch number                                                  |
//! | [`deps.publishable-sources`](deps_publishable_sources())     | Publishable crates have no git dependencies or version-less path dependencies                    |
//! | [`license.files-match`](license_files_match())               | `LICENSE` files match the `license` field                                                        |

use macro_rules_attribute::apply;

use super::{Status, check, fail, info, is_dual, pass, skip, warn};
use crate::facts::{Facts, Layout};

/// The crate uses edition 2024.
///
/// Each edition changes language defaults (`unsafe extern`, RPIT capture rules, the resolver), so a
/// repo on an older edition behaves differently from the rest and misses lints written for the new
/// one. Keeping every repo on the same edition means a fix or idiom from one applies to all.
///
/// Warns with the edition found; a manifest without `edition` counts as 2015.
#[apply(check!)]
#[id = "cargo.edition"]
pub(super) fn cargo_edition(f: &Facts) -> (Status, String) {
    match f.cargo.edition.as_str() {
        "2024" => pass(),
        e => warn(format!("edition {e}")),
    }
}

/// `rust-version` is set.
///
/// Without a declared MSRV, cargo can't pick dependency versions that still build on older
/// toolchains, and users find out the real minimum from a compile error.
///
/// Warns when no `rust-version` is set or inherited.
#[apply(check!)]
#[id = "cargo.rust-version"]
pub(super) fn cargo_rust_version(f: &Facts) -> (Status, String) {
    match &f.cargo.rust_version {
        Some(_) => pass(),
        None => warn("no rust-version"),
    }
}

/// `rust-version` uses the two-part form, `1.NN`.
///
/// MSRV is about which compiler releases work, and patch releases don't add language features, so
/// `1.85.0` claims more precision than it has and drifts from repos that write `1.85`.
///
/// Reports the value as info when it has a patch number; skips when no `rust-version` is set.
#[apply(check!)]
#[id = "cargo.rust-version-format"]
pub(super) fn cargo_rust_version_format(f: &Facts) -> (Status, String) {
    match &f.cargo.rust_version {
        Some(v) if v.matches('.').count() == 1 => pass(),
        Some(v) => info(v.clone()),
        None => skip("no rust-version"),
    }
}

/// Workspaces use resolver 3, set explicitly or implied by edition 2024.
///
/// Resolver 3 makes dependency resolution respect `rust-version`. Edition 2024 implies it only
/// through a root `[package]`; a virtual workspace has none, so without `resolver = "3"` it
/// silently falls back to resolver 1.
///
/// Warns with the resolver in effect; skips single-crate repos, where the edition decides.
#[apply(check!)]
#[id = "cargo.resolver"]
pub(super) fn cargo_resolver(f: &Facts) -> (Status, String) {
    match (f.cargo.layout, f.cargo.resolver.as_deref()) {
        (Layout::Single, _) => skip("not a workspace"),
        (_, Some("3")) => pass(),
        (_, None) if f.cargo.edition == "2024" && f.cargo.layout == Layout::WorkspaceWithRoot => {
            pass()
        }
        (_, r) => warn(format!(
            "resolver {}",
            r.unwrap_or("unset (defaults to 1 in virtual ws)")
        )),
    }
}

/// Publishable crates set `license`, `repository` and `description`.
///
/// crates.io shows these on the crate page and uses them in search; a crate without a license field
/// can't legally be reused, and one without a repository can't be traced to its source.
///
/// Warns listing the missing fields; skips crates with `publish = false`.
#[apply(check!)]
#[id = "cargo.metadata"]
pub(super) fn cargo_metadata(f: &Facts) -> (Status, String) {
    if f.cargo.publish_false {
        return skip("publish = false");
    }
    let missing: Vec<&str> = [
        ("license", f.cargo.license.is_some()),
        ("repository", f.cargo.repository),
        ("description", f.cargo.description),
    ]
    .into_iter()
    .filter_map(|(n, ok)| (!ok).then_some(n))
    .collect();
    if missing.is_empty() {
        pass()
    } else {
        warn(format!("missing {}", missing.join(", ")))
    }
}

/// Published libraries with features configure `[package.metadata.docs.rs]`.
///
/// docs.rs builds with default features unless told otherwise, so feature-gated items silently
/// vanish from the published docs.
///
/// Warns naming each crate that lacks the table; skips repos with no features.
#[apply(check!)]
#[id = "meta.docs-rs-config"]
pub(super) fn meta_docs_rs_config(f: &Facts) -> (Status, String) {
    let missing: Vec<&str> = f
        .crates
        .iter()
        .filter(|c| c.lib && c.publish && !c.features.is_empty() && !c.docs_rs)
        .map(|c| c.name.as_str())
        .collect();
    if f.crates.iter().all(|c| c.features.is_empty()) {
        skip("no features")
    } else if missing.is_empty() {
        pass()
    } else {
        warn(missing.join(", "))
    }
}

/// Feature names are neither negative (`no-std`) nor placeholders (`use-x`, `with-x`).
///
/// Cargo features are additive: enabling one must never remove behavior, which a negative name
/// promises to do. `use-`/`with-` prefixes add nothing; the feature should be named after what it
/// enables.
///
/// Warns listing the offending feature names.
#[apply(check!)]
#[id = "feat.names"]
pub(super) fn feat_names(f: &Facts) -> (Status, String) {
    let bad: Vec<String> = f
        .crates
        .iter()
        .flat_map(|c| c.features.iter())
        .filter(|n| {
            let n = n.replace('_', "-");
            ["no-", "without-", "disable-", "use-", "with-"]
                .iter()
                .any(|p| n.starts_with(p))
        })
        .cloned()
        .collect();
    if bad.is_empty() {
        pass()
    } else {
        warn(bad.join(", "))
    }
}

/// Optional dependencies are enabled through `dep:name`.
///
/// An optional dependency never mentioned as `dep:name` becomes an implicit public feature, so its
/// name turns into API that can't be renamed or removed without a breaking change.
///
/// Warns listing optional dependencies that create implicit features.
#[apply(check!)]
#[id = "deps.optional-dep-syntax"]
pub(super) fn deps_optional_dep_syntax(f: &Facts) -> (Status, String) {
    let bad: Vec<String> = f
        .crates
        .iter()
        .flat_map(|c| c.implicit_optional.iter().cloned())
        .collect();
    if bad.is_empty() {
        pass()
    } else {
        warn(bad.join(", "))
    }
}

/// Members inherit `edition`, `rust-version`, `license` and `repository` from
/// `[workspace.package]`.
///
/// Fields set once in the workspace stay consistent; a member that sets its own copy drifts the
/// next time the workspace value changes.
///
/// Warns naming each crate and the fields it sets locally.
#[apply(check!)]
#[id = "meta.workspace-inheritance"]
pub(super) fn meta_workspace_inheritance(f: &Facts) -> (Status, String) {
    let bad: Vec<String> = f
        .crates
        .iter()
        .filter(|c| !c.uninherited.is_empty())
        .map(|c| format!("{} ({})", c.name, c.uninherited.join(", ")))
        .collect();
    if bad.is_empty() {
        pass()
    } else {
        warn(bad.join("; "))
    }
}

/// Dependencies used by several members live in `[workspace.dependencies]`.
///
/// Declaring a shared dependency per crate lets versions and features drift apart, which can pull
/// in two copies of the same crate and makes updates touch every manifest.
///
/// Warns with the count and the first six shared names; skips single-crate repos.
#[apply(check!)]
#[id = "meta.workspace-deps"]
pub(super) fn meta_workspace_deps(f: &Facts) -> (Status, String) {
    if f.crates.len() < 2 {
        return skip("single crate");
    }
    let shared = crate::facts::shared_local_deps(&f.crates);
    if shared.is_empty() {
        pass()
    } else {
        warn(format!(
            "{} shared deps declared per crate: {}",
            shared.len(),
            shared
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

/// Version requirements leave out the patch number.
///
/// A requirement is a minimum. `"1.4.2"` forces every user up to that patch even when `1.4.0`
/// works, and usually records only the version that was current when the dependency was added.
/// Compatible updates belong in `Cargo.lock`.
///
/// Reports the number of patch-level requirements as info.
#[apply(check!)]
#[id = "deps.no-patch-pins"]
pub(super) fn deps_no_patch_pins(f: &Facts) -> (Status, String) {
    let n: usize = f.crates.iter().map(|c| c.patch_pins.len()).sum();
    if n == 0 {
        pass()
    } else {
        info(format!("{n} patch-level requirements"))
    }
}

/// Publishable crates have no git dependencies or version-less path dependencies.
///
/// `cargo publish` rejects both, so the problem otherwise surfaces only at release time.
///
/// Warns naming each crate and dependency, and suggests `publish = false` when the crate isn't
/// meant for crates.io.
#[apply(check!)]
#[id = "deps.publishable-sources"]
pub(super) fn deps_publishable_sources(f: &Facts) -> (Status, String) {
    let bad: Vec<String> = f
        .crates
        .iter()
        .filter(|c| c.publish && !c.unpublishable_deps.is_empty())
        .map(|c| format!("{} ({})", c.name, c.unpublishable_deps.join(", ")))
        .collect();
    if bad.is_empty() {
        pass()
    } else {
        warn(format!("{} (or set publish = false)", bad.join("; ")))
    }
}

/// `LICENSE` files match the `license` field.
///
/// The license text is what grants the rights; a field without the file, or a dual license with
/// only one text, leaves users unsure which terms apply.
///
/// Fails when a license is declared with no file, or `MIT OR Apache-2.0` lacks either text; warns
/// when files exist but no field does; skips repos with neither.
#[apply(check!)]
#[id = "license.files-match"]
pub(super) fn license_files_match(f: &Facts) -> (Status, String) {
    let files = &f.hygiene.license_files;
    match &f.cargo.license {
        None if files.is_empty() => skip("no license"),
        None => warn(format!("{} present but no license field", files.join(", "))),
        Some(_) if files.is_empty() => fail("license set but no LICENSE file"),
        Some(_) if is_dual(f) => dual_license_files(files),
        Some(_) => pass(),
    }
}

/// A dual-licensed crate must ship both license texts: the license requires the text to be
/// distributed, and one file alone suggests only one license applies.
fn dual_license_files(files: &[String]) -> (Status, String) {
    let mit = files.iter().any(|x| x.contains("MIT"));
    let apache = files.iter().any(|x| x.contains("APACHE"));
    if mit && apache {
        pass()
    } else {
        fail(format!("dual license but files: {}", files.join(", ")))
    }
}
