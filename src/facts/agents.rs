//! Agent-instruction facts: AGENTS.md shape and whether CLAUDE.md points at it.

use serde::Serialize;

use crate::tree::Tree;

/// Agent-instruction facts.
#[derive(Debug, Default, Serialize)]
pub struct Agents {
    /// AGENTS.md line count.
    pub agents_lines: usize,

    /// AGENTS.md uses the stock Codex `/init` headings.
    pub init_headings: bool,

    /// CLAUDE.md exists and imports AGENTS.md.
    pub claude_imports_agents: bool,
}

/// Agent-instruction facts.
pub fn agents(tree: &Tree) -> Agents {
    let agents = tree.read("AGENTS.md").unwrap_or_default();
    let claude = tree
        .first(&["CLAUDE.md", ".claude/CLAUDE.md"])
        .and_then(|f| tree.read(&f));
    Agents {
        agents_lines: agents.lines().count(),
        init_headings: INIT_HEADINGS.iter().filter(|h| agents.contains(*h)).count() >= 3,
        claude_imports_agents: claude
            .is_some_and(|c| c.contains("@AGENTS.md") || c.contains("AGENTS.md")),
    }
}

/// Codex `/init` default headings.
const INIT_HEADINGS: &[&str] = &[
    "Project Structure & Module Organization",
    "Build, Test, and Development Commands",
    "Coding Style & Naming Conventions",
    "Testing Guidelines",
    "Commit & Pull Request Guidelines",
];
