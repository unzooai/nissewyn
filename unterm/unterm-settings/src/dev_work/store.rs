//! Partitioned persistence and in-memory cache for [`Book`].
//!
//! Legacy monolithic `dev_work.json` files are loaded transparently and
//! migrated on the first write so `dev_work.json` holds only metadata and
//! projects (`split: true`), while items (`dev_work/items/<id>.json`),
//! reports (`dev_work/reports.json`), talk (`dev_work/talk.json`), and
//! findings (`dev_work/findings.json`) live in their own files. Subsequent
//! `change()` calls write only the sections and item files that actually
//! changed, and `read()` serves from cache unless the state directory or
//! `dev_work.json` changed on disk.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::*;

const SPLIT_DIR: &str = "dev_work";
const ITEMS_DIR: &str = "items";
const ITEMS_ORDER: &str = "items_order.json";
const REPORTS_FILE: &str = "reports.json";
const TALK_FILE: &str = "talk.json";
const FINDINGS_FILE: &str = "findings.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BookMeta {
    #[serde(default)]
    split: bool,
    #[serde(default = "two")]
    max_running: usize,
    #[serde(default = "one")]
    max_per_project: usize,
    #[serde(default)]
    projects: Vec<Project>,
    #[serde(default)]
    worker: worker::Rules,
    #[serde(default)]
    tokens_per_day: u64,
    #[serde(default)]
    google_accepted: bool,
}

impl BookMeta {
    fn from_book(book: &Book) -> Self {
        Self {
            split: true,
            max_running: book.max_running,
            max_per_project: book.max_per_project,
            projects: book.projects.clone(),
            worker: book.worker.clone(),
            tokens_per_day: book.tokens_per_day,
            google_accepted: book.google_accepted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    std::fs::metadata(path).ok().map(|m| FileStamp {
        len: m.len(),
        modified: m.modified().ok(),
    })
}

struct Cached {
    path: PathBuf,
    stamp: Option<FileStamp>,
    was_split: bool,
    book: Book,
}

static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn split_dir(meta_path: &Path) -> PathBuf {
    meta_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(SPLIT_DIR)
}

fn item_file_name(id: &str) -> String {
    if !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        format!("{id}.json")
    } else {
        format!("hex_{}.json", hex::encode(id.as_bytes()))
    }
}

fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("{} cannot be read", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("state");
    let temp = path.with_file_name(format!(".{name}.{}.tmp", short_id()));
    std::fs::write(&temp, bytes)?;
    if let Err(e) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(e).with_context(|| path.display().to_string());
    }
    Ok(())
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

fn load_items(dir: &Path) -> Result<Vec<Item>> {
    let order: Vec<String> = read_json_or_default(&dir.join(ITEMS_ORDER))?;
    let items_dir = dir.join(ITEMS_DIR);
    let mut by_id: HashMap<String, Item> = HashMap::new();
    match std::fs::read_dir(&items_dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with('.') {
                    continue;
                }
                let text =
                    std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
                let item: Item = serde_json::from_str(&text)
                    .with_context(|| format!("{} cannot be read", path.display()))?;
                by_id.insert(item.id.clone(), item);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| items_dir.display().to_string()),
    }
    let mut items = Vec::with_capacity(by_id.len());
    for id in order {
        if let Some(item) = by_id.remove(&id) {
            items.push(item);
        }
    }
    // Preserve any item files not listed in items_order.json in deterministic order.
    let mut extras: Vec<Item> = by_id.into_values().collect();
    extras.sort_by(|a, b| a.id.cmp(&b.id));
    items.extend(extras);
    Ok(items)
}

fn load_from_disk(path: &Path) -> Result<(Book, bool)> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Book::default(), false)),
        Err(e) => return Err(e).with_context(|| path.display().to_string()),
    };
    let meta: BookMeta = serde_json::from_str(&text)
        .with_context(|| format!("{} cannot be read", path.display()))?;
    if !meta.split {
        // Legacy monolithic dev_work.json.
        let book: Book = serde_json::from_str(&text)
            .with_context(|| format!("{} cannot be read", path.display()))?;
        return Ok((book, false));
    }
    let dir = split_dir(path);
    let reports: Vec<Report> = read_json_or_default(&dir.join(REPORTS_FILE))?;
    let talk: Vec<talk::Said> = read_json_or_default(&dir.join(TALK_FILE))?;
    let findings: Vec<tidy::Finding> = read_json_or_default(&dir.join(FINDINGS_FILE))?;
    let items = load_items(&dir)?;
    Ok((
        Book {
            max_running: meta.max_running,
            max_per_project: meta.max_per_project,
            projects: meta.projects,
            reports,
            items,
            talk,
            findings,
            worker: meta.worker,
            tokens_per_day: meta.tokens_per_day,
            google_accepted: meta.google_accepted,
        },
        true,
    ))
}

fn current_locked(path: &Path) -> Result<(Book, bool)> {
    let stamp = file_stamp(path);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref() {
        if cached.path == path && cached.stamp == stamp {
            return Ok((cached.book.clone(), cached.was_split));
        }
    }
    let (book, was_split) = load_from_disk(path)?;
    *guard = Some(Cached {
        path: path.to_path_buf(),
        stamp,
        was_split,
        book: book.clone(),
    });
    Ok((book, was_split))
}

