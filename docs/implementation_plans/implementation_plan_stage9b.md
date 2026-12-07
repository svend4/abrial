# План реализации — Этап 9B: Ядро v3.5 (языковые и движковые расширения Семейства B)

Превращает стабилизированное на Этапе 9A ядро Abrial 3.0 в современный высокоточный логический движок v3.5 — строго **zero-dep** в Rust-бэкенде, со **100% обратной совместимостью** с классическими файлами `.AB` (`class1.AB`, `TestDB.ab`) и изоляцией новых конструкций при включённом `strict_v16`.

> [!IMPORTANT]
> **Ограничения сохраняются:** ни один существующий файл документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и `backend/migrations/` не модифицируются. Все изменения строго в `backend/` и `frontend/`.

---

## Блок 1. Именованные роли в фактах, запросах, VR и RULE (`B1`)

1. **Однозначный синтаксис без конфликта с `Obj:Class`:**
   - В [lexer.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/lexer.rs) и [parser.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/parser.rs): внутри списков аргументов фактов, запросов, голов/тел `VR` и условий/действий `RULE` поддержать именованные аргументы вида **`Role=Term`** (например, `Родитель(Родитель=Папа, Ребёнок=Иван)`, `Брат(Брат_для=Анна, Брат=X)`).
   - Классическая квалификация `Иван:Личность` продолжает работать без изменений и даже комбинируется с ролями: `Пол(Кто=X, Значение=Муж:ПолКласс)`.
2. **AST и нормализация (`ast.rs`, `ddl/mod.rs`, `vr.rs`, `rules.rs`):**
   - Добавить `arg_roles: Vec<Option<String>>` в `FactAst`, `CondAtomAst` и `AssociationClause` (по умолчанию пустой / `None` для позиционных вызовов — полная обратная совместимость).
   - Ввести единую функцию `reorder_named_args(ldef, roles, args, fill_missing_with_wildcard)`:
     - Запрещает смешивать позиционные и именованные аргументы в одном атоме;
     - Отклоняет неизвестную роль или дубликат роли (`AbrialError::Schema`);
     - Сопоставляет имя роли как с `aspect.name`, так и с `aspect.param_names`;
     - В запросах (`query_str`) и `~Rel(...)` позволяет опускать ненужные роли (автоматически подставляется `_` wildcard);
     - В режиме `strict_v16: true` отклоняет именованные роли с понятным диагностическим сообщением.

---

## Блок 2. Приоритеты правил (`PRIORITY`), стратификация и статический анализ (`B2`, `Dir 8/49`)

1. **Метаданные правил в DDL и рантайме (`ast.rs`, `parser.rs`, `serializer.rs`, `schema.rs`, `rules.rs`):**
   - Расширить `RuleAst` опциональными полями:
     - `priority: i32` (по умолчанию `0`, выше — раньше срабатывает);
     - `enabled: bool` (по умолчанию `true`);
     - `require: Vec<CondAtomAst>` и `ensure: Vec<CondAtomAst>` (Блок 3).
   - Синтаксис заголовка в `RULE(...)` (опциональные директивы до `;`, запрещены в `strict_v16`):
     ```abrial
     RuleVIP:RULE(PRIORITY=100, ENABLED=true; Order(O, Amt) => ...)
     ```
   - `export_ddl` сериализует `PRIORITY`/`ENABLED`/`REQUIRE`/`ENSURE` **только если они заданы** (не дефолтные), поэтому вывод классических `.AB` остаётся побайтно прежним.
   - В `RuleRunner` ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs)): пропускать правила с `!enabled`, а собранные активации упорядочивать детерминированно по `(-priority, rule_name)`.
   - В `Network` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs)): добавить `set_rule_priority(name, i32)` и `set_rule_enabled(name, bool)`.
2. **Новый модуль статического анализа (`backend/crates/abrial-core/src/analysis.rs`):**
   - Строит ориентированный граф зависимостей по всем `VR` и `RULE` (позитивные чтения, негативные `~`-чтения, RHS-записи).
   - **Стратификация отрицания:** вычисляет страты предикатов и обнаруживает нестратифицируемые негативные циклы (`A --~--> B --> A`) с точным циклом.
   - **Детектор конфликтов и циклов правил:** находит пары правил, конкурирующих за запись в один и тот же `UNIQ`-слот по одному триггеру, а также циклы взаимовызовов правил (предупреждение о риске незавершимости).
   - **Транзитивный Impact Analysis (`impact_analysis(link_name)`):** возвращает все `VR` и `RULE`, прямо или каскадно зависящие от отношения `link_name`.

---

## Блок 3. Design by Contract (`REQUIRE` / `ENSURE`) и встроенные `TEST`-кейсы (`Dir 15`, `Dir 22`)

