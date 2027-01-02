//! What an agent is told about a kind of project before it begins: a few
//! rules that hold for such projects everywhere, chosen by what was found in
//! its files. They come with the app and ask nobody.

use super::profile::Profile;
use super::*;

const RULES: &[(&str, &str)] = &[
    ("rust", "Rust: `cargo clippy` and `cargo fmt --check` are clean for what you touched. No unwrap on what comes from outside. Tests that change the environment or the working directory do not run beside others. Build in your own folder: with a build folder shared by several copies, cargo runs the tests of another copy and says they passed."),
    ("tauri", "Tauri: a command reachable from the page checks its own arguments. A change to what is installed is tried by installing over the version before, and by removing it."),
    ("node", "Node: use the package manager whose lock file is there, and commit the lock file with a dependency."),
    ("web", "Web page: it works with the keyboard, at 360 pixels and in a dark theme. Use logical sides (margin-inline-start), not left and right. No new dependency for what the platform does."),
    ("ios", "iOS: the shop's version and build number only go up. Say what a new permission is for in every language."),
    ("android", "Android: versionCode only goes up. A new permission needs a reason. Test on the oldest version it supports, as far as you can."),
    ("python", "Python: keep to the versions the project names, and to its formatter."),
    ("go", "Go: `go vet` and `gofmt` are clean for what you touched. Errors say what was being done."),
    ("mcp", "MCP server: a tool's name and arguments are a promise. Add, do not rename. Its description says what it changes."),
    ("cli", "Command line: an error goes to stderr with an exit code that is not 0. Output others read does not change its shape."),
    ("game", "Game: time comes from the frame's delta. Assets keep their licences beside them."),
];

/// The ways in the person chose for the project: for who plans, who writes
/// and who reviews alike.
pub(super) fn ways_in(profile: &Profile) -> Option<String> {
    let names: Vec<&str> = [("mcp", "an MCP server"), ("cli", "a command line"), ("api", "an API")]
        .iter()
        .filter(|(id, _)| profile.ways_in.iter().any(|w| w == id))
        .map(|(_, name)| *name)
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "This project is also used through {}: something people can newly do in it can be done there too, in the same change, with \
its description and a test. One that does not exist yet is work of its own: say that it is missing, do not build it on the side. It calls \
the same code as the interface and can do no more than it. It listens on this computer only and asks who is calling, unless the project \
says otherwise.",
            names.join(" and ")
        )
    })
}

fn repo_agent_docs(project_path: &str) -> Vec<String> {
    if project_path.is_empty() {
        return vec![];
    }
    let root = Path::new(project_path);
    let mut lines = Vec::new();
    let rules_dir = root.join(".agents/rules");
    if let Ok(entries) = std::fs::read_dir(&rules_dir) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|n| n.ends_with(".md"))
            .collect();
        names.sort();
        if !names.is_empty() {
            lines.push(format!(
                "- Follow the repository rules under `.agents/rules/` before coding or committing: {}.",
                names.into_iter().take(12).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let skills_dir = root.join(".agents/skills");
    if let Ok(entries) = std::fs::read_dir(&skills_dir) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().join("SKILL.md").is_file())
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        names.sort();
        if !names.is_empty() {
            lines.push(format!(
                "- Repository skills available under `.agents/skills/`: {}.",
                names.into_iter().take(12).collect::<Vec<_>>().join(", ")
            ));
        }
    }
    lines
}

pub(super) fn for_project(project: &Project, profile: &Profile) -> String {
    let mut out: Vec<String> = RULES.iter().filter(|(kind, _)| profile.kinds.iter().any(|k| k == kind)).map(|(_, rule)| format!("- {rule}")).collect();
    out.extend(repo_agent_docs(&project.path));
    if !profile.i18n.targets.is_empty() {
        out.push(format!(
            "- Words people see are kept in {} and {}: a word added or changed in one is changed in all of them.",
            profile.i18n.source,
            profile.i18n.targets.join(", ")
        ));
    }
    out.extend(ways_in(profile).map(|told| format!("- {told}")));
    let style = product::style(&project.id);
    if !style.is_empty() {
        out.push(format!("- How its pages look, as the person chose; what you add to a page looks like this too:\n{style}"));
    }
    let most = bounds::Size::of(project);
    let lines = if most.lines > 0 { format!(" and {} lines, added and removed together", most.lines) } else { String::new() };
    out.push(format!("- Change no more than {} files{lines}. If it takes more, stop and say what the parts would be.", most.files));
    for c in &profile.companions {
        out.push(format!("- {} depends on some of this ({}): say in your last reply what has to change there.", c.name, c.paths.join(", ")));
    }
    out.push("- If a tool of yours fails for want of permission, do not look for a way around it: say so and stop.".into());
    format!("\n\nFor this kind of project:\n{}", out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_gets_the_rules_of_its_kind_only() {
        let p = Profile { kinds: vec!["rust".into()], ..Profile::default() };
        let told = for_project(&Project { most_files: Some(7), most_lines: Some(90), ..Project::default() }, &p);
        assert!(told.contains("clippy") && told.contains("no more than 7 files and 90 lines") && !told.contains("versionCode"));
        assert!(!told.contains("also used through"), "nobody asked for it");
        let told = ways_in(&Profile { ways_in: vec!["api".into(), "mcp".into()], ..Profile::default() }).unwrap();
        assert!(told.contains("through an MCP server and an API:"), "{told}");
    }

    #[test]
    fn repo_agents_rules_and_skills_are_included() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".agents/rules")).unwrap();
        std::fs::write(dir.path().join(".agents/rules/quality-gate.md"), "# gate").unwrap();
        std::fs::create_dir_all(dir.path().join(".agents/skills/seo-geo")).unwrap();
        std::fs::write(dir.path().join(".agents/skills/seo-geo/SKILL.md"), "# skill").unwrap();
        let proj = Project { path: dir.path().display().to_string(), ..Project::default() };
        let told = for_project(&proj, &Profile::default());
        assert!(told.contains("quality-gate.md"), "{told}");
        assert!(told.contains("seo-geo"), "{told}");
    }
}
