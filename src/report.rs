//! Вывод результатов: таблица и JSON.

use std::path::Path;

use crate::cli::Options;
use crate::human::{display_path, format_age, human, objects, pad, pad_left};
use crate::rules::{action_label, should_delete};
use crate::scan::{Candidate, Category};

fn totals(candidates: &[Candidate], options: &Options) -> (u64, u64) {
    let total: u64 = candidates.iter().map(|candidate| candidate.bytes).sum();
    let deletable: u64 = candidates
        .iter()
        .filter(|candidate| should_delete(candidate, options))
        .map(|candidate| candidate.bytes)
        .sum();
    (total, deletable)
}

pub fn table(root: &Path, candidates: &[Candidate], options: &Options) {
    if candidates.is_empty() {
        println!(
            "Кандидатов не найдено (минимальный размер {}).",
            human(options.min_size)
        );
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
        let age = crate::human::age_days(candidate.modified);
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
    if candidates.iter().any(|candidate| {
        candidate.category == Category::Leftover
            && should_delete(candidate, options)
            && !options.permanent
    }) {
        println!("Хвосты будут перемещены в ~/.Trash; для удаления сразу добавьте --permanent.");
    }
}

pub fn json(root: &Path, candidates: &[Candidate], options: &Options) {
    let (total, deletable) = totals(candidates, options);
    let items: Vec<String> = candidates
        .iter()
        .map(|candidate| {
            format!(
                "{{\"path\":\"{}\",\"category\":\"{}\",\"safe\":{},\"foreign_mount\":{},\"bytes\":{},\"age_days\":{},\"deletable\":{},\"action\":\"{}\",\"note\":\"{}\"}}",
                crate::human::escape_json(&display_path(root, &candidate.path)),
                candidate.category.id(),
                candidate.safe,
                candidate.foreign_mount,
                candidate.bytes,
                crate::human::age_days(candidate.modified),
                should_delete(candidate, options),
                crate::human::escape_json(action_label(candidate, options)),
                crate::human::escape_json(&candidate.note)
            )
        })
        .collect();
    println!(
        "{{\"root\":\"{}\",\"min_size\":{},\"total_bytes\":{},\"deletable_bytes\":{},\"candidates\":[{}]}}",
        crate::human::escape_json(&root.display().to_string()),
        options.min_size,
        total,
        deletable,
        items.join(",")
    );
}
