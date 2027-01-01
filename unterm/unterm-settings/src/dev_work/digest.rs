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

    let waiting: Vec<&Item> = book.items.iter().filter(|i| i.status == "held").collect();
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
                reason.join("；")
            };
            out.push_str(&format!("- **[{}]** {}（已改 {} 个文件 — {}）\n", proj_name(&i.project), i.title, i.changed, why));
        }
        out.push('\n');
    }

    let delivered: Vec<&Item> = book
        .items
        .iter()
        .filter(|i| matches!(i.status.as_str(), "pr" | "done" | "branch"))
        .take(20)
        .collect();
    if !delivered.is_empty() {
        out.push_str(if zh { "## 已交付成果（草稿 PR / 已合并）\n\n" } else { "## Delivered Work (Draft PRs / Merged)\n\n" });
        for i in &delivered {
            let badge = match (i.status.as_str(), i.pr) {
                ("done", Some(n)) => format!("已合并 PR #{n}"),
                ("pr", Some(n)) => format!("草稿 PR #{n}"),
                ("done", None) => "已完成".into(),
                _ => "待放进项目".into(),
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
            out.push_str(&format!("- **[{}]** {}（`{}`，已改 {} 个文件）\n", proj_name(&i.project), i.title, i.status, i.changed));
        }
        out.push('\n');
    }

    out.push_str(if zh { "## 项目健康一览\n\n" } else { "## Project Overview\n\n" });
    for p in &book.projects {
        let listed = book.items.iter().filter(|i| i.project == p.id && i.status == "listed").count();
        let account = p.account.as_deref().unwrap_or("-");
        let qa = if p.functional_review == "on" { "双AI实测" } else if p.review == "on" { "代码Review" } else { "基础" };
        out.push_str(&format!("- **{}** (`@{account}` · {qa})：待选 {} 项\n", p.name, listed));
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
