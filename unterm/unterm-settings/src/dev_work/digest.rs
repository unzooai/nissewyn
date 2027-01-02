//! Daily Markdown report across all projects, written in plain language for
//! non-technical users and saved under `<state>/dev/reports/YYYY-MM-DD.md`.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::*;

fn report_path(day: &str) -> Result<PathBuf> {
    Ok(state("dev/reports")?.join(format!("{day}.md")))
}

/// Build a plain-language Markdown summary of today's activity across all projects.
pub(super) fn render(book: &Book, day: &str) -> String {
    let zh = book.projects.iter().any(|p| p.lang == "zh") || book.projects.is_empty();
    let digest = worker::digest(book);
    let done = digest["done"].as_u64().unwrap_or(0);
    let held = digest["held"].as_u64().unwrap_or(0);
    let failed = digest["failed"].as_u64().unwrap_or(0);
    let tokens = digest["tokens"].as_u64().unwrap_or(0);

    let mut out = String::new();
    if zh {
        out.push_str(&format!("# 小尼每日工作日报（{day}）\n\n"));
        out.push_str(&format!(
            "- **托管项目**：{} 个\n- **今日已完成**：{} 项\n- **等你确认/拍板**：{} 项\n- **遇到问题**：{} 项\n- **今日消耗 Token**：{}\n\n",
            book.projects.len(),
            done,
            held,
            failed,
            tokens
        ));
    } else {
        out.push_str(&format!("# Nissewyn Daily Report ({day})\n\n"));
        out.push_str(&format!(
            "- **Projects managed**: {}\n- **Completed today**: {}\n- **Waiting for you**: {}\n- **Failed**: {}\n- **Tokens used**: {}\n\n",
            book.projects.len(),
            done,
            held,
            failed,
            tokens
        ));
    }

    let proj_name = |pid: &str| -> String {
        book.projects
            .iter()
            .find(|p| p.id == pid)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| pid.to_string())
    };

    let waiting: Vec<&Item> = book.items.iter().filter(|i| i.status == "held" && !design::drawing(i)).collect();
    if !waiting.is_empty() {
        out.push_str(if zh { "## 需要你点一下（等你拍板）\n\n" } else { "## Waiting for Your Decision\n\n" });
        for i in &waiting {
            let reason: Vec<String> = i
                .holds
                .iter()
                .map(|h| if h.detail.is_empty() { h.code.clone() } else { format!("{}: {}", h.code, clip(&h.detail, 80)) })
                .collect();
            let why = if reason.is_empty() {
                if zh { "请打开查看改动".into() } else { "Please review changes".into() }
            } else {
                reason.join(if zh { "；" } else { "; " })
            };
            let (name, title, n) = (proj_name(&i.project), &i.title, i.changed);
            out.push_str(&if zh { format!("- **[{name}]** {title}（已改 {n} 个文件 — {why}）\n") } else { format!("- **[{name}]** {title} ({n} files changed: {why})\n") });
        }
        out.push('\n');
    }

    let delivered: Vec<&Item> = book
        .items
        .iter()
        .filter(|i| matches!(i.status.as_str(), "pr" | "done" | "branch"))
        .filter(|i| time(&i.updated_at).is_some_and(|t| t.to_utc() > chrono::Utc::now() - chrono::Duration::hours(24)))
        .take(20)
        .collect();
    if !delivered.is_empty() {
        out.push_str(if zh { "## 已交付成果（草稿 PR / 已合并）\n\n" } else { "## Delivered Work (Draft PRs / Merged)\n\n" });
        for i in &delivered {
            let badge = match (i.status.as_str(), i.pr) {
                ("done", Some(n)) if zh => format!("已合并 PR #{n}"),
                ("done", Some(n)) => format!("merged PR #{n}"),
                ("pr", Some(n)) if zh => format!("草稿 PR #{n}"),
                ("pr", Some(n)) => format!("draft PR #{n}"),
                ("done", None) => if zh { "已完成" } else { "done" }.into(),
                _ => if zh { "待放进项目" } else { "to be put in the project" }.into(),
            };
            out.push_str(&format!("- **[{}]** {} — `{badge}`\n", proj_name(&i.project), i.title));
        }
        out.push('\n');
    }

    let running: Vec<&Item> = book
        .items
        .iter()
        .filter(|i| matches!(i.status.as_str(), "working" | "checking" | "queued"))
        .take(20)
        .collect();
    if !running.is_empty() {
        out.push_str(if zh { "## 正在进行 / 排队中\n\n" } else { "## In Progress / Queued\n\n" });
        for i in &running {
            let (name, title, n, at) = (proj_name(&i.project), &i.title, i.changed, &i.status);
            out.push_str(&if zh { format!("- **[{name}]** {title}（`{at}`，已改 {n} 个文件）\n") } else { format!("- **[{name}]** {title} (`{at}`, {n} files changed)\n") });
        }
        out.push('\n');
    }

    out.push_str(if zh { "## 项目健康一览\n\n" } else { "## Project Overview\n\n" });
    for p in &book.projects {
        let listed = book.items.iter().filter(|i| i.project == p.id && i.status == "listed").count();
        let account = p.account.as_deref().unwrap_or("-");
        let qa = match (p.functional_review == "on", p.review == "on", zh) {
            (true, _, true) => "双AI实测",
            (true, _, false) => "tried out by a second AI",
            (_, true, true) => "代码Review",
            (_, true, false) => "code review",
            (_, _, true) => "基础",
            _ => "basic",
        };
        out.push_str(&if zh { format!("- **{}** (`@{account}` · {qa})：待选 {listed} 项\n", p.name) } else { format!("- **{}** (`@{account}`, {qa}): {listed} in the list\n", p.name) });
    }
    out
}

/// Generate and persist today's daily Markdown report.
pub(super) fn generate_today() -> Result<Value> {
    let book = read()?;
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let markdown = render(&book, &day);
    let path = report_path(&day)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("creating reports directory")?;
    }
    std::fs::write(&path, &markdown).context("writing daily report")?;
    Ok(json!({
        "day": day,
        "path": path.display().to_string(),
        "markdown": markdown,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_markdown_report_summarizes_projects_and_holds() {
        let (_env, _root) = super::super::tests::isolated();
        change(|b| {
            b.projects.push(Project {
                id: "p1".into(),
                name: "solomd".into(),
                account: Some("zhitongblog".into()),
                lang: "zh".into(),
                review: "on".into(),
                functional_review: "on".into(),
                ..Project::default()
            });
            b.items.push(Item {
                id: "i1".into(),
                project: "p1".into(),
                title: "Fix math block".into(),
                status: "pr".into(),
                pr: Some(1028),
                updated_at: now(),
                ..Item::default()
            });
            b.items.push(Item {
                id: "i2".into(),
                project: "p1".into(),
                title: "Batch fix 5 bugs".into(),
                status: "held".into(),
                changed: 13,
                holds: vec![note("qa", "button did not open")],
                ..Item::default()
            });
            Ok(())
        })
        .unwrap();
        let res = generate_today().unwrap();
        let md = res["markdown"].as_str().unwrap();
        assert!(md.contains("小尼每日工作日报"), "{md}");
        assert!(md.contains("草稿 PR #1028"), "{md}");
        assert!(md.contains("Batch fix 5 bugs"), "{md}");
        assert!(md.contains("双AI实测"), "{md}");
        assert!(Path::new(res["path"].as_str().unwrap()).is_file());
    }
}
