//! Планирование и выполнение удаления/переноса «хвостов» в корзину.
//!
//! Слой не печатает пользовательский вывод и не завершает процесс: результат
//! возвращается вызывающему (CLI или GUI).

use std::fs;
use std::path::{Path, PathBuf};

use crate::human::{ensure_same_device_tree, safe_target, set_permissions_mode};
use crate::journal;
use crate::options::Options;
use crate::rules::should_delete;
use crate::scan::{Candidate, Category};

/// Результат выполнения плана.
#[derive(Debug, Default)]
pub struct Execution {
    pub deleted: Vec<PathBuf>,
    pub moved: Vec<(PathBuf, PathBuf)>,
    pub freed_bytes: u64,
    pub moved_bytes: u64,
    pub errors: Vec<String>,
}

impl Execution {
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Отбирает кандидатов по флагам и сортирует: корзина → кэши → хвосты.
///
/// Порядок важен: перемещённый в корзину хвост не должен быть сразу же
/// стёрт при `--trash` в том же запуске.
pub fn plan<'a>(candidates: &'a [Candidate], options: &Options) -> Vec<&'a Candidate> {
    let mut planned: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| should_delete(candidate, options))
        .collect();
    planned.sort_by_key(|candidate| order(candidate.category));
    planned
}

/// Выполняет план и возвращает результат; ошибки не прерывают остальные
/// операции, а накапливаются в [`Execution::errors`].
pub fn execute(root: &Path, planned: &[&Candidate], options: &Options) -> Execution {
    let mut result = Execution::default();
    for candidate in planned.iter().copied() {
        if is_move(candidate, options) {
            match move_to_trash(root, candidate) {
                Ok(destination) => {
                    result.moved_bytes += candidate.bytes;
                    journal::record(
                        root,
                        "move_to_trash",
                        candidate.category,
                        &candidate.path,
                        candidate.bytes,
                        Some(&destination),
                    );
                    result.moved.push((candidate.path.clone(), destination));
                }
                Err(error) => result.errors.push(error),
            }
        } else {
            match remove_candidate(root, candidate) {
                Ok(bytes) => {
                    result.freed_bytes += bytes;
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
                    result.deleted.push(candidate.path.clone());
                }
                Err(error) => result.errors.push(error),
            }
        }
    }
    result
}

/// Хвосты по умолчанию перемещаются в корзину, а не удаляются безвозвратно.
pub fn is_move(candidate: &Candidate, options: &Options) -> bool {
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
///
/// Ошибки по отдельным записям не прерывают очистку: остальные записи
/// всё равно удаляются, а ошибки возвращаются одной строкой.
fn empty_directory(path: &Path) -> Result<(), String> {
    let entries = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut errors: Vec<String> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                errors.push(format!("{}: {error}", path.display()));
                continue;
            }
        };
        let entry_path = entry.path();
        let meta = match fs::symlink_metadata(&entry_path) {
            Ok(meta) => meta,
            Err(error) => {
                errors.push(format!("{}: {error}", entry_path.display()));
                continue;
            }
        };
        let result = if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&entry_path)
        } else {
            fs::remove_file(&entry_path)
        };
        if let Err(error) = result {
            errors.push(format!("{}: {error}", entry_path.display()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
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

    #[cfg(unix)]
    #[test]
    fn empty_directory_continues_after_error() {
        use std::os::unix::fs::PermissionsExt;

        let root = temp_dir("empty");
        let trash = root.join("trash");
        fs::create_dir(&trash).unwrap();
        fs::write(trash.join("free.bin"), b"x").unwrap();
        let locked = trash.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("inner.bin"), b"x").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

        let result = empty_directory(&trash);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        let error = result.expect_err("ошибка должна быть");
        assert!(error.contains("locked"), "{error}");
        assert!(
            !trash.join("free.bin").exists(),
            "остальные записи должны удаляться"
        );
        assert!(locked.exists(), "неудаляемый каталог остаётся");

        fs::remove_dir_all(&root).unwrap();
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
