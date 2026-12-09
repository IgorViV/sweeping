//! Разбор аргументов командной строки (без внешних зависимостей).

use std::path::PathBuf;

use crate::human::parse_size;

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

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Help,
    Version,
    Usage(String),
}

pub const HELP: &str = "\
sweepings — безопасная очистка диска macOS

Использование:
  sweepings scan  [опции]        показать кандидатов на удаление
  sweepings clean [опции]        удалить (по умолчанию — пробный прогон)

Опции:
  --json                 вывод в JSON (для scan/clean)
  --min-size <SIZE>      минимальный размер кандидата (по умолчанию 1M;
                         на корзину не действует — она очищается целиком)
  --older-than <DAYS>    минимальный возраст в днях (для хвостов по умолчанию 30)
  --leftovers            разрешить обработку данных неустановленных приложений
  --permanent            хвосты удалять сразу, а не перемещать в ~/.Trash
  --all-caches           разрешить удаление неклассифицированных кэшей
  --trash                разрешить очистку ~/.Trash
  --category <LIST>      ограничить категории: leftovers,caches,trash
  --root <DIR>           работать с другим домашним каталогом (не /)
  --yes                  действительно удалять (без него clean — dry-run)
  --dry-run              печатать план, ничего не удалять
  -h, --help             эта справка
  -V, --version          версия

Безопасность:
  * удаляются только пути внутри домашнего каталога и только из разрешённых
    подкаталогов (~/Library/..., ~/.cache, ~/.npm, ~/.cargo, ~/.Trash);
  * символические ссылки не удаляются, не разыменовываются и не допускаются
    ни в одном компоненте пути;
  * пути и вложенные каталоги на других томах (mount points) не удаляются;
  * данные неустановленных приложений удаляются только с --leftovers и
    соблюдением --older-than; по умолчанию они перемещаются в ~/.Trash,
    а --permanent удаляет их сразу;
  * журнал действий: ~/.sweepings/journal.jsonl (права 0600; симлинки не
    разыменовываются);
  * без --yes ничего не удаляется.
";

fn parse_categories(value: &str) -> Result<Categories, ParseError> {
    let mut categories = Categories {
        leftovers: false,
        caches: false,
        trash: false,
    };
    for part in value.split(',') {
        match part.trim() {
            "leftovers" => categories.leftovers = true,
            "caches" => categories.caches = true,
            "trash" => categories.trash = true,
            "" => {}
            other => {
                return Err(ParseError::Usage(format!(
                    "неизвестная категория: {other} (ожидается leftovers, caches, trash)"
                )))
            }
        }
    }
    if !categories.leftovers && !categories.caches && !categories.trash {
        return Err(ParseError::Usage(
            "--category: не указано ни одной категории".to_string(),
        ));
    }
    Ok(categories)
}

fn parse_days(value: &str) -> Result<u64, ParseError> {
    value
        .trim()
        .trim_end_matches('d')
        .parse()
        .map_err(|_| ParseError::Usage(format!("--older-than: не число дней: {value}")))
}

pub fn parse(args: &[String]) -> Result<Options, ParseError> {
    let mut options = Options::default();
    let mut command_seen = false;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "scan" | "clean" => {
                if command_seen {
                    return Err(ParseError::Usage("команда указана дважды".to_string()));
                }
                options.command = if arg == "scan" {
                    Command::Scan
                } else {
                    Command::Clean
                };
                command_seen = true;
            }
            "--json" => options.json = true,
            "--yes" | "-y" => options.yes = true,
            "--dry-run" => options.dry_run = true,
            "--leftovers" => options.include_leftovers = true,
            "--permanent" => options.permanent = true,
            "--all-caches" => options.all_caches = true,
            "--trash" => options.include_trash = true,
            "-h" | "--help" => return Err(ParseError::Help),
            "-V" | "--version" => return Err(ParseError::Version),
            "--min-size" | "--older-than" | "--category" | "--root" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| ParseError::Usage(format!("{arg} требует значение")))?;
                match arg {
                    "--min-size" => {
                        options.min_size = parse_size(value).map_err(ParseError::Usage)?
                    }
                    "--older-than" => options.older_than = Some(parse_days(value)?),
                    "--category" => options.categories = parse_categories(value)?,
                    "--root" => options.root = Some(PathBuf::from(value)),
                    _ => unreachable!(),
                }
            }
            other if other.starts_with("--min-size=") => {
                options.min_size =
                    parse_size(&other["--min-size=".len()..]).map_err(ParseError::Usage)?
            }
            other if other.starts_with("--older-than=") => {
                options.older_than = Some(parse_days(&other["--older-than=".len()..])?)
            }
            other if other.starts_with("--category=") => {
                options.categories = parse_categories(&other["--category=".len()..])?
            }
            other if other.starts_with("--root=") => {
                options.root = Some(PathBuf::from(&other["--root=".len()..]))
            }
            other => {
                return Err(ParseError::Usage(format!(
                    "неизвестный аргумент: {other}\n\n{HELP}"
                )))
            }
        }
        index += 1;
    }
    if options.dry_run {
        options.yes = false;
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults_are_scan() {
        let options = parse(&args(&[])).unwrap();
        assert_eq!(options.command, Command::Scan);
        assert!(!options.yes);
        assert!(!options.permanent);
        assert_eq!(options.min_size, 1024 * 1024);
    }

    #[test]
    fn parses_clean_flags() {
        let options = parse(&args(&[
            "clean",
            "--yes",
            "--leftovers",
            "--permanent",
            "--trash",
            "--older-than",
            "7",
            "--min-size=10M",
            "--root",
            "/tmp/fake",
        ]))
        .unwrap();
        assert_eq!(options.command, Command::Clean);
        assert!(options.yes && options.include_leftovers && options.include_trash);
        assert!(options.permanent);
        assert_eq!(options.older_than, Some(7));
        assert_eq!(options.min_size, 10 * 1024 * 1024);
        assert_eq!(options.root.unwrap().to_str().unwrap(), "/tmp/fake");
    }

    #[test]
    fn dry_run_wins_over_yes() {
        let options = parse(&args(&["clean", "--yes", "--dry-run"])).unwrap();
        assert!(!options.yes);
    }

    #[test]
    fn category_parsing() {
        let options = parse(&args(&["scan", "--category", "caches,trash"])).unwrap();
        assert!(options.categories.caches && options.categories.trash);
        assert!(!options.categories.leftovers);
        assert!(matches!(
            parse(&args(&["scan", "--category", "bogus"])),
            Err(ParseError::Usage(_))
        ));
    }

    #[test]
    fn help_and_version() {
        assert!(matches!(parse(&args(&["--help"])), Err(ParseError::Help)));
        assert!(matches!(parse(&args(&["-V"])), Err(ParseError::Version)));
    }

    #[test]
    fn rejects_unknown() {
        assert!(parse(&args(&["--nope"])).is_err());
        assert!(parse(&args(&["clean", "--min-size"])).is_err());
    }
}
