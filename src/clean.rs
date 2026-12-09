//! Удаление кандидатов и перемещение «хвостов» в корзину с проверками
//! безопасности.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cli::Options;
use crate::human::{
    display_path, ensure_same_device_tree, escape_json, human, objects, pad, pad_left, safe_target,
    set_permissions_mode,
};
use crate::journal;
use crate::rules::{action_label, should_delete};
use crate::scan::{Candidate, Category};

pub fn run(root: &Path, candidates: &[Candidate], options: &Options) {
    let mut planned: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| should_delete(candidate, options))
        .collect();
    // Сначала очищаем корзину, затем кэши, затем перемещаем/удаляем хвосты:
    // так перемещённые в этом же запуске хвосты не будут сразу же стёрты
    // вместе с содержимым корзины.
    planned.sort_by_key(|candidate| order(candidate.category));

    let planned_bytes: u64 = planned.iter().map(|candidate| candidate.bytes).sum();
    let planned_moved_bytes: u64 = planned
        .iter()
        .filter(|candidate| is_move(candidate, options))
        .map(|candidate| candidate.bytes)
        .sum();
    let planned_moved_count = planned
        .iter()
        .filter(|candidate| is_move(candidate, options))
        .count();
    let planned_deleted_count = planned.len() - planned_moved_count;
    let planned_deleted_bytes = planned_bytes - planned_moved_bytes;

    if !options.yes {
        if options.json {
            let items: Vec<String> = planned
                .iter()
                .map(|candidate| {
                    format!(
                        "{{\"path\":\"{}\",\"category\":\"{}\",\"bytes\":{},\"action\":\"{}\"}}",
                        escape_json(&display_path(root, &candidate.path)),
                        candidate.category.id(),
                        candidate.bytes,
                        escape_json(action_label(candidate, options))
                    )
                })
                .collect();
            println!(
                "{{\"dry_run\":true,\"planned_count\":{},\"planned_bytes\":{},\"planned_deleted_count\":{},\"planned_deleted_bytes\":{},\"planned_moved_count\":{},\"planned_moved_bytes\":{},\"journal\":\"{}\",\"planned\":[{}]}}",
                planned.len(),
                planned_bytes,
                planned_deleted_count,
                planned_deleted_bytes,
                planned_moved_count,
                planned_moved_bytes,
                escape_json(&display_path(root, &journal::path(root))),
                items.join(",")
            );
            return;
        }
        if planned.is_empty() {
            println!("Нечего удалять с текущими флагами.");
            println!(
                "Посмотрите `sweepings scan` и добавьте нужные флаги: --leftovers, --all-caches, --trash."
            );
            return;
        }
        println!(
            "Пробный прогон: будет удалено {} {} ({}), перемещено в корзину {} {} ({}).",
            planned_deleted_count,
            objects(planned_deleted_count as u64),
            human(planned_deleted_bytes),
            planned_moved_count,
            objects(planned_moved_count as u64),
            human(planned_moved_bytes)
        );
        for candidate in &planned {
            println!(
                "  {}  {}  {}",
                pad(action_label(candidate, options), 12),
                pad_left(&human(candidate.bytes), 9),
                display_path(root, &candidate.path)
            );
        }
        println!("\nНичего не удалено. Для удаления добавьте --yes.");
        return;
    }

    let mut freed = 0u64;
    let mut moved_bytes = 0u64;
    let mut deleted: Vec<String> = Vec::new();
    let mut moved: Vec<(String, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for candidate in planned {
        if is_move(candidate, options) {
            match move_to_trash(root, candidate) {
                Ok(destination) => {
                    moved_bytes += candidate.bytes;
                    let source_display = display_path(root, &candidate.path);
                    let destination_display = display_path(root, &destination);
                    journal::record(
                        root,
                        "move_to_trash",
                        candidate.category,
                        &candidate.path,
                        candidate.bytes,
                        Some(&destination),
                    );
                    moved.push((source_display, destination_display));
                }
                Err(error) => errors.push(error),
            }
        } else {
            match remove_candidate(root, candidate) {
                Ok(bytes) => {
                    freed += bytes;
                    let action = if candidate.category == Category::Trash
                        && candidate.path == root.join(".Trash")
                    {
                        "empty_trash"
                    } else {
                        "delete"
                    };
                    journal::record(
                        root,
                        action,
                        candidate.category,
                        &candidate.path,
                        bytes,
                        None,
                    );
                    deleted.push(display_path(root, &candidate.path));
                }
                Err(error) => errors.push(error),
            }
        }
    }

    if options.json {
        let deleted_json: Vec<String> = deleted
            .iter()
            .map(|path| format!("\"{}\"", escape_json(path)))
            .collect();
        let moved_json: Vec<String> = moved
            .iter()
            .map(|(source, destination)| {
                format!(
                    "{{\"path\":\"{}\",\"trash\":\"{}\"}}",
                    escape_json(source),
                    escape_json(destination)
                )
            })
            .collect();
        let errors_json: Vec<String> = errors
            .iter()
            .map(|error| format!("\"{}\"", escape_json(error)))
            .collect();
        println!(
            "{{\"dry_run\":false,\"deleted_count\":{},\"moved_count\":{},\"freed_bytes\":{},\"moved_bytes\":{},\"journal\":\"{}\",\"deleted\":[{}],\"moved\":[{}],\"errors\":[{}]}}",
            deleted.len(),
            moved.len(),
            freed,
            moved_bytes,
            escape_json(&display_path(root, &journal::path(root))),
            deleted_json.join(","),
            moved_json.join(","),
            errors_json.join(",")
        );
        if !errors.is_empty() {
            std::process::exit(1);
        }
        return;
    }

    println!(
        "Удалено: {} {}, освобождено {}.",
        deleted.len(),
        objects(deleted.len() as u64),
        human(freed)
    );
    for path in &deleted {
        println!("  - {path}");
    }
    if !moved.is_empty() {
        println!(
            "Перемещено в корзину: {} {}, {} (место освободится после `sweepings clean --trash --yes`).",
            moved.len(),
            objects(moved.len() as u64),
            human(moved_bytes)
        );
        for (source, destination) in &moved {
            println!("  {source} -> {destination}");
        }
    }
    if !deleted.is_empty() || !moved.is_empty() {
        println!("Журнал: {}", display_path(root, &journal::path(root)));
    }
    if !errors.is_empty() {
        eprintln!("\nОшибки ({}):", errors.len());
        for error in errors {
            eprintln!("  ! {error}");
        }
        std::process::exit(1);
    }
}

