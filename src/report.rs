//! Вывод результатов CLI: таблица и JSON.

use std::path::Path;

use sweepings_core::clean::{is_move, Execution};
use sweepings_core::human::{display_path, escape_json, format_age, human, objects, pad, pad_left};
use sweepings_core::journal;
use sweepings_core::rules::{action_label, should_delete};
use sweepings_core::scan::{Candidate, Category, ScanResult};
use sweepings_core::{Options, JSON_SCHEMA_VERSION};

fn totals(candidates: &[Candidate], options: &Options) -> (u64, u64) {
    let total: u64 = candidates.iter().map(|candidate| candidate.bytes).sum();
    let deletable: u64 = candidates
        .iter()
        .filter(|candidate| should_delete(candidate, options))
        .map(|candidate| candidate.bytes)
        .sum();
    (total, deletable)
}

pub fn table(root: &Path, result: &ScanResult, options: &Options) {
    let candidates = &result.candidates;
    if candidates.is_empty() {
        println!(
            "Кандидатов не найдено (минимальный размер {}).",
            human(options.min_size)
        );
        if !result.skipped.is_empty() {
            println!(
                "Пропущено: {} (причины — в `--json`).",
                result.skipped.len()
            );
        }
        return;
    }
    let (total, deletable) = totals(candidates, options);
    println!(
        "{} {} {} {}  путь",
        pad("категория", 9),
        pad("действие", 20),
        pad("возраст", 9),
        pad_left("размер", 9)
    );
    println!("{}", "-".repeat(100));
    for candidate in candidates {
        let age = sweepings_core::human::age_days(candidate.modified);
        println!(
            "{} {} {} {}  {}",
            pad(candidate.category.as_str(), 9),
            pad(action_label(candidate, options), 20),
            pad(&format_age(age), 9),
            pad_left(&human(candidate.bytes), 9),
            display_path(root, &candidate.path)
        );
        if !candidate.note.is_empty() {
            println!("{}  {}", " ".repeat(9), candidate.note);
        }
    }
    println!("{}", "-".repeat(100));
    println!(
        "Найдено: {} {}, {}",
        candidates.len(),
        objects(candidates.len() as u64),
        human(total)
    );
    println!(
        "Будет обработано сейчас (с текущими флагами): {}",
        human(deletable)
    );
    if deletable < total {
        println!("Остальное: добавьте --leftovers, --all-caches или --trash (см. --help).");
    }
    if !result.skipped.is_empty() {
        println!(
            "Пропущено: {} (причины — в `--json`).",
            result.skipped.len()
        );
    }
    if candidates.iter().any(|candidate| {
        candidate.category == Category::Leftover
            && should_delete(candidate, options)
            && !options.permanent
    }) {
        println!("Хвосты будут перемещены в ~/.Trash; для удаления сразу добавьте --permanent.");
    }
}

pub fn json(root: &Path, result: &ScanResult, options: &Options) {
    let candidates = &result.candidates;
    let (total, deletable) = totals(candidates, options);
    let items: Vec<String> = candidates
        .iter()
        .map(|candidate| {
            format!(
                "{{\"path\":\"{}\",\"category\":\"{}\",\"safe\":{},\"foreign_mount\":{},\"bytes\":{},\"age_days\":{},\"deletable\":{},\"action\":\"{}\",\"note\":\"{}\"}}",
                escape_json(&display_path(root, &candidate.path)),
                candidate.category.id(),
                candidate.safe,
                candidate.foreign_mount,
                candidate.bytes,
                sweepings_core::human::age_days(candidate.modified),
                should_delete(candidate, options),
                escape_json(action_label(candidate, options)),
                escape_json(&candidate.note)
            )
        })
        .collect();
    let skipped: Vec<String> = result
        .skipped
        .iter()
        .map(|entry| {
            let mut fields = vec![
                format!(
                    "\"path\":\"{}\"",
                    escape_json(&display_path(root, &entry.path))
                ),
                format!("\"category\":\"{}\"", entry.category.id()),
                format!("\"reason\":\"{}\"", entry.reason.id()),
            ];
            if let Some(bytes) = entry.bytes {
                fields.push(format!("\"bytes\":{bytes}"));
            }
            if let Some(detail) = &entry.detail {
                fields.push(format!("\"detail\":\"{}\"", escape_json(detail)));
            }
            format!("{{{}}}", fields.join(","))
        })
        .collect();
    println!(
        "{{\"schema_version\":{},\"root\":\"{}\",\"min_size\":{},\"total_bytes\":{},\"deletable_bytes\":{},\"skipped_count\":{},\"candidates\":[{}],\"skipped\":[{}]}}",
        JSON_SCHEMA_VERSION,
        escape_json(&root.display().to_string()),
        options.min_size,
        total,
        deletable,
        result.skipped.len(),
        items.join(","),
        skipped.join(",")
    );
}

