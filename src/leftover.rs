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

use crate::human::normalize;

/// Системные и служебные каталоги macOS, которые не принадлежат приложениям.
/// Сравнение идёт по нормализованному имени (без регистра, точек и разделителей).
const SYSTEM_NAMES: &[&str] = &[
    "addressbook",
    "animoji",
    "apple",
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
    "fileprovider",
    "homekit",
    "icloud",
    "instruments",
    "intelligenceflow",
    "isolatedstorage",
    "knowledge",
    "metadata",
    "mobilesync",
    "personalizationportrait",
    "simulator",
    "siriknowledge",
    "spotlight",
    "systemlog",
    "trial",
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
    if normalized.starts_with("comapple") || normalized.starts_with("orgapple") {
        return true;
    }
    SYSTEM_NAMES.iter().any(|known| normalized == *known)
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