/// Хвосты по умолчанию перемещаются в корзину, а не удаляются безвозвратно.
fn is_move(candidate: &Candidate, options: &Options) -> bool {
    candidate.category == Category::Leftover && !options.permanent
}

fn order(category: Category) -> u8 {
    match category {
        Category::Trash => 0,
        Category::Cache => 1,
        Category::Leftover => 2,
    }
}

fn remove_candidate(root: &Path, candidate: &Candidate) -> Result<u64, String> {
    safe_target(root, &candidate.path)?;
    // Свежая проверка: том мог появиться внутри после сканирования.
    ensure_same_device_tree(root, &candidate.path)?;
    if candidate.category == Category::Trash && candidate.path == root.join(".Trash") {
        empty_directory(&candidate.path)?;
        return Ok(candidate.bytes);
    }
    let metadata = fs::symlink_metadata(&candidate.path)
        .map_err(|error| format!("{}: {error}", candidate.path.display()))?;
    if metadata.is_dir() {
        fs::remove_dir_all(&candidate.path)
    } else {
        fs::remove_file(&candidate.path)
    }
    .map_err(|error| format!("{}: {error}", candidate.path.display()))?;
    Ok(candidate.bytes)
}

fn move_to_trash(root: &Path, candidate: &Candidate) -> Result<PathBuf, String> {
    safe_target(root, &candidate.path)?;
    ensure_same_device_tree(root, &candidate.path)?;
    let trash = ensure_trash(root)?;
    let destination = unique_destination(&trash, &candidate.path)?;
    fs::rename(&candidate.path, &destination).map_err(|error| {
        format!(
            "{} -> {}: {error}",
            candidate.path.display(),
            destination.display()
        )
    })?;
    Ok(destination)
}

