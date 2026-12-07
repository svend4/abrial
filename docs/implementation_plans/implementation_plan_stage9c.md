# План реализации — Этап 9C: Плагины, оболочки и Web/IDE-экосистема

Строит поверх ядра v3.5 (Этап 9B) полноценную экосистему представлений, расширяемости, интеграции, безопасности и инструментов разработчика — строго **zero-dep** в Rust-бэкенде, со **100% обратной совместимостью** с классическими `.AB` и изоляцией новых DDL-конструкций при `strict_v16: true`.

> [!IMPORTANT]
> **Ограничения сохраняются:** существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и `backend/migrations/` не модифицируются. Все изменения строго внутри `backend/` и `frontend/`.

---

## Блок 1. CQRS-гипертаблицы и автогенерация форм из UI-связей Nucleo (`C2`, `nucleo.htm:870-910`)

Все 8 классических UI-связей метаданных уже материализованы в [nucleo.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/nucleo.rs#L584-L639): `BODYATR`, `ROOTATR`, `TITLE`, `TITLR`, `MASK`, `NO_TXT`, `WIDE`, `WIDER`.

1. **Проекция представлений в ядре (`backend/crates/abrial-core/src/views.rs`):**
   - `Network::class_hypertable(class_name, HypertableQuery) -> AbrialResult<HypertablePage>`:
     - Собирает колонки класса из `CLASS(Link\Aspect, ...)` и всех `REAL`/`VIRT` связей, где участвует класс (и его предки по `ISA`), учитывая `include_subclasses`.
     - Подтягивает UI-метаданные для каждого слота:
       - `TITLE` / `TITLR` → заголовок колонки / обратный заголовок;
       - `WIDE` / `WIDER` → рекомендуемая ширина столбца / поля;
       - `MASK` → маска форматирования и валидации (`"0.00"`, `"YYYY-MM-DD"`, шаблон);
       - `NO_TXT` → текст-плейсхолдер для пустого значения;
       - `ROOTATR` / `BODYATR` → пометка приоритетных/корневых и основных атрибутов для сортировки колонок и группировки в карточке.
     - Выполняет CQRS-чтение (фильтрация `search`, числовая/лексикографическая сортировка `sort_by`/`sort_desc`, пагинация `offset`/`limit`) с возвратом `fact_id` и признака редактируемости ячейки.
   - `Network::object_form(oid: ObjectId) -> AbrialResult<ObjectFormSpec>`:
     - Формирует декларативную спецификацию формы объекта, сгруппированную на секции `root_fields` (`ROOTATR`), `body_fields` (`BODYATR`) и `other_fields`, включая `aspect_type` (`UNIQ`/`SET`/`LIST`/`TARGET`), `MASK`, `NO_TXT`, `WIDE`/`WIDER`, текущие значения и список допустимых целевых объектов класса для ссылочных полей.
2. **REST API (`abrial-server/src/router.rs`):**
   - `GET /api/v1/kb/{id}/views/class/{class_name}?search=&sort_by=&sort_desc=&offset=&limit=&include_subclasses=` — пагинированная CQRS-гипертаблица;
   - `GET /api/v1/kb/{id}/views/object/{oid}/form` — спецификация автогенерируемой формы объекта.
   - Записи (Command-сторона) выполняются через существующие транзакционные эндпоинты (`PATCH /objects/{oid}`, `POST /facts`, `DELETE /facts/{fid}`) с полным прогоном правил и сохранением в журнал.
3. **Frontend (`frontend/src/components/HypertableView.tsx` + маршрут `/views` в [App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx)):**
   - Новая вкладка **«Views»** (CQRS Hypertable & Auto-Forms): выбор класса, поиск, переключатель `Include ISA subclasses`, сортируемая гипертаблица с учётом `TITLE`/`WIDE`/`MASK`/`NO_TXT`, и боковая автогенерируемая форма объекта с инлайн-редактированием скаляров и фактов.

---

## Блок 2. Плагины-примитивы как объекты БД (`CUSTOM_PRIMITIVE`, `Dir 8` / `B-8`)

Позволяет расширять язык Abrial новыми вычислимыми примитивами прямо в `.AB`-базе без перекомпиляции движка.

1. **Синтаксис DDL и регистрация в Nucleo (`ddl/{ast,parser,serializer,mod}.rs`, `storage.rs`):**
   - Новый верхнеуровневый оператор (запрещён при `strict_v16: true`):
     ```abrial
     Tax20:PRIMITIVE(IN=(Amount:INT), OUT=Result:INT, EXPR="round(Amount * 0.2)", DOC="20% VAT")
     SplitCsv:PRIMITIVE(IN=(Text:STR, Sep:STR), OUT=Part:STR, MULTI=true, EXPR="split(Text, Sep)")
     ```
   - Регистрируется как `CustomPrimitiveDef` в `Network.custom_primitives` и одновременно как `LinkDef` с `LinkType::Prim` (материализуется в метаданных Nucleo, участвует в `inspect`, `EXPLAIN`, `export_ddl`).
2. **Безопасный zero-dep вычислитель выражений (`backend/crates/abrial-core/src/custom_prim.rs`):**
   - Рекурсивный парсер и детерминированный песочный интерпретатор без I/O и побочных эффектов, с жёсткими лимитами (`MAX_EXPR_STEPS = 4096`, `MAX_EXPR_DEPTH = 64`).
   - Типы: `Int`, `Float`, `Str`, `Bool`, `List`.
   - Операции: `+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`, условная `if(cond, a, b)`.
   - Встроенные чистые функции:
     - Математика: `abs`, `min`, `max`, `round`, `floor`, `ceil`, `clamp`, `sqrt`, `pow`, `int`, `float`;
     - Строки: `len`, `upper`, `lower`, `trim`, `contains`, `starts_with`, `ends_with`, `replace`, `substr`, `split`, `join`, `str`;
     - Списки (в т.ч. для `MULTI=true`, порождающих несколько строк-решений как генераторный примитив): `count`, `first`, `last`, `join`.
   - Интеграция в `vr.rs`, `rules.rs` и `explain.rs`: любой `VR` или `RULE` может вызывать пользовательский примитив как обычный `PRIM` (как в режиме вычисления свободного выхода, так и в режиме проверки связанного выхода).
3. **REST API и UI:**
   - `GET /api/v1/kb/{id}/primitives` — список встроенных и пользовательских примитивов;
   - `POST /api/v1/kb/{id}/primitives` — создание/обновление `CUSTOM_PRIMITIVE` с валидацией синтаксиса выражения;
   - `DELETE /api/v1/kb/{id}/primitives/{name}` — удаление пользовательского примитива.
   - Компактная панель управления и тестирования `Custom Primitives` в `WorkspaceOverview.tsx`.

---

## Блок 3. Унифицированный формат обмена знаниями **UKIF v1.0** (`Innov 21` / `A-21`)

1. **Zero-dep экспортёр и импортёр (`backend/crates/abrial-core/src/ukif.rs`):**
   - Использует существующий zero-dep JSON-парсер (`abrial_core::json`) и SHA-256 (`abrial_core::sha256`).
   - Структура документа **UKIF v1.0**:
     - `ukif_version: "1.0"`
     - `metadata`: `schema_url`, `source_system`, `exported_at`, `strict_v16`, `checksum_sha256`
     - `ontology`: `classes` (`name`, `categ`, `parents`, `columns`, `genlk`), `links` (`name`, `type`, `aspects`, `keys`), `ui_metadata` (все 8 UI-связей Nucleo)
     - `objects` (включая `path` и скалярные `value`), `facts` (позиционные + именованные роли + опциональный `provenance`), `associations`, `rules` (включая `priority`/`enabled`/контракты), `tests`, `custom_primitives`.
   - `export_ukif(net: &Network, exported_at: u64) -> String` и `import_ukif(net: &mut Network, json: &str, run_rules: bool) -> AbrialResult<UkifImportReport>` с гарантией семантического round-trip без потерь.
2. **REST API, CLI и UI:**
   - `GET /api/v1/kb/{id}/ukif` (экспорт JSON) и `POST /api/v1/kb/{id}/ukif` (импорт с `mode: "merge" | "replace"`, `run_rules: bool`);
   - CLI (`abrial-cli`): `abrial ukif export <file.ab>` и `abrial ukif import <file.ukif.json> [--export-ab]`;
   - UI (`WorkspaceOverview.tsx`): кнопки **Export UKIF (.json)** и **Import UKIF** рядом с `.AB`.

---

## Блок 4. Production-укрепление сервера: Auth/RBAC, Rate Limiting, `/metrics` и OpenAPI 3.1 (`A-1`, `A-2`, `A-4`)

1. **Опциональная Auth + RBAC (`backend/crates/abrial-server/src/security.rs`):**
   - Три роли: `Viewer` (чтение/запросы/explain/analysis/export/views), `Editor` (мутации фактов, объектов, DDL, правил, веток, макросов, примитивов, UKIF в существующих БЗ), `Admin` (создание/удаление/сброс БЗ, undo/redo, полный доступ).
   - Конфигурация через `ServerConfig::auth_tokens`, env `ABRIAL_API_KEYS="tok1:admin,tok2:editor,tok3:viewer"` или CLI `--api-keys`.
   - **По умолчанию выключена (opt-in):** при пустом списке ключей сервер работает открыто, не ломая локальную разработку, фронтенд и существующие тесты. При включении принимает `Authorization: Bearer <token>` или `X-API-Key: <token>`; публичными остаются `/api/v1/health`, `/api/v1/openapi.json`, `/api/v1/docs` и `OPTIONS`; возвращает `401` / `403`.
2. **Per-IP Token-Bucket Rate Limiter (`security.rs`):**
   - Настраивается через `ABRIAL_RATE_LIMIT_RPS` / `ABRIAL_RATE_LIMIT_BURST` / `--rate-limit-rps` (по умолчанию выключен). При превышении возвращает `429 Too Many Requests` с заголовком `Retry-After: 1`.
3. **Prometheus `/metrics` и structured access log (`backend/crates/abrial-server/src/metrics.rs`):**
   - Lock-free `AtomicU64`-счётчики и бакеты латентности (`<5ms`, `<25ms`, `<100ms`, `<500ms`, `+Inf`): запросы по классам статусов, `rate_limited`, `auth_rejected`, `queue_rejected`, агрегаты по БЗ (workspaces, objects, facts, rules) и транзакциям правил (committed / rolled_back).
   - Доступно на `GET /metrics` и `GET /api/v1/metrics` в формате `text/plain; version=0.0.4; charset=utf-8`.
   - Опциональный access-лог (`ABRIAL_ACCESS_LOG=1` / `--access-log`).
4. **OpenAPI 3.1 и встроенный оффлайн-UI документации (`backend/crates/abrial-server/src/openapi.rs`):**
   - `GET /api/v1/openapi.json` — полная спецификация OpenAPI `3.1.0` всех эндпоинтов сервера и схем безопасности.
   - `GET /api/v1/docs` — минималистичная самодостаточная HTML-страница (без внешних CDN), загружающая `/api/v1/openapi.json` для просмотра маршрутов и отправки тестовых запросов.

---

## Блок 5. Local-First WebAssembly-сборка (`backend/crates/abrial-wasm`, `C4`)

1. **WASM-совместимость `abrial-core`:**
   - Защитить использование `std::time::Instant` в [explain.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/explain.rs#L10) через `#[cfg(not(target_arch = "wasm32"))]` (на `wasm32-unknown-unknown` `Instant::now()` паникует в рантайме; в WASM возвращается `elapsed_us: Some(0)`).
2. **Новый zero-dep крейт `backend/crates/abrial-wasm` (`crate-type = ["cdylib", "rlib"]`):**
   - Включён в [backend/Cargo.toml](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/Cargo.toml), зависит только от `abrial-core` и `abrial-macro` (без `wasm-bindgen` и внешних крейтов).
   - Экспортирует минимальный C-ABI над линейной памятью:
     - `abrial_alloc(len: usize) -> *mut u8`, `abrial_dealloc(ptr: *mut u8, len: usize)`
     - `abrial_version() -> u64` (упакованная пара `(ptr << 32) | len`)
     - `abrial_exec_json(ptr: *const u8, len: usize) -> u64` — единый JSON-диспетчер для stateless-операций (`check`, `query`, `explain`, `analyze`, `test`, `export_ukif`, `macro`) и stateful-сессий (`session_create`, `session_load_ddl`, `session_assert_fact`, `session_query`, `session_drop`) для оффлайн-работы в браузере.
3. **TypeScript-обёртка для браузера/Node (`frontend/src/api/wasmBridge.ts`):**
   - Лёгкий типизированный адаптер поверх стандартного `WebAssembly.instantiate` без сторонних зависимостей.

---

## Блок 6. Language Server Protocol для `.AB` (`abrial lsp`, `C3`)

1. **Zero-dep JSON-RPC 2.0 LSP-сервер (`backend/crates/abrial-cli/src/lsp.rs` + подкоманда `abrial lsp`):**
   - Транспорт: стандартный LSP-фрейминг `Content-Length: N\r\n\r\n<json>` поверх `stdin`/`stdout`.
   - Поддерживаемые методы LSP:
     - `initialize` / `initialized` / `shutdown` / `exit`;
     - `textDocument/didOpen`, `textDocument/didChange`, `textDocument/didClose`;
     - **`textDocument/publishDiagnostics`** в реальном времени: синтаксические ошибки с точными позициями `Span`, ошибки схемы/загрузки и предупреждения статического анализа `analyze_rules()` (циклы отрицания, конфликты `UNIQ`, циклы правил);
     - **`textDocument/hover`**: Markdown-документация для классов (категория, `ISA`, колонки, число объектов), связей (`REAL`/`VIRT`/`PRIM`, аспекты и роли, ключи), правил (`PRIORITY`, контракты) и `CUSTOM_PRIMITIVE`;
     - **`textDocument/completion`**: ключевые слова DDL (`CLASS`, `LINK`, `VR`, `RULE`, `TEST`, `PRIMITIVE`, `PRIORITY`, `REQUIRE`, `ENSURE`, `KEY`), имена классов/связей/примитивов и контекстные имена ролей `Role=` внутри `Rel(...)`;
     - **`textDocument/definition`**: переход к объявлению класса, связи, объекта, правила, теста или примитива в документе;
     - **`textDocument/documentSymbol`**: дерево символов документа для Outline / breadcrumbs в IDE.

---

## План верификации

1. **Новые автоматические тесты:**
   - `backend/crates/abrial-core/tests/stage9c_ecosystem.rs`:
     - CQRS-гипертаблицы и автоформы со всеми 8 UI-связями (`BODYATR`, `ROOTATR`, `TITLE`, `TITLR`, `MASK`, `NO_TXT`, `WIDE`, `WIDER`), пагинация, сортировка, `ISA`-подклассы;
     - `CUSTOM_PRIMITIVE` (скалярные, строковые, условные, `MULTI=true` генераторы, вызов из `VR` и `RULE`, лимит шагов, отклонение в `strict_v16`);
     - UKIF v1.0 lossless round-trip (классы, связи, UI-метаданные, объекты, факты, провенанс, VR, правила с приоритетами/контрактами, тесты, custom primitives, проверка SHA-256).
   - `backend/crates/abrial-server/tests/stage9c_server.rs`:
     - Views & Forms endpoints, Custom Primitives CRUD, UKIF export/import;
     - Auth/RBAC (анонимно `401`, `Viewer` → `403` на запись, `Editor` → `200`/`403` на admin, `Admin` → `200`, публичный `/health` и `/openapi.json`);
     - Rate Limiter (`429 Too Many Requests` + `Retry-After`);
     - Prometheus `/metrics` (валидный формат и рост счётчиков) + валидность `/api/v1/openapi.json` и `/api/v1/docs`.
   - `backend/crates/abrial-wasm/src/lib.rs` (unit tests для `abrial_exec_json` + stateful sessions) **плюс** реальная сборка `--target wasm32-unknown-unknown` в Docker и исполнение скомпилированного `.wasm` через Node.js `WebAssembly.instantiate`.
   - `backend/crates/abrial-cli/tests/cli_smoke.rs`: тесты `abrial ukif export|import` и полноценный stdio JSON-RPC LSP-тест (`initialize` → `didOpen` → `publishDiagnostics` → `hover` → `completion` → `definition` → `documentSymbol` → `shutdown`).
   - `frontend/src/App.test.tsx`: тесты вкладки **Views** (CQRS Hypertable + Auto-Form) и UKIF/Primitives в Overview.
2. **Контроль качества и сборка:**
   - `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
   - Docker `cargo test --workspace` с `RUSTFLAGS="-D warnings"` (все старые + новые тесты без предупреждений)
   - Docker `wasm32-unknown-unknown` build + Node.js WASM smoke test
   - Frontend: `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run`, `npm run build`
   - Пересборка Docker-образов `backend` и `frontend` и живая smoke-проверка на `http://localhost:3000` (`/api/v1/openapi.json`, `/api/v1/docs`, `/metrics`, `/views/class/...`, `/ukif`, `/primitives`).
