//! Определение установленных приложений, чтобы находить данные удалённых.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::human::normalize;

/// Слишком общие имена: считаем установленными, чтобы ничего не удалить по ошибке.
const GENERIC: &[&str] = &[
    "resources",
    "framework",
    "helper",
    "content",
    "macos",
    "plugins",
    "support",
    "library",
    "system",
    "shared",
    "private",
    "users",
    "desktop",
    "documents",
    "downloads",
    "data",
    "cache",
    "caches",
    "logs",
    "app",
    "apps",
    "mobile",
    "sync",
    "default",
    "group",
];

/// Набор «токенов» установленных приложений: имена бандлов, идентификаторы и их части.
pub struct InstalledApps {
    tokens: HashSet<String>,
}

impl InstalledApps {
    pub fn load(root: &Path) -> Self {
        let mut tokens = HashSet::new();
        let mut dirs: Vec<PathBuf> = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/Applications/Utilities"),
            PathBuf::from("/System/Applications/Utilities"),
        ];
        dirs.push(root.join("Applications"));
        for dir in dirs {
            collect_apps(&dir, &mut tokens);
        }
        Self { tokens }
    }

    /// Эвристика: есть ли установленное приложение с таким именем/идентификатором.
    ///
    /// Системные каталоги `com.apple.*` защищены: у части системных служб нет
    /// .app-бандла, и удалять их данные нельзя.
    pub fn is_installed(&self, name: &str) -> bool {
        let candidate = normalize(name);
        if candidate.len() < 3 || GENERIC.contains(&candidate.as_str()) {
            return true;
        }
        if candidate.starts_with("comapple") || candidate.starts_with("orgapple") {
            return true;
        }
        let stripped = strip_vendor_prefix(&candidate);
        self.tokens
            .iter()
            .any(|token| token_matches(token, &candidate) || token_matches(token, &stripped))
    }

    #[cfg(test)]
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }
}

fn strip_vendor_prefix(name: &str) -> String {
    for prefix in ["com", "org", "net", "io", "ru", "me", "de", "co"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            if rest.len() >= 4
                && rest
                    .chars()
                    .next()
                    .map(|ch| ch.is_alphabetic())
                    .unwrap_or(false)
            {
                return rest.to_string();
            }
        }
    }
    name.to_string()
}

fn token_matches(token: &str, candidate: &str) -> bool {
    if token == candidate {
        return true;
    }
    // `google` -> `googlechrome`, `chrome` -> `googlechrome`.
    if candidate.len() >= 5 && token.starts_with(candidate) {
        return true;
    }
    // `code` -> `visualstudiocode`, `vscode`, `xcode`.
    // Короткие имена каталогов (`Code`, `Arc`, `Zed`) тоже должны защищаться,
    // если установлено приложение с подходящим токеном.
    if candidate.len() >= 3 && token.ends_with(candidate) {
        return true;
    }
    // `yandex` -> `yandexmusic`.
    if token.len() >= 5 && candidate.starts_with(token) {
        return true;
    }
    false
}

fn collect_apps(dir: &Path, tokens: &mut HashSet<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|ext| ext != "app").unwrap_or(true) {
            continue;
        }
        if let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) {
            add_token(tokens, name, 3);
        }
        if let Some(identifier) = bundle_id(&path) {
            add_token(tokens, &identifier, 4);
            for part in identifier.split('.') {
                add_token(tokens, part, 4);
            }
        }
    }
}

fn add_token(tokens: &mut HashSet<String>, raw: &str, min_length: usize) {
    let token = normalize(raw);
    if token.len() >= min_length {
        tokens.insert(token);
    }
}

fn bundle_id(app: &Path) -> Option<String> {
    let plist = app.join("Contents/Info.plist");
    let bytes = fs::read(&plist).ok()?;
    if bytes.starts_with(b"bplist") {
        return defaults_bundle_id(&plist);
    }
    let text = String::from_utf8_lossy(&bytes);
    xml_bundle_id(&text).or_else(|| defaults_bundle_id(&plist))
}

fn defaults_bundle_id(plist: &Path) -> Option<String> {
    let output = Command::new("/usr/bin/defaults")
        .arg("read")
        .arg(plist)
        .arg("CFBundleIdentifier")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let identifier = String::from_utf8_lossy(&output.stdout)
        .trim()
        .trim_matches('"')
        .to_string();
    if identifier.is_empty() {
        None
    } else {
        Some(identifier)
    }
}

fn xml_bundle_id(text: &str) -> Option<String> {
    let key = "<key>CFBundleIdentifier</key>";
    let start = text.find(key)? + key.len();
    let rest = &text[start..];
    let value_start = rest.find("<string>")? + "<string>".len();
    let value_end = rest[value_start..].find("</string>")? + value_start;
    let identifier = rest[value_start..value_end].trim();
    if identifier.is_empty() {
        None
    } else {
        Some(identifier.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "diskjanitor-apps-{tag}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_app(root: &Path, name: &str, identifier: &str) {
        let contents = root.join(format!("Applications/{name}.app/Contents"));
        fs::create_dir_all(&contents).unwrap();
        fs::write(
            contents.join("Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>{identifier}</string>\
                 </dict></plist>\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn matching_rules() {
        assert!(token_matches("googlechrome", "chrome"));
        assert!(token_matches("yandex", "yandexmusic"));
        assert!(token_matches("googlechrome", "google"));
        assert!(token_matches("zed", "zed"));
        assert!(token_matches("oneme", "oneme"));
        assert!(token_matches("visualstudiocode", "code"));
        assert!(token_matches("vscode", "code"));
        assert!(token_matches("xcode", "code"));
        assert!(!token_matches("notion", "figma"));
    }

    #[test]
    fn generic_names_are_protected() {
        let apps = InstalledApps {
            tokens: HashSet::new(),
        };
        assert!(apps.is_installed("data"));
        assert!(apps.is_installed("ab"));
        assert!(!apps.is_installed("TotallyGoneAppZz"));
        assert!(apps.is_installed("com.apple.iTunesCloud"));
    }

    #[test]
    fn short_dir_name_is_protected_by_suffix_token() {
        let mut tokens = HashSet::new();
        tokens.insert("visualstudiocode".to_string());
        let apps = InstalledApps { tokens };
        assert!(apps.is_installed("Code"));
    }

    #[test]
    fn loads_apps_from_fixture() {
        let root = unique_dir("fixture");
        write_app(&root, "FakeApp", "com.example.fakeapp");
        let apps = InstalledApps::load(&root);
        assert!(apps.token_count() >= 3);
        assert!(apps.is_installed("FakeApp"));
        assert!(apps.is_installed("com.example.fakeapp"));
        fs::remove_dir_all(&root).unwrap();
    }
}
