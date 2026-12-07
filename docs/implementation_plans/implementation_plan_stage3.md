# План реализации — Этап 3: Персистентность на диске, Undo/Redo, интерактивный отладчик правил и импорт/экспорт `.AB`

> **Текущая точка отсчёта:** Этапы 1 (`ef82821`) и 2 (`ead90e9`) завершены; стек `docker compose` уже собран, запущен и проверен в браузере (`http://localhost:3000`).  
> **Ограничение области (без изменений):** никакие файлы документации (`.md`, `.htm`, `.zip`, `class1.AB`, `TestDB.ab`, `out_*.txt`, `remarks.ab`) и `backend/migrations/` не модифицируются.

---

## Рекомендация: с чего начать прямо сейчас

Поскольку сборка и живой запуск `docker compose` уже выполнены и работают в браузере, **логичнее всего начать Этап 3 с персистентности баз знаний на диске и истории сессии (Undo/Redo/Reset)** — это устраняет главный пробел текущей версии (сброс всех пользовательских КБ и фактов при перезапуске контейнера), после чего сразу дополнить веб-интерфейс загрузкой/выгрузкой `.AB`-файлов и пошаговым отладчиком правил `RULE`.

Многопользовательскую аутентификацию, RBAC и P2P/CRDT-синхронизацию целесообразно оставить на **Этап 4**, чтобы не смешивать локальный движок хранения с моделью безопасности и сетевого консенсуса.

---

## Архитектура Этапа 3

```mermaid
flowchart LR
    UI["Web UI (React + Vite)"] -->|"/api/v1/kb/*"| SRV["abrial-server"]
    UI -->|"Upload .AB / Download .AB / Undo / Redo / Reset"| SRV
    UI -->|"Step-by-step Rule Trace Viewer"| SRV
    SRV --> CORE["abrial-core (Network + Structured Trace + Lossless .AB)"]
    SRV --> STORE["DiskStore (std::fs, atomic write)"]
    STORE --> META["workspaces.json"]
    STORE --> SNAP["<kb_id>/snapshot.ab"]
    STORE --> WAL["<kb_id>/journal.jsonl"]
```

---

## Подэтапы реализации

### 3.1. Полнота сериализации `.AB` и структурированная трасса правил (`abrial-core`)

1. **Беспотерная сериализация `.AB`** ([serializer.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/serializer.rs)):
   - Добавить сериализацию анонимных `STRUCT`-объектов (`#id:Class` и ссылок `#id` в фактах), которые сейчас пропускаются, так как фильтруются по `o.name.is_some()`.
   - Проверить сохранение порядка фактов в `LIST`-аспектах после операций `MOVE` (при необходимости сериализовать факты в порядке активного списка или фиксировать перестановки).
   - Добавить round-trip тест в `backend/crates/abrial-core/tests/` (создание `STRUCT`, `LIST` + `MOVE`, `GENLK`, `VR`, `RULE` → `export_ddl` → загрузка в чистую `Network` → сверка эквивалентности).

2. **Структурированный отладчик правил** ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs), [json.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/json.rs)):
   - Ввести структуру `TxTraceEvent` (`step`, `depth`, `kind`: `root | root_event | try_rule | update_fact | retract_fact | backtrack | commit | rollback`, `rule_name`, `alt_index`, `alt_total`, `bindings`, `detail`) и добавить поле `events: Vec<TxTraceEvent>` в `TxReport` и `AbrialError::TransactionRollback`.
   - Сохранить существующее поле `trace: Vec<String>` для полной обратной совместимости API и CLI.

---

### 3.2. Персистентное хранилище на диске без внешних СУБД (`abrial-server`)

Новый модуль `backend/crates/abrial-server/src/persistence.rs` (чистый Rust `std::fs`):

1. **Структура каталога `--data-dir` / `DATA_DIR`** (по умолчанию отключено в unit-тестах, включено в Docker Compose как `/data/workspaces`):
   - `workspaces.json` — реестр метаданных всех КБ (`id`, `name`, `description`, `preset`, `strict_v16`, `revision`, `updated_at`).
   - `<kb_id>/snapshot.ab` — канонический `.AB`-снимок текущего состояния сети.
   - `<kb_id>/journal.jsonl` — append-only журнал зафиксированных операций (`seq`, `revision`, `timestamp`, `op`: `create | load_ddl | assert_fact | assert_event | retract_fact | undo | redo | reset`, `summary`, `steps`, `events_count`).

2. **Атомарность и устойчивость к сбоям:**
   - Запись `snapshot.ab` и `workspaces.json` строго через временный файл `*.tmp` + `sync_all()` + атомарный `fs::rename`, чтобы сбой во время записи не повреждал КБ.
   - Загрузка при старте сервера:
     - Если каталог `DATA_DIR` пуст — инициализируются 4 встроенных пресета (`calendar`, `family`, `banking`, `roget`) и сохраняются на диск.
     - Если `workspaces.json` уже существует — восстанавливаются все сохранённые рабочие пространства (пользовательские и изменённые пресеты) в точности после последнего коммита.
   - Добавить CLI-флаг `--data-dir <PATH>` и переменную окружения `DATA_DIR` в [main.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/main.rs).

---

### 3.3. Undo / Redo, Reset пресета и ревизии (`abrial-server`)

Обновление [state.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/state.rs) и [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs):

1. **История сессии на уровне `Workspace`:**
   - Монотонный счётчик `revision: u64`, стеки `undo_stack` / `redo_stack` (ограничение, например, 50 шагов на КБ) с сохранением снимка `Network` и описания операции.
   - При любой успешной мутации (`load_ddl`, `assert_fact`, `assert_event`, `retract_fact`): состояние до мутации кладётся в `undo_stack`, `redo_stack` очищается, `revision += 1`, обновляется `snapshot.ab` и дописывается запись в `journal.jsonl`.

