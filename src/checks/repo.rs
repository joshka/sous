//! Checks on repo housekeeping: dependency bots, tool configs, release setup, agent docs.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                                    | Passes when                                                                                                     |
//! |----------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------|
//! | [`deps.dependabot-strategy`](deps_dependabot_strategy()) | Dependabot doesn't raise manifest minimums: `versioning-strategy` is `increase-if-necessary` or `lockfile-only` |
//! | [`deps.bot`](deps_bot())                                 | A dependency bot covers both cargo and GitHub Actions                                                           |
//! | [`hygiene.cargo-lock`](hygiene_cargo_lock())             | `Cargo.lock` is committed                                                                                       |
//! | [`tools.config-dir`](tools_config_dir())                 | Tool configs live in `.config/`; `rustfmt.toml` and `clippy.toml` stay at the root                              |
//! | [`release.legacy-dist`](release_legacy_dist())           | No leftover setup from old cargo-dist versions                                                                  |
//! | [`agents.agents-md`](agents_agents_md())                 | The repo has an `AGENTS.md`                                                                                     |
//! | [`agents.map-style`](agents_map_style())                 | `AGENTS.md` is a short map (60 lines or fewer), not the stock Codex `/init` headings                            |
//! | [`agents.claude-md`](agents_claude_md())                 | `CLAUDE.md` imports `AGENTS.md`, so Claude Code reads the same guide                                            |

use macro_rules_attribute::apply;

use super::{Status, check, has_ci, info, pass, skip, warn};
use crate::facts::Facts;

/// Dependabot doesn't raise manifest minimums: `versioning-strategy` is `increase-if-necessary` or
/// `lockfile-only`.
///
/// The default strategy bumps the requirement in `Cargo.toml` on every update, which forces newer
/// versions on users and undoes the lowest-honest-version rule; compatible updates belong in the
/// lockfile.
///
/// Warns with the strategy in effect; skips repos without dependabot.
#[apply(check!)]
#[id = "deps.dependabot-strategy"]
pub(super) fn deps_dependabot_strategy(f: &Facts) -> (Status, String) {
    match (
        f.hygiene.deps_bot.as_deref(),
        f.ci.dependabot_strategy.as_deref(),
    ) {
        (Some(d), Some("increase-if-necessary" | "lockfile-only")) if d.contains("dependabot") => {
            pass()
        }
        (Some(d), s) if d.contains("dependabot") => warn(format!(
            "versioning-strategy {}",
            s.unwrap_or("unset (auto)")
        )),
        _ => skip("no dependabot"),
    }
}

/// A dependency bot covers both cargo and GitHub Actions.
///
/// Actions go stale and hit deprecations just as crates do, and nobody updates them by hand.
///
/// Warns when there is no dependabot or Renovate config, or dependabot skips `github-actions`;
/// skips repos without CI.
#[apply(check!)]
#[id = "deps.bot"]
pub(super) fn deps_bot(f: &Facts) -> (Status, String) {
    match (&f.hygiene.deps_bot, f.hygiene.deps_bot_actions) {
        (None, _) if !has_ci(f) => skip("no CI"),
        (None, _) => warn("no dependabot/renovate"),
        (Some(d), false) if d.contains("dependabot") => warn("dependabot without github-actions"),
        _ => pass(),
    }
}

/// `Cargo.lock` is committed.
///
/// A committed lockfile makes CI and every contributor build the same dependency versions, so a
/// failure can be reproduced; Cargo recommends it for libraries too.
///
/// Warns when it isn't committed.
#[apply(check!)]
#[id = "hygiene.cargo-lock"]
pub(super) fn hygiene_cargo_lock(f: &Facts) -> (Status, String) {
    if f.hygiene.cargo_lock {
        pass()
    } else {
        warn("Cargo.lock not committed")
    }
}

/// Tool configs live in `.config/`; `rustfmt.toml` and `clippy.toml` stay at the root.
///
/// Keeping configs in one folder keeps the root to what a reader needs first. rustfmt and clippy
/// are excepted because they only find their config at the root.
///
/// Reports the number of configs at the root as info; skips repos with none.
#[apply(check!)]
#[id = "tools.config-dir"]
pub(super) fn tools_config_dir(f: &Facts) -> (Status, String) {
    match (f.tools.at_root, f.tools.in_config_dir) {
        (0, 0) => skip("no tool configs"),
        (0, _) => pass(),
        (n, _) => info(format!("{n} tool config(s) at repo root")),
    }
}

/// No leftover setup from old cargo-dist versions.
///
/// Old cargo-dist versions configured a `[profile.dist]` and generated workflows that newer
/// versions replace, so a leftover profile is a sign the release setup is stale.
///
/// Warns when cargo-dist config exists alongside a `dist` profile.
#[apply(check!)]
#[id = "release.legacy-dist"]
pub(super) fn release_legacy_dist(f: &Facts) -> (Status, String) {
    match &f.release.cargo_dist {
        Some(_) if f.cargo.profiles.iter().any(|p| p == "dist") => {
            warn("cargo-dist config present; check version")
        }
        _ => pass(),
    }
}

/// The repo has an `AGENTS.md`.
///
/// Coding agents read it first; without it each session rediscovers how to build, test and change
/// the repo.
///
/// Reports as info when there is none.
#[apply(check!)]
#[id = "agents.agents-md"]
pub(super) fn agents_agents_md(f: &Facts) -> (Status, String) {
    if f.hygiene.agents_md.is_some() {
        pass()
    } else {
        info("no AGENTS.md")
    }
}

/// `AGENTS.md` is a short map (60 lines or fewer), not the stock Codex `/init` headings.
///
/// Agents read the whole file every session, so it should point to the docs that own each rule
/// rather than restate them; the stock `/init` headings mean it was generated and never curated.
///
/// Warns on the stock headings; reports the length as info when it is over 60 lines; skips repos
/// without one.
#[apply(check!)]
#[id = "agents.map-style"]
pub(super) fn agents_map_style(f: &Facts) -> (Status, String) {
    if f.hygiene.agents_md.is_none() {
        skip("no AGENTS.md")
    } else if f.agents.init_headings {
        warn("stock Codex /init headings")
    } else if f.agents.agents_lines > 60 {
        info(format!("{} lines", f.agents.agents_lines))
    } else {
        pass()
    }
}

/// `CLAUDE.md` imports `AGENTS.md`, so Claude Code reads the same guide.
///
/// Claude Code reads `CLAUDE.md`, not `AGENTS.md`; importing it keeps one guide instead of two that
/// drift.
///
/// Warns when no `CLAUDE.md` mentions `AGENTS.md`; skips repos without an `AGENTS.md`.
#[apply(check!)]
#[id = "agents.claude-md"]
pub(super) fn agents_claude_md(f: &Facts) -> (Status, String) {
    match (&f.hygiene.agents_md, f.agents.claude_imports_agents) {
        (None, _) => skip("no AGENTS.md"),
        (_, true) => pass(),
        (_, false) => warn("no CLAUDE.md with @AGENTS.md"),
    }
}
