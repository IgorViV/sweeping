//! Небольшие помощники: размеры, возраст, нормализация имён, пути.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

/// Человекочитаемый размер в двоичных единицах.
pub fn human(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut index = 0;
    while value >= 1024.0 && index + 1 < UNITS.len() {
        value /= 1024.0;
        index += 1;
    }
    if index == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[index])
    }
}

/// Разбор `--min-size`: 512K, 10M, 1.5G.
pub fn parse_size(input: &str) -> Result<u64, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("пустой размер".to_string());
    }
    let digits: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if digits.is_empty() {
        return Err(format!("не размер: {input}"));
    }
    let suffix = text[digits.len()..].trim().to_ascii_lowercase();
    let value: f64 = digits.parse().map_err(|_| format!("не размер: {input}"))?;
    let multiplier = match suffix.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        other => return Err(format!("неизвестная единица: {other}")),
    };
    Ok((value * multiplier) as u64)
}

/// Возраст пути в днях.
pub fn age_days(modified: Option<SystemTime>) -> u64 {
    match modified.and_then(|m| SystemTime::now().duration_since(m).ok()) {
        Some(duration) => duration.as_secs() / 86_400,
        None => 0,
    }
}

pub fn format_age(days: u64) -> String {
    if days == 0 {
        return "сегодня".to_string();
    }
    let word = match (days % 100, days % 10) {
        (11..=14, _) => "дн.",
        (_, 1) => "день",
        (_, 2..=4) => "дня",
        _ => "дн.",
    };
    format!("{days} {word}")
}

/// Устанавливает права доступа (Unix-биты), если путь существует и не является
/// символической ссылкой. Ошибки игнорируются: это вспомогательная мера, она не
/// должна срывать очистку.
pub fn set_permissions_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
            _ => return,
        };
        let mut permissions = metadata.permissions();
        permissions.set_mode(mode);
        let _ = std::fs::set_permissions(path, permissions);
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

/// Склонение слова «объект»: 1 объект, 2 объекта, 5 объектов.
pub fn objects(count: u64) -> &'static str {
    match (count % 100, count % 10) {
        (11..=14, _) => "объектов",
        (_, 1) => "объект",
        (_, 2..=4) => "объекта",
        _ => "объектов",
    }
}

/// Приводит имя к нижнему регистру и убирает разделители: `Visual Studio Code` -> `visualstudiocode`.
pub fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Путь `path` лежит строго внутри `root` (покомпонентно, без учёта регистра).
pub fn is_within(root: &Path, path: &Path) -> bool {
    let root_parts: Vec<String> = root
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let path_parts: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    path_parts.len() > root_parts.len() && path_parts.starts_with(&root_parts)
}

/// Каталоги под `root`, внутри которых инструменту разрешено удалять.
pub fn allowed_roots(root: &Path) -> Vec<PathBuf> {
    let library = root.join("Library");
    vec![
        root.join(".Trash"),
        root.join(".cache"),
        root.join(".npm"),
        root.join(".cargo"),
        library.join("Application Support"),
        library.join("Application Scripts"),
        library.join("Caches"),
        library.join("Containers"),
        library.join("Logs"),
        library.join("Preferences"),
        library.join("Saved Application State"),
        library.join("HTTPStorages"),
        library.join("Developer"),
    ]
}

/// Есть ли в пути (от `root` до самого пути) символическая ссылка.
///
/// Проверяются все компоненты, а не только последний: иначе `~/Library`,
/// являющийся симлинком на внешний диск, позволил бы удалить данные вне дома.
fn has_symlink_component(root: &Path, path: &Path) -> bool {
    let relative = match path.strip_prefix(root) {
        Ok(relative) => relative,
        Err(_) => return true,
    };
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return true,
            Ok(_) => {}
            // Пропавший или недоступный компонент — тоже отказ.
            Err(_) => return true,
        }
    }
    false
}

/// Устройство, на котором лежит путь (Unix `st_dev`).
#[cfg(unix)]
pub fn device_id(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|meta| meta.dev())
}

#[cfg(not(unix))]
pub fn device_id(_path: &Path) -> Option<u64> {
    None
}

/// Лежат ли метаданные на заданном устройстве.
#[cfg(unix)]
pub fn same_device(dev: u64, metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.dev() == dev
}

#[cfg(not(unix))]
pub fn same_device(_dev: u64, _metadata: &std::fs::Metadata) -> bool {
    true
}

/// Проверяет, что путь и все каталоги под ним лежат на том же устройстве,
/// что и `root`. Нужна перед удалением: `remove_dir_all` не различает
/// смонтированный том и обычный подкаталог и удалил бы данные на нём.
pub fn ensure_same_device_tree(root: &Path, path: &Path) -> Result<(), String> {
    let root_dev = match device_id(root) {
        Some(dev) => dev,
        None => return Ok(()),
    };
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !same_device(root_dev, &metadata) {
        return Err(format!("отказ: путь на другом томе ({})", path.display()));
    }
    if !metadata.is_dir() {
        return Ok(());
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            // Нечитаемый каталог не скрываем: удаление само сообщит об ошибке.
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let entry_meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            if entry_meta.file_type().is_symlink() {
                continue;
            }
            if !same_device(root_dev, &entry_meta) {
                return Err(format!(
                    "отказ: внутри есть другой том ({})",
                    entry_path.display()
                ));
            }
            if entry_meta.is_dir() {
                stack.push(entry_path);
            }
        }
    }
    Ok(())
}

