//! A task's own copy of a git project, so that several can work on one
//! project at once without treading on each other or on the person.
//!
//! The copy is a git worktree on a branch of its own, from what the project
//! has committed when it is made. Nothing reaches the person's folder until
//! they bring it back ([`bring_back`]): a merge, and only when their folder
//! has nothing uncommitted and the two do not conflict.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::dev_work::{git, worktree_lock};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    /// The project's top folder.
    pub repo: String,
    /// The copy's.
    pub dir: String,
    pub branch: String,
    pub base: String,
}

/// The project a folder is in, if it is one git knows, with a commit.
pub fn project_of(folder: &str) -> Option<PathBuf> {
    let top = git(Path::new(folder), &["rev-parse", "--show-toplevel"]).ok()?;
    git(Path::new(&top), &["rev-parse", "--verify", "HEAD^{commit}"]).ok()?;
    Some(PathBuf::from(top))
}

fn root() -> Result<PathBuf> {
    unterm_protocol::state_path("copies").context("no state directory")
}

/// Make the copy a task works in.
pub fn make(folder: &str, task: &str) -> Result<Copy> {
    let repo = project_of(folder).with_context(|| format!("{folder} is not a git project with a commit in it"))?;
    let short: String = task.chars().filter(char::is_ascii_alphanumeric).collect();
    let name = format!("{}-{}", &short[short.len().saturating_sub(10)..], &uuid::Uuid::new_v4().simple().to_string()[..6]);
    let root = root()?;
    std::fs::create_dir_all(&root)?;
    let dir = root.join(&name).display().to_string();
    let branch = format!("nissewyn/{name}");
    let base = git(&repo, &["rev-parse", "HEAD"])?;
    let _guard = worktree_lock();
    let _ = git(&repo, &["worktree", "prune"]);
    git(&repo, &["worktree", "add", "--no-track", "-b", &branch, &dir, &base])?;
    Ok(Copy { repo: repo.display().to_string(), dir, branch, base })
}

/// Where in the copy a task works: the same place in it as `folder` is in
/// the project.
pub fn place_in(copy: &Copy, folder: &str) -> String {
    let inside = git(Path::new(folder), &["rev-parse", "--show-prefix"]).unwrap_or_default();
    let place = Path::new(&copy.dir).join(inside.trim_end_matches('/'));
    if place.is_dir() { place.display().to_string() } else { copy.dir.clone() }
}

/// What the copy has that the project did not have when it was made.
pub fn status(copy: &Copy) -> Value {
    let dir = Path::new(&copy.dir);
    if !dir.is_dir() {
        return json!({"branch": copy.branch, "repo": copy.repo, "gone": true});
    }
    let _ = git(dir, &["add", "--intent-to-add", "--all"]);
    // Since the last time it was brought back, or since it was made.
    let base = git(Path::new(&copy.repo), &["rev-parse", "HEAD"])
        .and_then(|theirs| git(dir, &["merge-base", "HEAD", theirs.trim()]))
        .map_or_else(|_| copy.base.clone(), |base| base.trim().to_string());
    let changed = git(dir, &["diff", "--name-only", &base]).unwrap_or_default();
    let files: Vec<&str> = changed.lines().filter(|l| !l.is_empty()).collect();
    json!({"branch": copy.branch, "repo": copy.repo, "dir": copy.dir, "files": files.len(), "names": files.iter().take(50).collect::<Vec<_>>()})
}

fn commit_all(dir: &Path, message: &str) -> Result<()> {
    git(dir, &["add", "--all"])?;
    if git(dir, &["status", "--porcelain"])?.is_empty() {
        return Ok(());
    }
    let named = git(dir, &["config", "user.email"]).is_ok_and(|email| !email.is_empty());
    let mut args = Vec::new();
    if !named {
        args.extend(["-c", "user.name=Nissewyn", "-c", "user.email=agent@localhost"]);
    }
    args.extend(["commit", "--no-verify", "-m", message]);
    git(dir, &args).map(|_| ())
}

