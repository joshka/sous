# Agent guide

sous is a single-crate CLI that audits Rust repos for consistency. It reads each repo from git
objects, never the working copy, and writes only under `cache/` and `reports/`. `src/main.rs`
describes the pipeline: discover, observe, judge, render.

Run `just ci` before handing off a change. While iterating, run the focused recipe (`just --list`);
`just fmt` applies nightly rustfmt and rumdl.

Read the convention that applies to the task:

- [Code](docs/conventions/code.md): layout, ordering, imports, and function and module size.
- [Docs](docs/conventions/docs.md): what comments and rustdoc should say.
- [Commits](docs/conventions/commits.md): how changes are shaped and described.
- [Dependencies](docs/conventions/dependencies.md): versions, features, and tool configuration.
- [Writing](docs/conventions/writing.md): prose in Markdown, commit bodies, and PRs.

## Working here

- Use jj. Start a described change for each independent review unit, and work in `work/<name>`
  workspaces rather than the root.
- Fix warnings at their source. Suppress a lint only with `#[expect(lint, reason = "...")]`.
- Keep behavior changes, refactors, and dependency updates in separate changes.
- A refactor must not change output: compare `reports/scan.json` and `reports/audit.json` from
  before and after.
- When feedback establishes a reusable rule, add it to the convention file that owns it, with its
  reason. Keep this file as the map.
- Local, machine-specific instructions may live in an ignored `AGENTS.override.md`. Read it if it
  exists.

## GitHub Actions

- GitHub Actions are locked in `.github/workflows/actions.lock`. After changing any `uses:`, run
  `gh actions-lock` and commit both files. See `docs/github-actions.md`. Never edit or delete the
  lockfile by hand.
