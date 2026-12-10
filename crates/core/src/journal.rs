//! Журнал действий: JSONL-файл в `~/.sweepings/journal.jsonl`.
//!
//! Журнал best-effort: если записать его не удалось, операция всё равно
//! выполняется, а пользователь получает предупреждение в stderr.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::human::{escape_json, set_permissions_mode};
use crate::scan::Category;

/// Путь журнала для заданного домашнего каталога.
pub fn path(root: &Path) -> PathBuf {
    root.join(".sweepings").join("journal.jsonl")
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
        "{{\"schema_version\":{},\"time\":{},\"action\":\"{}\",\"category\":\"{}\",\"path\":\"{}\",\"bytes\":{}{}}}\n",
        crate::JSON_SCHEMA_VERSION,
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
        if is_symlink(parent) {
            warn_message(&journal, "каталог журнала — символическая ссылка");
            return;
        }
        // Журнал содержит пути и размеры; каталог и файл не должны быть
        // доступны другим пользователям.
        set_permissions_mode(parent, 0o700);
    }
    if is_symlink(&journal) {
        warn_message(&journal, "файл журнала — символическая ссылка");
        return;
    }
    match OpenOptions::new().create(true).append(true).open(&journal) {
        Ok(mut file) => {
            set_permissions_mode(&journal, 0o600);
            if let Err(error) = file.write_all(line.as_bytes()) {
                warn(&journal, &error);
            }
        }
        Err(error) => warn(&journal, &error),
    }
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false)
}

fn warn(journal: &Path, error: &std::io::Error) {
    warn_message(journal, &error.to_string());
}

fn warn_message(journal: &Path, message: &str) {
    eprintln!(
        "sweepings: не удалось записать журнал {}: {message}",
        journal.display()
    );
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
