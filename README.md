# sous

A mise en place for Rust projects: prep new ones, understand existing ones, audit them for
consistency. Local-only; not published.

## Usage

```sh
cargo run --release -- repos    # refresh owned repos (gh + local checkouts) -> cache/owned.tsv
cargo run --release -- scan     # facts for every repo -> reports/scan.json
cargo run --release -- audit    # checks for active repos -> reports/audit.md, audit.json
cargo run --release -- audit ~/local/girt   # one repo, plain text; exits 1 on any FAIL
cargo run --release -- checks   # list check ids
```

`just audit-all` does the first three.

## How repos are read

Read-only. Each repo is read at its remote default branch straight from the git object store, so jj
workspaces (`work/*`, `workspaces/*`), detached heads, and dirty working copies don't matter. In jj
repos the branch is jj's `trunk()`; in git repos it is `<remote>/main`, falling back to `master`,
then `HEAD`. Non-colocated jj repos are read via `.jj/repo/store/git`. sous never fetches; run
`jj git fetch` first if you want fresh results.

`--rev` reads another revision of an explicit path. In a jj repo, `sous audit --rev @ .` audits the
working copy, uncommitted edits included; `just self-audit` runs that on sous itself, and `just ci`
includes it.

Discovery: `gh repo list joshka --source --no-archived --language Rust` plus Rust repos in the
`ratatui` org, matched against any remote of every directory in `~/local` and `~`. When several
checkouts share a repo, the one with the newest remote ref wins.

## Opting out of a check

In the repo: `.config/sous.toml`

```toml
[allow]
"ci.os-matrix" = "web-only crate"
```

Centrally (for repos sous shouldn't write to): `config/allow.toml`, keyed by `owner/name`.

## Layout

- `src/main.rs`: CLI and the `Sous` paths struct.
- `src/repos.rs`: discovery.
- `src/tree.rs`: git-ref file view.
- `src/facts.rs` + `src/facts/`: neutral observations, one module per area (cargo, crates, source,
  ci, tools, release, docs, hygiene, agents).
- `src/checks.rs` + `src/checks/`: the check table and verdict helpers; check functions grouped by
  area (manifest, lints, source, docs, ci, repo).
- `src/report.rs`: output.
- `reports/`: generated output plus dated hand-written analyses.
- `research/`: background research behind the checks and templates.