/// План очистки без выполнения (dry-run).
pub fn clean_dry_run(root: &Path, planned: &[&Candidate], options: &Options) {
    let planned_bytes: u64 = planned.iter().map(|candidate| candidate.bytes).sum();
    let planned_moved_bytes: u64 = planned
        .iter()
        .filter(|candidate| is_move(candidate, options))
        .map(|candidate| candidate.bytes)
        .sum();
    let planned_moved_count = planned
        .iter()
        .filter(|candidate| is_move(candidate, options))
        .count();
    let planned_deleted_count = planned.len() - planned_moved_count;
    let planned_deleted_bytes = planned_bytes - planned_moved_bytes;

    if options.json {
        let items: Vec<String> = planned
            .iter()
            .map(|candidate| {
                format!(
                    "{{\"path\":\"{}\",\"category\":\"{}\",\"bytes\":{},\"action\":\"{}\"}}",
                    escape_json(&display_path(root, &candidate.path)),
                    candidate.category.id(),
                    candidate.bytes,
                    escape_json(action_label(candidate, options))
                )
            })
            .collect();
        println!(
            "{{\"schema_version\":{},\"dry_run\":true,\"planned_count\":{},\"planned_bytes\":{},\"planned_deleted_count\":{},\"planned_deleted_bytes\":{},\"planned_moved_count\":{},\"planned_moved_bytes\":{},\"journal\":\"{}\",\"planned\":[{}]}}",
            JSON_SCHEMA_VERSION,
            planned.len(),
            planned_bytes,
            planned_deleted_count,
            planned_deleted_bytes,
            planned_moved_count,
            planned_moved_bytes,
            escape_json(&display_path(root, &journal::path(root))),
            items.join(",")
        );
        return;
    }

    if planned.is_empty() {
        println!("Нечего удалять с текущими флагами.");
        println!(
            "Посмотрите `sweepings scan` и добавьте нужные флаги: --leftovers, --all-caches, --trash."
        );
        return;
    }
    println!(
        "Пробный прогон: будет удалено {} {} ({}), перемещено в корзину {} {} ({}).",
        planned_deleted_count,
        objects(planned_deleted_count as u64),
        human(planned_deleted_bytes),
        planned_moved_count,
        objects(planned_moved_count as u64),
        human(planned_moved_bytes)
    );
    for candidate in planned {
        println!(
            "  {}  {}  {}",
            pad(action_label(candidate, options), 12),
            pad_left(&human(candidate.bytes), 9),
            display_path(root, &candidate.path)
        );
    }
    println!("\nНичего не удалено. Для удаления добавьте --yes.");
}

/// Результат выполненной очистки.
pub fn clean_result(root: &Path, execution: &Execution, options: &Options) {
    let deleted: Vec<String> = execution
        .deleted
        .iter()
        .map(|path| display_path(root, path))
        .collect();
    let moved: Vec<(String, String)> = execution
        .moved
        .iter()
        .map(|(source, destination)| (display_path(root, source), display_path(root, destination)))
        .collect();

    if options.json {
        let deleted_json: Vec<String> = deleted
            .iter()
            .map(|path| format!("\"{}\"", escape_json(path)))
            .collect();
        let moved_json: Vec<String> = moved
            .iter()
            .map(|(source, destination)| {
                format!(
                    "{{\"path\":\"{}\",\"trash\":\"{}\"}}",
                    escape_json(source),
                    escape_json(destination)
                )
            })
            .collect();
        let errors_json: Vec<String> = execution
            .errors
            .iter()
            .map(|error| format!("\"{}\"", escape_json(error)))
            .collect();
        println!(
            "{{\"schema_version\":{},\"dry_run\":false,\"deleted_count\":{},\"moved_count\":{},\"freed_bytes\":{},\"moved_bytes\":{},\"journal\":\"{}\",\"deleted\":[{}],\"moved\":[{}],\"errors\":[{}]}}",
            JSON_SCHEMA_VERSION,
            execution.deleted.len(),
            execution.moved.len(),
            execution.freed_bytes,
            execution.moved_bytes,
            escape_json(&display_path(root, &journal::path(root))),
            deleted_json.join(","),
            moved_json.join(","),
            errors_json.join(",")
        );
        return;
    }

    println!(
        "Удалено: {} {}, освобождено {}.",
        execution.deleted.len(),
        objects(execution.deleted.len() as u64),
        human(execution.freed_bytes)
    );
    for path in &deleted {
        println!("  - {path}");
    }
    if !moved.is_empty() {
        println!(
            "Перемещено в корзину: {} {}, {} (место освободится после `sweepings clean --trash --yes`).",
            moved.len(),
            objects(moved.len() as u64),
            human(execution.moved_bytes)
        );
        for (source, destination) in &moved {
            println!("  {source} -> {destination}");
        }
    }
    if !execution.deleted.is_empty() || !execution.moved.is_empty() {
        println!("Журнал: {}", display_path(root, &journal::path(root)));
    }
    if !execution.errors.is_empty() {
        eprintln!("\nОшибки ({}):", execution.errors.len());
        for error in &execution.errors {
            eprintln!("  ! {error}");
        }
    }
}
