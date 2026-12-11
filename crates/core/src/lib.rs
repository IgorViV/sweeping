//! Ядро `sweepings`: поиск данных удалённых приложений и кэшей, политика
//! удаления и безопасное выполнение операций.
//!
//! Слой не зависит от argv и не печатает пользовательский вывод: CLI и GUI
//! используют одни и те же типы и проверки, а форматирование остаётся на
//! стороне интерфейса.

pub mod apps;
pub mod clean;
pub mod human;
pub mod journal;
pub mod leftover;
pub mod options;
pub mod rules;
pub mod scan;

pub use apps::InstalledApps;
pub use clean::{execute, plan, Execution};
pub use options::{Categories, Command, Options};
pub use scan::{
    collect, path_size, Candidate, Category, ScanResult, SizeInfo, SkipReason, Skipped,
};

/// Версия JSON-контракта для `scan`/`clean`/журнала.
///
/// Меняется только при несовместимом изменении: удаление/переименование
/// полей, смена типа или семантики. Добавление необязательных полей версию
/// не повышает. Правила — в `docs/JSON.md`.
pub const JSON_SCHEMA_VERSION: u32 = 1;
