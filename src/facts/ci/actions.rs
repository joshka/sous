//! The actions a repo's workflows use: how each is pinned, and which are deprecated.

use regex::Regex;
use serde::Serialize;

use super::Ci;
use crate::facts::re;

/// Pinning, deprecation and inventory facts for each `uses: action@ref` in the repo's own
/// workflows. Local actions (`./...`) are skipped: they have no ref to pin.
pub(super) fn add_actions(ci: &mut Ci, own_text: &str) {
    let deprecated: Vec<(Regex, &str)> = DEPRECATED.iter().map(|(p, m)| (re(p), *m)).collect();
    for c in re(r#"uses:\s*['"]?([\w.\-/]+)@([\w.\-]+)"#).captures_iter(own_text) {
        let (action, r) = (&c[1], &c[2]);
        if action.starts_with("./") {
            continue;
        }
        let kind = pin_kind(r);
        *ci.pins.entry(kind).or_default() += 1;
        let full = format!("{action}@{r}");
        ci.deprecated.extend(
            deprecated
                .iter()
                .filter(|(pat, _)| pat.is_match(&full))
                .map(|(_, msg)| (*msg).to_owned()),
        );
        if kind == PinKind::Branch && !BRANCH_OK.iter().any(|ok| action.starts_with(ok)) {
            ci.branch_pinned.insert(full.clone());
        }
        ci.actions.insert(if kind == PinKind::Sha {
            format!("{action}@sha")
        } else {
            full
        });
    }
}

/// How tightly a `uses: action@ref` is pinned, from most to least reproducible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, strum::Display)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum PinKind {
    /// A full 40-character commit SHA.
    Sha,

    /// An exact version tag such as `v1.2.3`.
    Exact,

    /// A major-version tag such as `v4`, which moves with each release.
    Major,

    /// Anything else, usually a branch, which can change at any time.
    Branch,
}

/// How tightly a `uses: action@ref` is pinned: full SHA, major tag, exact version, or branch.
fn pin_kind(r: &str) -> PinKind {
    if r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit()) {
        PinKind::Sha
    } else if re(r"^v?\d+$").is_match(r) {
        PinKind::Major
    } else if re(r"^v?\d+\.\d+(\.\d+)?$").is_match(r) {
        PinKind::Exact
    } else {
        PinKind::Branch
    }
}

/// Deprecated or superseded actions: (regex over `action@ref`, message).
const DEPRECATED: &[(&str, &str)] = &[
    (r"^actions-rs/", "actions-rs/* (unmaintained)"),
    (r"^actions/checkout@v[1-3]\b", "actions/checkout < v4"),
    (r"^actions/cache@v[1-3]\b", "actions/cache < v4 (retired)"),
    (
        r"^actions/(upload|download)-artifact@v[1-3]\b",
        "artifact actions < v4 (retired)",
    ),
    (r"^actions/setup-node@v[1-3]\b", "actions/setup-node < v4"),
    (r"^codecov/codecov-action@v[1-4]\b", "codecov-action < v5"),
    (
        r"^actions/create-release@",
        "actions/create-release (archived)",
    ),
    (
        r"^actions/upload-release-asset@",
        "actions/upload-release-asset (archived)",
    ),
    (r"^Swatinem/rust-cache@v1\b", "rust-cache v1"),
    (
        r"^MarcoIeni/release-plz-action@",
        "MarcoIeni/release-plz-action (renamed release-plz/action)",
    ),
    (
        r"^clechasseur/rs-clippy-check@",
        "rs-clippy-check (unneeded wrapper)",
    ),
];

/// Actions where a branch ref is the documented usage.
const BRANCH_OK: &[&str] = &["dtolnay/rust-toolchain", "dtolnay/install"];
