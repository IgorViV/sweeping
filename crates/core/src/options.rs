//! Конфигурация сканирования и очистки (без разбора argv — он в CLI).

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Scan,
    Clean,
}

#[derive(Clone, Copy, Debug)]
pub struct Categories {
    pub leftovers: bool,
    pub caches: bool,
    pub trash: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Self {
            leftovers: true,
            caches: true,
            trash: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub command: Command,
    pub json: bool,
    pub min_size: u64,
    pub older_than: Option<u64>,
    pub include_leftovers: bool,
    pub all_caches: bool,
    pub include_trash: bool,
    pub yes: bool,
    pub dry_run: bool,
    pub permanent: bool,
    pub root: Option<PathBuf>,
    pub categories: Categories,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            command: Command::Scan,
            json: false,
            min_size: 1024 * 1024,
            older_than: None,
            include_leftovers: false,
            all_caches: false,
            include_trash: false,
            yes: false,
            dry_run: false,
            permanent: false,
            root: None,
            categories: Categories::default(),
        }
    }
}
