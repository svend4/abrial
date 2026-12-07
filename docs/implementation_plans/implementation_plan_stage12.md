# План реализации Этапа 12 (Вариант B): «Браузерный Offline-First (`WASM + IndexedDB + CRDT`) и 4-тактный ИИ-конвейер (`AI2DTab L1→L4`)»

> **Место в общей дорожной карте:**
> - **Этап 11 (Вариант A — ЗАВЕРШЁН, коммит `862fbca`):** Zero-dep `SHA-512` + `Ed25519` (RFC 8032), шлюз `Human vs Machine` (`Draft → Review → Canon → Appeal`) и 5-уровневый Provenance (`Executive → Auditor`).
> - **Этап 12 (текущий план — Вариант B):**
>   1. **Настоящий браузерный Offline-First** поверх уже собранного `abrial_wasm.wasm` + `IndexedDB` + очередь `Lamport CRDT` с автосинхронизацией и отображением конфликтов правил (единый Rust-движок на сервере и в браузере, отклик `<1 ms` без Python/TS-дублей).
>   2. **4-тактный диалоговый конвейер `AI2DTab` (`L1 лента → PLANT → L2 плоскость черновиков → ACCEPT → L3 канон Abrial → RUN → L4 действие`, обратно через `FETCH`)** с безопасным командным языком (без LFI/RCE) и жёсткой связкой со шлюзом Этапа 11 (*ИИ/машина пишет только в `L1`/`L2 Draft`, а переход `L2 → L3 Canon` идёт через Ed25519-подпись независимого `Human Guardian`*).
> - **Этап 13 (следующий — Вариант C):** Визуальный Dataflow-конструктор правил (`AST ↔ блоки`) + генератор «Живой документации» (HTML/Markdown-спецификация из Nucleo + правил + `Matrix ↔ Graph` + `Ed25519`/5-уровневый Provenance).

---

## 1. Ключевые инварианты Этапа 12

1. **Единый движок логики (без расхождения правил):** браузерный офлайн-режим запускает **тот же скомпилированный Rust `abrial-core` (`abrial_wasm.wasm`)**, а не переписанный на TypeScript/Python эрзац.
2. **Жёсткая стыковка с Этапом 11 (`Human vs Machine`):**
   - Автоматическая дистилляция (`L1 → L2`) и любые команды от `Machine`/LLM создают ячейки только в `L2` (`Draft`) или подают подписанный `Draft` в `TrustStore` — **прямая запись ИИ в `L3 Canon` технически невозможна**.
   - В браузере подпись `Ed25519` выполняется **локально в WASM** (приватный ключ из `IndexedDB` вообще не обязан покидать браузер).
3. **Безопасность командного языка `AI2DTab` (устранение исторических уязвимостей `PLANT --file`):**
   - Команды `SAY`, `PLANT`, `LOOK`, `GRID`, `COUNTIF`, `ACCEPT`, `RUN`, `FETCH` работают строго в памяти над текущим воркспейсом и потоком `L1` — **полный запрет** чтения/записи произвольных файлов хоста или исполнения shell-команд.
4. **Zero-dep Rust + Zero new npm runtime deps:** `IndexedDB` реализуется нативным Web API браузера с прозрачным in-memory fallback для Vitest/jsdom и приватного режима; Rust остаётся строго zero-dependency.

---

## 2. Изменения по модулям и файлам

### Шаг 12.1 — Ядро 4-тактного конвейера `AI2DTab` в `abrial-core`

#### [NEW] `backend/crates/abrial-core/src/dialog4.rs`
- **Модель данных (`Dialog4State`, встроена в `Network`):**
  - `L1` — `StreamMessage`: `id` (`m-0001`), `speaker` (`Human` | `Machine`), `actor_id`, `text`, `timestamp`, `source_query: Option<String>` (для записей, возвращённых командой `FETCH`), `tags: Vec<String>`.
  - `L2` — `DraftCell`:
    - `cell_id` (`c-0001`), `row_label`, `col_label`, `title`, `candidate_ddl`, `note`,
    - `source_l1_ids: Vec<String>`,
    - `author_id`, `author_kind` (`ActorKind`),
    - `status`: `Planted` | `SubmittedReview` | `AcceptedCanon` | `Rejected`,
    - `score_10: f64` (`0.0..=10.0` — вычисляется автоматически по 4 критериям: синтаксическая/доменная валидность DDL на клоне `Network`, отсутствие отката `:RULE`, привязка к `L1`/якорям, покрытие схемы),
    - `dry_run_ok: bool`, `dry_run_error: Option<String>`,
    - `linked_proposal_id: Option<String>` (ссылка на предложение в `TrustStore` Этапа 11),
    - `applied_fact_ids: Vec<FactId>`, `created_at: u64`.
  - `L4` — `ActionLogEntry`: `action_id` (`a-0001`), `kind` (`query` | `event` | `macro` | `provenance`), `expr`, `ok`, `summary`, `output_preview`, `timestamp`.