fn persist_diff(path: &Path, before: &Book, after: &Book, was_split: bool) -> Result<()> {
    let dir = split_dir(path);
    let items_dir = dir.join(ITEMS_DIR);

    // 1. Items: write only added/modified items, delete removed ones, update order if IDs changed.
    let before_items: HashMap<&str, &Item> =
        before.items.iter().map(|i| (i.id.as_str(), i)).collect();
    let after_ids: HashSet<&str> = after.items.iter().map(|i| i.id.as_str()).collect();
    for item in &after.items {
        let changed = !was_split
            || before_items
                .get(item.id.as_str())
                .is_none_or(|prev| *prev != item);
        if changed {
            write_json(&items_dir.join(item_file_name(&item.id)), item)?;
        }
    }
    for prev in &before.items {
        if !after_ids.contains(prev.id.as_str()) {
            let p = items_dir.join(item_file_name(&prev.id));
            let _ = std::fs::remove_file(p);
        }
    }
    let before_order: Vec<&str> = before.items.iter().map(|i| i.id.as_str()).collect();
    let after_order: Vec<&str> = after.items.iter().map(|i| i.id.as_str()).collect();
    if !was_split || before_order != after_order {
        write_json(&dir.join(ITEMS_ORDER), &after_order)?;
    }

    // 2. Large collections: write only when changed.
    if !was_split || before.reports != after.reports {
        write_json(&dir.join(REPORTS_FILE), &after.reports)?;
    }
    if !was_split || before.talk != after.talk {
        write_json(&dir.join(TALK_FILE), &after.talk)?;
    }
    if !was_split || before.findings != after.findings {
        write_json(&dir.join(FINDINGS_FILE), &after.findings)?;
    }

    // 3. Root metadata + projects: written last during migration so a crash
    //    mid-migration leaves the legacy dev_work.json intact.
    let before_meta = BookMeta::from_book(before);
    let after_meta = BookMeta::from_book(after);
    if !was_split || before_meta != after_meta {
        write_json(path, &after_meta)?;
    }
    Ok(())
}

pub(super) fn read() -> Result<Book> {
    let _guard = lock();
    let path = state(FILE)?;
    let (book, _) = current_locked(&path)?;
    Ok(book)
}

/// Change what is kept. Nothing slow happens inside.
pub(super) fn change<T>(f: impl FnOnce(&mut Book) -> Result<T>) -> Result<T> {
    let _guard = lock();
    let path = state(FILE)?;
    let (before, was_split) = current_locked(&path)?;
    let mut after = before.clone();
    let out = f(&mut after)?;
    if let Err(e) = persist_diff(&path, &before, &after, was_split) {
        // Reload from disk on next access in case of a partial write failure.
        *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Err(e);
    }
    let stamp = file_stamp(&path);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cached {
        path,
        stamp,
        was_split: true,
        book: after,
    });
    Ok(out)
}

#[cfg(test)]
pub(super) fn clear_cache() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::super::tests::isolated;
    use super::*;

    #[test]
    fn legacy_book_migrates_and_item_updates_do_not_rewrite_untouched_sections() {
        let (_env, _dir) = isolated();
        let meta_path = state(FILE).unwrap();
        std::fs::create_dir_all(meta_path.parent().unwrap()).unwrap();
        let legacy = Book {
            max_running: 3,
            projects: vec![Project {
                id: "p1".into(),
                name: "demo".into(),
                ..Project::default()
            }],
            reports: vec![Report {
                key: "issue-1".into(),
                project: "p1".into(),
                title: "t".into(),
                ..Report::default()
            }],
            items: vec![
                Item {
                    id: "a".into(),
                    project: "p1".into(),
                    status: "listed".into(),
                    ..Item::default()
                },
                Item {
                    id: "b".into(),
                    project: "p1".into(),
                    status: "listed".into(),
                    ..Item::default()
                },
            ],
            talk: vec![talk::Said {
                id: "s1".into(),
                project: "p1".into(),
                text: "hi".into(),
                ..talk::Said::default()
            }],
            findings: vec![tidy::Finding {
                id: "f1".into(),
                project: "p1".into(),
                kind: "issue".into(),
                ..tidy::Finding::default()
            }],
            ..Book::default()
        };
        std::fs::write(&meta_path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();
        clear_cache();

        let loaded = read().unwrap();
        assert_eq!(
            (loaded.max_running, loaded.items.len(), loaded.reports.len()),
            (3, 2, 1)
        );

        // First write migrates to partitioned storage.
        update_item("a", |i| i.worked = 10).unwrap();
        let dir = split_dir(&meta_path);
        let untouched = [
            meta_path.clone(),
            dir.join(REPORTS_FILE),
            dir.join(TALK_FILE),
            dir.join(FINDINGS_FILE),
            dir.join(ITEMS_ORDER),
            dir.join(ITEMS_DIR).join("b.json"),
        ];
        let old_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for p in &untouched {
            assert!(p.is_file(), "expected split file {}", p.display());
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old_time)
                .unwrap();
        }
        // Refresh cached meta stamp after pinning mtime for this test.
        clear_cache();
        assert_eq!(read().unwrap().item("a").unwrap().worked, 10);

        // Updating item "a" must rewrite only items/a.json.
        update_item("a", |i| i.worked = 42).unwrap();
        for p in &untouched {
            let mtime = std::fs::metadata(p).unwrap().modified().unwrap();
            assert_eq!(
                mtime,
                old_time,
                "{} should not have been rewritten",
                p.display()
            );
        }

        // Full reload from disk preserves every section and item order.
        clear_cache();
        let reloaded = read().unwrap();
        assert_eq!(reloaded.max_running, 3);
        assert_eq!(reloaded.projects[0].name, "demo");
        assert_eq!(reloaded.reports[0].key, "issue-1");
        assert_eq!(reloaded.talk[0].id, "s1");
        assert_eq!(reloaded.findings[0].id, "f1");
        let ids: Vec<&str> = reloaded.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(
            (
                reloaded.item("a").unwrap().worked,
                reloaded.item("b").unwrap().worked
            ),
            (42, 0)
        );
    }
}
