//! Light source-text facts: regex over each crate's `src/` and committed Markdown, no parsing.
//!
//! Regex instead of `syn` on purpose: repos are read from git objects without building them, the
//! counts only need to be roughly right to show a trend across repos, and a pattern is cheaper
//! than a parser that rejects code from newer or older editions. Comments and literal contents
//! are blanked first ([`mask`]), so patterns inside strings and docs don't count as code.

mod mask;

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use super::crates::{Crate, join};
use super::re;
use crate::tree::Tree;

/// Counts and locations from scanning Rust and Markdown sources.
#[derive(Debug, Default, Serialize)]
pub struct Code {
    /// `.rs` files scanned under crate `src/` dirs.
    pub rs_files: usize,

    /// `mod.rs` files.
    pub mod_rs: Vec<String>,

    /// `x.rs` + `x/` module pairs (the non-mod.rs style).
    pub module_files: usize,

    /// `unsafe` blocks/fns/impls/traits.
    pub unsafe_count: usize,

    /// `unsafe { ... }` blocks.
    pub unsafe_blocks: usize,

    /// `// SAFETY:` comments.
    pub safety_comments: usize,

    /// `#[allow(` / `#![allow(` attributes.
    pub allow_attrs: usize,

    /// `#[expect(` attributes.
    pub expect_attrs: usize,

    /// `allow`/`expect` attributes without `reason = ...` (single-line heuristic).
    pub suppressions_without_reason: usize,

    /// `#[path = ...]` attributes.
    pub path_attrs: Vec<String>,

    /// Inline `mod x {` blocks other than tests/prelude.
    pub inline_mods: usize,

    /// `pub use x::*;` outside a prelude.
    pub glob_reexports: Vec<String>,

    /// Library files that call `println!`/`eprintln!`/`print!`/`dbg!`.
    pub prints_in_lib: Vec<String>,

    /// Library files that install a global tracing subscriber or logger.
    pub global_subscriber_in_lib: Vec<String>,

    /// `.unwrap()` calls in non-test library code.
    pub unwraps_in_lib: usize,

    /// `.expect(` calls in non-test library code.
    pub expects_in_lib: usize,

    /// Committed Markdown files containing absolute local paths.
    pub md_local_paths: Vec<String>,
}

/// Scans Rust sources under each crate's `src/`, plus committed Markdown.
pub fn code(tree: &Tree, crates: &[Crate]) -> Code {
    let lib_dirs: Vec<String> = crates
        .iter()
        .filter(|k| k.lib)
        .map(|k| join(&k.dir, "src/"))
        .collect();
    let rs = rust_sources(tree, crates);
    let mut c = Code {
        rs_files: rs.len(),
        md_local_paths: md_local_paths(tree),
        ..Code::default()
    };
    count_module_style(&mut c, tree, &rs);
    for (path, text) in tree.read_many(&rs) {
        let masked = mask::mask(&text);
        let code = non_test(&masked);
        c.safety_comments += SAFETY.find_iter(&text).count();
        count_unsafe_and_suppressions(&mut c, &masked);
        scan_items(&mut c, &path, &masked, code);
        if is_lib_file(&lib_dirs, &path) {
            scan_lib_code(&mut c, &path, code);
        }
    }
    c
}

/// The part of a file before its first `#[cfg(test)]`, for the "in library code" counts.
fn non_test(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap_or(text)
}

/// Whether `path` is library code: under a library crate's `src/`, but not a binary target.
fn is_lib_file(lib_dirs: &[String], path: &str) -> bool {
    lib_dirs.iter().any(|d| path.starts_with(d.as_str()))
        && !path.ends_with("/main.rs")
        && !path.contains("/bin/")
}

/// `.rs` files under any crate's `src/`.
fn rust_sources<'a>(tree: &'a Tree, crates: &[Crate]) -> Vec<&'a str> {
    let src_dirs: Vec<String> = crates.iter().map(|k| join(&k.dir, "src/")).collect();
    tree.files()
        .filter(|f| has_ext(f, "rs") && src_dirs.iter().any(|d| f.starts_with(d.as_str())))
        .collect()
}

/// Counts `mod.rs` files against `x.rs` + `x/` pairs, the two module layouts.
fn count_module_style(c: &mut Code, tree: &Tree, rs: &[&str]) {
    for f in rs {
        if f.ends_with("/mod.rs") {
            c.mod_rs.push((*f).to_owned());
        } else if let Some(stem) = f.strip_suffix(".rs")
            && tree.is_dir(stem)
        {
            c.module_files += 1;
        }
    }
}

