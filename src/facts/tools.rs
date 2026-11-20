//! Dev-tool configs (rustfmt, clippy, deny, typos, ...) and where they live.

use serde::Serialize;

use super::{JUSTFILES, config_path, re};
use crate::tree::Tree;

/// Tool config files present (path of the file found).
#[derive(Debug, Default, Serialize)]
pub struct Tools {
    /// `rustfmt.toml`.
    pub rustfmt: Option<String>,

    /// `clippy.toml`.
    pub clippy: Option<String>,

    /// cargo-deny config.
    pub deny: Option<String>,

    /// typos spell-checker config.
    pub typos: Option<String>,

    /// taplo TOML formatter config.
    pub taplo: Option<String>,

    /// bacon background checker config.
    pub bacon: Option<String>,

    /// markdownlint or rumdl config.
    pub markdown_lint: Option<String>,

    /// Pinned toolchain channel from `rust-toolchain(.toml)`.
    pub toolchain: Option<String>,

    /// `.editorconfig`.
    pub editorconfig: Option<String>,

    /// `.cargo/config.toml`.
    pub cargo_config: Option<String>,

    /// justfile.
    pub justfile: Option<String>,

    /// mise tool config.
    pub mise: Option<String>,

    /// Has an `xtask/` crate.
    pub xtask: bool,

    /// rustfmt options that need nightly.
    pub rustfmt_unstable: Vec<String>,

    /// Number of tool configs kept under `.config/`.
    pub in_config_dir: usize,

    /// Number of tool configs at the repo root.
    pub at_root: usize,
}

/// Which dev-tool configs exist, and whether they live at the root or under `.config/`.
pub(super) fn tools(tree: &Tree) -> Tools {
    let mut t = Tools {
        rustfmt: config_path(tree, &["rustfmt.toml", ".rustfmt.toml"]),
        clippy: config_path(tree, &["clippy.toml", ".clippy.toml"]),
        deny: config_path(tree, &["deny.toml"]).or_else(|| tree.first(&[".cargo/deny.toml"])),
        typos: config_path(tree, &["typos.toml", "_typos.toml", ".typos.toml"]),
        taplo: config_path(tree, &["taplo.toml", ".taplo.toml"]),
        bacon: config_path(tree, &["bacon.toml"]),
        markdown_lint: config_path(tree, MARKDOWN_LINT_CONFIGS),
        toolchain: toolchain(tree),
        editorconfig: tree.first(&[".editorconfig"]),
        cargo_config: tree.first(&[".cargo/config.toml", ".cargo/config"]),
        justfile: tree.first(JUSTFILES),
        mise: config_path(tree, &["mise.toml", ".mise.toml"]),
        xtask: tree.is_dir("xtask"),
        ..Tools::default()
    };
    t.rustfmt_unstable = rustfmt_unstable(tree, t.rustfmt.as_deref());
    // rustfmt/clippy configs belong at the root: cargo only discovers them there.
    let movable = [&t.deny, &t.typos, &t.taplo, &t.bacon, &t.markdown_lint];
    let (in_config_dir, at_root): (Vec<_>, Vec<_>) = movable
        .into_iter()
        .flatten()
        .partition(|f| f.starts_with(".config/"));
    t.in_config_dir = in_config_dir.len();
    t.at_root = at_root.len();
    t
}

/// Config files for markdownlint and its rumdl replacement.
const MARKDOWN_LINT_CONFIGS: &[&str] = &[
    ".markdownlint.yaml",
    ".markdownlint.yml",
    ".markdownlint.json",
    ".markdownlint.jsonc",
    ".markdownlint-cli2.yaml",
    ".markdownlint.toml",
    "rumdl.toml",
    ".rumdl.toml",
];

/// The pinned toolchain channel, or the start of a legacy one-line `rust-toolchain` file.
pub(super) fn toolchain(tree: &Tree) -> Option<String> {
    let file = tree.first(&["rust-toolchain.toml", "rust-toolchain"])?;
    let text = tree.read(&file).unwrap_or_default();
    Some(
        re(r#"channel\s*=\s*"([^"]+)""#)
            .captures(&text)
            .map_or_else(
                || text.trim().chars().take(20).collect(),
                |c| c[1].to_owned(),
            ),
    )
}

/// rustfmt options set in `config` that need nightly.
pub(super) fn rustfmt_unstable(tree: &Tree, config: Option<&str>) -> Vec<String> {
    let Some(cfg) = config.and_then(|f| tree.read(f)) else {
        return Vec::new();
    };
    re(r"(?m)^\s*([a-z_]+)\s*=")
        .captures_iter(&cfg)
        .map(|c| c[1].to_owned())
        .filter(|k| !STABLE_RUSTFMT.contains(&k.as_str()))
        .collect()
}

/// rustfmt options available on stable.
const STABLE_RUSTFMT: &[&str] = &[
    "max_width",
    "hard_tabs",
    "tab_spaces",
    "newline_style",
    "use_small_heuristics",
    "fn_call_width",
    "attr_fn_like_width",
    "struct_lit_width",
    "struct_variant_width",
    "array_width",
    "chain_width",
    "single_line_if_else_max_width",
    "single_line_let_else_max_width",
    "reorder_imports",
    "reorder_modules",
    "remove_nested_parens",
    "edition",
    "style_edition",
    "merge_derives",
    "use_try_shorthand",
    "use_field_init_shorthand",
    "force_explicit_abi",
    "short_array_element_width_threshold",
    "match_arm_leading_pipes",
    "fn_params_layout",
    "disable_all_formatting",
    "ignore",
];