- **Безопасный командный интерпретатор (`Network::dialog4_exec_command`):**
  - `SAY [human|machine] <actor_id>: <текст>` → добавляет сообщение в `L1`.
  - `PLANT [@m-0001] <row> | <col> | <ddl> [| <note>]` → высаживает структурированную ячейку в `L2`, прогоняет **dry-run валидацию на клоне `Network`** (`load_ddl(..., true)`), вычисляет `score_10` (`0..10`) и фиксирует ошибки правил без изменения `L3`.
  - `LOOK [cell_id | row | col]` → детальная инспекция ячейки `L2` (DDL, dry-run статус, скоринг, привязка к `L1` и `TrustStore`).
  - `GRID` → сводка 2D-плоскости `L2` (оси строк/столбцов, распределение статусов и средний `score_10`).
  - `COUNTIF <status=planted|accepted_canon|rejected | score>=7.5 | valid=true>` → точный подсчёт по `L2`.
  - `ACCEPT <cell_id> [--reviewer=<guardian_id>]` → передаёт ячейку `L2` в контур доверия Этапа 11:
    - без независимого `Human Guardian` переводит в `TrustStore::Draft` (`status = SubmittedReview`) — безопасный путь для `Machine` и обычных авторов;
    - при наличии валидной подписи независимого `Human Guardian` (`reviewer != author`, `kind == Human`, `role >= Guardian`) атомарно утверждает в `L3 Canon`!
  - `RUN <query|event> <expr>` → исполняет проверяемое действие на `L3` (`L4` лог).
  - `FETCH <query_expr>` → выполняет запрос к `L3` с трассой вывода и **возвращает проверенные факты обратно в ленту `L1`** как верифицированный контекст (`source_query: Some(...)`).
- **Офлайн-дистиллятор `L1 → L2` (`Network::dialog4_distill_stream`):**
  - Детерминированный schema-aware анализатор русскоязычных и англоязычных реплик `L1`:
    - находит упоминания известных объектов/классов/связей текущей БД (или извлекает правила через существующий `neuro::compile_nl_to_rule`),
    - автоматически формирует до $N$ кандидатов-ячеек `L2` от имени `Machine`-актора с dry-run оценкой `score_10` — готовых к ревью человеком.

#### [MODIFY] `backend/crates/abrial-core/src/storage.rs`, `lib.rs`, `json.rs`
- Встроить `pub(crate) dialog4: Dialog4State` в `Network` + реэкспорт типов и JSON-сериализаторы/парсеры (`dialog4_state_to_json`, `parse_dialog4_state_json`, `dialog4_command_result_to_json`).

---

### Шаг 12.2 — Серверный API (`stage12.rs`), персистентность `dialog4.json`, OpenAPI 3.1 и RBAC

#### [MODIFY] `backend/crates/abrial-server/src/persistence.rs` & `state.rs`
- Добавить `DiskStore::save_dialog4` / `DiskStore::load_dialog4` (`<data_dir>/<kb_id>/dialog4.json`, атомарная запись) — аналогично `trust.json`, с автозагрузкой при рестарте сервера.

