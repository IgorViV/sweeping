# JSON-контракт

Документ описывает машинный вывод `sweepings`: `scan --json`,
`clean --json` (dry-run и выполнение) и журнал. Версия контракта — **1**;
правила совместимости ниже. Человеческий вывод (таблица) контрактом не
является.

## Версионирование

- `schema_version` — целое число, присутствует в каждом новом ответе и в
  каждой новой строке журнала.
- **Не ломающие изменения** (добавление необязательного поля, нового значения
  в `skipped[].reason`) версию не повышают; потребитель обязан игнорировать
  неизвестные поля.
- **Ломающие изменения** (удаление/переименование поля, смена типа или
  семантики, изменение смысла существующего значения) повышают версию.
- `action` и `note` — локализованный текст для человека. Их не нужно
  парсить: для логики есть `category`, `safe`, `foreign_mount`, `deletable`,
  `reason`.
- Старые строки журнала (до версии 1) могут не содержать `schema_version`;
  читатель должен это допускать.

## `scan --json`

Пример (сокращён):

```json
{
  "schema_version": 1,
  "root": "/Users/me",
  "min_size": 1048576,
  "total_bytes": 5242880,
  "deletable_bytes": 2097152,
  "skipped_count": 1,
  "candidates": [
    {
      "path": "~/Library/Application Support/GoneAppZz",
      "category": "leftover",
      "safe": false,
      "foreign_mount": false,
      "bytes": 3145728,
      "age_days": 0,
      "deletable": false,
      "action": "нужен --leftovers",
      "note": "данные удалённого приложения"
    },
    {
      "path": "~/Library/Caches/pip",
      "category": "cache",
      "safe": true,
      "foreign_mount": false,
      "bytes": 2097152,
      "age_days": 0,
      "deletable": true,
      "action": "удалить",
      "note": "кэш: pip"
    }
  ],
  "skipped": [
    {
      "path": "~/Library/Caches/small",
      "category": "cache",
      "reason": "too_small",
      "bytes": 10240
    }
  ]
}
```

### Верхний уровень

| Поле | Тип | Описание |
|---|---|---|
| `schema_version` | integer | версия контракта |
| `root` | string | канонический корень (абсолютный путь) |
| `min_size` | integer | применённый порог `--min-size`, байты |
| `total_bytes` | integer | сумма размеров кандидатов |
| `deletable_bytes` | integer | сумма размеров кандидатов, которые будут обработаны с текущими флагами |
| `skipped_count` | integer | длина `skipped` |
| `candidates` | array | кандидаты, отсортированы по убыванию `bytes` |
| `skipped` | array | отброшенные пути, отсортированы по `path` |

### Кандидат (`candidates[]`)

| Поле | Тип | Описание |
|---|---|---|
| `path` | string | путь с `~` вместо домашнего каталога |
| `category` | string | `leftover` / `cache` / `trash` |
| `safe` | bool | известное безопасное правило кэша |
| `foreign_mount` | bool | внутри есть смонтированный том; кандидат не удаляется |
| `bytes` | integer | измеренный размер |
| `age_days` | integer | возраст по mtime; `0`, если mtime неизвестен |
| `deletable` | bool | будет ли обработан с текущими флагами |
| `action` | string | человекочитаемое действие (не парсить) |
| `note` | string | человекочитаемая заметка (не парсить) |

### Пропуск (`skipped[]`)

| Поле | Тип | Описание |
|---|---|---|
| `path` | string | путь с `~` |
| `category` | string | `leftover` / `cache` / `trash` |
| `reason` | string | стабильный идентификатор причины |
| `bytes` | integer, опционально | известен для `too_small` |
| `detail` | string, опционально | локализованное пояснение (не парсить) |

Причины версии 1:

| `reason` | Когда |
|---|---|
| `too_small` | размер меньше `--min-size`; к корзине не применяется |
| `unsafe_path` | `safe_target` отклонил путь: симлинк в компоненте, другой том, выход за allowlist и т. п. |