/// Merge what the copy has into the person's folder. Nothing is changed
/// there when it cannot be done cleanly.
pub fn bring_back(copy: &Copy, title: &str) -> Result<()> {
    let (repo, dir) = (Path::new(&copy.repo), Path::new(&copy.dir));
    if !dir.is_dir() {
        bail!("the task's copy is gone: {}", copy.dir);
    }
    let _guard = worktree_lock();
    if !git(repo, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        bail!("{} has changes that are not committed; commit them first", copy.repo);
    }
    commit_all(dir, title)?;
    let named = git(repo, &["config", "user.email"]).is_ok_and(|email| !email.is_empty());
    let mut args = if named { vec![] } else { vec!["-c", "user.name=Nissewyn", "-c", "user.email=agent@localhost"] };
    args.extend(["merge", "--no-edit", "--no-verify", &copy.branch]);
    if let Err(error) = git(repo, &args) {
        let _ = git(repo, &["merge", "--abort"]);
        bail!("it does not fit with what is in {} now, so nothing was changed there; the work is on the branch {}: {error:#}", copy.repo, copy.branch);
    }
    Ok(())
}

/// The task is gone: its copy with it. What was not brought back stays on
/// its branch.
pub fn clear(copy: &Copy) {
    let dir = Path::new(&copy.dir);
    // Only ever inside our own folder, whatever the record says.
    if !root().is_ok_and(|root| dir.parent() == Some(root.as_path())) || !copy.branch.starts_with("nissewyn/") {
        return;
    }
    let repo = Path::new(&copy.repo);
    let _guard = worktree_lock();
    if dir.is_dir() {
        if let Err(error) = commit_all(dir, "Unfinished work") {
            log::warn!("the copy {} was kept: its changes could not be committed: {error:#}", copy.dir);
            return;
        }
        if let Err(error) = git(repo, &["worktree", "remove", "--force", &copy.dir]) {
            log::warn!("the copy {} was not removed: {error:#}", copy.dir);
        }
    }
    // Refuses a branch with work nobody merged, which is the point.
    let _ = git(repo, &["branch", "-d", &copy.branch]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(root: &Path) -> PathBuf {
        let repo = root.join("project");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@localhost"], &["config", "user.name", "t"]] {
            git(&repo, args).unwrap();
        }
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        std::fs::write(repo.join("sub/b.txt"), "b\n").unwrap();
        git(&repo, &["add", "."]).unwrap();
        git(&repo, &["commit", "-q", "-m", "first"]).unwrap();
        repo
    }

    #[test]
    fn work_in_a_copy_comes_back_only_when_it_fits() {
        let _env = crate::test_env::EnvGuard::new();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("UNTERM_STATE_DIR", home.path().join("state"));
        assert!(make(&home.path().display().to_string(), "t").is_err(), "not a project");
        let repo = project(home.path());
        let sub = repo.join("sub").display().to_string();
        let one = make(&sub, "task-1").unwrap();
        let two = make(&sub, "task-1").unwrap();
        assert_ne!(one.dir, two.dir);
        assert!(Path::new(&place_in(&one, &sub)).join("b.txt").is_file());

        std::fs::write(Path::new(&one.dir).join("a.txt"), "changed\n").unwrap();
        std::fs::write(Path::new(&one.dir).join("new.txt"), "new\n").unwrap();
        assert_eq!(status(&one)["files"], 2);
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap().trim(), "one");

        std::fs::write(repo.join("sub/b.txt"), "mine\n").unwrap();
        assert!(bring_back(&one, "Work").is_err(), "the person's uncommitted work is left alone");
        git(&repo, &["checkout", "--", "."]).unwrap();
        bring_back(&one, "Work").unwrap();
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap().trim(), "changed");
        assert_eq!(status(&one)["files"], 0, "brought back: nothing left to bring");

        std::fs::write(Path::new(&two.dir).join("a.txt"), "other\n").unwrap();
        assert!(bring_back(&two, "Other").is_err(), "a conflict");
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap().trim(), "changed", "nothing half done");
        assert!(git(&repo, &["status", "--porcelain"]).unwrap().is_empty());

        clear(&one);
        clear(&two);
        assert!(!Path::new(&one.dir).exists() && !Path::new(&two.dir).exists());
        let left = git(&repo, &["branch", "--list", "nissewyn/*"]).unwrap();
        assert!(!left.contains(&one.branch) && left.contains(&two.branch), "unmerged work keeps its branch: {left}");
        clear(&Copy { dir: repo.display().to_string(), ..one });
        assert!(repo.is_dir());
    }
}
