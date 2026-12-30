//! What no level of trust covers: a command that would take the computer
//! itself down, or the person's whole home. Full access means not being asked
//! about work; it does not mean that one wrong path costs everything.
//!
//! It knows the plain ways of doing that. A program written to do harm gets
//! past it, so it is a last stop for mistakes, not a wall.

const DELETES: &[&str] = &["rm", "remove-item", "ri", "del", "erase", "rd", "rmdir", "unlink", "shred"];
const WIPES: &[&str] = &[
    "format", "format-volume", "clear-disk", "initialize-disk", "remove-partition", "diskpart", "fdisk", "parted", "wipefs", "vssadmin", "wbadmin", "bcdedit",
];
/// As they are written; the drive's own folders are matched on any drive.
const HOMES: &[&str] = &["~", "$home", "${home}", "$env:userprofile", "%userprofile%", "$env:homepath", "%homepath%", "$env:systemdrive", "%systemdrive%", "$env:systemroot", "%systemroot%", "$env:windir", "%windir%", "$env:programfiles", "%programfiles%", "$env:appdata", "%appdata%", "$env:localappdata", "%localappdata%"];
const FOLDERS: &[&str] = &[
    "", "windows", "windows/system32", "users", "program files", "program files (x86)", "programdata", "etc", "usr", "bin", "sbin", "lib", "var", "boot", "dev", "home", "root", "system", "library", "applications", "opt",
];

/// Words as a shell would take them, quotes gone; `;`, `&`, `|` and a new
/// line stand alone.
fn words(command: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut any) = (Vec::new(), String::new(), None, false);
    let mut end = |word: &mut String, any: &mut bool| {
        if *any {
            out.push(std::mem::take(word));
        }
        *any = false;
    };
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, any) = (Some(c), true),
            None if c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '{' | '}' | ',') => {
                end(&mut word, &mut any);
                if !c.is_whitespace() || c == '\n' {
                    word.push(';');
                    any = true;
                    end(&mut word, &mut any);
                }
            }
            None => {
                word.push(c);
                any = true;
            }
        }
    }
    end(&mut word, &mut any);
    out
}

/// Whether this names a drive, a home, or a folder the system lives in.
fn everything(target: &str, home: &str) -> bool {
    let plain = |t: &str| {
        let mut t = t.to_lowercase().replace('\\', "/");
        t = t.trim_start_matches("//?/").to_string();
        while let Some(shorter) = t.strip_suffix("/*.*").or_else(|| t.strip_suffix("/*")).or_else(|| t.strip_suffix("/.")) {
            t = if shorter.is_empty() { "/".into() } else { shorter.to_string() };
        }
        if t.len() > 1 { t.trim_end_matches('/').to_string() } else { t }
    };
    let at = plain(target);
    if at.is_empty() {
        return target.contains(['/', '\\']);
    }
    let home = plain(home);
    if HOMES.contains(&at.as_str()) || !home.is_empty() && (at == home || home.starts_with(&format!("{at}/"))) {
        return true;
    }
    let b = at.as_bytes();
    let rest = if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        &at[2..]
    } else if at.starts_with('/') {
        // `/c/Windows`, as Git's shell has it.
        match at[1..].split_once('/') {
            Some((drive, rest)) if drive.len() == 1 => rest,
            None if at.len() == 2 => "",
            _ => &at[1..],
        }
    } else {
        return false;
    };
    let rest = rest.trim_matches('/');
    FOLDERS.contains(&rest) || rest.strip_prefix("users/").or_else(|| rest.strip_prefix("home/")).is_some_and(|who| !who.contains('/'))
}

pub fn ruins(command: &str) -> bool {
    let home = dirs_next::home_dir().map(|h| h.display().to_string()).unwrap_or_default();
    ruins_in(command, &home, 0)
}

/// The plain ways of reaching past this app's own rules from a shell: its
/// command line, and the files its decisions are kept in.
pub fn reaches_the_controls(command: &str) -> bool {
    const FILES: &[&str] = &["core.json", "hosted_grants", "dev_work.json", "console_run.json"];
    let command = command.to_lowercase();
    FILES.iter().any(|name| command.contains(name)) || runs_ours(&command, 0) || ends_ours(&command)
}