1. **Контракты правил (`rules.rs`):**
   - `REQUIRE(Cond1, ...)` проверяется на связывании LHS (`fresh_env`) **до** запуска альтернатив `|`. При нарушении фиксируется `TxTraceEvent` (`kind: "contract_require_fail"`) и транзакция откатывается с `AbrialError::TransactionRollback`.
   - `ENSURE(Cond1, ...)` проверяется **после** выполнения действий альтернативы `|` (в обновлённом состоянии БД). При нарушении фиксируется `TxTraceEvent` (`kind: "contract_ensure_fail"`), ветка откатывается и движок переходит к следующей `|`-альтернативе (либо откатывает транзакцию).
2. **Декларативные `TEST`-кейсы внутри `.AB` (`ast.rs`, `parser.rs`, `serializer.rs`, `rules.rs`):**
   - Новый верхнеуровневый оператор (не в `strict_v16`):
     ```abrial
     TestOverdraft:TEST(
       EVENT(Transfer(Alice, Bob, 500)),
       EXPECT_ROLLBACK
     )
     TestValidTransfer:TEST(
       EVENT(Transfer(Alice, Bob, 25)),
       EXPECT(Balance(Alice, 75)),
       EXPECT(Balance(Bob, 75))
     )
     ```
     Поддерживаются действия `ASSERT(...)`, `EVENT(...)`, `RETRACT(...)` и проверки `EXPECT(...)`, `EXPECT_EMPTY(...)`, `EXPECT_ROLLBACK`.
   - Хранятся в `Network.tests` (не выполняются при загрузке, кругло сериализуются в `export_ddl`).
   - `Network::run_tests(&self) -> TestSuiteReport` прогоняет каждый тест на **изолированном клоне сети** (0 побочных эффектов на живую БЗ).

---

## Блок 4. Оптимизатор `EXPLAIN` (`B3`, `C5`) и индексная проверка `KEY`

1. **`Network::explain_query(&self, expr: &str, opts: QueryOptions, analyze: bool) -> AbrialResult<QueryPlan>`** (`backend/crates/abrial-core/src/explain.rs`):
   - Для `REAL`-связей: показывает выбранный индекс (`AspectObjIndex`, `AspectValIndex`, `FullLinkScan`), слот, оценку кардинальности (точный размер корзины) и диагностические рекомендации.
   - Для `VIRT`-ассоциаций: моделирует пошаговый порядок планировщика `pick_next_atom` для каждой клаузы (приоритет, bound-переменные, стратегия, признак рекурсии/tabling).
   - При `analyze = true` дополнительно исполняет запрос и прикладывает `actual_rows`, `actual_steps`, `elapsed_us`.
2. **Индексная проверка `KEY` при `set_object_value` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs)):**
   - Вместо скана всей `facts_of_link` выбирать минимальную индексную корзину по полям ключа (`facts_for_slot_arg` / `facts_for_slot_value`), ускоряя проверки уникальности на больших связях.

---

## Блок 5. Персистентный SHA-256 провенанс (`C1`, `G-03`) и контрфактический `Why-Not` (`Gap 1c`)

1. **Zero-dep SHA-256 (`backend/crates/abrial-core/src/sha256.rs`):**
   - Компактная реализация FIPS 180-4 SHA-256 (~90 строк чистого Rust без внешних крейтов), покрытая официальными тестовыми векторами NIST.
2. **Криптографическая хеш-цепь журнала и провенанс фактов (`provenance.rs`, `persistence.rs`, `state.rs`):**
   - В `JournalEntry` добавляются опциональные (обратно совместимые при чтении старых `journal.jsonl`) поля: `ddl_hash`, `prev_hash`, `entry_hash = SHA-256(seq|rev|ts|op|summary|ddl_hash|prev_hash)`.
   - `verify_journal_chain(entries) -> ChainVerification`: проверяет целостность всей цепочки (`valid`, `checked_entries`, `head_hash`, `broken_at_seq`).
   - В `Network`: карта `fact_provenance: HashMap<FactId, FactProvenance>` записывает для каждого факта, выведенного/обновлённого транзакцией правил, источник (`root_trigger`, `derived_by_rule`, `steps_summary`, `rejected_alternatives`, `tx_hash`) с откатом при `rollback_to`.
   - Метод `Network::why_fact(fid)` отвечает на вопрос **«почему этот факт в БД и какие альтернативы были отвергнуты»**.
