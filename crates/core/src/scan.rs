//! Обход диска: поиск кандидатов и подсчёт их размеров.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::apps::InstalledApps;
use crate::human::{device_id, safe_target, same_device};
use crate::leftover::is_plausible_leftover;
use crate::options::Options;
use crate::rules::{category_enabled, is_known_cache, CACHE_RULES};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Leftover,
    Cache,
    Trash,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Leftover => "хвост",
            Category::Cache => "кэш",
            Category::Trash => "корзина",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Category::Leftover => "leftover",
            Category::Cache => "cache",
            Category::Trash => "trash",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub category: Category,
    pub safe: bool,
    /// Внутри кандидата есть смонтированный том (другое устройство): удалять
    /// такой путь нельзя, `remove_dir_all` ушёл бы на этот том.
    pub foreign_mount: bool,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub note: String,
}

/// Результат измерения размера: байты и признак другого тома внутри.
#[derive(Clone, Copy, Debug)]
pub struct SizeInfo {
    pub bytes: u64,
    pub foreign_mount: bool,
}

/// Причина, по которой обнаруженный путь не попал в результат сканирования.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Размер меньше `--min-size` (для корзины не применяется).
    TooSmall,
    /// Путь не прошёл `safe_target`: симлинк, другой том, allowlist и т. п.
    UnsafePath,
}

impl SkipReason {
    /// Стабильный идентификатор для JSON.
    pub fn id(self) -> &'static str {
        match self {
            SkipReason::TooSmall => "too_small",
            SkipReason::UnsafePath => "unsafe_path",
        }
    }
}

/// Запись, которая прошла обнаружение, но была исключена до выдачи.
#[derive(Clone, Debug)]
pub struct Skipped {
    pub path: PathBuf,
    pub category: Category,
    pub reason: SkipReason,
    pub bytes: Option<u64>,
    pub detail: Option<String>,
}

/// Результат сканирования: кандидаты и отброшенные пути с причинами.
#[derive(Debug, Default)]
pub struct ScanResult {
    pub candidates: Vec<Candidate>,
    pub skipped: Vec<Skipped>,
}

struct Spec {
    path: PathBuf,
    category: Category,
    safe: bool,
    note: String,
}

/// Каталоги, где ищем данные удалённых приложений.
const LEFTOVER_DIRS: &[&str] = &[
    "Library/Application Support",
    "Library/Containers",
    "Library/Saved Application State",
    "Library/HTTPStorages",
    "Library/Application Scripts",
    "Library/Logs",
    "Library/Preferences",
];

const CACHE_DIRS: &[&str] = &["Library/Caches", ".cache"];

fn real_entry(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => !meta.file_type().is_symlink(),
        Err(_) => false,
    }
}

/// Есть ли в каталоге хотя бы одна запись: пустую корзину показывать и
/// «очищать» бессмысленно.
fn has_entries(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_some(),
        // Нечитаемый каталог не скрываем: очистка сама сообщит об ошибке.
        Err(_) => true,
    }
}

fn add(
    specs: &mut Vec<Spec>,
    seen: &mut HashSet<PathBuf>,
    path: PathBuf,
    category: Category,
    safe: bool,
    note: String,
) {
    if seen.insert(path.clone()) {
        specs.push(Spec {
            path,
            category,
            safe,
            note,
        });
    }
}