`skipped` содержит только то, что прошло обнаружение и фильтр категорий, но
было отброшено политикой. Записи, отсеянные на этапе обнаружения (dot-файлы,
UUID, `.lock`/`.sock`, системные имена, данные установленных приложений,
верхнеуровневые симлинки), а также категории, выключенные через `--category`,
в `skipped` не попадают.

## `clean --json` — dry-run

```json
{
  "schema_version": 1,
  "dry_run": true,
  "planned_count": 2,
  "planned_bytes": 5242880,
  "planned_deleted_count": 1,
  "planned_deleted_bytes": 2097152,
  "planned_moved_count": 1,
  "planned_moved_bytes": 3145728,
  "journal": "~/.sweepings/journal.jsonl",
  "planned": [
    {
      "path": "~/Library/Caches/pip",
      "category": "cache",
      "bytes": 2097152,
      "action": "удалить"
    },
    {
      "path": "~/Library/Application Support/GoneAppZz",
      "category": "leftover",
      "bytes": 3145728,
      "action": "в корзину"
    }
  ]
}
```

| Поле | Тип | Описание |
|---|---|---|
| `schema_version` | integer | версия контракта |
| `dry_run` | bool | всегда `true` |
| `planned_count` | integer | число запланированных объектов |
| `planned_bytes` | integer | их суммарный размер |
| `planned_deleted_count` / `planned_deleted_bytes` | integer | будет удалено |
| `planned_moved_count` / `planned_moved_bytes` | integer | будет перемещено в корзину |
| `journal` | string | путь будущего журнала |
| `planned` | array | `{path, category, bytes, action}` |

## `clean --json` — выполнение

```json
{
  "schema_version": 1,
  "dry_run": false,
  "deleted_count": 1,
  "moved_count": 1,
  "freed_bytes": 2097152,
  "moved_bytes": 3145728,
  "journal": "~/.sweepings/journal.jsonl",
  "deleted": ["~/Library/Caches/pip"],
  "moved": [
    {
      "path": "~/Library/Application Support/GoneAppZz",
      "trash": "~/.Trash/GoneAppZz"
    }
  ],
  "errors": []
}
```

| Поле | Тип | Описание |
|---|---|---|
| `schema_version` | integer | версия контракта |
| `dry_run` | bool | всегда `false` |
| `deleted_count` / `moved_count` | integer | число успешных операций |
| `freed_bytes` / `moved_bytes` | integer | байты по успешным операциям |
| `journal` | string | путь журнала |
| `deleted` | array of string | удалённые пути |
| `moved` | array | `{path, trash}` |
| `errors` | array of string | ошибки; непустой массив ⇒ код возврата `1` |

`dry_run` — единственный признак, отличающий план от факта.
`clean --json` не повторяет `skipped`: для диагностики отброшенных путей
используйте `scan --json`.

## Журнал (`~/.sweepings/journal.jsonl`)

Одна строка — один JSON-объект:

```json
{"schema_version":1,"time":1796897771,"action":"delete","category":"cache","path":"/Users/me/Library/Caches/pip","bytes":2097152}
{"schema_version":1,"time":1796897771,"action":"move_to_trash","category":"leftover","path":"/Users/me/Library/Application Support/GoneAppZz","bytes":3145728,"destination":"/Users/me/.Trash/GoneAppZz"}
```

| Поле | Тип | Описание |
|---|---|---|
| `schema_version` | integer | версия контракта |
| `time` | integer | Unix time, секунды |
| `action` | string | `delete` / `move_to_trash` / `empty_trash` |
| `category` | string | `leftover` / `cache` / `trash` |
| `path` | string | абсолютный исходный путь |
| `bytes` | integer | размер |
| `destination` | string, опционально | новое место для `move_to_trash` |

## Что не входит в версию 1

- `--json-lines` и потоковые события прогресса — отдельный транспорт, будет
  описан после появления хуков прогресса в ядре.
- Человеческая таблица и текст `action`/`note`.
- Внутренние ошибки `detail` (локализованы; используйте `reason`).

## История версий

| Версия | Изменения |
|---|---|
| 1 | Первый контракт: `schema_version`, `skipped[]`, `foreign_mount`, JSON-журнал |
