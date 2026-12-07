# План реализации Этапа 13 (Вариант C): «Визуальный Dataflow-конструктор правил (`AST ↔ блоки`) и Живая документация»

> **Завершающий шаг трёхэтапной программы (Вариант A → B → C):**
> - **Этап 11 (Вариант A — ЗАВЕРШЁН, `862fbca`):** Zero-dep `Ed25519` + `Human vs Machine` (`Draft → Review → Canon → Appeal`) + 5-уровневый Provenance.
> - **Этап 12 (Вариант B — ЗАВЕРШЁН, `db67a06`):** Браузерный `Offline-First` (`abrial-wasm + IndexedDB + CRDT`) + 4-тактный ИИ-конвейер `AI2DTab` (`L1 → PLANT → L2 → ACCEPT → L3 → RUN/FETCH → L4`).
> - **Этап 13 (текущий план — Вариант C):**
>   1. **Визуальный Dataflow-конструктор правил (Top-10 MVP №4 / Волна 4 №18):** двусторонняя компиляция без потерь **`Abrial DDL (RULE / VIRT) ↔ AST ↔ визуальные блоки и провода переменных`** + живой Dry-Run симулятор на клоне БД.
>   2. **Генератор «Живой документации» (Волна 3 №14 + Волна 4 №22 — 3-й режим мультимодальности «Текст/Спецификация»):** самодостаточный HTML/Markdown-портал спецификации прямо из живого Nucleo AST, правил (с Mermaid-диаграммами и RU/EN пояснениями), покрытия `Matrix ↔ Graph`, якорей и крипто-приложения `Ed25519`.

---

## 1. Ключевые инварианты Этапа 13

1. **Двусторонность без потерь (`DDL ↔ DataflowGraph ↔ DDL`):**
   - Любое существующее правило `RULE` (включая `PRIORITY`, `ENABLED`, `REQUIRE`, `ENSURE`, `~`/`^`/`@` кванторы, `|` альтернативы и именованные роли) и любая виртуальная ассоциация `VIRT` раскладываются в визуальный граф блоков и проводов переменных, а после редактирования компилируются обратно в валидный канонический Abrial DDL (с немедленной проверкой парсером и статическим анализатором!).
2. **Безопасность предпросмотра и публикации:**
   - Dry-Run симуляция в визуальном редакторе выполняется на изолированном клоне `Network` (живая БД не затрагивается).
   - Готовое правило можно либо применить напрямую (в локальном/редакторском режиме), либо отправить как `Draft` в шлюз `TrustStore` Этапа 11 (под ревью `Human Guardian`).
   - Предпросмотр сгенерированной HTML-документации в UI рендерится строго в `<iframe sandbox="" />` (zero XSS, zero external CDN).
3. **Zero-dep Rust + Zero new npm runtime deps:** никаких сторонних React Flow / Graphviz / CDN-зависимостей — чистый нативный SVG Dataflow-холст и zero-dep Rust генераторы (работают и на сервере, и в CLI, и в WASM).

---

## 2. Изменения по модулям и файлам

### Шаг 13.1 — Двусторонний Dataflow-движок в `abrial-core`

#### [NEW] `backend/crates/abrial-core/src/dataflow.rs`
- **Модель данных:**
  - `DataflowKind`: `Rule` | `Virt`.
  - `DataflowLane`: `Require` | `Lhs` | `Ensure` | `Alternative(usize)` | `VirtHead` | `VirtBody`.
  - `DataflowNode`: `id`, `lane`, `quantifier` (`None` | `Neg` | `Once` | `Rep`), `relation`, `args: Vec<String>`, `arg_roles: Vec<Option<String>>`, `x: f64`, `y: f64`.
  - `DataflowEdgeKind`: `Sequence` | `BranchOr` | `ContractGuard` | `VarBinding`.
  - `DataflowEdge`: `id`, `from_node`, `to_node`, `kind`, `label` (имя общей переменной, например `Bf`, `X`, `Y`, или `AND` / `OR` / `GUARD`).
  - `DataflowGraph`: `kind`, `name`, `priority`, `enabled`, `head_args`, `nodes`, `edges`, `canonical_ddl`, `narrative_ru`, `narrative_en`, `mermaid_flowchart`.