fn ensure_trash(root: &Path) -> Result<PathBuf, String> {
    let trash = root.join(".Trash");
    match fs::symlink_metadata(&trash) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(format!(
                    "отказ: ~/.Trash — символическая ссылка ({})",
                    trash.display()
                ));
            }
            if !metadata.is_dir() {
                return Err(format!("{}: не каталог", trash.display()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&trash).map_err(|error| format!("{}: {error}", trash.display()))?;
            // Системная корзина macOS обычно 0700; не делаем созданную нами
            // корзину доступной другим пользователям.
            set_permissions_mode(&trash, 0o700);
        }
        Err(error) => return Err(format!("{}: {error}", trash.display())),
    }

    let canonical =
        fs::canonicalize(&trash).map_err(|error| format!("{}: {error}", trash.display()))?;
    let canonical_root =
        fs::canonicalize(root).map_err(|error| format!("{}: {error}", root.display()))?;
    if canonical != canonical_root.join(".Trash") {
        return Err(format!(
            "отказ: ~/.Trash ведёт в другое место ({})",
            trash.display()
        ));
    }
    Ok(canonical)
}

fn unique_destination(trash: &Path, source: &Path) -> Result<PathBuf, String> {
    let name = source
        .file_name()
        .ok_or_else(|| format!("{}: не удалось получить имя", source.display()))?;
    let mut destination = trash.join(name);
    let mut counter = 1u32;
    while fs::symlink_metadata(&destination).is_ok() {
        if counter > 10_000 {
            return Err(format!(
                "{}: слишком много одноимённых объектов в корзине",
                source.display()
            ));
        }
        let mut candidate_name = name.to_os_string();
        candidate_name.push(format!(" ({counter})"));
        destination = trash.join(candidate_name);
        counter += 1;
    }
    Ok(destination)
}

/// Очищает каталог, удаляя его содержимое, но оставляя сам каталог.
fn empty_directory(path: &Path) -> Result<(), String> {
    let entries = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    for entry in entries.flatten() {
        let entry_path = entry.path();
        let meta = match fs::symlink_metadata(&entry_path) {
            Ok(meta) => meta,
            Err(error) => return Err(format!("{}: {error}", entry_path.display())),
        };
        let result = if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&entry_path)
        } else {
            fs::remove_file(&entry_path)
        };
        result.map_err(|error| format!("{}: {error}", entry_path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::SystemTime;

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sweepings-clean-{tag}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_candidate(category: Category, permanent: bool) -> (Candidate, Options) {
        let candidate = Candidate {
            path: PathBuf::from("/tmp/x"),
            category,
            safe: false,
            foreign_mount: false,
            bytes: 10,
            modified: None,
            note: String::new(),
        };
        let options = Options {
            permanent,
            ..Options::default()
        };
        (candidate, options)
    }

    #[test]
    fn leftovers_move_by_default() {
        let (item, options) = make_candidate(Category::Leftover, false);
        assert!(is_move(&item, &options));
        let (item, options) = make_candidate(Category::Leftover, true);
        assert!(!is_move(&item, &options));
        let (item, options) = make_candidate(Category::Cache, false);
        assert!(!is_move(&item, &options));
    }

    #[test]
    fn unique_destination_uses_suffix() {
        let root = temp_dir("dest");
        let trash = root.join(".Trash");
        fs::create_dir(&trash).unwrap();
        let source = root.join("GoneAppZz");
        fs::create_dir(&source).unwrap();
        fs::create_dir(trash.join("GoneAppZz")).unwrap();

        let destination = unique_destination(&trash, &source).unwrap();
        assert_eq!(destination, trash.join("GoneAppZz (1)"));

        fs::remove_dir_all(&root).unwrap();
    }
}
