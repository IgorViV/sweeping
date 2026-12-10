//! Каталог известных кэшей и политика удаления.

use crate::options::Options;
use crate::scan::{Candidate, Category};

pub struct CacheRule {
    /// Путь относительно домашнего каталога.
    pub rel: &'static str,
    pub label: &'static str,
}

/// Кэши, которые пересоздаются сами и которые безопасно чистить.
pub const CACHE_RULES: &[CacheRule] = &[
    CacheRule {
        rel: "Library/Caches/pip",
        label: "pip",
    },
    CacheRule {
        rel: "Library/Caches/node-gyp",
        label: "node-gyp",
    },
    CacheRule {
        rel: "Library/Caches/Homebrew",
        label: "Homebrew",
    },
    CacheRule {
        rel: "Library/Caches/go-build",
        label: "Go build cache",
    },
    CacheRule {
        rel: "Library/Caches/typescript",
        label: "TypeScript",
    },
    CacheRule {
        rel: "Library/Caches/composer",
        label: "Composer",
    },
    CacheRule {
        rel: "Library/Caches/JetBrains",
        label: "JetBrains IDEs",
    },
    CacheRule {
        rel: "Library/Caches/Firefox",
        label: "Firefox",
    },
    CacheRule {
        rel: "Library/Caches/Mozilla",
        label: "Mozilla",
    },
    CacheRule {
        rel: "Library/Caches/Yandex",
        label: "Yandex Browser",
    },
    CacheRule {
        rel: "Library/Caches/com.apple.Music",
        label: "Apple Music",
    },
    CacheRule {
        rel: "Library/Caches/SiriTTS",
        label: "Siri TTS",
    },
    CacheRule {
        rel: "Library/Caches/@deepseek-aidsh-desktop-updater",
        label: "DeepSeek Harness updater",
    },
    CacheRule {
        rel: "Library/Caches/io.podmandesktop.PodmanDesktop",
        label: "Podman Desktop",
    },
    CacheRule {
        rel: "Library/Caches/draw.io-updater",
        label: "draw.io updater",
    },
    CacheRule {
        rel: "Library/Caches/yandexmusic-updater",
        label: "Yandex Music updater",
    },
    CacheRule {
        rel: "Library/Developer/Xcode/DerivedData",
        label: "Xcode DerivedData",
    },
    CacheRule {
        rel: "Library/Developer/CoreSimulator/Caches",
        label: "CoreSimulator",
    },
    CacheRule {
        rel: ".npm/_cacache",
        label: "npm",
    },
    CacheRule {
        rel: ".npm/_npx",
        label: "npx",
    },
    CacheRule {
        rel: ".cache/codex-runtimes",
        label: "Codex runtimes",
    },
    CacheRule {
        rel: ".cache/selenium",
        label: "Selenium",
    },
    CacheRule {
        rel: ".cache/uv",
        label: "uv",
    },
    CacheRule {
        rel: ".cargo/registry/cache",
        label: "Cargo registry",
    },
];

pub fn is_known_cache(rel: &str) -> bool {
    CACHE_RULES.iter().any(|rule| rule.rel == rel)
}

pub fn category_enabled(category: Category, options: &Options) -> bool {
    match category {
        Category::Leftover => options.categories.leftovers,
        Category::Cache => options.categories.caches,
        Category::Trash => options.categories.trash,
    }
}

/// Хвосты удалённых приложений удаляются только по флагу и не моложе срока.
fn leftover_is_old_enough(candidate: &Candidate, options: &Options) -> bool {
    let limit = options.older_than.unwrap_or(30);
    crate::human::age_days(candidate.modified) >= limit
}

/// Будет ли кандидат удалён при текущих флагах.
pub fn should_delete(candidate: &Candidate, options: &Options) -> bool {
    if candidate.foreign_mount {
        // Внутри путь есть смонтированный том: удаление ушло бы на него.
        return false;
    }
    if !category_enabled(candidate.category, options) {
        return false;
    }
    match candidate.category {
        Category::Cache => candidate.safe || options.all_caches,
        Category::Leftover => {
            options.include_leftovers && leftover_is_old_enough(candidate, options)
        }
        Category::Trash => options.include_trash,
    }
}

/// Человекочитаемое действие для таблицы.
pub fn action_label(candidate: &Candidate, options: &Options) -> &'static str {
    if !category_enabled(candidate.category, options) {
        return "категория выключена";
    }
    if candidate.foreign_mount {
        return "другой том";
    }
    if should_delete(candidate, options) {
        return if candidate.category == Category::Leftover && !options.permanent {
            "в корзину"
        } else {
            "удалить"
        };
    }
    match candidate.category {
        Category::Cache => "нужен --all-caches",
        Category::Leftover => {
            if !options.include_leftovers {
                "нужен --leftovers"
            } else {
                "моложе срока"
            }
        }
        Category::Trash => "нужен --trash",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{Command, Options};
    use crate::scan::{Candidate, Category};
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn candidate(category: Category, safe: bool, days_old: u64) -> Candidate {
        Candidate {
            path: PathBuf::from("/tmp/x"),
            category,
            safe,
            foreign_mount: false,
            bytes: 10,
            modified: Some(SystemTime::now() - Duration::from_secs(days_old * 86_400)),
            note: String::new(),
        }
    }

    fn options() -> Options {
        Options {
            command: Command::Clean,
            ..Options::default()
        }
    }

    #[test]
    fn safe_caches_delete_by_default() {
        assert!(should_delete(
            &candidate(Category::Cache, true, 0),
            &options()
        ));
    }

    #[test]
    fn unknown_caches_need_flag() {
        let mut base = options();
        assert!(!should_delete(&candidate(Category::Cache, false, 0), &base));
        base.all_caches = true;
        assert!(should_delete(&candidate(Category::Cache, false, 0), &base));
    }

    #[test]
    fn leftovers_need_flag_and_age() {
        let mut base = options();
        let fresh = candidate(Category::Leftover, false, 2);
        let old = candidate(Category::Leftover, false, 60);
        base.include_leftovers = true;
        assert!(!should_delete(&fresh, &base));
        assert!(should_delete(&old, &base));
        base.older_than = Some(0);
        assert!(should_delete(&fresh, &base));
        base.include_leftovers = false;
        assert!(!should_delete(&old, &base));
    }

    #[test]
    fn foreign_device_is_not_deleted() {
        let mut item = candidate(Category::Cache, true, 0);
        item.foreign_mount = true;
        let base = options();
        assert!(!should_delete(&item, &base));
        assert_eq!(action_label(&item, &base), "другой том");
    }

    #[test]
    fn trash_needs_flag() {
        let mut base = options();
        assert!(!should_delete(&candidate(Category::Trash, false, 0), &base));
        base.include_trash = true;
        assert!(should_delete(&candidate(Category::Trash, false, 0), &base));
    }

    #[test]
    fn category_filter_respected() {
        let mut base = options();
        base.categories.caches = false;
        assert!(!should_delete(&candidate(Category::Cache, true, 0), &base));
    }
}