#### [NEW] `backend/crates/abrial-server/src/stage12.rs`
- **6 REST-эндпоинтов:**
  1. `GET  /api/v1/kb/{id}/dialog4` — текущее состояние 4 слоёв (`L1`, `L2`, `L3` метрики, `L4` лог) (`Viewer`).
  2. `POST /api/v1/kb/{id}/dialog4/command` — выполнить команду из командной строки (`SAY`/`PLANT`/`LOOK`/`GRID`/`COUNTIF`/`ACCEPT`/`RUN`/`FETCH`) (`Editor`).
  3. `POST /api/v1/kb/{id}/dialog4/distill` — запустить офлайн-дистилляцию `L1 → L2` (всегда маркируется `Machine` / `Draft`) (`Editor`).
  4. `POST /api/v1/kb/{id}/dialog4/cells/{cell_id}/accept` — провести ячейку `L2` через шлюз Этапа 11 (`Draft` или независимая Ed25519-подпись `Human Guardian` → `L3 Canon`) (`Editor`).
  5. `POST /api/v1/kb/{id}/dialog4/run` — выполнить `L4`-действие (`query` / `event` / `macro`) с опциональным `fetch_to_l1: true` (`Editor`).
  6. `POST /api/v1/kb/{id}/dialog4/demo-seed` — предзаполнить показательный 4-тактный сценарий для активного воркспейса (`Editor`).
- Зарегистрировать маршруты в `router.rs`, роли в `security.rs` и схемы в `openapi.rs`.

---

### Шаг 12.3 — Расширение `abrial-wasm` для полноценного локального браузерного движка

#### [MODIFY] `backend/crates/abrial-wasm/src/lib.rs`
- Расширить stateful-сессии в `abrial-wasm` (`SessionEntry { network: Network, crdt: CrdtReplica }`), чтобы браузер мог работать **полностью автономно** с тем же функционалом, что и сервер:
  - `session_export_ddl` — экспорт актуального `.AB` для сохранения в `IndexedDB`;
  - `session_stats` — мгновенная статистика схемы/фактов;
  - `session_assert_fact` / `session_retract_fact` — транзакционные правки с записью в локальный `CrdtReplica`;
  - `session_crdt_state` / `session_crdt_sync` — двусторонняя синхронизация Lamport CRDT с сервером и обнаружением конфликтов правил;
  - `session_matrix_graph_project` / `session_matrix_graph_verify` — локальная проекция `Matrix ↔ Graph` в браузере;
  - `session_dialog4_command` / `session_dialog4_distill` / `session_dialog4_state` — полноценный локальный 4-тактный цикл `AI2DTab` в WASM!
- Пересобрать `frontend/public/wasm/abrial_wasm.wasm` и проверить в Node.js.

---

### Шаг 12.4 — Браузерный `Offline-First` (`IndexedDB` + `abrial-wasm` + авто-CRDT) и UI-вкладка `Dialog 2D (L1–L4)`

#### [NEW] `frontend/src/storage/offlineStore.ts`
- Zero-dep обёртка над нативным `IndexedDB` (`abrial_offline_v1`) с прозрачным in-memory fallback (для тестов Vitest/jsdom):
  - `saveWorkspaceSnapshot(rec)`, `loadWorkspaceSnapshot(kbId)`, `listOfflineWorkspaces()`;
  - `enqueueCrdtOp(kbId, op)`, `getOutboxOps(kbId)`, `clearSyncedOps(kbId, syncedIds)`;
  - `saveLocalKeypair(actorId, { publicKeyHex, seedHex })`, `loadLocalKeypair(actorId)` (хранение клиентского ключа Ed25519 локально в браузере!).

#### [NEW] `frontend/src/api/offlineEngine.ts`
- Единый клиентский контроллер `OfflineWasmRuntime`:
  - Лениво загружает `/wasm/abrial_wasm.wasm` один раз и кэширует `AbrialWasmEngine`;
  - `snapshotServerToOffline(kbId)` — выгружает текущий `.AB` + `revision` с сервера в `IndexedDB` и поднимает локальную WASM-сессию;
  - `execLocalQuery`, `assertLocalFact`, `execLocalDialog4Command`, `signLocalEd25519` — мгновенное исполнение (`<1 ms`) с замером `elapsedMs` и автоматической записью `CrdtOp` в `IndexedDB` outbox;
  - `syncWithServer(kbId)` — отправляет `outbox` в `POST /api/v1/kb/{id}/crdt/sync`, применяет `delta_for_peer` к локальной WASM-сессии, обновляет `IndexedDB`, сохраняет список конфликтов правил (`CrdtConflict[]`) для разбора пользователем;
  - Слушатель браузерного события `window.addEventListener('online', ...)` для автоматической фоновой синхронизации при восстановлении сети.