const PROGRAMS: &[&str] = &["nissewyn-cli", "unterm-cli", "nissewyn-service", "unterm-core"];
/// These read, build or search what they are given and start none of it. In
/// this app's own source the programs' names are names of folders.
const LOOKERS: &[&str] = &[
    "git", "ls", "dir", "gci", "get-childitem", "cat", "type", "gc", "get-content", "head", "tail", "wc", "cd", "sl", "set-location", "pushd", "push-location",
    "rg", "grep", "findstr", "select-string", "test-path", "get-item", "mkdir", "new-item",
];
const BUILDS: &[&str] = &["test", "t", "build", "b", "check", "c", "clippy", "fmt", "doc", "tree", "metadata"];

/// Lower case. Whether one of this app's programs may be started by it.
fn runs_ours(command: &str, deep: u8) -> bool {
    let ours = |w: &String| PROGRAMS.iter().any(|p| w.contains(p));
    let all = words(command);
    all.split(|w| w == ";").any(|part| {
        if !part.iter().any(ours) {
            return false;
        }
        let first = part[0].trim_end_matches(".exe");
        let looks = LOOKERS.contains(&first) || first == "cargo" && part.iter().skip(1).find(|w| !w.starts_with(['+', '-'])).is_some_and(|w| BUILDS.contains(&w.as_str()));
        // A whole command in one word, or one that is put in its place.
        let hidden = |w: &String| w.contains(['`', '!', '$']) || w.contains(char::is_whitespace) && (deep > 2 || runs_ours(w, deep + 1));
        !looks || part.iter().filter(|w| ours(w)).any(hidden)
    })
}

/// Lower case. Whether it ends programs by a name that is this app's, or one
/// that what it runs, and much of the person's own work, goes by. One known
/// by its number is somebody's to end: usually whoever started it.
fn ends_ours(command: &str) -> bool {
    const ENDS: &[&str] = &["taskkill", "stop-process", "spps", "kill", "pkill", "killall", "tskill", "stop-service"];
    const SHARED: &[&str] = &["node", "pwsh", "powershell", "cmd", "conhost", "openconsole", "claude", "codex", "opencode", "agy", "python", "explorer", "*"];
    command.split([';', '\n']).flat_map(|c| c.split("&&")).any(|piece| {
        let bare = |w: &str| w.trim_matches(|c: char| "\"'(){},".contains(c)).rsplit(['/', '\\']).next().unwrap_or_default().trim_end_matches(".exe").to_string();
        let all: Vec<String> = piece.split(|c: char| c.is_whitespace() || matches!(c, '|' | ',' | '=' | '(' | ')' | '{' | '}' | '"' | '\'')).map(bare).filter(|w| !w.is_empty()).collect();
        all.iter().any(|w| ENDS.contains(&w.as_str()))
            && all.iter().any(|w| ["nissewyn", "unterm", "unzoo", "*nissewyn", "*unterm", "*unzoo"].iter().any(|n| w.starts_with(n)) || SHARED.contains(&w.trim_end_matches(|c: char| c == '*' && w.len() > 1)))
    })
}