2. **Новые эндпоинты `/api/v1`:**
   - `GET /api/v1/kb/{id}/history?limit=50` — возвращает `revision`, `can_undo`, `can_redo`, `undo_label`, `redo_label` и последние записи `journal.jsonl`.
   - `POST /api/v1/kb/{id}/undo` — откат на предыдущую ревизию с немедленным сохранением `snapshot.ab`.
   - `POST /api/v1/kb/{id}/redo` — повтор отменённой операции.
   - `POST /api/v1/kb/{id}/reset` — сброс пресетной КБ (`calendar`, `family`, `banking`, `roget`) к эталонному состоянию (или очистка пользовательской КБ) с возможностью отмены через `undo`.
   - Опциональный заголовок `If-Match: "<revision>"` на мутирующих запросах → `409 REVISION_CONFLICT` при устаревшей ревизии во второй вкладке браузера.

---

### 3.4. Новые возможности в Web UI (`frontend/`)

1. **Панель истории в шапке ([App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx)):**
   - Индикатор текущей ревизии (`rev #N`), кнопки **Undo**, **Redo** и **Reset Preset** (с отключением, когда стек пуст).
   - Поддержка импорта локального `.AB`-файла прямо в форме **+ New KB** (`<input type="file" accept=".ab,.AB,.txt">`).

2. **Импорт/экспорт файлов и журнал операций ([WorkspaceOverview.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/WorkspaceOverview.tsx)):**
   - Кнопка **Import .AB file** в блоке `Load .AB DDL` (чтение файла в браузере через `File.text()`).
   - Кнопка **Download `<kb_id>.ab`** рядом с `Copy` в блоке `Canonical .AB Export`.
   - Новая вкладка **History / Journal** в инспекторе рабочей области (таблица зафиксированных операций из `GET /history`).

3. **Пошаговый визуальный отладчик правил ([FactList.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/FactList.tsx)):**
   - Новый компонент `frontend/src/components/RuleDebugger.tsx` для отображения структурированных `events: TxTraceEvent[]` (как для успешных коммитов, так и для откатов `409 TRANSACTION_ROLLBACK`):
     - Навигация **Prev / Next / First / Last** + ползунок шага.
     - Визуальная глубина вложенности (`depth`), цветовые бейджи (`TRY RULE`, `UPDATE`, `BACKTRACK`, `ROLLBACK`), таблица подстановок переменных `bindings` на выбранном шаге и выделение отброшенных веток бэктрекинга.

---

### 3.5. Docker Compose и эксплуатация

1. Обновить [docker-compose.yml](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/docker-compose.yml):
   - Параметризовать внешние порты: `${ABRIAL_API_PORT:-8000}:8000` и `${ABRIAL_UI_PORT:-3000}:80` (устраняет конфликт с занятым портом `8000` одной переменной окружения без override-файлов).
   - Подключить именованный volume `abrial_data:/data/workspaces` и переменную `DATA_DIR: "/data/workspaces"` в сервисе `backend` (с правами на запись для пользователя `abrial` в [backend/Dockerfile](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/Dockerfile)).
2. Обновить [Makefile](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/Makefile): прокидывать `--data-dir` в `dev-server` и добавить цель `docker-smoke` для автоматической проверки персистентности при перезапуске контейнера.

---

## План верификации

1. **Backend (`rust:latest`, `RUSTFLAGS="-D warnings"`):**
   - Тест беспотерного round-trip `.AB` (`STRUCT`, `LIST`, `GENLK`, `VR`, `RULE`).
   - Тест `DiskStore`: создание КБ, загрузка DDL, коммит фактов и событий, `undo`/`redo`, полный рестарт `WorkspaceManager` из того же `tempdir` → проверка сохранности фактов, ревизии и `journal.jsonl`.
   - Тест структурированных `TxTraceEvent` для каскадного `calendar` и отката `409` в `banking`.
   - Все существующие 15 тестов + новые интеграционные HTTP-тесты (`/history`, `/undo`, `/redo`, `/reset`, `If-Match` `409`).
2. **Frontend (`tsc`, `eslint --max-warnings 0`, `Vitest`, `vite build` в `node:22-alpine`):**
   - Новые тесты для `RuleDebugger` (переключение шагов и отображение бэктрекинга), кнопок `Undo/Redo/Reset`, загрузки `.AB`-файла и вкладки `History`.
3. **End-to-End проверка персистентности в Docker Compose:**
   - Пересобрать стек с `abrial_data`, создать КБ / утвердить факт через API, выполнить `docker compose restart backend`, убедиться, что созданная КБ и факты сохранились на диске.

---

## Вопросы для согласования перед стартом

1. **Формат персистентности:** подходит ли связка **канонический `.AB`-снимок (`snapshot.ab`) + журнал `journal.jsonl`** (без внешних БД, 100% читаемо и совместимо с CLI), или вам критично хранение именно в PostgreSQL/SQLite? *(Рекомендую `.AB` + `journal.jsonl` — нулевые зависимости и мгновенная совместимость с `.AB`-файлами.)*
2. **Объём Этапа 3:** реализуем все 5 блоков выше одним этапом (персистентность + Undo/Redo/Reset + отладчик правил + `.AB` upload/download + Docker volume), или хотите разбить (сначала только персистентность + Docker volume, а отладчик и UI-улучшения отдельным подэтапом)?