fn looks_like_uuid(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if *byte != b'-' {
                    return false;
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

pub fn collect(root: &Path, apps: &InstalledApps, options: &Options) -> ScanResult {
    let mut specs: Vec<Spec> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    // Корзина
    let trash = root.join(".Trash");
    if real_entry(&trash) && has_entries(&trash) {
        add(
            &mut specs,
            &mut seen,
            trash,
            Category::Trash,
            false,
            "Корзина".to_string(),
        );
    }

    // Известные кэши
    for rule in CACHE_RULES {
        let path = root.join(rule.rel);
        if real_entry(&path) {
            add(
                &mut specs,
                &mut seen,
                path,
                Category::Cache,
                true,
                format!("кэш: {}", rule.label),
            );
        }
    }

    // Данные удалённых приложений
    for rel in LEFTOVER_DIRS {
        let dir = root.join(rel);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        let is_preferences = rel.ends_with("Preferences");
        let is_logs = rel.ends_with("Logs");
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || looks_like_uuid(&name) {
                continue;
            }
            if name.ends_with(".lock") || name.ends_with(".sock") {
                continue;
            }
            if !real_entry(&path) {
                continue;
            }
            if is_preferences {
                if !name.ends_with(".plist") {
                    continue;
                }
                let stem = name.trim_end_matches(".plist");
                if !is_plausible_leftover(stem, true) {
                    continue;
                }
                if apps.is_installed(stem) {
                    continue;
                }
                add(
                    &mut specs,
                    &mut seen,
                    path,
                    Category::Leftover,
                    false,
                    "настройки удалённого приложения".to_string(),
                );
            } else {
                if !is_plausible_leftover(&name, false) {
                    continue;
                }
                if apps.is_installed(&name) {
                    continue;
                }
                let note = if is_logs {
                    "логи удалённого приложения"
                } else {
                    "данные удалённого приложения"
                };
                add(
                    &mut specs,
                    &mut seen,
                    path,
                    Category::Leftover,
                    false,
                    note.to_string(),
                );
            }
        }
    }

    // Неклассифицированные кэши (удаляются только с --all-caches)
    for rel in CACHE_DIRS {
        let dir = root.join(rel);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if !real_entry(&path) {
                continue;
            }
            let relative = format!("{rel}/{name}");
            if is_known_cache(&relative) {
                continue;
            }
            add(
                &mut specs,
                &mut seen,
                path,
                Category::Cache,
                false,
                "неклассифицированный кэш".to_string(),
            );
        }
    }

    // Выключенные категории — выбор пользователя, а не «пропуск»: в отчёт
    // они не попадают. Всё, что прошло фильтр категорий, но не прошло
    // проверку пути, фиксируется в `skipped`.
    let mut skipped: Vec<Skipped> = Vec::new();
    let mut kept: Vec<Spec> = Vec::new();
    for spec in specs {
        if !category_enabled(spec.category, options) {
            continue;
        }
        match safe_target(root, &spec.path) {
            Ok(()) => kept.push(spec),
            Err(detail) => skipped.push(Skipped {
                path: spec.path,
                category: spec.category,
                reason: SkipReason::UnsafePath,
                bytes: None,
                detail: Some(detail),
            }),
        }
    }

    let paths: Vec<PathBuf> = kept.iter().map(|spec| spec.path.clone()).collect();
    let sizes = sizes_of(root, &paths);

    let mut candidates: Vec<Candidate> = kept
        .into_iter()
        .zip(sizes)
        .filter_map(|(spec, size)| {
            // Корзина очищается целиком, поэтому порог размера к ней не
            // применяется: иначе `clean --yes --trash` молча ничего бы не делал
            // для корзины меньше `--min-size`.
            if spec.category != Category::Trash && size.bytes < options.min_size {
                skipped.push(Skipped {
                    path: spec.path,
                    category: spec.category,
                    reason: SkipReason::TooSmall,
                    bytes: Some(size.bytes),
                    detail: None,
                });
                return None;
            }
            let modified = fs::symlink_metadata(&spec.path)
                .ok()
                .and_then(|meta| meta.modified().ok());
            Some(Candidate {
                path: spec.path,
                category: spec.category,
                safe: spec.safe,
                foreign_mount: size.foreign_mount,
                bytes: size.bytes,
                modified,
                note: spec.note,
            })
        })
        .collect();

    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.bytes));
    skipped.sort_by(|a, b| a.path.cmp(&b.path));
    ScanResult {
        candidates,
        skipped,
    }
}

/// Суммарный размер пути без перехода по символическим ссылкам. Заодно
/// отмечает вложенные тома: обход не заходит на другое устройство.
pub fn path_size(root: &Path, path: &Path) -> SizeInfo {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => {
            return SizeInfo {
                bytes: 0,
                foreign_mount: false,
            }
        }
    };
    if meta.file_type().is_symlink() {
        return SizeInfo {
            bytes: 0,
            foreign_mount: false,
        };
    }
    let root_dev = device_id(root);
    if let Some(root_dev) = root_dev {
        if !same_device(root_dev, &meta) {
            return SizeInfo {
                bytes: 0,
                foreign_mount: true,
            };
        }
    }
    if !meta.is_dir() {
        return SizeInfo {
            bytes: meta.len(),
            foreign_mount: false,
        };
    }
    let mut total = 0u64;
    let mut foreign_mount = false;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let entry_meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if entry_meta.file_type().is_symlink() {
                continue;
            }
            if let Some(root_dev) = root_dev {
                if !same_device(root_dev, &entry_meta) {
                    // На смонтированный том не заходим: его данные не наши.
                    foreign_mount = true;
                    continue;
                }
            }
            if entry_meta.is_dir() {
                stack.push(entry.path());
            } else {
                total += entry_meta.len();
            }
        }
    }
    SizeInfo {
        bytes: total,
        foreign_mount,
    }
}

fn sizes_of(root: &Path, paths: &[PathBuf]) -> Vec<SizeInfo> {
    let empty = SizeInfo {
        bytes: 0,
        foreign_mount: false,
    };
    let mut result = vec![empty; paths.len()];
    if paths.is_empty() {
        return result;
    }
    let workers = std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(paths.len());
    if workers <= 1 || paths.len() < 4 {
        for (index, path) in paths.iter().enumerate() {
            result[index] = path_size(root, path);
        }
        return result;
    }
    let next = AtomicUsize::new(0);
    let sizes = Mutex::new(vec![empty; paths.len()]);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= paths.len() {
                    break;
                }
                let size = path_size(root, &paths[index]);
                if let Ok(mut guard) = sizes.lock() {
                    guard[index] = size;
                }
            });
        }
    });
    result = sizes.into_inner().unwrap_or(result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn unique_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sweepings-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file(path: &Path, size: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        file.write_all(&vec![b'x'; size]).unwrap();
    }

    #[test]
    fn size_skips_symlinks_and_sums_files() {
        let root = unique_dir("size");
        write_file(&root.join("a/b.bin"), 100);
        write_file(&root.join("a/c.bin"), 50);
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", root.join("a/link")).unwrap();
        let info = path_size(&root, &root);
        assert_eq!(info.bytes, 150);
        assert!(!info.foreign_mount);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn path_size_marks_foreign_device() {
        // /dev — devfs, заведомо другое устройство, чем корень APFS.
        let info = path_size(Path::new("/"), Path::new("/dev"));
        assert!(info.foreign_mount);
    }

    #[test]
    fn uuid_detection() {
        assert!(looks_like_uuid("CDA8A6F6-EF65-40A6-857B-982FC0BB157D"));
        assert!(!looks_like_uuid("com.todesktop.230313"));
    }
}