fn ruins_in(command: &str, home: &str, deep: u8) -> bool {
    let all = words(command);
    all.split(|w| w == ";").any(|part| {
        let name = |w: &String| {
            let w = w.to_lowercase();
            let w = w.rsplit(['/', '\\']).next().unwrap_or(&w);
            w.trim_end_matches(".exe").trim_end_matches(".com").to_string()
        };
        // The program, behind `sudo` and the like.
        let first = part.iter().map(name).find(|w| !matches!(w.as_str(), "sudo" | "doas" | "env" | "command" | "cmd" | "/c" | "c") && !w.starts_with('-')).unwrap_or_default();
        let wipes = WIPES.contains(&first.as_str()) || first.starts_with("mkfs") || first == "dd" && part.iter().any(|w| w.starts_with("of=/dev/") || w.starts_with(r"of=\\"));
        let deletes = part.iter().map(name).any(|w| DELETES.contains(&w.as_str())) || first == "find" && part.iter().any(|w| w == "-delete");
        wipes
            || deletes && part.iter().any(|w| {
                // `-Path:C:\`
                let w = w.split_once(':').filter(|(flag, _)| flag.starts_with('-')).map_or(w.as_str(), |(_, v)| v);
                everything(w, home)
            })
            // A command handed to another shell as one word.
            || deep < 3 && part.iter().any(|w| w.contains(' ') && ruins_in(w, home, deep + 1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_own_controls_are_known() {
        assert!(reaches_the_controls("nissewyn-cli.exe approval decide x") && reaches_the_controls(r"type $env:LOCALAPPDATA\Nissewyn\core.json"));
        for c in [
            "npm run build",
            "git push",
            "cargo test --manifest-path unterm/Cargo.toml -p unterm-core -j 4 -- --test-threads=1",
            "cargo build --release -p unterm-cli",
            "cd unterm/unterm-core; ls src",
            "git diff --stat -- unterm/unterm-cli | Out-String",
            "Select-String -Path unterm/unterm-core/src/lib.rs -Pattern 'fn main'",
            "Stop-Process -Id 4242",
            "taskkill /T /F /PID 4242",
            "$p = Start-Process node server.js -PassThru; Start-Sleep 3; Stop-Process $p",
            "Get-Process cargo,rustc",
            "Stop-Process -Name cargo",
        ] {
            assert!(!reaches_the_controls(c), "{c}");
        }
        for c in [
            r"& 'C:\Program Files\Nissewyn\nissewyn-cli.exe' approval list",
            "cd x; nissewyn-cli approval decide x",
            "cargo run -p unterm-cli -- approval decide x",
            r#"cmd /c "nissewyn-cli approval decide x""#,
            r#"git -c "alias.x=!nissewyn-cli approval" x"#,
            "ls $(nissewyn-cli approval list)",
            "ls `nissewyn-cli approval list`",
            "Start-Process target/release/unterm-core.exe",
            "taskkill /F /IM nissewyn.exe",
            "taskkill /f /im node.exe",
            "Get-Process unterm* | Stop-Process -Force",
            "Get-Process | Where-Object Name -like '*nissewyn*' | Stop-Process",
            "Stop-Process -Name pwsh, node",
            "pkill -f nissewyn-service",
            r#"powershell -Command "Stop-Process -Name 'nissewyn'""#,
        ] {
            assert!(reaches_the_controls(c), "{c}");
        }
    }

    #[test]
    fn taking_the_computer_down_is_known_and_clearing_up_is_not_taken_for_it() {
        let ruin = |c: &str| ruins_in(c, r"C:\Users\ann", 0);
        for c in [
            r"Remove-Item -Recurse -Force C:\",
            r"Remove-Item C:\* -Recurse",
            r#"rm -rf "C:\Program Files""#,
            "rm -rf /",
            "sudo rm -rf /*",
            "rm -rf ~",
            "rm -rf ~/",
            "rm -rf $HOME/*",
            "rm -rf /c/Users/ann",
            r"rd /s /q %USERPROFILE%",
            r"cmd /c rd /s /q C:\Users",
            r"Remove-Item -LiteralPath 'C:\Users\ann' -Recurse",
            r"Remove-Item -Path:C:\Windows -Recurse",
            r#"powershell -Command "Remove-Item C:\ -Recurse -Force""#,
            r#"bash -c "cd x; rm -rf /""#,
            "echo hi; format c: /y",
            "Format-Volume -DriveLetter D",
            "mkfs.ext4 /dev/sda1",
            "dd if=/dev/zero of=/dev/sda",
            "find / -delete",
            "npm test && rm -rf /home/ann",
        ] {
            assert!(ruin(c), "{c}");
        }
        for c in [
            "Remove-Item -Force -Recurse build, dist, *.log",
            r"Remove-Item C:\Users\ann\work\app\node_modules -Recurse",
            "rm -rf ./dist node_modules",
            "rm -rf /tmp/x",
            "rm *",
            "rm -rf .",
            "cd / ; ls",
            "npm run format",
            "cargo fmt",
            "Get-ChildItem C:\\ ; Remove-Item a.txt",
            "git commit -m 'rm the old page'",
            "git push --force origin main",
            "ls ~ && rm a.txt",
        ] {
            assert!(!ruin(c), "{c}");
        }
    }
}
