//! Политика «хвостов»: какие имена вообще можно считать данными удалённых
//! приложений, а какие принадлежат системе или общим компонентам.
//!
//! Эвристика «нет установленного приложения с таким именем» сама по себе
//! слишком опасна: в `~/Library/Application Support` лежат `MobileSync`
//! (бэкапы iPhone), `CallHistoryDB`, `Knowledge`, `DiagnosticReports` и другие
//! системные каталоги, у которых нет `.app`-бандла. Поэтому к имени кандидата
//! применяются дополнительные ограничения:
//!
//! * системные/служебные имена из [`SYSTEM_NAMES`] не трогаем никогда;
//! * `com.apple.*` и `org.apple.*` не трогаем никогда;
//! * reverse-DNS имена (`com.foo.bar`, `ru.foo.bar`) считаем данными
//!   приложения;
//! * простые имена короче 6 символов (`Code`, `Arc`, `Zed`, `Max`) не считаем
//!   хвостами: их слишком легко перепутать с системным или общим каталогом;
//! * в `Preferences` рассматриваем только reverse-DNS имена.

use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

use crate::human::normalize;

/// Системные и служебные каталоги macOS, которые не принадлежат приложениям.
/// Сравнение идёт по нормализованному имени (без регистра, точек и разделителей).
const SYSTEM_NAMES: &[&str] = &[
    "addressbook",
    "animoji",
    "apple",
    "askpermissiond",
    "biome",
    "caches",
    "callhistorydb",
    "callhistorytransactions",
    "clouddocs",
    "cloudkit",
    "coresimulator",
    "controlcenter",
    "crashreporter",
    "diagnosticreports",
    "differentialprivacy",
    "dock",
    "duetexpertcenter",
    "electron",
    "familycircled",
    "fileprovider",
    "homekit",
    "icloud",
    "instruments",
    "intelligenceflow",
    "iphoneupdaterlogs",
    "isolatedstorage",
    "knowledge",
    "metadata",
    "mobilesync",
    "networkserviceproxy",
    "personalizationportrait",
    "simulator",
    "siriknowledge",
    "spotlight",
    "syncservices",
    "systemlog",
    "trial",
    "videosubscriptionsd",
    "webkit",
];

/// Первые компоненты reverse-DNS идентификаторов, которые встречаются у
/// приложений. Список намеренно широкий: ложное «это приложение» безопаснее
/// ложного «это хвост».
const REVERSE_DNS_PREFIXES: &[&str] = &[
    "com", "org", "net", "io", "ru", "me", "de", "co", "app", "dev", "xyz", "tv", "fm", "ai",
    "edu", "gov", "info", "biz", "cc", "uk", "fr", "jp", "cn", "eu", "us", "ca", "au", "nl", "se",
    "no", "fi", "dk", "pl", "cz", "br", "in", "it", "es", "ch", "at", "be", "kr", "tw", "hk", "sg",
    "il", "za", "mx", "ar", "cl", "tr", "ua", "by", "kz",
];

/// Имя принадлежит системе или общему компоненту, а не приложению.
pub fn is_system_name(name: &str) -> bool {
    let normalized = normalize(name);
    if is_apple_bundle_name(&normalized) {
        return true;
    }
    if SYSTEM_NAMES.iter().any(|known| normalized == *known) {
        return true;
    }
    matches_system_tokens(system_tokens(), &normalized)
}

/// `com.apple.*`, `org.apple.*` и контейнеры групп `group.com.apple.*`.
fn is_apple_bundle_name(normalized: &str) -> bool {
    let name = normalized.strip_prefix("group").unwrap_or(normalized);
    name.starts_with("comapple") || name.starts_with("orgapple")
}

/// Имена системных компонентов macOS: фреймворки и демоны из launchd.
///
/// Постоянный список [`SYSTEM_NAMES`] не может успевать за новыми версиями
/// macOS, поэтому дополнительно сверяемся с системой: у части системных служб
/// нет `.app`-бандла, и по эвристике «приложение не найдено» их данные
/// выглядели бы хвостами (`videosubscriptionsd`, `networkserviceproxy`, …).
fn system_tokens() -> &'static HashSet<String> {
    static TOKENS: OnceLock<HashSet<String>> = OnceLock::new();
    TOKENS.get_or_init(|| {
        let mut tokens = HashSet::new();
        for dir in [
            "/System/Library/Frameworks",
            "/System/Library/PrivateFrameworks",
            "/System/Library/LaunchAgents",
            "/System/Library/LaunchDaemons",
        ] {
            collect_system_tokens(Path::new(dir), &mut tokens);
        }
        tokens
    })
}

