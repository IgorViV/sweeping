//! Сквозные тесты CLI на временной фикстуре.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_sweepings")
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Уникальный каталог. Счётчик и атомарное создание защищают от коллизий
/// параллельных тестов: `SystemTime` на macOS имеет разрешение около 1 мкс.
fn unique_dir(tag: &str) -> PathBuf {
    loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "sweepings-{tag}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        match fs::create_dir(&root) {
            Ok(()) => return root,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("не удалось создать {}: {error}", root.display()),
        }
    }
}

fn write_file(path: &Path, size: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, vec![b'x'; size]).unwrap();
}

fn write_app_at(root: &Path, relative: &str, identifier: &str) {
    let contents = root.join(relative).join("Contents");
    fs::create_dir_all(&contents).unwrap();
    fs::write(
        contents.join("Info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>{identifier}</string>\
             </dict></plist>\n"
        ),
    )
    .unwrap();
}

fn write_app(root: &Path, name: &str, identifier: &str) {
    write_app_at(root, &format!("Applications/{name}.app"), identifier);
}

fn run_root(root: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(binary());
    command.arg("--root").arg(root).args(args);
    command.output().unwrap()
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = unique_dir("it");
        write_file(
            &root.join("Library/Caches/pip/wheels/pkg.whl"),
            2 * 1024 * 1024,
        );
        write_file(
            &root.join("Library/Application Support/TotallyGoneAppZz/data.bin"),
            3 * 1024 * 1024,
        );
        // Системный каталог, который не должен считаться хвостом.
        write_file(
            &root.join("Library/Application Support/MobileSync/Backup/backup.bin"),
            2 * 1024 * 1024,
        );
        write_file(&root.join(".Trash/old.bin"), 1_500_000);
        Self { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn run(&self, args: &[&str]) -> Output {
        run_root(&self.root, args)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

/// Вырезает массив верхнего уровня `"key":[...]` из простого JSON.
fn json_array<'a>(json: &'a str, key: &str) -> &'a str {
    let marker = format!("\"{key}\":[");
    let start = json
        .find(&marker)
        .unwrap_or_else(|| panic!("нет массива {key} в {json}"));
    let rest = &json[start..];
    let end = rest
        .find(']')
        .unwrap_or_else(|| panic!("нет конца массива {key} в {json}"));
    &rest[..=end]
}

#[test]
fn scan_reports_all_categories() {
    let fixture = Fixture::new();
    let output = fixture.run(&["scan", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let json = stdout(&output);
    assert!(json.contains("\"schema_version\":1"), "{json}");
    assert!(json.contains("\"skipped_count\":0"), "{json}");
    assert!(json.contains("\"skipped\":[]"), "{json}");
    assert!(json.contains("\"category\":\"cache\""), "{json}");
    assert!(json.contains("\"category\":\"leftover\""), "{json}");
    assert!(json.contains("\"category\":\"trash\""), "{json}");
    assert!(json.contains("TotallyGoneAppZz"), "{json}");
    assert!(json.contains("Library/Caches/pip"), "{json}");
    assert!(json.contains(".Trash"), "{json}");
    assert!(
        !json.contains("MobileSync"),
        "системный MobileSync не должен быть хвостом: {json}"
    );
}

#[test]
fn scan_category_filter_is_applied() {
    let fixture = Fixture::new();

    let caches = stdout(&fixture.run(&["scan", "--json", "--category", "caches"]));
    assert!(caches.contains("\"category\":\"cache\""), "{caches}");
    assert!(!caches.contains("\"category\":\"leftover\""), "{caches}");
    assert!(!caches.contains("\"category\":\"trash\""), "{caches}");

    let leftovers = stdout(&fixture.run(&["scan", "--json", "--category", "leftovers"]));
    assert!(
        leftovers.contains("\"category\":\"leftover\""),
        "{leftovers}"
    );
    assert!(!leftovers.contains("\"category\":\"cache\""), "{leftovers}");
    assert!(!leftovers.contains("\"category\":\"trash\""), "{leftovers}");

    let trash = stdout(&fixture.run(&["scan", "--json", "--category", "trash"]));
    assert!(trash.contains("\"category\":\"trash\""), "{trash}");
    assert!(!trash.contains("\"category\":\"cache\""), "{trash}");
    assert!(!trash.contains("\"category\":\"leftover\""), "{trash}");
}

#[test]
fn clean_without_yes_is_dry_run() {
    let fixture = Fixture::new();
    let output = fixture.run(&["clean"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("Пробный прогон"));
    assert!(
        fixture.path("Library/Caches/pip").exists(),
        "dry-run не должен удалять"
    );
    assert!(
        !fixture.path(".sweepings/journal.jsonl").exists(),
        "dry-run не должен писать журнал"
    );

    let json_dry = fixture.run(&["clean", "--json"]);
    let json = stdout(&json_dry);
    assert!(json.contains("\"schema_version\":1"), "{json}");
    assert!(json.contains("\"dry_run\":true"), "{json}");
}

#[test]
fn clean_deletes_only_safe_caches_by_default() {
    let fixture = Fixture::new();
    let output = fixture.run(&["clean", "--yes", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("\"schema_version\":1"),
        "{}",
        stdout(&output)
    );
    assert!(
        !fixture.path("Library/Caches/pip").exists(),
        "кэш pip должен удалиться"
    );
    assert!(
        fixture
            .path("Library/Application Support/TotallyGoneAppZz")
            .exists(),
        "хвост без --leftovers не удаляется"
    );
    assert!(
        fixture
            .path("Library/Application Support/MobileSync")
            .exists(),
        "системный каталог не должен удаляться"
    );
    assert!(
        fixture.path(".Trash").exists(),
        "корзина без --trash не удаляется"
    );
}

#[test]
fn leftovers_are_moved_to_trash_by_default() {
    let fixture = Fixture::new();
    let output = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !fixture
            .path("Library/Application Support/TotallyGoneAppZz")
            .exists(),
        "хвост должен уйти из Application Support"
    );
    assert!(
        fixture.path(".Trash/TotallyGoneAppZz").exists(),
        "хвост должен оказаться в корзине"
    );
    assert!(
        !fixture.path("Library/Caches/pip").exists(),
        "безопасный кэш всё равно удаляется"
    );
    assert!(
        fixture
            .path("Library/Application Support/MobileSync")
            .exists(),
        "системный MobileSync не должен попадать в корзину"
    );

    let json = stdout(&output);
    assert!(json.contains("\"schema_version\":1"), "{json}");
    assert!(json.contains("\"moved_count\":1"), "{json}");
    assert!(json.contains("\"moved_bytes\":"), "{json}");

    let journal = fs::read_to_string(fixture.path(".sweepings/journal.jsonl")).unwrap();
    assert!(journal.contains("\"schema_version\":1"), "{journal}");
    assert!(journal.contains("move_to_trash"), "{journal}");
    assert!(journal.contains("TotallyGoneAppZz"), "{journal}");
    assert!(journal.contains("\"destination\""), "{journal}");
}

#[test]
fn clean_permanently_removes_leftovers_with_permanent_flag() {
    let fixture = Fixture::new();
    let output = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--permanent",
        "--trash",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !fixture
            .path("Library/Application Support/TotallyGoneAppZz")
            .exists(),
        "с --permanent хвост удаляется сразу"
    );
    assert!(
        fixture
            .path("Library/Application Support/MobileSync")
            .exists(),
        "системный каталог не удаляется даже с --permanent"
    );
    let trash = fixture.path(".Trash");
    assert!(trash.exists(), "каталог ~/.Trash сохраняется");
    assert!(
        fs::read_dir(&trash).unwrap().next().is_none(),
        "содержимое корзины должно быть удалено"
    );
    assert!(!fixture.path("Library/Caches/pip").exists());
}

#[test]
fn trash_is_emptied_before_leftovers_are_moved() {
    let fixture = Fixture::new();
    let output = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--trash",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !fixture.path(".Trash/old.bin").exists(),
        "старое содержимое корзины должно быть удалено"
    );
    assert!(
        fixture.path(".Trash/TotallyGoneAppZz").exists(),
        "перемещённый хвост должен остаться в корзине, а не быть стёртым сразу"
    );
    let json = stdout(&output);
    assert!(json.contains("\"moved_count\":1"), "{json}");
    let journal = fs::read_to_string(fixture.path(".sweepings/journal.jsonl")).unwrap();
    assert!(journal.contains("empty_trash"), "{journal}");
    assert!(journal.contains("move_to_trash"), "{journal}");
}

#[test]
fn symlinks_are_not_followed_or_deleted() {
    let fixture = Fixture::new();
    let outside = unique_dir("outside");
    fs::write(outside.join("keep.txt"), b"keep").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, fixture.path("Library/Caches/linked-outside")).unwrap();

    let scan = fixture.run(&["scan", "--json"]);
    assert!(
        !stdout(&scan).contains("linked-outside"),
        "симлинк не должен попадать в кандидаты"
    );

    let clean = fixture.run(&["clean", "--yes", "--all-caches", "--json"]);
    assert!(clean.status.success());
    assert!(
        outside.join("keep.txt").exists(),
        "цель симлинка должна остаться"
    );
    let _ = fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn intermediate_symlink_is_not_followed() {
    let base = unique_dir("parent-link");
    let home = base.join("home");
    fs::create_dir(&home).unwrap();
    let outside = unique_dir("parent-outside");
    write_file(&outside.join("Library/Caches/pip/big.bin"), 2 * 1024 * 1024);
    std::os::unix::fs::symlink(outside.join("Library"), home.join("Library")).unwrap();

    let scan = run_root(&home, &["scan", "--json"]);
    assert!(scan.status.success(), "{}", stderr(&scan));
    let json = stdout(&scan);
    assert!(
        !json_array(&json, "candidates").contains("Library/Caches/pip"),
        "путь через симлинк не должен попадать в кандидаты: {json}"
    );
    assert!(
        json.contains("\"reason\":\"unsafe_path\""),
        "отказ пути должен быть виден в skipped: {json}"
    );

    let clean = run_root(&home, &["clean", "--yes", "--json"]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(
        outside.join("Library/Caches/pip/big.bin").exists(),
        "данные за симлинком должны остаться"
    );

    fs::remove_dir_all(&base).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn min_size_filters_small_entries() {
    let fixture = Fixture::new();
    let output = fixture.run(&[
        "scan",
        "--json",
        "--min-size",
        "10M",
        "--category",
        "caches,leftovers",
    ]);
    assert!(output.status.success());
    let json = stdout(&output);
    assert_eq!(
        json_array(&json, "candidates"),
        "\"candidates\":[]",
        "2 МиБ и 3 МиБ меньше порога 10M: {json}"
    );
    assert!(json.contains("\"skipped_count\":2"), "{json}");
    assert!(json.contains("\"reason\":\"too_small\""), "{json}");
    assert!(
        json_array(&json, "skipped").contains("Library/Caches/pip"),
        "путь должен быть в skipped: {json}"
    );
}

#[test]
fn missing_root_is_an_error() {
    let output = Command::new(binary())
        .args(["--root", "/definitely/not/here", "scan"])
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn root_must_be_a_directory() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = run_root(&file, &["scan"]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("не каталог"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn warns_about_ignored_flags() {
    let fixture = Fixture::new();

    let scan = fixture.run(&["scan", "--yes"]);
    assert!(scan.status.success(), "{}", stderr(&scan));
    assert!(stderr(&scan).contains("--yes"), "{}", stderr(&scan));

    let clean = fixture.run(&["clean", "--yes", "--permanent"]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(stderr(&clean).contains("--permanent"), "{}", stderr(&clean));
}

#[test]
fn root_slash_is_rejected() {
    let output = Command::new(binary())
        .args(["--root", "/", "scan"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("корн"), "{}", stderr(&output));
}

#[test]
fn missing_home_is_rejected() {
    let output = Command::new(binary())
        .env_remove("HOME")
        .arg("scan")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("HOME"), "{}", stderr(&output));
}

#[cfg(unix)]
#[test]
fn json_delete_errors_exit_nonzero() {
    let fixture = Fixture::new();
    let cache = fixture.path("Library/Caches/pip");
    let original = fs::metadata(&cache).unwrap().permissions().mode();
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o555)).unwrap();

    let output = fixture.run(&["clean", "--yes", "--json"]);

    fs::set_permissions(&cache, fs::Permissions::from_mode(original)).unwrap();

    assert!(
        !output.status.success(),
        "ошибка удаления должна давать ненулевой код: {}",
        stdout(&output)
    );
    let json = stdout(&output);
    assert!(json.contains("\"errors\":[\""), "{json}");
    assert!(
        json.contains("Permission denied") || json.contains("os error 13"),
        "{json}"
    );
}

#[test]
fn installed_app_with_dotted_dir_is_not_a_leftover() {
    let fixture = Fixture::new();
    write_app(&fixture.root, "Zoom", "us.zoom.xos");
    write_file(
        &fixture
            .path("Library/Application Support/zoom.us")
            .join("data.bin"),
        2 * 1024 * 1024,
    );

    let scan = fixture.run(&["scan", "--category", "leftovers", "--json"]);
    assert!(scan.status.success(), "{}", stderr(&scan));
    assert!(
        !stdout(&scan).contains("zoom.us"),
        "данные установленного Zoom не должны считаться хвостом: {}",
        stdout(&scan)
    );

    let clean = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(
        fixture.path("Library/Application Support/zoom.us").exists(),
        "данные установленного Zoom не должны удаляться"
    );
}

#[test]
fn nested_app_is_not_a_leftover() {
    let fixture = Fixture::new();
    write_app_at(
        &fixture.root,
        "Applications/Vendor/Nested.app",
        "com.vendor.nested",
    );
    write_file(
        &fixture
            .path("Library/Application Support/NestedData")
            .join("data.bin"),
        2 * 1024 * 1024,
    );

    let scan = fixture.run(&["scan", "--category", "leftovers", "--json"]);
    assert!(scan.status.success(), "{}", stderr(&scan));
    let json = stdout(&scan);
    assert!(
        !json_array(&json, "candidates").contains("NestedData"),
        "данные вложенного установленного приложения не должны быть хвостом: {json}"
    );

    let clean = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(
        fixture
            .path("Library/Application Support/NestedData")
            .exists(),
        "данные вложенного приложения не должны удаляться"
    );
}

#[test]
fn system_daemon_data_is_not_a_leftover() {
    let fixture = Fixture::new();
    write_file(
        &fixture
            .path("Library/Application Support/networkserviceproxy")
            .join("data.bin"),
        2 * 1024 * 1024,
    );
    write_file(
        &fixture
            .path("Library/HTTPStorages/askpermissiond")
            .join("data.bin"),
        2 * 1024 * 1024,
    );
    write_file(
        &fixture
            .path("Library/Application Scripts/group.com.apple.stocks-news")
            .join("data.bin"),
        2 * 1024 * 1024,
    );

    let output = fixture.run(&["scan", "--category", "leftovers", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let json = stdout(&output);
    assert!(!json.contains("networkserviceproxy"), "{json}");
    assert!(!json.contains("askpermissiond"), "{json}");
    assert!(!json.contains("group.com.apple"), "{json}");
}

#[test]
fn small_trash_is_cleaned_with_trash_flag() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.path(".Trash/old.bin")).unwrap();
    write_file(&fixture.path(".Trash/tiny.bin"), 10_000);

    let scan = fixture.run(&["scan", "--json"]);
    assert!(scan.status.success(), "{}", stderr(&scan));
    assert!(
        stdout(&scan).contains("\"category\":\"trash\""),
        "корзина должна показываться независимо от --min-size: {}",
        stdout(&scan)
    );

    let clean = fixture.run(&["clean", "--yes", "--trash", "--json"]);
    assert!(clean.status.success(), "{}", stderr(&clean));
    assert!(
        !fixture.path(".Trash/tiny.bin").exists(),
        "маленькая корзина должна очищаться"
    );
    let journal = fs::read_to_string(fixture.path(".sweepings/journal.jsonl")).unwrap();
    assert!(journal.contains("empty_trash"), "{journal}");
}

#[cfg(unix)]
#[test]
fn journal_and_created_trash_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    fs::remove_dir_all(fixture.path(".Trash")).unwrap();

    let output = fixture.run(&[
        "clean",
        "--yes",
        "--leftovers",
        "--older-than",
        "0",
        "--json",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));

    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&fixture.path(".Trash")), 0o700);
    assert_eq!(mode(&fixture.path(".sweepings")), 0o700);
    assert_eq!(mode(&fixture.path(".sweepings/journal.jsonl")), 0o600);
}

#[cfg(unix)]
#[test]
fn journal_directory_symlink_is_not_followed() {
    let fixture = Fixture::new();
    let target = unique_dir("journal-dir");
    std::os::unix::fs::symlink(&target, fixture.path(".sweepings")).unwrap();

    let output = fixture.run(&["clean", "--yes", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !target.join("journal.jsonl").exists(),
        "журнал не должен создаваться по симлинку"
    );
    assert!(
        stderr(&output).contains("символическ"),
        "ожидалось предупреждение: {}",
        stderr(&output)
    );
    assert!(
        !fixture.path("Library/Caches/pip").exists(),
        "очистка должна выполниться, несмотря на отказ журнала"
    );

    fs::remove_dir_all(&target).unwrap();
}

#[cfg(unix)]
#[test]
fn journal_file_symlink_is_not_followed() {
    let fixture = Fixture::new();
    let dir = unique_dir("journal-file");
    let target = dir.join("target.txt");
    fs::write(&target, b"ORIGINAL").unwrap();
    fs::create_dir(fixture.path(".sweepings")).unwrap();
    std::os::unix::fs::symlink(&target, fixture.path(".sweepings/journal.jsonl")).unwrap();

    let output = fixture.run(&["clean", "--yes", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        fs::read(&target).unwrap(),
        b"ORIGINAL",
        "файл-цель не должен измениться"
    );
    assert!(
        stderr(&output).contains("символическ"),
        "ожидалось предупреждение: {}",
        stderr(&output)
    );
    assert!(!fixture.path("Library/Caches/pip").exists());

    fs::remove_dir_all(&dir).unwrap();
}
