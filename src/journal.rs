//! Журнал действий: JSONL-файл в `~/.diskjanitor/journal.jsonl`.
//!
//! Журнал best-effort: если записать его не удалось, операция всё равно
//! выполняется, а пользователь получает предупреждение в stderr.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::human::escape_json;
use crate::scan::Category;

/// Путь журнала для заданного домашнего каталога.
pub fn path(root: &Path) -> PathBuf {
    root.join(".diskjanitor").join("journal.jsonl")
}

/// Записывает одно действие в журнал.
///
/// * `action` — `delete`, `move_to_trash` или `empty_trash`;
/// * `destination` — новое место для `move_to_trash`.
pub fn record(
    root: &Path,
    action: &str,
    category: Category,
    source: &Path,
    bytes: u64,
    destination: Option<&Path>,
) {
    let journal = path(root);
    let destination_json = match destination {
        Some(destination) => format!(
            ",\"destination\":\"{}\"",
            escape_json(&destination.display().to_string())
        ),
        None => String::new(),
    };
    let line = format!(
        "{{\"time\":{},\"action\":\"{}\",\"category\":\"{}\",\"path\":\"{}\",\"bytes\":{}{}}}\n",
        now_seconds(),
        escape_json(action),
        category.id(),
        escape_json(&source.display().to_string()),
        bytes,
        destination_json
    );

    if let Some(parent) = journal.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            warn(&journal, &error);
            return;
        }
    }
    match OpenOptions::new().create(true).append(true).open(&journal) {
        Ok(mut file) => {
            if let Err(error) = file.write_all(line.as_bytes()) {
                warn(&journal, &error);
            }
        }
        Err(error) => warn(&journal, &error),
    }
}

fn warn(journal: &Path, error: &std::io::Error) {
    eprintln!(
        "diskjanitor: не удалось записать журнал {}: {error}",
        journal.display()
    );
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