/// Counts that cover the whole (masked) file, tests included. `// SAFETY:` comments are counted
/// by the caller on the unmasked text, since masking blanks comments.
fn count_unsafe_and_suppressions(c: &mut Code, text: &str) {
    c.unsafe_count += UNSAFE.find_iter(text).count();
    c.unsafe_blocks += UNSAFE_BLOCK.find_iter(text).count();
    c.allow_attrs += ALLOW.find_iter(text).count();
    c.expect_attrs += EXPECT.find_iter(text).count();
    c.suppressions_without_reason += SUPPRESS_LINE
        .captures_iter(text)
        .filter(|cap| !cap[2].contains("reason"))
        .count();
}

/// Module-structure findings: `#[path]`, inline modules and glob re-exports.
///
/// Inline modules and re-exports are only looked for in non-test code, where `mod tests {}` and
/// test helpers would otherwise dominate.
fn scan_items(c: &mut Code, path: &str, text: &str, code: &str) {
    if PATH_ATTR.is_match(text) {
        c.path_attrs.push(path.to_owned());
    }
    c.inline_mods += INLINE_MOD
        .captures_iter(code)
        .filter(|cap| !matches!(&cap[3], "tests" | "test" | "prelude"))
        .count();
    if !path.contains("prelude") && GLOB_REEXPORT.is_match(code) {
        c.glob_reexports.push(path.to_owned());
    }
}

/// Findings that only matter in library code: printing, global loggers, panicking calls.
fn scan_lib_code(c: &mut Code, path: &str, code: &str) {
    if PRINT.is_match(code) {
        c.prints_in_lib.push(path.to_owned());
    }
    if SUBSCRIBER.is_match(code) {
        c.global_subscriber_in_lib.push(path.to_owned());
    }
    c.unwraps_in_lib += UNWRAP.find_iter(code).count();
    c.expects_in_lib += EXPECT_CALL.find_iter(code).count();
}

/// Markdown files (outside vendored code) that contain a path on someone's machine.
pub(super) fn md_local_paths(tree: &Tree) -> Vec<String> {
    let md: Vec<&str> = tree
        .files()
        .filter(|f| has_ext(f, "md") && !f.contains("node_modules/") && !f.starts_with("vendor/"))
        .collect();
    tree.read_many(&md)
        .into_iter()
        .filter(|(_, text)| LOCAL_PATH.is_match(text))
        .map(|(path, _)| path)
        .collect()
}

/// Any `unsafe` site (block, fn, impl, trait or extern), for counting unsafe use overall.
static UNSAFE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\bunsafe\s*(\{|fn\b|impl\b|trait\b|extern\b)"));

/// Just `unsafe {`, the sites that need a `// SAFETY:` comment.
static UNSAFE_BLOCK: LazyLock<Regex> = LazyLock::new(|| re(r"\bunsafe\s*\{"));

/// A `// SAFETY:` comment.
static SAFETY: LazyLock<Regex> = LazyLock::new(|| re(r"//\s*SAFETY:"));

/// An `allow` attribute.
static ALLOW: LazyLock<Regex> = LazyLock::new(|| re(r"#!?\[allow\("));

/// An `expect` attribute.
static EXPECT: LazyLock<Regex> = LazyLock::new(|| re(r"#!?\[expect\("));

/// An `allow`/`expect` attribute line, captured so the rest can be checked for `reason =`.
static SUPPRESS_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*#!?\[(allow|expect)\((.*)$"));

/// A `#[path = ...]` attribute.
static PATH_ATTR: LazyLock<Regex> = LazyLock::new(|| re(r"#\[path\s*="));

/// An inline `mod name {`, captured by name so `tests` and `prelude` can be exempted.
static INLINE_MOD: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)^\s*(pub(\([^)]*\))?\s+)?mod\s+(\w+)\s*\{"));

/// A `pub use ...::*;` re-export.
static GLOB_REEXPORT: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*pub\s+use\s+[^;]*::\*\s*;"));

/// Direct printing, which a library should leave to its caller.
static PRINT: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(println|eprintln|print|eprint|dbg)!\s*\("));

/// Installing a global logger or tracing subscriber, which only a binary should do.
static SUBSCRIBER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"set_global_default|tracing_subscriber::[\w:]*\s*\(\s*\)\s*(\.\w+\([^)]*\))*\.(try_)?init\(|env_logger::(try_)?init|\.with\([^)]*\)\.init\(\)",
    )
});

/// An `.unwrap()` call.
static UNWRAP: LazyLock<Regex> = LazyLock::new(|| re(r"\.unwrap\(\)"));

/// An `.expect(` call.
static EXPECT_CALL: LazyLock<Regex> = LazyLock::new(|| re(r"\.expect\("));

/// A path on someone's machine (`/Users/x`, `/home/x/`, `](~/`) that leaks into committed docs.
static LOCAL_PATH: LazyLock<Regex> =
    LazyLock::new(|| re(r"/Users/[a-z]|/home/[a-z][\w-]+/|\]\(~/"));

/// Case-insensitive extension test, so `README.MD` counts as Markdown.
fn has_ext(path: &str, ext: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}