/// Проверка, что путь можно удалять: внутри `root`, внутри разрешённого каталога,
/// не сам разрешённый каталог и без символических ссылок в пути.
pub fn safe_target(root: &Path, path: &Path) -> Result<(), String> {
    if !is_within(root, path) {
        return Err(format!(
            "отказ: путь вне домашнего каталога ({})",
            path.display()
        ));
    }
    if has_symlink_component(root, path) {
        return Err(format!(
            "отказ: в пути есть символическая ссылка ({})",
            path.display()
        ));
    }
    let metadata =
        std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "отказ: это символическая ссылка ({})",
            path.display()
        ));
    }
    // Смонтированный том внутри дома — не повод удалять данные на нём.
    if let Some(root_dev) = device_id(root) {
        if !same_device(root_dev, &metadata) {
            return Err(format!("отказ: путь на другом томе ({})", path.display()));
        }
    }

    // Канонизация — дополнительная страховка от платформенных особенностей
    // (например, firmlinks). После проверки компонентов она не должна менять
    // путь, но проверить это дёшево.
    let canonical_root =
        std::fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let canonical = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !is_within(&canonical_root, &canonical) {
        return Err(format!(
            "отказ: путь ведёт за пределы домашнего каталога ({})",
            path.display()
        ));
    }

    let trash_root = canonical_root.join(".Trash");
    if canonical == trash_root {
        return Ok(());
    }
    let inside = allowed_roots(&canonical_root)
        .iter()
        .any(|base| is_within(base, &canonical));
    if !inside {
        return Err(format!(
            "отказ: путь вне разрешённых каталогов ({})",
            path.display()
        ));
    }
    Ok(())
}

/// Подставляет `~` вместо домашнего каталога.
pub fn display_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Дополняет строку пробелами слева до нужной ширины.
pub fn pad_left(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{text}", " ".repeat(width - len))
    }
}

/// Экранирование строки для JSON.
pub fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Дополняет строку пробелами до нужной ширины (по числу символов).
pub fn pad(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse() {
        assert_eq!(parse_size("1").unwrap(), 1);
        assert_eq!(parse_size("1K").unwrap(), 1024);
        assert_eq!(parse_size("1.5M").unwrap(), 1024 * 1024 * 3 / 2);
        assert_eq!(parse_size("2GiB").unwrap(), 2 * 1024 * 1024 * 1024);
        assert!(parse_size("abc").is_err());
        assert!(parse_size("10X").is_err());
    }

    #[test]
    fn sizes_human() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(1536), "1.5 KiB");
        assert_eq!(human(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn names_normalize() {
        assert_eq!(normalize("Visual Studio Code"), "visualstudiocode");
        assert_eq!(normalize("ru.oneme.desktop"), "ruonemedesktop");
        assert_eq!(normalize("MAX"), "max");
    }

    #[test]
    fn containment_checks() {
        let root = Path::new("/Users/test");
        assert!(is_within(root, Path::new("/Users/test/Library/Caches/x")));
        assert!(!is_within(root, Path::new("/Users/test")));
        assert!(!is_within(root, Path::new("/Users/tester/x")));
        assert!(!is_within(root, Path::new("/etc/passwd")));
    }

    #[test]
    fn age_formatting() {
        assert_eq!(format_age(0), "сегодня");
        assert_eq!(format_age(1), "1 день");
        assert_eq!(format_age(3), "3 дня");
        assert_eq!(format_age(21), "21 день");
        assert_eq!(format_age(22), "22 дня");
        assert_eq!(format_age(25), "25 дн.");
        assert_eq!(format_age(40), "40 дн.");
        assert_eq!(format_age(111), "111 дн.");
        assert_eq!(objects(1), "объект");
        assert_eq!(objects(2), "объекта");
        assert_eq!(objects(5), "объектов");
        assert_eq!(objects(21), "объект");
        assert_eq!(objects(111), "объектов");
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sweepings-human-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn safe_target_accepts_regular_path() {
        let root = temp_dir("safe-ok");
        let path = root.join("Library/Caches/pip");
        std::fs::create_dir_all(&path).unwrap();
        assert!(safe_target(&root, &path).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn safe_target_rejects_symlinked_component() {
        let root = temp_dir("safe-link");
        let outside = temp_dir("safe-outside");
        let target = outside.join("Library/Caches/pip");
        std::fs::create_dir_all(&target).unwrap();
        std::os::unix::fs::symlink(outside.join("Library"), root.join("Library")).unwrap();

        let path = root.join("Library/Caches/pip");
        let result = safe_target(&root, &path);
        assert!(
            result.is_err(),
            "симлинк в середине пути должен отвергаться"
        );

        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_dir("perm");
        let file = root.join("journal.jsonl");
        std::fs::write(&file, b"x").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

        set_permissions_mode(&file, 0o600);

        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn same_device_tree_accepts_local_path() {
        let root = temp_dir("device-ok");
        let path = root.join("Library/Caches/pip");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("a.bin"), b"x").unwrap();
        assert!(ensure_same_device_tree(&root, &path).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rejects_foreign_device() {
        // /dev — devfs, заведомо другое устройство, чем корень APFS.
        assert!(ensure_same_device_tree(Path::new("/"), Path::new("/dev")).is_err());
        assert!(safe_target(Path::new("/"), Path::new("/dev")).is_err());
    }
}
