//! diskjanitor — безопасная очистка диска macOS.
//!
//! Ищет данные неустановленных приложений и кэши, показывает размеры и
//! удаляет только по явному подтверждению (`--yes`) и в разрешённых каталогах.

mod apps;
mod clean;
mod cli;
mod human;
mod journal;
mod leftover;
mod report;
mod rules;
mod scan;

use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(cli::ParseError::Help) => {
            print!("{}", cli::HELP);
            return;
        }
        Err(cli::ParseError::Version) => {
            println!("diskjanitor {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Err(cli::ParseError::Usage(message)) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };

    let root = match options.root.clone() {
        Some(root) => root,
        None => match default_home() {
            Ok(root) => root,
            Err(message) => {
                eprintln!("diskjanitor: {message}");
                std::process::exit(2);
            }
        },
    };
    let root = match root.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("diskjanitor: каталог {}: {error}", root.display());
            std::process::exit(1);
        }
    };
    if root == Path::new("/") {
        eprintln!("diskjanitor: работа с корнем файловой системы запрещена; укажите --root <DIR>");
        std::process::exit(2);
    }

    let apps = apps::InstalledApps::load(&root);
    let candidates = scan::collect(&root, &apps, &options);

    match options.command {
        cli::Command::Scan => {
            if options.json {
                report::json(&root, &candidates, &options);
            } else {
                report::table(&root, &candidates, &options);
            }
        }
        cli::Command::Clean => clean::run(&root, &candidates, &options),
    }
}

fn default_home() -> Result<PathBuf, String> {
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
        _ => Err("HOME не задан; укажите --root <DIR>".to_string()),
    }
}