fn collect_system_tokens(dir: &Path, tokens: &mut HashSet<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let stem = name
            .strip_suffix(".framework")
            .or_else(|| name.strip_suffix(".plist"))
            .unwrap_or(&name);
        let whole = normalize(stem);
        if whole.len() >= 5 {
            tokens.insert(whole);
        }
        // `com.apple.askpermissiond.plist` -> `askpermissiond`.
        for part in stem.split('.') {
            let part = normalize(part);
            if part.len() >= 5 {
                tokens.insert(part);
            }
        }
    }
}

/// Совпадает ли имя с системным компонентом. Демоны часто называются как
/// фреймворк с суффиксом `d`: `AskPermission.framework` -> `askpermissiond`.
fn matches_system_tokens(tokens: &HashSet<String>, candidate: &str) -> bool {
    if tokens.contains(candidate) {
        return true;
    }
    match candidate.strip_suffix('d') {
        Some(stem) if stem.len() >= 5 => tokens.contains(stem),
        _ => false,
    }
}

/// Похоже ли имя на reverse-DNS идентификатор (`com.example.app`).
pub fn looks_like_bundle_id(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let mut parts = lower.split('.');
    let prefix = parts.next().unwrap_or_default();
    if parts.next().is_none() {
        return false;
    }
    REVERSE_DNS_PREFIXES.contains(&prefix)
}

/// Можно ли рассматривать запись как хвост удалённого приложения.
///
/// `require_bundle_id` включается для `Preferences`, где почти всё — системные
/// plist-файлы, и для простых имён нет надёжного сигнала.
pub fn is_plausible_leftover(name: &str, require_bundle_id: bool) -> bool {
    if is_system_name(name) {
        return false;
    }
    if looks_like_bundle_id(name) {
        return true;
    }
    if require_bundle_id {
        return false;
    }
    normalize(name).chars().count() >= 6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_names_are_protected() {
        assert!(is_system_name("MobileSync"));
        assert!(is_system_name("CallHistoryDB"));
        assert!(is_system_name("DiagnosticReports"));
        assert!(is_system_name("AddressBook"));
        assert!(is_system_name("CloudDocs"));
        assert!(is_system_name("com.apple.Safari"));
        assert!(is_system_name("org.apple.Something"));
        assert!(!is_system_name("GoneAppZz"));
    }

    #[test]
    fn system_daemons_are_protected() {
        for name in [
            "videosubscriptionsd",
            "askpermissiond",
            "familycircled",
            "networkserviceproxy",
            "SyncServices",
            "iPhone Updater Logs",
        ] {
            assert!(is_system_name(name), "{name} должен считаться системным");
        }

        let mut tokens = HashSet::new();
        tokens.insert("networkserviceproxy".to_string());
        tokens.insert("askpermission".to_string());
        tokens.insert("videosubscriptionsd".to_string());
        assert!(matches_system_tokens(&tokens, "networkserviceproxy"));
        assert!(matches_system_tokens(&tokens, "askpermissiond"));
        assert!(matches_system_tokens(&tokens, "videosubscriptionsd"));
        assert!(!matches_system_tokens(&tokens, "goneappzz"));
    }

    #[test]
    fn apple_group_containers_are_protected() {
        assert!(is_system_name("group.com.apple.stocks-news"));
        assert!(is_system_name("group.org.apple.something"));
        assert!(!is_system_name("group.net.whatsapp.WhatsApp"));
    }

    #[test]
    fn bundle_ids_are_plausible() {
        assert!(looks_like_bundle_id("com.example.gone"));
        assert!(looks_like_bundle_id("ru.oneme.desktop"));
        assert!(looks_like_bundle_id("io.podmandesktop.PodmanDesktop"));
        assert!(!looks_like_bundle_id("GoneAppZz"));
        assert!(!looks_like_bundle_id("install.log"));
    }

    #[test]
    fn short_plain_names_are_not_leftovers() {
        assert!(!is_plausible_leftover("Code", false));
        assert!(!is_plausible_leftover("Arc", false));
        assert!(!is_plausible_leftover("Zed", false));
        assert!(!is_plausible_leftover("Max", false));
        assert!(is_plausible_leftover("GoneAppZz", false));
        assert!(is_plausible_leftover("com.example.gone", false));
    }

    #[test]
    fn preferences_require_bundle_id() {
        assert!(!is_plausible_leftover("loginwindow", true));
        assert!(!is_plausible_leftover("WindowServer", true));
        assert!(is_plausible_leftover("com.example.gone", true));
    }

    #[test]
    fn system_names_win_over_bundle_like_names() {
        assert!(!is_plausible_leftover("com.apple.Safari", false));
        assert!(!is_plausible_leftover("com.apple.Safari", true));
    }
}
