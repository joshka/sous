//! Checks on Rust source: module layout, printing and logging in libraries, panics.
//!
//! Each check's doc says what it wants, why, and when it warns or fails; `sous explain <id>`
//! prints the same text.
//!
//! | Check                                                                  | Passes when                                                                                    |
//! |------------------------------------------------------------------------|------------------------------------------------------------------------------------------------|
//! | [`layout.mod-rs`](layout_mod_rs())                                     | No `mod.rs` files: modules use `name.rs` beside `name/`, and `clippy::mod_module_files` agrees |
//! | [`layout.no-path-attr`](layout_no_path_attr())                         | No `#[path]` attributes                                                                        |
//! | [`layout.inline-modules`](layout_inline_modules())                     | Inline `mod name { ... }` is used only for tests and preludes                                  |
//! | [`layout.glob-reexports`](layout_glob_reexports())                     | No glob re-exports (`pub use x::*;`) outside a prelude                                         |
//! | [`log.no-print-in-lib`](log_no_print_in_lib())                         | Library code doesn't print with `println!`, `eprintln!`, `print!` or `dbg!`                    |
//! | [`log.no-global-subscriber-in-lib`](log_no_global_subscriber_in_lib()) | Library code doesn't install a global tracing subscriber or logger                             |
//! | [`panic.unwrap-inventory`](panic_unwrap_inventory())                   | Counts `unwrap()` and `expect()` in non-test library code                                      |

use macro_rules_attribute::apply;

use super::{Status, check, enabled, fail, info, pass, warn};
use crate::facts::Facts;

/// No `mod.rs` files: modules use `name.rs` beside `name/`, and `clippy::mod_module_files` agrees.
///
/// With `mod.rs`, every module root has the same file name, so editor tabs and search results don't
/// say which module they are. One style per repo keeps the tree predictable.
///
/// Fails when `mod.rs` files exist despite the lint; warns when both styles are mixed; otherwise
/// reports the count as info.
#[apply(check!)]
#[id = "layout.mod-rs"]
pub(super) fn layout_mod_rs(f: &Facts) -> (Status, String) {
    let n = f.code.mod_rs.len();
    let lint = enabled(f, "clippy:mod_module_files");
    match (n, lint) {
        (0, _) => pass(),
        (_, true) => fail(format!("{n} mod.rs files despite mod_module_files")),
        _ if f.code.module_files > 0 => warn(format!(
            "mixed: {n} mod.rs and {} module.rs files",
            f.code.module_files
        )),
        _ => info(format!("{n} mod.rs files")),
    }
}

/// No `#[path]` attributes.
///
/// `#[path]` breaks the mapping from module path to file, so neither readers nor tools can find a
/// module from its name.
///
/// Warns listing files that use it.
#[apply(check!)]
#[id = "layout.no-path-attr"]
pub(super) fn layout_no_path_attr(f: &Facts) -> (Status, String) {
    if f.code.path_attrs.is_empty() {
        pass()
    } else {
        warn(f.code.path_attrs.join(", "))
    }
}

/// Inline `mod name { ... }` is used only for tests and preludes.
///
/// An inline module hides a unit of code inside another file, so it doesn't appear in the file tree
/// where readers look for it.
///
/// Reports the count as info; `tests`, `test` and `prelude` are exempt.
#[apply(check!)]
#[id = "layout.inline-modules"]
pub(super) fn layout_inline_modules(f: &Facts) -> (Status, String) {
    match f.code.inline_mods {
        0 => pass(),
        n => info(format!("{n} inline modules")),
    }
}

/// No glob re-exports (`pub use x::*;`) outside a prelude.
///
/// A glob re-export makes the public API whatever the inner module happens to contain, so adding a
/// private-looking item can silently become a public, semver-relevant one.
///
/// Reports files that do it as info; files whose path mentions `prelude` are exempt.
#[apply(check!)]
#[id = "layout.glob-reexports"]
pub(super) fn layout_glob_reexports(f: &Facts) -> (Status, String) {
    if f.code.glob_reexports.is_empty() {
        pass()
    } else {
        info(f.code.glob_reexports.join(", "))
    }
}

/// Library code doesn't print with `println!`, `eprintln!`, `print!` or `dbg!`.
///
/// Output belongs to the application; a library that prints corrupts a TUI's screen or a CLI's
/// machine-readable output, and its caller can't turn it off.
///
/// Warns listing library files that print. Test modules and binaries are excluded.
#[apply(check!)]
#[id = "log.no-print-in-lib"]
pub(super) fn log_no_print_in_lib(f: &Facts) -> (Status, String) {
    if f.code.prints_in_lib.is_empty() {
        pass()
    } else {
        warn(f.code.prints_in_lib.join(", "))
    }
}

/// Library code doesn't install a global tracing subscriber or logger.
///
/// Only one global subscriber can exist; a library that installs one takes that choice from the
/// application or makes its own initialization fail.
///
/// Warns listing library files that do it.
#[apply(check!)]
#[id = "log.no-global-subscriber-in-lib"]
pub(super) fn log_no_global_subscriber_in_lib(f: &Facts) -> (Status, String) {
    if f.code.global_subscriber_in_lib.is_empty() {
        pass()
    } else {
        warn(f.code.global_subscriber_in_lib.join(", "))
    }
}

/// Counts `unwrap()` and `expect()` in non-test library code.
///
/// Each one is a place the library can panic its caller. This is an inventory to compare repos and
/// spot growth, not a verdict, since some calls hold local invariants.
///
/// Reports both counts as info whenever there are any.
#[apply(check!)]
#[id = "panic.unwrap-inventory"]
pub(super) fn panic_unwrap_inventory(f: &Facts) -> (Status, String) {
    match (f.code.unwraps_in_lib, f.code.expects_in_lib) {
        (0, 0) => pass(),
        (u, e) => info(format!("{u} unwrap(), {e} expect()")),
    }
}
