//! Software that does not exist yet: a folder, a repository with one commit
//! and a goal, from a few plain words. It stays on this computer unless the
//! person has it put on GitHub, and what is made there is private.

use super::*;

/// Where new projects go when the person names no folder.
pub(super) fn home() -> Option<PathBuf> {
    console_tasks::work_root().map(|root| root.join("projects"))
}

const IGNORE: &str = "node_modules/\n__pycache__/\n.venv/\ntarget/\ndist/\n*.log\n.env\n.env.*\n!.env.example\n.DS_Store\nThumbs.db\n";

/// What tools and GitHub take without quoting: many break on anything else.
pub(super) fn plain_name(words: &str) -> String {
    let mut out = String::new();
    for c in words.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let short: String = out.chars().take(40).collect();
    short.trim_matches(['-', '_']).to_string()
}

pub(super) fn create(body: &Value) -> Result<Value> {
    let text = |k: &str| body.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    let words = text("text");
    if words.is_empty() {
        bail!("say what it should come to");
    }
    let parent = match text("into") {
        "" => {
            let home = home().context("there is no folder to put it in")?;
            std::fs::create_dir_all(&home)?;
            home
        }
        into => {
            let into = PathBuf::from(into);
            // The usual place, typed out, may not be there yet.
            if home().is_some_and(|home| home == into) {
                std::fs::create_dir_all(&into)?;
            }
            into
        }
    };
    if !parent.is_dir() {
        bail!("not a folder: {}", parent.display());
    }
    let name = clip(&text("name").split_whitespace().collect::<Vec<_>>().join(" "), 80);
    let dir = if name.is_empty() {
        // Named by the plan later on; the folder keeps what it is made with.
        let day = chrono::Local::now().format("%Y%m%d");
        (1..)
            .map(|n| parent.join(if n == 1 { format!("app-{day}") } else { format!("app-{day}-{n}") }))
            .find(|d| !d.exists())
            .context("there is no name left")?
    } else {
        let plain = plain_name(&name);
        parent.join(if plain.is_empty() { console_tasks::folder_name(&name, "app") } else { plain })
    };
    if dir.exists() {
        bail!("exists:{}", dir.display());
    }
    let shown = if name.is_empty() { clip(words.lines().next().unwrap_or(words).trim(), 40) } else { name.clone() };
    std::fs::create_dir(&dir).with_context(|| dir.display().to_string())?;
    let id = match begin(&dir, &shown, words).and_then(|()| {
        add_project(&json!({"path": dir.display().to_string(), "name": shown, "lang": text("lang"), "agent": text("agent"), "mode": text("mode"), "access": text("access")}))
    }) {
        Ok(id) => id,
        Err(e) => {
            // Made a moment ago, and by us.
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    // It is there either way: what GitHub says against it is told, no more.
    let github = if body.get("github").and_then(Value::as_bool).unwrap_or(false) { to_github(&id).err() } else { None };
    let item = goal::begin(&json!({"project": id, "text": words}), goal::Goal { fresh: true, unnamed: name.is_empty(), ..goal::Goal::default() })?;
    Ok(json!({"id": id, "item": item, "path": dir.display().to_string(), "github_error": github.map(|e| e.to_string())}))
}

fn begin(dir: &Path, name: &str, words: &str) -> Result<()> {
    git(dir, &["init", "-q"])?;
    // Whatever this computer calls a first branch.
    git(dir, &["symbolic-ref", "HEAD", "refs/heads/main"])?;
    std::fs::write(dir.join("README.md"), format!("# {name}\n\n{words}\n"))?;
    std::fs::write(dir.join(".gitignore"), IGNORE)?;
    // Somebody who never used git has no name in it, and it then refuses.
    if git(dir, &["config", "user.email"]).is_err() || git(dir, &["config", "user.name"]).is_err() {
        git(dir, &["config", "user.name", "Nissewyn"])?;
        git(dir, &["config", "user.email", "nissewyn@localhost"])?;
    }
    git(dir, &["add", "--", "README.md", ".gitignore"])?;
    git(dir, &["commit", "-q", "-m", "Begin"]).map(|_| ())
}

/// Added to what a planner is told.
pub(super) fn planning(goal: &goal::Goal) -> String {
    if !goal.fresh {
        return String::new();
    }
    let name = if goal.unnamed { "\n- Add \"name\" to the JSON object: a short name for this software, at most 30 characters." } else { "" };
    format!(
        "\n- Nothing is built yet: the folder has a README with the person's words and nothing else. Choose what to build it with: \
common, well kept, and as little of it as the goal needs; prefer what is already installed on this computer. Say in the first step what you chose and why.\n\
- The first step ends with something that starts and shows the core of it, and with one command that runs its tests. \
The README says how to install, start and test it, and every step keeps that true.\n\
- Add \"test\" to the JSON object: that one command, which runs all of its tests, those of later steps too.\n\
- Add \"open\" to the JSON object: how a person opens it to see it. For a page that needs no server of its own, the path of its HTML file, \
for example index.html (it is served to them over http); otherwise the one command that starts it and prints its address, without && or a second command. \
From the first step on this works, and the person looks at it after any step.\n\
- The summary and the step titles are read by somebody who may never have programmed. Summary: at most 150 words, what they will be able to do with it, \
then what you decided for them that they may want otherwise, at most five points. Titles: what works after the step, seen from their side. \
No file names, commands or technical terms in either: those belong in what, proof and check.\n\
- What the person did not say, decide sensibly, and list it in the summary, so that they can object.{name}"
    )
}

/// New software has no tests to know of when it is added: once there are,
/// they are run from then on.
pub(super) fn learn_tests(project: &Project, item: &Item) -> Result<()> {
    let Some(goal) = item.goal.as_ref().filter(|g| g.fresh && project.test.is_empty()) else { return Ok(()) };
    let mut test = profile::detect(Path::new(&item.worktree))?.test;
    if test.is_empty() {
        // Shown with the plan, which the person agreed to.
        test = goal.test.clone();
    }
    if test.is_empty() {
        return Ok(());
    }
    change(|b| {
        let p = b.project_mut(&project.id)?;
        if p.test.is_empty() {
            p.test = test;
        }
        Ok(())
    })
}

/// The person takes finished work into their own folder. Only for a project
/// that lives on this computer alone: elsewhere the pull request is the way.
pub(super) fn take(id: &str) -> Result<()> {
    let book = read()?;
    let item = book.item(id)?.clone();
    let project = book.project(&item.project)?.clone();
    if item.status != "branch" || project.has_remote {
        bail!("this cannot be done to an item that is {}", item.status);
    }
    if item.goal.as_ref().is_some_and(|g| g.state != "done") {
        bail!("agent is working on it");
    }
    if !untouched(&item) {
        bail!("changed_since_check");
    }
    let repo = Path::new(&project.path);
    let clash = {
        let _guard = worktree_lock();
        let on = git(repo, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
        if on != project.base {
            bail!("not_on_base:{}", project.base);
        }
        if !git(repo, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            bail!("unsaved_changes");
        }
        match git(repo, &["merge", "-q", "--no-edit", &item.head]) {
            Ok(_) => false,
            // Only one we began: git refuses to when there is nothing to undo.
            Err(e) => {
                git(repo, &["merge", "--abort"]).map_err(|_| e)?;
                true
            }
        }
    };
    if clash {
        return fit_again(&project, &item);
    }
    update_item(id, |i| {
        i.status = "done".into();
        i.ended = "merged".into();
        i.error = None;
        i.worktree.clear();
    })?;
    clear_worktree(Some(&project), &item);
    let _ = checklist::now_for(&project.id);
    Ok(())
}

/// The project went on in the same places meanwhile. The work is laid over
/// what is there now, in its own copy, and its agent settles what clashes.
fn fit_again(project: &Project, item: &Item) -> Result<()> {
    let dir = Path::new(&item.worktree);
    let base = newest_base(project)?;
    git(dir, &["reset", "-q", "--hard", &base])?;
    // Fails by design: the clashes are left in the files.
    let _ = git(dir, &["merge", "--squash", &item.head]);
    // They stay as plain changes; nothing of a merge under way.
    git(dir, &["reset", "-q"])?;
    update_item(&item.id, |i| {
        (i.base_commit, i.head) = (base.clone(), base.clone());
        i.seen.clear();
        i.trouble.clear();
        tell(
            i,
            "The project changed in the same places while this was done. Your work now lies over the newest code in your folder, \
with conflict markers (<<<<<<<, =======, >>>>>>>) where the two clash. Settle each one so that both changes keep working, leave no marker, \
and run the tests. Do not commit.",
        );
        i.warns = vec![note("refit", "")];
    })
}

/// Put a project that is only here on GitHub, for the person's eyes only.
pub(super) fn to_github(id: &str) -> Result<()> {
    let project = read()?.project(id)?.clone();
    if project.has_remote {
        bail!("it has a place already");
    }
    let account = project.account.as_deref();
    let dir = Path::new(&project.path);
    // A push that failed left the address: go on from there.
    let there = git(dir, &["remote", "get-url", "origin"]).ok();
    let repo = match there.as_deref().map(github_repo) {
        Some(Some(repo)) => repo,
        Some(None) => bail!("it has a place already"),
        None => {
            if super::super::connectors::key_of("github", account).is_none() {
                bail!("note:github_connect:");
            }
            let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut name = plain_name(&folder);
            if name.is_empty() {
                name = format!("app-{}", project.id);
            }
            let made = github(account, reqwest::Method::POST, "/user/repos", Some(json!({"name": name, "private": true, "auto_init": false}))).map_err(|e| anyhow!("note:{}:{}", e.code, e.detail))?;
            if made["private"] != true {
                bail!("GitHub did not make it private");
            }
            let repo = typed_repo(&text_of(&made, "full_name")).context("GitHub did not say where it is")?;
            git(dir, &["remote", "add", "origin", &format!("https://github.com/{repo}.git")])?;
            repo
        }
    };
    let base = &project.base;
    git_remote(Some(dir), Some(&repo), account, &["push", "origin", &format!("refs/heads/{base}:refs/heads/{base}")], GIT_NETWORK).map_err(|e| anyhow!("note:push:{e}"))?;
    change(|b| {
        let p = b.project_mut(id)?;
        p.repo = Some(repo);
        p.has_remote = true;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{isolated, sh};
    use super::*;

    fn made(root: &Path, name: &str) -> (Project, Item) {
        let got = create(&json!({"text": "A page that adds two numbers\nand shows the sum", "name": name, "into": root.display().to_string(), "lang": "en"})).unwrap();
        let book = read().unwrap();
        (book.project(got["id"].as_str().unwrap()).unwrap().clone(), book.item(got["item"].as_str().unwrap()).unwrap().clone())
    }

    /// As an agent and the checks leave a finished goal.
    fn finished(project: &Project, item: &Item, file: &str, text: &str) -> Item {
        let (dir, branch, commit) = make_worktree(project, item).unwrap();
        std::fs::write(Path::new(&dir).join(file), text).unwrap();
        sh(Path::new(&dir), &["add", "-A"]);
        sh(Path::new(&dir), &["commit", "-q", "-m", "work"]);
        let head = sh(Path::new(&dir), &["rev-parse", "HEAD"]);
        update_item(&item.id, |i| {
            (i.worktree, i.branch, i.base_commit, i.head, i.status) = (dir, branch, commit, head, "branch".into());
            i.goal.as_mut().unwrap().state = "done".into();
        })
        .unwrap();
        read().unwrap().item(&item.id).unwrap().clone()
    }

    #[test]
    fn a_name_is_made_plain() {
        assert_eq!(plain_name("My  Budget App!"), "my-budget-app");
        assert_eq!(plain_name("../../etc"), "etc");
        assert_eq!(plain_name("记账"), "");
        assert_eq!(plain_name("记账 v2"), "v2");
    }

    #[test]
    fn a_few_words_become_a_project_with_a_first_commit_and_a_goal() {
        let (_env, root) = isolated();
        let (project, item) = made(root.path(), "Adder");
        let dir = root.path().join("adder");
        assert!(same_folder(&project.path, &dir.display().to_string()));
        assert_eq!((project.name.as_str(), project.base.as_str(), project.has_remote), ("Adder", "main", false));
        assert_eq!(sh(&dir, &["log", "--format=%s"]), "Begin");
        assert_eq!(sh(&dir, &["status", "--porcelain"]), "");
        let goal = item.goal.clone().unwrap();
        assert!(goal.fresh && !goal.unnamed && goal.state == "planning" && item.status == "queued");
        assert!(goal::plan_prompt(&project, &item).contains("Nothing is built yet"));
        // The same name again: nothing of the first is touched.
        let again = create(&json!({"text": "x", "name": "Adder", "into": root.path().display().to_string()}));
        assert!(again.unwrap_err().to_string().starts_with("exists:"));
        assert!(dir.join("README.md").is_file());
        assert!(create(&json!({"text": "  "})).is_err());
        assert!(create(&json!({"text": "x", "into": root.path().join("no").display().to_string()})).is_err());
        // Without a name, twice on one day.
        let (one, first) = made(root.path(), "");
        let (two, _) = made(root.path(), "");
        assert_ne!(one.path, two.path);
        assert!(first.goal.unwrap().unnamed);
        assert_eq!(one.name, "A page that adds two numbers");
    }

    #[test]
    fn finished_work_goes_into_the_folder_and_never_over_the_persons_own() {
        let (_env, root) = isolated();
        let (project, item) = made(root.path(), "adder");
        let dir = PathBuf::from(&project.path);
        let item = finished(&project, &item, "app.txt", "1\n");
        std::fs::write(dir.join("README.md"), "mine\n").unwrap();
        assert_eq!(take(&item.id).unwrap_err().to_string(), "unsaved_changes");
        assert_eq!(std::fs::read_to_string(dir.join("README.md")).unwrap(), "mine\n");
        sh(&dir, &["checkout", "-q", "--", "README.md"]);
        sh(&dir, &["checkout", "-q", "-b", "other"]);
        assert_eq!(take(&item.id).unwrap_err().to_string(), "not_on_base:main");
        sh(&dir, &["checkout", "-q", "main"]);
        std::fs::write(Path::new(&item.worktree).join("app.txt"), "2\n").unwrap();
        assert_eq!(take(&item.id).unwrap_err().to_string(), "changed_since_check");
        std::fs::write(Path::new(&item.worktree).join("app.txt"), "1\n").unwrap();
        // The person wrote the same file: said, and undone.
        std::fs::write(dir.join("app.txt"), "other\n").unwrap();
        sh(&dir, &["add", "-A"]);
        sh(&dir, &["commit", "-q", "-m", "mine"]);
        take(&item.id).unwrap();
        assert_eq!(sh(&dir, &["status", "--porcelain"]), "", "the person's folder is as it was");
        assert_eq!(std::fs::read_to_string(dir.join("app.txt")).unwrap().trim(), "other");
        let again = read().unwrap().item(&item.id).unwrap().clone();
        assert_eq!((again.status.as_str(), again.warns[0].code.as_str()), ("queued", "refit"));
        assert_eq!(again.base_commit, sh(&dir, &["rev-parse", "HEAD"]));
        let copy = Path::new(&item.worktree);
        assert!(std::fs::read_to_string(copy.join("app.txt")).unwrap().contains("<<<<<<<"));
        // Its agent settles it, and it is committed as ever.
        std::fs::write(copy.join("app.txt"), "1\n").unwrap();
        update_item(&item.id, |i| i.status = "checking".into()).unwrap();
        check::check_and_push(None, &item.id).unwrap();
        let item = read().unwrap().item(&item.id).unwrap().clone();
        assert_eq!((item.status.as_str(), item.holds.len()), ("branch", 0), "{:?} {:?}", item.holds, item.error);
        take(&item.id).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("app.txt")).unwrap().trim(), "1");
        let after = read().unwrap().item(&item.id).unwrap().clone();
        assert_eq!((after.status.as_str(), after.ended.as_str()), ("done", "merged"));
        assert!(!Path::new(&item.worktree).exists());
        assert!(take(&item.id).is_err(), "once");
        // The next piece of work begins from there.
        assert_eq!(newest_base(&project).unwrap(), item.head);
    }

    #[test]
    fn the_tests_of_new_software_are_found_once_it_has_some() {
        let (_env, root) = isolated();
        let (project, item) = made(root.path(), "adder");
        assert_eq!(project.test, "");
        let item = finished(&project, &item, "package.json", r#"{"scripts":{"test":"node --test"}}"#);
        learn_tests(&project, &item).unwrap();
        assert_eq!(read().unwrap().project(&project.id).unwrap().test, "npm test");
        change(|b| {
            b.project_mut(&project.id)?.test = "mine".into();
            Ok(())
        })
        .unwrap();
        learn_tests(&project, &item).unwrap();
        assert_eq!(read().unwrap().project(&project.id).unwrap().test, "mine", "what the person set stays");

        // Nothing in its files says how: what the plan said.
        let (project, item) = made(root.path(), "counter");
        let step = r#"{"title":"Count","what":"w","proof":"p","check":""}"#;
        update_item(&item.id, |i| (i.worktree, i.base_commit) = (project.path.clone(), "HEAD".into())).unwrap();
        goal::take_plan(&item.id, &format!(r#"{{"summary":"s","name":"Other","test":"python -m unittest","steps":[{step}]}}"#)).unwrap();
        assert_eq!(read().unwrap().project(&project.id).unwrap().name, "counter", "named by the person");
        let item = finished(&project, &item, "count.py", "x = 1\n");
        learn_tests(&project, &item).unwrap();
        assert_eq!(read().unwrap().project(&project.id).unwrap().test, "python -m unittest");
    }

    #[test]
    fn on_github_it_is_private_and_a_refusal_leaves_the_project_here() {
        let (_env, root) = isolated();
        let origin = root.path().join("origin.git");
        std::fs::create_dir_all(&origin).unwrap();
        sh(&origin, &["init", "--bare", "-q"]);
        // Never the real address: what is pushed ends in the folder above.
        let to = format!("url.file:///{}.insteadOf", origin.display().to_string().replace('\\', "/"));
        for (name, value) in [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", to.as_str()), ("GIT_CONFIG_VALUE_0", "https://github.com/acme/adder.git")] {
            std::env::set_var(name, value);
        }
        std::env::set_var("UNTERM_TEST_CONNECTOR_KEY", "k");
        let ask = |name: &str| create(&json!({"text": "Adds", "name": name, "into": root.path().display().to_string(), "github": true})).unwrap();
        let of = |made: &Value| read().unwrap().project(made["id"].as_str().unwrap()).unwrap().clone();

        let none = super::super::tests::github_says(vec![]);
        let made = ask("Refused");
        assert!(made["github_error"].as_str().unwrap().starts_with("note:github_refused:"), "{made}");
        assert!(!of(&made).has_remote && read().unwrap().items.len() == 1, "it goes on without");
        drop(none);

        let open = super::super::tests::github_says(vec![("/user/repos", json!({"full_name": "acme/adder", "private": false}))]);
        let made = ask("Open");
        assert!(made["github_error"].is_string() && !of(&made).has_remote);
        assert!(git(Path::new(&of(&made).path), &["remote", "get-url", "origin"]).is_err(), "nothing goes to one others can read");
        drop(open);

        let _server = super::super::tests::github_says(vec![("/user/repos", json!({"full_name": "acme/adder", "private": true}))]);
        let made = ask("Adder");
        assert!(made["github_error"].is_null(), "{made}");
        let project = of(&made);
        assert_eq!((project.repo.as_deref(), project.has_remote), (Some("acme/adder"), true));
        assert_eq!(sh(&origin, &["log", "--format=%s", "main"]), "Begin");
        assert!(newest_base(&project).is_ok(), "work begins from what is there");
        assert!(to_github(&project.id).is_err(), "once");
        for name in ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"] {
            std::env::remove_var(name);
        }
    }
}