- **Ключевые функции:**
  - `rule_ast_to_dataflow(&RuleAst) -> DataflowGraph` и `association_clause_to_dataflow(&AssociationClause) -> DataflowGraph` — автоматически строят дорожки, координаты и **рёбра потока логических переменных** между блоками (если переменная `Bf` связывается в LHS `Balance(From, Bf)` и используется в RHS `SUB(nf, Amt)` / `LET(Bf, nf)`, появляется явное ребро `VarBinding("Bf")`), а также генерируют **RU/EN словесное описание правила** и **Mermaid `flowchart LR`**!
  - `compile_dataflow_to_ddl(&DataflowGraph) -> AbrialResult<String>` — собирает `DataflowGraph` обратно в канонический `.AB` DDL и проверяет через `parse_ddl`.
  - `Network::list_dataflow_graphs() -> Vec<DataflowGraph>` — экспортирует все пользовательские `RULE` и `VIRT` рабочей базы.
  - `Network::preview_dataflow_graph(&DataflowGraph, trigger_expr: Option<&str>, is_event: bool) -> AbrialResult<DataflowPreviewReport>` — компилирует граф, грузит на клон `Network`, запускает `analyze()` (стратификация/конфликты/циклы) и опционально прогоняет тестовый факт/событие, возвращая `compiled_ddl`, `valid`, `warnings`, `committed`, `steps`, `trace`, `error`.

---

### Шаг 13.2 — Генератор «Живой документации» в `abrial-core`

#### [NEW] `backend/crates/abrial-core/src/living_docs.rs`
- **Вход (`LivingDocOptions`):**
  - `title: Option<String>`,
  - `locale: "ru" | "en"`,
  - `include_matrix_graph: bool` (по умолчанию `true` — автоматически проецирует главную матрицу покрытия `Matrix ↔ Graph`!),
  - `include_trust_appendix: bool` (по умолчанию `true` — включает реестр `Human`/`Machine` акторов, статус `SHA-256 + Ed25519` проверки журнала и сводку `Dialog4`),
  - `include_mermaid: bool` (по умолчанию `true`),
  - `signing_seed_hex: Option<String>` (опциональная Ed25519-подпись спецификации поверх `doc_sha256`).
- **Секции единого документа (`LivingDocReport`):**
  1. **Паспорт и телеметрия БД:** статистика классов/связей/фактов/правил, результат статического анализа (`stratified`, конфликты, циклы) и автоматический прогон всех встроенных `:TEST(...)`.
  2. **Каталог онтологии (Nucleo):** таблица всех `CLASS` (наследование `ISA`, `CATEG`, колонки, `GENLK`) и n-арных `LINK` (формы аспектов, `UNIQ`/`SET`/`LIST`/`HOLD`/`REF`/`*`, `KEY`).
  3. **Каталог логики (`RULE` & `VIRT`) — мультимодальность «Код + Граф + Текст»:** для каждого правила/ассоциации — RU/EN нарративное объяснение, канонический DDL и встроенная Mermaid-диаграмма из `dataflow.rs`.
  4. **Матрица покрытия и доказательств (`Matrix ↔ Graph`):** честные знаменатели (`"нет измерений"` при `measured == 0`), статус Verify Gate и таблица первоисточников `SourceAnchor` (`Mentioned ≠ Applicable`).
  5. **Криптографическое приложение комплаенса (`Ed25519`):** акторы, отпечатки публичных ключей, валидность `TrustLedger`, `doc_sha256` и опциональная Ed25519-подпись спецификации.
- **Форматы вывода:**
  - `markdown: String` (чистый GFM с Mermaid и таблицами),
  - `html: String` (самодостаточный HTML5-портал с оглавлением, аккуратной вёрсткой и полным HTML-экранированием, zero CDN).

#### [MODIFY] `backend/crates/abrial-core/src/lib.rs` & `json.rs`
- Подключить `dataflow` и `living_docs`, реэкспортировать типы и добавить JSON-сериализаторы/парсеры (`dataflow_graph_to_json`, `parse_dataflow_graph_json`, `dataflow_preview_to_json`, `living_doc_report_to_json`).

---

### Шаг 13.3 — Серверный API (`stage13.rs`), OpenAPI 3.1, CLI и WASM

#### [NEW] `backend/crates/abrial-server/src/stage13.rs`
- **6 REST-эндпоинтов:**
  1. `GET  /api/v1/kb/{id}/dataflow` — список всех `DataflowGraph` для `RULE` и `VIRT` в воркспейсе (`Viewer`).
  2. `POST /api/v1/kb/{id}/dataflow/parse` — разбор произвольного DDL-фрагмента в `DataflowGraph[]` (`Viewer`).
  3. `POST /api/v1/kb/{id}/dataflow/compile` — компиляция визуального `DataflowGraph` → DDL + опциональный Dry-Run симулятор (`Viewer`).
  4. `POST /api/v1/kb/{id}/dataflow/apply` — применение скомпилированного `DataflowGraph` в воркспейс (либо отправка в `TrustStore` как `Draft` при `as_draft: true`) (`Editor`).
  5. `POST /api/v1/kb/{id}/docs/generate` — генерация `LivingDocReport` (`json` / `markdown` / `html`, RU/EN, опциональная подпись Ed25519) (`Viewer`).
  6. `GET  /api/v1/kb/{id}/docs/living` — прямой экспорт живой спецификации (`?format=html|md|json&locale=ru|en`) (`Viewer`).