3. **Контрфактический анализатор `Why-Not / What-If` (`Network::explain_why_not(&self, expr, is_event)`):**
   - Запускает операцию на клоне сети; при `TransactionRollback` анализирует провалившиеся сравнения (`GT`/`GE`/`LT`/`LE`) и контракты (`REQUIRE`/`ENSURE`), вычисляет числовые дельты поправок (например, «уменьшите `Amt` на ≥400 до `<= 100` или увеличьте `Balance(Alice)` на ≥400») и **верифицирует** предложенный контрфактический фикс на клоне сети!

---

## Блок 6. Ветки и логический 3-way Merge (`B4`, `B-4`)

1. **Логический 3-way Merge в ядре (`backend/crates/abrial-core/src/merge.rs`):**
   - `three_way_merge(base: &Network, ours: &Network, theirs: &Network, strategy: MergeStrategy) -> MergeReport`:
     - Работает по **семантическим элементам** (классы, связи, `ISA`, `VR`, `RULE`, именованные объекты, кортежи фактов), а не по строкам текста.
     - Классифицирует конфликты: `UniqSlotConflict`, `ModifyDeleteConflict`, `SchemaConflict`, `RuleInvariantConflict`.
     - Стратегии: `Strict` (останавливается на конфликтах), `Ours`, `Theirs`, плюс `dry_run`.
     - После слияния проверяет целостность результирующей сети через инварианты/контракты.
2. **Ветки в `abrial-server` и `DiskStore` (`state.rs`, `persistence.rs`, `router.rs`):**
   - В `Workspace`: `active_branch: String` (по умолчанию `"main"`) и `branches: BTreeMap<String, BranchRecord>` (`head_revision`, `base_ddl`, `network`, `updated_at`), с персистенцией в `<kb_id>/branches.json` и `<kb_id>/branches/<name>.ab` (старые БЗ без `branches.json` прозрачно стартуют на `main`).
   - Новые REST-эндпоинты:
     - `PATCH /api/v1/kb/{id}/rules/{name}` (изменение `priority` / `enabled`)
     - `GET /api/v1/kb/{id}/analysis` (стратификация, граф зависимостей, конфликты, `?impact=<rel>`)
     - `POST /api/v1/kb/{id}/tests/run` (запуск встроенных `TEST`-кейсов)
     - `POST /api/v1/kb/{id}/explain` (`EXPLAIN` / `EXPLAIN ANALYZE`)
     - `GET /api/v1/kb/{id}/facts/{fid}/why` (провенанс факта)
     - `POST /api/v1/kb/{id}/why-not` (контрфактический What-If анализ отката)
     - `GET /api/v1/kb/{id}/provenance/verify` (проверка SHA-256 хеш-цепи журнала)
     - `GET / POST / DELETE /api/v1/kb/{id}/branches`, `POST /branches/{name}/checkout`, `POST /branches/merge`
3. **CLI и Web UI (`abrial-cli`, `frontend/`):**
   - CLI: `abrial explain`, `abrial analyze`, `abrial test`.
   - Frontend: кнопка **Explain Plan** в `SemanticSearch.tsx`, кнопка **Why?** и контрфактические подсказки при `409` в `FactList.tsx`, компактная секция **v3.5 Engine Tools** (ветки/merge, `Analyze`, `Run Tests`, проверка SHA-256 цепи) в `WorkspaceOverview.tsx`.

---

## План верификации

1. **Новые тесты (4 набора):**
   - `backend/crates/abrial-core/tests/stage9b_v35_engine.rs`: именованные роли `B1` (факты, запросы, VR, RULE + запрет в `strict_v16`), приоритеты правил `B2` и детерминизм, стратификация + детектор конфликтов + `impact_analysis`, `REQUIRE`/`ENSURE` контракты, встроенные `TEST`-кейсы, `EXPLAIN` / `EXPLAIN ANALYZE`, NIST-векторы SHA-256, `why_fact`, `explain_why_not` с верифицированным фиксом, логический 3-way merge (`clean`, `UniqSlotConflict`, `Ours`/`Theirs`).
   - `backend/crates/abrial-server/tests/stage9b_api.rs`: все новые REST-эндпоинты (ветки, checkout, 3-way merge, `explain`, `analysis`, `tests/run`, `facts/{id}/why`, `why-not`, `provenance/verify`, `PATCH /rules/{name}`, персистенция веток и хеш-цепи при рестарте).
   - `backend/crates/abrial-cli/tests/cli_smoke.rs`: расширение на `abrial explain`, `abrial analyze`, `abrial test`.
   - `frontend/src/App.test.tsx`: тесты новых UI-элементов (`Explain Plan`, панель веток/анализа).
2. **Полный прогон:**
   - `cargo fmt --all -- --check`
   - `cargo test --workspace` в Docker с `RUSTFLAGS="-D warnings"`
   - `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run`, `npm run build`
   - Пересборка Docker-контейнеров `backend` и `frontend` и живой smoke-test на `http://localhost:3000`.
