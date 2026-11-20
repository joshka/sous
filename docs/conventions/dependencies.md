# Dependency conventions

- Prefer a maintained crate to writing our own, unless what we need is small or nothing fits.
- Require the lowest version the code honestly works with, without a patch version unless the code
  needs something a specific patch release added. Compatible updates go in `Cargo.lock`, not the
  manifest.
- Turn off default features where that's practical, and enable only the features the code uses.
- If a lint proves more noise than value, turn it off in `Cargo.toml` with a comment saying why.
- Put routine dependency updates in one change, and any update that changes behavior in its own.
- Configure tool rules by name, not ID, where the tool allows it. In `rumdl.toml` write
  `[line-length]`, not `[MD013]`.
- Every check is a `just` recipe, and `just ci` runs them all. Tool versions live in
  `.config/mise.toml`.
