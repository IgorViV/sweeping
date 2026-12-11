//! sweepings — безопасная очистка диска macOS.
//!
//! Ищет данные неустановленных приложений и кэши, показывает размеры и
//! удаляет только по явному подтверждению (`--yes`) и в разрешённых каталогах.

mod cli;
mod report;

use std::path::{Path, PathBuf};

use sweepings_core::{clean, scan, Command, InstalledApps};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(cli::ParseError::Help) => {
            print!("{}", cli::HELP);
            return;
        }
        Err(cli::ParseError::Version) => {
            println!("sweepings {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Err(cli::ParseError::Usage(message)) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };

    cli::warn_ignored(&options);

    let root = match options.root.clone() {
        Some(root) => root,
        None => match default_home() {
            Ok(root) => root,
            Err(message) => {
                eprintln!("sweepings: {message}");
                std::process::exit(2);
            }
        },
    };
    let root = match root.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("sweepings: каталог {}: {error}", root.display());
            std::process::exit(1);
        }
    };
    if !root.is_dir() {
        eprintln!("sweepings: {}: не каталог", root.display());
        std::process::exit(2);
    }
    if root == Path::new("/") {
        eprintln!("sweepings: работа с корнем файловой системы запрещена; укажите --root <DIR>");
        std::process::exit(2);
    }

    let apps = InstalledApps::load(&root);
    let scan_result = scan::collect(&root, &apps, &options);

    match options.command {
        Command::Scan => {
            if options.json {
                report::json(&root, &scan_result, &options);
            } else {
                report::table(&root, &scan_result, &options);
            }
        }
        Command::Clean => {
            let planned = clean::plan(&scan_result.candidates, &options);
            if !options.yes {
                report::clean_dry_run(&root, &planned, &options);
                return;
            }
            let execution = clean::execute(&root, &planned, &options);
            report::clean_result(&root, &execution, &options);
            if execution.has_errors() {
                std::process::exit(1);
            }
        }
    }
}

fn default_home() -> Result<PathBuf, String> {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
        _ => Err("HOME не задан; укажите --root <DIR>".to_string()),
    }
}