- Зарегистрировать в `lib.rs`, `router.rs`, `security.rs` (добавить `POST /dataflow/{parse,compile}` и `POST /docs/generate` в `Role::Viewer`!), `openapi.rs`.

#### [MODIFY] `backend/crates/abrial-cli/src/main.rs` & `backend/crates/abrial-wasm/src/lib.rs`
- **CLI:**
  - `abrial docs <file.ab> [--format=md|html|json] [--locale=ru|en] [--out=<path>]` — генерация живой спецификации из командной строки / CI.
  - `abrial dataflow <file.ab> [--rule=<name>] [--json]` — экспорт графа правил/VR в JSON или Mermaid.
- **WASM:**
  - `dataflow_parse`, `dataflow_compile`, `living_docs_generate` — полная доступность визуального компилятора и генератора документации даже в браузерном Offline-First режиме!

---

### Шаг 13.4 — Frontend UI (`Rule Studio & Living Docs` на `/studio`)

#### [NEW] `frontend/src/components/RuleStudioDocsWorkbench.tsx`
- Новая вкладка **`Rule Studio & Docs` (`/studio`)** с двумя подвкладками:
  1. **Визуальный Dataflow-конструктор правил (`AST ↔ блоки`):**
     - Выбор любого существующего `RULE`/`VIRT` в базе или кнопка **«+ Новое правило»**.
     - Интерактивный **SVG Dataflow-холст** с цветовыми дорожками (`REQUIRE`, `LHS Triggers`, `ENSURE`, `RHS Alt 1..N`) и проводами связывания переменных (`VarBinding`).
     - Панель редактирования блоков: добавление/удаление/перестановка атомов в любой дорожке, выбор квантора (`none` / `~` Neg / `^` Once / `@` Rep), выпадающий список связей/примитивов схемы, редактирование аргументов, приоритета `PRIORITY`, флага `ENABLED`, добавление `|` альтернатив.
     - Двусторонняя синхронизация с полем **Abrial DDL** + RU/EN нарративный перевод правила.
     - **Dry-Run симулятор** (тестовый факт/событие → живой статус `COMMIT` / `ROLLBACK` и трасса) + кнопки **«Применить в KB»** и **«Отправить в Trust Draft (Ed25519)»**.
  2. **Портал «Живой документации» (`Граф ↔ Матрица ↔ Текст`):**
     - Настройки: язык (`RU` / `EN`), включение секций `Matrix ↔ Graph` и `Trust Ed25519`, опциональная подпись спецификации.
     - Переключатель **HTML-портал (sandboxed `<iframe sandbox="" />`)** ↔ **Markdown + Mermaid** + кнопки скачивания **`.html`** и **`.md`** с отображением `doc_sha256` и Ed25519-подписи.

#### [MODIFY] `frontend/src/App.tsx`, `frontend/src/api/client.ts`, `frontend/src/api/wasmBridge.ts`, `frontend/src/App.test.tsx`
- Добавить вкладку **`Rule Studio & Docs` (`/studio`)** в навигацию `App.tsx`, методы API и WASM, и Vitest-тест полного цикла визуального редактирования правила + генерации Живой документации.

---

## 3. План верификации Этапа 13

1. **Rust тесты (`abrial-core/tests/stage13_dataflow_docs.rs` + `abrial-server/tests/stage13_server.rs` + `cli_smoke.rs`):**
   - Roundtrip `DDL → DataflowGraph → DDL → parse_ddl` для сложных правил (`RuleTransfer`, `Rule3` с `|` альтернативами, `REQUIRE`/`ENSURE`, `~`/`^` кванторы) и рекурсивного `VIRT` (`ReachesVia`).
   - Dry-Run симулятор подтверждает `committed=true` для допустимого перевода и `committed=false` (откат без мутации основной БД!) при нарушении `RuleNonNeg`.
   - Генератор `LivingDocReport` на `spec-matrix` и `doc-cartridge` проверяет наличие всех 5 секций, корректное HTML-экранирование (`<script>` не просачивается), валидную `Ed25519`-подпись `doc_sha256` и CLI-команды `abrial docs` / `abrial dataflow`.
2. **WASM & Frontend & Docker Compose:**
   - Пересборка `abrial_wasm.wasm` + Node.js smoke test (`dataflow_parse`, `dataflow_compile`, `living_docs_generate`).
   - `cargo fmt --check`, `cargo test --workspace` (`RUSTFLAGS="-D warnings"`), `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run`, `npm run build`.
   - Пересборка Docker Compose, живая проверка `/studio` и `/api/v1/kb/spec-matrix-pilot/docs/living?format=html`, чистый коммит Этапа 13!
