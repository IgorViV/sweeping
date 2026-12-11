# Архитектура sweepings

Документ описывает устройство утилиты `sweepings` версии `0.1.0`: слои, модель
данных, поток выполнения, инварианты безопасности и известные архитектурные
долги. Цифры (LOC, число тестов, размер бинаря) приведены по состоянию на
декабрь 2026.

Связанные документы: [README](../README.md) — пользовательская документация,
[ядро](../crates/core/README.md) — библиотечный крейт,
[JSON-контракт](JSON.md) — машинный вывод,
[CI](../.github/workflows/ci.yml) — проверки, [тесты](../tests/cli.rs) —
интеграционные сценарии.

---

## Содержание

1. [Назначение и границы](#1-назначение-и-границы)
2. [Архитектурный стиль](#2-архитектурный-стиль)
3. [Карта модулей](#3-карта-модулей)
4. [Поток выполнения](#4-поток-выполнения)
5. [Модель данных](#5-модель-данных)
6. [Жизненный цикл кандидата](#6-жизненный-цикл-кандидата)
7. [Слой знаний](#7-слой-знаний)
8. [Сканирование](#8-сканирование)
9. [Очистка](#9-очистка)
10. [Безопасность](#10-безопасность)
11. [Контракты вывода](#11-контракты-вывода)
12. [Тестирование](#12-тестирование)
13. [Сборка, CI, производительность](#13-сборка-ci-производительность)
14. [Ключевые решения и компромиссы](#14-ключевые-решения-и-компромиссы)
15. [Точки синхронизации](#15-точки-синхронизации)
16. [Оценка: сильные стороны и долги](#16-оценка-сильные-стороны-и-долги)
17. [Глоссарий](#17-глоссарий)

---

## 1. Назначение и границы

`sweepings` — консольная утилита для macOS, которая находит **данные
удалённых приложений** и **кэши**, показывает их размеры и удаляет только по
явному подтверждению. Хвосты приложений по умолчанию перемещаются в корзину,
кэши удаляются сразу; действия пишутся в журнал.

**Цели:**

- предсказуемый, неинтерактивный CLI для ручных запусков и автоматизации;
- безопасность по умолчанию: без `--yes` ничего не удаляется, без флага не
  трогается категория, хвосты — только после возрастного порога;
- аудируемость: один бинарь без зависимостей, JSON-вывод и журнал.

**Не цели:** GUI/TUI, удаление самих приложений (uninstall), работа с
root-каталогами и системными путями, кроссплатформенность, точный учёт
APFS-клонов и hardlinks.

**Ключевые метрики:**

| Показатель | Значение |
|---|---|
| Модулей | 11 (8 в ядре + 3 в CLI) |
| Строк в `crates/core` + `src/` | 3 016 |
| Строк интеграционных тестов | 700 |
| Тестов | 66 (36 unit core + 7 unit CLI + 23 integration) |
| Внешних зависимостей | 0 |
| `unsafe` | 0 |
| Release-бинарь | ≈541 КиБ (553 872 байт) |
| MSRV | Rust 1.70 |
| Платформа | macOS |

---

## 2. Архитектурный стиль

Это **пакетный CLI-конвейер с выделенным слоем политики безопасности**. Один
процесс, один проход «разобрать аргументы → найти → решить → сделать →
отчитаться», без состояния между запусками (единственное персистентное
состояние — журнал действий).

Композиция строится на трёх принципах:

1. **Знания отделены от механики.** «Что считается мусором» живёт в
   `apps` / `leftover` / `rules`; «как обходить и удалять» — в
   `scan` / `clean`; «как показать» — в `report` / `human`.
2. **Политика — чистые функции.** `should_delete`, `is_plausible_leftover`,
   `token_matches`, `age_days` не трогают файловую систему и тестируются
   юнит-тестами.
3. **Единый источник кандидатов.** `scan` и `clean` вызывают один и тот же
   `collect`: нельзя удалить то, чего не было в `scan`.

Осознанный обмен: простота и аудируемость важнее расширяемости. Новые правила
кэшей и системные имена добавляются правкой констант в коде, а не конфигом.

---

## 3. Карта модулей

Ядро вынесено в библиотечный крейт `sweepings-core`, CLI остаётся корневым
пакетом `sweepings` (имя, README, тесты и `cargo install` не меняются).

```mermaid
flowchart TD
    subgraph core["sweepings-core (lib, MIT)"]
        options["options.rs"]
        scan["scan.rs"]
        apps["apps.rs"]
        leftover["leftover.rs"]
        rules["rules.rs"]
        clean["clean.rs"]
        journal["journal.rs"]
        human["human.rs"]
    end

    subgraph bin["sweepings (bin, MIT)"]
        main["main.rs"]
        cli["cli.rs"]
        report["report.rs"]
    end

    main --> cli
    main --> apps
    main --> scan
    main --> clean
    main --> report

    cli --> options
    cli --> human
    apps --> human
    leftover --> human
    journal --> human

    scan --> apps
    scan --> leftover
    scan --> rules
    scan --> human

    rules --> options
    rules --> scan
    rules --> human

    clean --> options
    clean --> rules
    clean --> scan
    clean --> journal
    clean --> human

    report --> options
    report --> clean
    report --> rules
    report --> scan
    report --> journal
    report --> human

    journal --> scan

    classDef cycle fill:#ffe3e3,stroke:#c62828,stroke-width:2px;
    class scan,rules cycle;
```

**Ядро `sweepings-core` (lib, MIT):**

| Модуль | LOC | Ответственность | Зависит от |
|---|---:|---|---|
| [options.rs](../crates/core/src/options.rs) | 61 | `Command`, `Categories`, `Options` — конфигурация без argv | — |
| [scan.rs](../crates/core/src/scan.rs) | 524 | обход, фильтры, размеры; модель `Category`/`Candidate` | apps, leftover, rules, human |
| [apps.rs](../crates/core/src/apps.rs) | 371 | множество токенов установленных приложений | human |
| [leftover.rs](../crates/core/src/leftover.rs) | 260 | политика «это хвост?», системный denylist | human |
| [rules.rs](../crates/core/src/rules.rs) | 256 | каталог кэшей и политика удаления | options, scan, human |
| [clean.rs](../crates/core/src/clean.rs) | 327 | `plan`/`execute`: удаление, корзина, журнал | options, rules, scan, journal, human |
| [journal.rs](../crates/core/src/journal.rs) | 100 | JSONL-журнал, best-effort | scan, human |
| [human.rs](../crates/core/src/human.rs) | 467 | размеры, возраст, имена, безопасность путей, права, JSON-escape | — |

**CLI `sweepings` (bin, MIT):**

| Модуль | LOC | Ответственность | Зависит от |
|---|---:|---|---|
| [main.rs](../src/main.rs) | 90 | точка входа, разрешение `root`, диспетчеризация | cli, apps, scan, clean, report |
| [cli.rs](../src/cli.rs) | 241 | ручной парсер аргументов, `HELP` | options, human |
| [report.rs](../src/report.rs) | 290 | таблица/JSON для `scan`, dry-run и результат `clean` | options, clean, rules, scan, journal, human |

Итого 3 016 строк в коде (включая `lib.rs`), 2 395 из них — ядро.

Три особенности видны на графе:

- **Цикл `scan ↔ rules`** (выделен красным) остаётся внутри ядра. `scan`
  использует `CACHE_RULES`, `is_known_cache` и `category_enabled`; `rules`
  использует `scan::Candidate` и `Category`. Вынос модели в `model.rs`
  разорвал бы цикл: `scan → rules → model`, `scan → model`.
- **Ядро не печатает и не завершает процесс.** `clean::plan` и
  `clean::execute` возвращают данные (`Execution`), а форматирование и
  `process::exit` живут в CLI. Это и есть подготовка к GUI: тот же core можно
  подключить к SwiftUI или вызвать через CLI JSON.
- **`human` — это четыре модуля в одном:** форматирование и разбор
  (`human`, `parse_size`), имена (`normalize`), **безопасность путей**
  (`safe_target`), права доступа и JSON-escape. Самое нагруженное место
  приложения соседствует с паддингом таблиц.

---

## 4. Поток выполнения

```
argv
 └─ cli::parse ──► Options
      ├─ HOME / --root ──► canonicalize ──► root (не "/")
      ├─ InstalledApps::load ──► tokens
      └─ scan::collect ──► ScanResult (candidates + skipped)
            ├─ Command::Scan ──► report::table / report::json
            └─ Command::Clean
                  ├─ clean::plan ──► planned
                  ├─ sort: trash → cache → leftover
                  ├─ без --yes ──► план (JSON или таблица)
                  └─ с --yes ──► execute
                        ├─ move_to_trash ──► journal::record
                        ├─ remove_candidate ──► journal::record
                        └─ итог, exit 0 / 1
```

| Фаза | Эффект | Модуль |
|---|---|---|
| Разбор аргументов | чистый | `cli::parse` |
| Разрешение `root` | I/O: canonicalize, проверка `/` | `main` |
| Инвентаризация приложений | I/O, при бинарных plist — подпроцесс `defaults` | `apps::load` |
| Сбор кандидатов | I/O, параллельное измерение | `scan::collect` |
| Показ | чистый | `report` |
| Мутация | I/O | `clean`, `journal` |

`scan` и `clean` отличаются только финальной фазой. План `clean` — это
фильтр `should_delete` над тем же снимком кандидатов, который показывает
`scan`; повторная проверка `safe_target` перед каждой мутацией добавляет
второй слой защиты.

---

## 5. Модель данных

| Тип | Где | Роль |
|---|---|---|
| `Command` | [options.rs](../crates/core/src/options.rs) | `Scan` или `Clean`; по умолчанию `Scan` |
| `Categories` | options.rs | три `bool`: какие категории включены |
| `Options` | options.rs | 12 полей: команда, `--json`, пороги, флаги, `root` |
| `ParseError` | [cli.rs](../src/cli.rs) | `Help` / `Version` / `Usage(String)` |
| `Category` | [scan.rs](../crates/core/src/scan.rs#L17) | `Leftover` / `Cache` / `Trash`; `as_str()` для UI, `id()` для JSON |
| `Spec` | scan.rs (приватный) | кандидат до измерения: путь, категория, `safe`, `note` |
| `Candidate` | [scan.rs](../crates/core/src/scan.rs#L42) | `Spec` + `bytes` + `modified` + `foreign_mount` |
| `ScanResult` | scan.rs | `candidates` + `skipped` |
| `Skipped` | scan.rs | путь, категория, `reason`, `bytes?`, `detail?` |
| `SkipReason` | scan.rs | `too_small` / `unsafe_path` |
| `CacheRule` | [rules.rs](../crates/core/src/rules.rs#L6) | статическая пара `(rel, label)` известного кэша |
| `InstalledApps` | [apps.rs](../crates/core/src/apps.rs#L40) | инкапсулированный `HashSet<String>` токенов |

Замечания:

- **`Spec → Candidate`** — правильная оптимизация: дорогие `size`/`mtime`
  считаются один раз, уже после дешёвых фильтров.
- **`safe`** означает не «путь безопасен», а «это известное правило кэша».
  Имя стоит уточнить (`known_cache`), иначе поле читается неверно.
- **`modified: Option<SystemTime>`**; `age_days(None) = 0`, поэтому при
  `--older-than 0` кандидат с неизвестным mtime тоже проходит порог.
- **`Categories` дублирует `Category`** (три `bool` против enum). Два
  источника истины; мост — `category_enabled`.
- **`Options` — «общая» структура для двух команд.** Представимы невалидные
  комбинации (`--permanent` при `scan`), которые просто игнорируются. Это
  плата за простой парсер.
- **`note`** — презентационное поле внутри доменного типа; безвредно, но
  смешивает слои.

---

## 6. Жизненный цикл кандидата

```mermaid
stateDiagram-v2
    [*] --> Spec: запись найдена
    Spec --> Rejected: dot/UUID/.lock/.sock, симлинк, фильтр категории
    Spec --> Candidate: safe_target, размер, mtime
    Candidate --> Rejected: --min-size (кроме корзины)
    Candidate --> Planned: should_delete = true
    Candidate --> Skipped: нет флага, возраст, категория выключена
    Planned --> Moved: хвост без --permanent
    Planned --> Removed: кэш, корзина или --permanent
    Moved --> [*]
    Removed --> [*]
    Skipped --> [*]
    Rejected --> [*]

    note right of Planned
        Стабильная сортировка:
        trash → cache → leftover
    end note
```

Порядок `trash → cache → leftover` — не косметика: он гарантирует, что
перемещённый в корзину хвост не будет стёрт в том же запуске при `--trash`.

---

## 7. Слой знаний

### 7.1. Установленные приложения ([apps.rs](../crates/core/src/apps.rs))

Источники: `/Applications`, `/System/Applications`, их `Utilities`,
`$HOME/Applications`. Подкаталоги обходятся на два уровня вглубь (вендорские
папки вроде `Adobe Photoshop 2024/`), внутрь `.app` обход не заходит. Для
каждого найденного `.app` собираются:

- имя бандла (нормализованное, минимум 3 символа);
- `CFBundleIdentifier` и его части (минимум 4 символа). Бинарный plist
  читается через `/usr/bin/defaults read`, XML — ручным поиском
  `CFBundleIdentifier`/`<string>`.

Сопоставление ([token_matches](../crates/core/src/apps.rs#L138)) — эвристики: равенство,
префикс кандидата (≥5), суффикс (≥3), префикс токена (≥5). Дополнительно
проверяются варианты имени:

| Вариант | Пример | Зачем |
|---|---|---|
| нормализованное | `Visual Studio Code` → `visualstudiocode` | базовое сравнение |
| без vendor-префикса | `com.google.Chrome` → `googlechrome` | bundle id |
| первый сегмент до точки | `zoom.us` → `zoom` | каталоги вида `имя.tld` |
| остаток group-контейнера | `group.net.whatsapp.WhatsApp` → `whatsapp…` | групповые контейнеры |

`GENERIC` (25 общих слов) и Apple-префиксы защищают по умолчанию. Философия:
**ложное «установлено» безопаснее ложного «хвост»**, поэтому переобобщение —
намеренный компромисс.

### 7.2. Политика хвостов ([leftover.rs](../crates/core/src/leftover.rs))

Три уровня защиты имени:

1. **Статический denylist** — 39 системных имён: `MobileSync`, `AddressBook`,
   `CallHistoryDB`, `DiagnosticReports`, `Knowledge`, `IntelligenceFlow`…
2. **Apple-префиксы** — `com.apple.*`, `org.apple.*`, `group.com.apple.*`,
   `group.org.apple.*`.
3. **Динамическая сверка** ([system_tokens](../crates/core/src/leftover.rs#L102)) —
   множество имён из `/System/Library/{Frameworks,PrivateFrameworks,LaunchAgents,LaunchDaemons}`,
   с правилом «демон = имя фреймворка + `d`» (`AskPermission` →
   `askpermissiond`). Строится лениво через `OnceLock` (~3 700 записей, один
   раз на процесс).

Затем проверяется форма имени:

- reverse-DNS (54 префикса: `com`, `org`, `ru`, `io`, …) → хвост;
- простое имя короче 6 нормализованных символов → не хвост;
- для `Preferences` — только reverse-DNS и только `.plist`.

Порядок важен: системная проверка идёт **до** эвристик, чтобы `com.apple.*`
не стал «хвостом» из-за отсутствия `.app`-бандла.

### 7.3. Каталог кэшей и политика ([rules.rs](../crates/core/src/rules.rs))

24 известных правила (`pip`, `npm`, `Homebrew`, `Firefox`, `Yandex`,
`Xcode DerivedData`, `uv`, `Cargo registry`…). Политика удаления — чистая
функция [should_delete](../crates/core/src/rules.rs#L131):

| Категория | Флаг | Возраст | Действие по умолчанию |
|---|---|---|---|
| Кэш известный | — | — | удалить |
| Кэш неизвестный | `--all-caches` | — | удалить |
| Хвост | `--leftovers` | `age ≥ --older-than` (30 дней) | в корзину; `--permanent` → удалить |
| Корзина | `--trash` | — | очистить содержимое |

`--category leftovers,caches,trash` ограничивает и `scan`, и `clean` — фильтр
применяется в `collect`, до измерения размеров. `action_label` — обратная
функция для таблицы («нужен --leftovers», «моложе срока»).

---

## 8. Сканирование

Сканирование реализовано в [scan.rs](../crates/core/src/scan.rs).

| Источник | Пути | Категория | Фильтры |
|---|---|---|---|
| Корзина | `~/.Trash` | trash | непустая, не симлинк |
| Известные кэши | 24 правила из `rules.rs` | cache | не симлинк |
| Хвосты | 7 каталогов `~/Library/...` | leftover | см. ниже |
| Неизвестные кэши | `~/Library/Caches`, `~/.cache` | cache | не симлинк, не известное правило |

Каталоги хвостов: `Application Support`, `Containers`, `Saved Application
State`, `HTTPStorages`, `Application Scripts`, `Logs`, `Preferences`.
Отбрасываются: dot-файлы, UUID-имена, `.lock`/`.sock`, симлинки; для
`Preferences` — не `.plist` и не bundle-id.

Алгоритм:

1. Собрать `Spec` из всех источников, дедупликация через `HashSet<PathBuf>`.
2. Отбросить выключенные категории и всё, что не проходит `safe_target`.
3. Посчитать размеры (параллельно), затем `mtime`.
4. Применить `--min-size` (кроме корзины), собрать `Candidate`.
5. Отсортировать по убыванию размера.

Измерение ([path_size](../crates/core/src/scan.rs#L367)) — итеративный обход со стеком,
без рекурсии; симлинки пропускаются; суммируются длины файлов (не блоки, не
hardlinks, не APFS-клоны). Одновременно сравнивается `st_dev` каждого
каталога с устройством корня: если внутри есть смонтированный том, обход не
заходит на него, а кандидат помечается `foreign_mount` и не удаляется
(`scan` показывает действие «другой том»). Параллелизм — `thread::scope` +
`AtomicUsize` + `Mutex<Vec<u64>>`, до 8 потоков, только если кандидатов ≥4;
иначе последовательно.

Корзина — особый случай: пустая не показывается, `--min-size` к ней не
применяется (иначе `clean --yes --trash` молча ничего бы не делал для
маленькой корзины).

---

## 9. Очистка

Реализация — [clean.rs](../crates/core/src/clean.rs) (`plan` и `execute`). Ядро разделяет
планирование и выполнение и не печатает пользовательский вывод.

1. [`plan`](../crates/core/src/clean.rs) отбирает кандидатов по
   `should_delete` и стабильно сортирует: trash (0) → cache (1) →
   leftover (2). Внутри категории сохраняется порядок «по убыванию размера».
2. Без `--yes` CLI печатает план (таблица или JSON); журнал не пишется.
3. С `--yes` — [`execute`](../crates/core/src/clean.rs) последовательно
   выполняет план:
   - хвост без `--permanent` → `move_to_trash`: `safe_target` →
     `ensure_same_device_tree` → `ensure_trash` (реальный каталог,
     канонически `root/.Trash`, при создании `0700`) → `unique_destination`
     (`Имя (n)`, до 10 000) → `rename`;
   - иначе `remove_candidate`: `safe_target` → `ensure_same_device_tree` →
     для корзины `empty_directory` (каталог остаётся; ошибки по отдельным
     записям не прерывают очистку остальных), иначе
     `remove_dir_all`/`remove_file`.
4. После каждой успешной мутации — `journal::record`.
5. Ошибки аккумулируются в `Execution.errors`, выполнение продолжается.
   `execute` не завершает процесс: CLI печатает результат и делает `exit 1`,
   если ошибки есть.

`Execution` — граница для GUI: приложение получает списки `deleted`/`moved`,
байты и ошибки, а не парсит stdout. Перенос в корзину — это `rename` в
пределах той же файловой системы; при `EXDEV` (корзина на другом томе)
операция честно падает с ошибкой, а не копирует данные.

---

## 10. Безопасность

| # | Инвариант | Реализация | Что защищает |
|---|---|---|---|
| 1 | Корень канонизирован и не `/` | `main` | случайный запуск от системного корня |
| 2 | Удаление только в 13 разрешённых подкаталогах | [`allowed_roots`](../crates/core/src/human.rs#L123), [`safe_target`](../crates/core/src/human.rs#L236) | данные вне `~/Library`/`.cache`/`.npm`/`.cargo`/`.Trash`/`Library/Developer` |
| 3 | Нет симлинков ни в одном компоненте пути | [`has_symlink_component`](../crates/core/src/human.rs#L146), финальная проверка, канонизация | подмена каталога ссылкой на внешний диск |
| 4 | Явное намерение | `--yes`, флаги категорий, возрастной порог | случайное удаление |
| 5 | Обратимость хвостов | [`is_move`](../crates/core/src/clean.rs#L94) | потеря данных при обычном `--leftovers` |
| 6 | Повторная проверка перед мутацией | `safe_target` в `move_to_trash`/`remove_candidate` | дрейф между сканом и удалением |
| 7 | Корзина — настоящий каталог `root/.Trash` | [`ensure_trash`](../crates/core/src/clean.rs#L140) | перенос «в никуда» через подменённый `.Trash` |
| 8 | Журнал приватен и не идёт по симлинкам | `0600`/`0700` и отказ от симлинков в [journal.rs](../crates/core/src/journal.rs) | утечка путей и запись в чужой файл |
| 9 | Нет путей и вложенных каталогов на других томах | [`ensure_same_device_tree`](../crates/core/src/human.rs#L191), [`same_device`](../crates/core/src/human.rs#L178) | удаление данных смонтированного тома |

**Модель угроз.** Защищаемся от ошибок пользователя, устаревших эвристик,
симлинк-трюков и смонтированных томов (сверка `st_dev` по всему дереву
кандидата). Не защищаемся от: гонки TOCTOU (проверка и операция не
атомарны), hardlinks/клонов в оценке размера, враждебного процесса того же
пользователя, запуска от root. Эти границы задокументированы в README.

---

## 11. Контракты вывода

### JSON

| Формат | Ключи верхнего уровня |
|---|---|
| `scan --json` | `schema_version`, `root`, `min_size`, `total_bytes`, `deletable_bytes`, `skipped_count`, `candidates[]`, `skipped[]` |
| `clean --json` (dry-run) | `schema_version`, `dry_run: true`, `planned_count`, `planned_bytes`, `planned_deleted_count/bytes`, `planned_moved_count/bytes`, `journal`, `planned[]` |
| `clean --json` (execute) | `schema_version`, `dry_run: false`, `deleted_count`, `moved_count`, `freed_bytes`, `moved_bytes`, `journal`, `deleted[]`, `moved[{path,trash}]`, `errors[]` |
| Журнал (JSONL) | `schema_version`, `time`, `action`, `category`, `path`, `bytes`, `destination` (для переноса) |
| Кандидат в `scan` | `path`, `category`, `safe`, `foreign_mount`, `bytes`, `age_days`, `deletable`, `action`, `note` |
| Пропуск в `scan` | `path`, `category`, `reason` (`too_small` / `unsafe_path`), `bytes?`, `detail?` |

Версия контракта — `JSON_SCHEMA_VERSION = 1` (в ядре). Полное описание,
причины пропусков и правила совместимости — в [JSON.md](JSON.md). Добавление
необязательных полей версию не повышает, ломающие изменения — повышают;
`skipped` содержит только то, что прошло обнаружение и фильтр категорий, но
было отброшено политикой (размер или unsafe path).

JSON по-прежнему собирается вручную (`format!` + `escape_json`) — следствие
zero-dep; контракт проверяется интеграционными тестами.

### Коды возврата

| Код | Значение |
|---|---|
| `0` | успех (в том числе dry-run) |
| `1` | ошибка I/O, несуществующий `root`, ошибки удаления |
| `2` | ошибка использования: неизвестный аргумент, `HOME` не задан, `--root /` |

`dry_run: true/false` — единственный признак, отличающий план от факта.
Dry-run не пишет журнал.

---

## 12. Тестирование

| Уровень | Кол-во | Где | Что проверяет |
|---|---:|---|---|
| Unit (core) | 36 | `#[cfg(test)]` в `crates/core` | размеры/возраст, `safe_target` и другой том, политику хвостов и кэшей, `token_matches`, `unique_destination`, права |
| Unit (CLI) | 7 | `#[cfg(test)]` в `src/cli.rs` | парсинг аргументов, категории, `--dry-run` |
| Integration | 23 | [tests/cli.rs](../tests/cli.rs) | чёрный ящик через бинарь и `--root`: scan/clean, dry-run, корзина, симлинки (включая журнал), журнал, JSON-контракт (`schema_version`, `skipped`), exit code, права |

Шов тестируемости — **`--root`**: весь файловый мир подменяется фикстурой,
при этом запускается настоящий бинарь. Фикстуры создаются атомарно в
`temp_dir` и удаляются через `Drop`.

Известные пробелы:

- `InstalledApps::load` и `system_tokens` читают абсолютные
  `/Applications` и `/System/Library` — инъекции нет, интеграционные тесты
  частично зависят от хоста;
- не покрыты: сбой записи журнала, не-UTF8 имена, схема JSON;
- кросс-устройство проверяется юнит-тестом на `/dev`, вложенный mount point —
  ручным сценарием с образом диска;
- нет property-тестов на `safe_target` и fuzz-тестов парсера.

---

## 13. Сборка, CI, производительность

- Rust 2021, `rust-version = 1.70` (на этой границе появился `OnceLock`),
  без внешних зависимостей (внутри workspace — `sweepings-core`).
- Release: `lto = true`, `codegen-units = 1`, `strip = true` → ≈541 КиБ.
- CI: macOS, `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --locked`, `cargo build --workspace --release --locked`.
- Сканирование: O(файлов в кандидатах); измерение параллельное; обход
  корзины читается дважды (проверка непустоты + размер).
- `canonicalize` вызывается многократно (в `collect` и `clean`), список
  `allowed_roots` пересобирается на каждую проверку — приемлемо при сотнях
  кандидатов.
- `InstalledApps::load` может запускать `defaults` на каждый бинарный plist;
  динамический системный набор читается один раз на процесс.
- Нет кэша между запусками, прогресса и отмены: корректность важнее скорости.
- Публикация: сначала `sweepings-core`, затем `sweepings` — path-зависимость
  при `cargo publish` заменяется версией из crates.io.

---

## 14. Ключевые решения и компромиссы

| Решение | Плюс | Минус |
|---|---|---|
| Ноль зависимостей | аудируемость, офлайн-сборка, малый бинарь | ручной JSON/парсинг, нет `serde`/`clap` |
| Неинтерактивный CLI | автоматизация, детерминизм | нет выбора по одному элементу |
| Allowlist вместо blocklist | непредусмотренное не удаляется | новые безопасные пути требуют кода |
| Хвосты → корзина по умолчанию | восстановимость | место освобождается после `--trash` |
| Один `collect` для scan/clean | согласованность | `clean` не может «дособрать» данные |
| Переобобщение эвристик | меньше риск удалить чужое | часть хвостов не распознаётся |
| `--root` | тесты и прогон на копии | не изолирует `/Applications` и `/System` |
| Ядро-библиотека (`sweepings-core`) | общий код для CLI и будущего GUI | отдельный крейт и граница API |
| Проверка `st_dev` | смонтированные тома не удаляются | дополнительный обход каталогов перед удалением |

---

## 15. Точки синхронизации

При расширении легко получить молчаливое расхождение — эти места нужно
менять вместе:

| Что меняем | Файл | Не забыть |
|---|---|---|
| Новое правило кэша | [rules.rs](../crates/core/src/rules.rs) | путь должен входить в `allowed_roots`, иначе `safe_target` молча отбросит кандидата |
| Новый каталог хвостов | [scan.rs](../crates/core/src/scan.rs) (`LEFTOVER_DIRS`) | добавить в `human::allowed_roots` |
| Новое системное имя | [leftover.rs](../crates/core/src/leftover.rs) (`SYSTEM_NAMES`) | тест в `leftover::tests` |
| Новый флаг | [cli.rs](../src/cli.rs) + [options.rs](../crates/core/src/options.rs) | поле в `Options`, политика в `rules`/`clean`, `HELP` и README, тесты |
| Новое поле JSON | `src/report.rs` (и `Execution` в core) | описание схемы и тест |
| Новый каталог поиска кэшей | `CACHE_DIRS` | `allowed_roots` |

---

## 16. Оценка: сильные стороны и долги

**Сильные стороны:**

1. Минимализм: 3,0k строк, zero-dep, zero-`unsafe`, один бинарь; ядро отделено от CLI.
2. Безопасность централизована (`safe_target`, `ensure_same_device_tree`) и
   применена в глубину.
3. Чистая политика → дешёвые и быстрые юнит-тесты.
4. Единый пайплайн кандидатов → `scan` и `clean` не расходятся.
5. `--root` как тестовый шов и режим «прогон на копии».

**Долги (по приоритету):**

| # | Долг | Влияние | Решение |
|---|---|---|---|
| 1 | Внутри ядра остаётся цикл `scan ↔ rules`, модель живёт в сканере | сложнее расширять; ядро уже вынесено | вынести `model.rs` (`Category`, `Candidate`, `Spec`); `journal` принимает `&str` id |
| 2 | Дублирование системных знаний в `apps` и `leftover` | уже приводило к пропуску `group.com.apple.*` | единый `system.rs`: Apple-префиксы, динамические токены, denylist |
| 3 | `human` смешивает форматирование и безопасность | риск при правках | `units.rs`, `paths.rs`, `json.rs`, `fsutil.rs` |
| 4 | Нет диагностики пропусков | непонятно, почему элемент не удалён | `--verbose` или поле `skipped` с причиной |
| 5 | JSON собирается вручную (`format!`) | риск ошибок формата, нет типизированного writer | golden-тесты; схема уже описана в `docs/JSON.md` |
| 6 | Нет инъекции FS/приложений | тесты зависят от хоста, сбои не покрыты | трейт `Fs` или env-переопределение корней |
| 7 | `Options` допускает невалидные комбинации | тихая путаница флагов | раздельные структуры аргументов или валидация |
| 8 | Hardlinks/клоны врут в размерах | завышенная оценка освобождения | учитывать `nlink()` или помечать «оценка» |
| 9 | Правила только в коде | нельзя расширить без сборки | конфиг/внешние правила — при выходе в публику |

---

## 17. Глоссарий

| Термин | Значение |
|---|---|
| **Хвост** | данные приложения, которого больше нет в списке установленных |
| **Кэш известный** | путь из `CACHE_RULES`; удаляется без дополнительных флагов |
| **Кандидат** | измеренная запись с категорией, размером, возрастом и заметкой |
| **Spec** | кандидат до измерения размера/mtime |
| **safe_target** | проверка: внутри `root`, внутри allowlist, без симлинков |
| **dry-run** | режим без мутаций; по умолчанию для `clean` |
| **Корзина** | `~/.Trash`; хвосты переносятся туда, `--trash` очищает содержимое |