#### [NEW] `frontend/src/components/Dialog4Workbench.tsx`
- Новая вкладка **`Dialog 2D & Offline` (`/dialog4`)** с двумя синергичными зонами:
  1. **Панель Local-First WASM + IndexedDB + CRDT Sync:**
     - Тумблер режима **`Online (Server)` ↔ `Offline (Local WASM <1ms)`**, индикатор состояния `IndexedDB`, счётчик очереди `CRDT Outbox`, кнопки **«Снимок в Offline»** и **«Синхронизировать CRDT»**, вывод времени выполнения (`0.4 ms local WASM`) и карточка конфликтов правил (если сервер отклонил локальный конфликтный факт).
     - Мини-консоль локального WASM-запроса и локальной Ed25519-подписи (работает даже при выключенном сервере!).
  2. **4-тактный верстак `AI2DTab` (`L1 → L2 → L3 → L4`):**
     - Верхняя **Командная строка** (`SAY`, `PLANT`, `LOOK`, `GRID`, `COUNTIF`, `ACCEPT`, `RUN`, `FETCH`) + кнопки быстрых шаблонов и «Заполнить демо L1–L4».
     - **Колонка `L1` (Поток диалога/заметок):** список сообщений с бейджами `human`/`machine`/`FETCH`, форма добавления реплики, кнопка **«Дистиллировать L1 → L2»** (офлайн-извлечение кандидатов).
     - **Колонка `L2` (2D-плоскость черновиков):** интерактивная таблица `Row × Col` с цветными бейджами `score_10` (`0..10`), индикатором dry-run валидности DDL/правил и кнопкой **«ACCEPT → Draft / Canon (Ed25519)»** (с показом, что `Machine` может только подать `Draft`, а `Canon` требует подписи `Human Guardian` из Этапа 11!).
     - **Колонка `L3/L4` (Действия и возврат `FETCH`):** запуск `RUN` (`query`/`event`/`macro`) и возврат проверенного ответа в `L1` кнопкой `FETCH`.

#### [MODIFY] `frontend/src/App.tsx`, `frontend/src/api/client.ts`, `frontend/src/api/wasmBridge.ts`, `frontend/src/App.test.tsx`
- Добавить в шапку `App.tsx` компактный глобальный индикатор **Offline WASM / Outbox** (с быстрым переходом в `/dialog4`) и вкладку **`Dialog 2D & Offline` (`/dialog4`)**.
- Добавить типизированные методы `abrialApi` для всех 6 маршрутов `dialog4` и обёртки WASM-сессий в `wasmBridge.ts`.
- Добавить Vitest-тесты для `offlineStore.ts` (outbox/snapshot roundtrip) и `Dialog4Workbench.tsx` (командная строка `SAY`/`PLANT`/`COUNTIF`/`ACCEPT`/`RUN`/`FETCH` + переключение в `Offline WASM` режим + CRDT sync).

---

## 3. План верификации Этапа 12

1. **Rust тесты (`abrial-core/tests/stage12_dialog4.rs` + `abrial-server/tests/stage12_server.rs`):**
   - Полный 4-тактный цикл `SAY → PLANT → LOOK → GRID → COUNTIF → ACCEPT (Machine -> Draft, затем Human Guardian Ed25519 -> Canon) → RUN → FETCH -> L1`.
   - Проверка безопасности: попытка инъекции путей/команд в `PLANT` не обращается к ФС; `Machine` не может протащить `L2` напрямую в `L3 Canon`; `PLANT` с нарушением `:RULE` получает `dry_run_ok == false` и пониженный `score_10`.
   - Рестарт `DiskStore` подтверждает сохранение `dialog4.json` + `trust.json` + `snapshot.ab`.
2. **WASM & Node.js тест:**
   - Пересборка `abrial_wasm.wasm` (`wasm32-unknown-unknown --release`), прогон локальной stateful WASM-сессии с `session_assert_fact` + `session_crdt_sync` + `session_dialog4_command` в Node.js.
3. **Frontend и живой Docker Compose стенд:**
   - `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run`, `npm run build`.
   - Пересборка Docker Compose, живая проверка `/dialog4` и офлайн-режима через `/wasm/abrial_wasm.wasm` + CRDT sync, коммит Этапа 12 в `spectral_dust_launches_22h15`, после чего переходим к плану **Этапа 13 (Вариант C)**.
