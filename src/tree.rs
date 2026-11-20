//! Read-only view of a repository at a git ref.
//!
//! Repos are read from the git object store (never the working copy), so jj workspaces, detached
//! heads, and uncommitted edits don't skew results.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result, bail};

mod jj;

/// Runs a command and returns trimmed stdout, or `None` if it failed.
pub fn sh(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Finds the git store for a checkout: `.git` (dir or file), or a non-colocated jj repo's backing
/// store under `.jj/repo/store/git`.
pub fn git_dir(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    if dot_git.is_file() {
        let path = dir.to_str()?;
        return sh("git", &["-C", path, "rev-parse", "--absolute-git-dir"]).map(PathBuf::from);
    }
    let target = dir.join(".jj/repo/store/git_target");
    let rel = fs_err::read_to_string(&target).ok()?;
    target.parent()?.join(rel.trim()).canonicalize().ok()
}

/// A snapshot of one ref's file tree.
pub struct Tree {
    /// The git object store (`.git`, or jj's backing git dir).
    git_dir: PathBuf,

    /// How reports name the commit read, e.g. `origin/main` or `@`.
    pub git_ref: String,

    /// The commit (or ref) that git commands read from.
    commit: String,

    /// Every file path at the ref.
    files: BTreeSet<String>,

    /// Every directory that contains a file, since git trees list files only.
    dirs: BTreeSet<String>,
}

impl Tree {
    /// Opens the remote's default branch: jj's `trunk()` in jj repos, otherwise `<remote>/main`,
    /// falling back to `master`, `HEAD`, then local `HEAD`.
    pub fn open(path: &Path, remote: &str) -> Result<Self> {
        let mut tree = Self::empty(path)?;
        if let Some(resolved) = jj::is_jj(path).then(|| jj::trunk(path, remote)).flatten() {
            tree.git_ref = resolved.name;
            tree.commit = resolved.commit;
        } else {
            tree.git_ref = tree.resolve_ref(remote).context("no usable ref")?;
            tree.commit.clone_from(&tree.git_ref);
        }
        tree.list_files();
        Ok(tree)
    }

    /// Opens an explicit revision: a jj revset such as `@` in jj repos, a git rev otherwise.
    pub fn open_at(path: &Path, rev: &str) -> Result<Self> {
        let mut tree = Self::empty(path)?;
        let resolved = if jj::is_jj(path) {
            jj::revision(path, rev)
        } else {
            tree.git(&["rev-parse", "--verify", &format!("{rev}^{{commit}}")])
        };
        tree.commit = resolved.context(format!("no revision {rev}"))?;
        rev.clone_into(&mut tree.git_ref);
        tree.list_files();
        Ok(tree)
    }

    /// A tree over the git store at `path` with no commit chosen yet.
    fn empty(path: &Path) -> Result<Self> {
        let Some(git_dir) = git_dir(path) else {
            bail!("no git store in {}", path.display());
        };
        Ok(Self {
            git_dir,
            git_ref: String::new(),
            commit: String::new(),
            files: BTreeSet::new(),
            dirs: BTreeSet::new(),
        })
    }

    /// Lists the chosen commit's files and the directories that hold them.
    fn list_files(&mut self) {
        let listing = self
            .git(&["ls-tree", "-r", "--name-only", &self.commit])
            .unwrap_or_default();
        self.files = listing.lines().map(str::to_owned).collect();
        self.dirs = parent_dirs(&self.files);
    }

    /// The commit (or ref) git commands should read.
    pub fn commit(&self) -> &str {
        &self.commit
    }

    /// The first of the fallback refs that names a commit.
    fn resolve_ref(&self, remote: &str) -> Option<String> {
        [
            format!("{remote}/main"),
            format!("{remote}/master"),
            format!("{remote}/HEAD"),
            "HEAD".to_owned(),
        ]
        .into_iter()
        .find(|r| {
            self.git(&["rev-parse", "-q", "--verify", &format!("{r}^{{commit}}")])
                .is_some()
        })
    }

    /// Runs a git command against this repo's store.
    pub fn git(&self, args: &[&str]) -> Option<String> {
        let dir = format!("--git-dir={}", self.git_dir.display());
        let mut all = vec![dir.as_str()];
        all.extend_from_slice(args);
        sh("git", &all)
    }

    /// Whether `path` is a file at this ref.
    pub fn is_file(&self, path: &str) -> bool {
        self.files.contains(path)
    }

    /// Whether `path` is a directory at this ref.
    pub fn is_dir(&self, path: &str) -> bool {
        path.is_empty() || path == "." || self.dirs.contains(path.trim_end_matches('/'))
    }

    /// Reads a file's contents at this ref.
    pub fn read(&self, path: &str) -> Option<String> {
        if !self.is_file(path) {
            return None;
        }
        self.git(&["show", &format!("{}:{path}", self.commit)])
    }

    /// Returns the first of `names` that exists as a file.
    pub fn first(&self, names: &[&str]) -> Option<String> {
        names
            .iter()
            .find(|n| self.is_file(n))
            .map(|n| (*n).to_owned())
    }

    /// All files at this ref.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(String::as_str)
    }

    /// Files and dirs matching a glob, where `*` never crosses `/`.
    pub fn glob(&self, pattern: &str) -> Vec<String> {
        let Ok(pat) = glob::Pattern::new(pattern) else {
            return Vec::new();
        };
        let opts = glob::MatchOptions {
            require_literal_separator: true,
            ..glob::MatchOptions::new()
        };
        self.files
            .iter()
            .chain(&self.dirs)
            .filter(|p| pat.matches_with(p, opts))
            .cloned()
            .collect()
    }

    /// Reads many files in one `git cat-file --batch` call. Missing files are skipped.
    ///
    /// One process for the whole batch instead of one per file, which matters when scanning every
    /// source file of every repo.
    pub fn read_many(&self, paths: &[&str]) -> Vec<(String, String)> {
        let paths: Vec<&str> = paths.iter().copied().filter(|p| self.is_file(p)).collect();
        if paths.is_empty() {
            return Vec::new();
        }
        let Ok(mut child) = self.spawn_cat_file_batch() else {
            return Vec::new();
        };
        let mut stdin = child.stdin.take().expect("piped stdin");
        let lines: Vec<String> = paths
            .iter()
            .map(|p| format!("{}:{p}\n", self.commit))
            .collect();
        let input = lines.concat();
        // Write on another thread so a full stdout pipe can't deadlock us.
        let writer = std::thread::spawn(move || {
            // A failed write (git exited early) shows up as missing output below.
            stdin.write_all(input.as_bytes()).ok();
        });
        let out = BufReader::new(child.stdout.take().expect("piped stdout"));
        let results = read_batch_output(out, &paths);
        // The output is already read, so how the writer and git ended doesn't matter.
        writer.join().ok();
        child.wait().ok();
        results
    }

    /// Starts `git cat-file --batch` with piped stdin and stdout.
    fn spawn_cat_file_batch(&self) -> std::io::Result<Child> {
        Command::new("git")
            .arg(format!("--git-dir={}", self.git_dir.display()))
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    }

    /// Committer date (`YYYY-MM-DD`) of the ref.
    pub fn last_commit(&self) -> String {
        self.git(&["log", "-1", "--format=%cs", &self.commit])
            .unwrap_or_default()
    }
}

/// Parses `git cat-file --batch` output: per object, a `<sha> <type> <size>` header line, then
/// `size` bytes and a newline. Stops at the first short read; skips objects with no size
/// (`missing`).
fn read_batch_output(mut out: impl BufRead, paths: &[&str]) -> Vec<(String, String)> {
    let mut results = Vec::with_capacity(paths.len());
    for path in paths {
        let mut header = String::new();
        if out.read_line(&mut header).unwrap_or(0) == 0 {
            break;
        }
        let size: Option<usize> = header
            .split_whitespace()
            .nth(2)
            .and_then(|s| s.parse().ok());
        let Some(size) = size else { continue };
        let mut buf = vec![0; size + 1]; // content plus trailing newline
        if out.read_exact(&mut buf).is_err() {
            break;
        }
        buf.pop();
        results.push((
            (*path).to_owned(),
            String::from_utf8_lossy(&buf).into_owned(),
        ));
    }
    results
}

/// Every directory that contains at least one of `files`, since git trees list only files.
fn parent_dirs(files: &BTreeSet<String>) -> BTreeSet<String> {
    files
        .iter()
        .flat_map(|f| Path::new(f).ancestors().skip(1))
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}
