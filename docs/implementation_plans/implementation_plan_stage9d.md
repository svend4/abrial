# План реализации — Этап 9D: Темпоральность, вероятности, нейро-символика, AI2DTab и CRDT

Завершает дорожную карту развития Abrial 3.5+ слоем прорывных возможностей из инновационной документации — по-прежнему строго **zero-dep** в Rust-бэкенде, со **100% обратной совместимостью** с классическими `.AB` и полной изоляцией расширений в режиме `strict_v16: true`.

> [!IMPORTANT]
> **Ограничения сохраняются:** ни один существующий файл документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и `backend/migrations/` не модифицируются. Все изменения строго в `backend/` и `frontend/`.

---

## Блок 1. Темпоральное ядро: интервалы, `FACT_TTL` и LTL-верификатор (`B-5`, `B-20`, `A-27`)

1. **Модуль темпоральной логики (`backend/crates/abrial-core/src/temporal.rs`):**
   - `TemporalMeta` (хранится в `Network.fact_temporal: HashMap<FactId, TemporalMeta>`, с полным откатом через `UndoEntry::RestoreFactTemporal` и round-trip в UKIF v1.0):
     - `valid_from: Option<i64>`, `valid_to: Option<i64>` (интервал действия факта);
     - `created_at: i64`, `ttl_seconds: Option<u64>` (`FACT_TTL`);
     - `on_expire_event: Option<String>` (транзиентное событие/правило, запускаемое перед автоудалением при истечении TTL).
   - **Опциональный синтаксис аннотаций в `.AB` DDL** (запрещён в `strict_v16`, не выводится в `export_ddl`, если не задан):
     ```abrial
     TempAccess(Alice, Vault) @TTL(3600)
     Price(Item1, 100) @VALID(1700000000..1700086400)
     ```
   - **Операции над временем:**
     - `Network::query_at_time(expr, at_ts, opts)` — point-in-time запрос по срезу фактов, активных в момент `at_ts`;
     - `Network::sweep_expired(now_ts, run_rules) -> SweepReport` — автоудаление истёкших `FACT_TTL` фактов с выполнением `on_expire_event` через транзакционный движок правил;
     - `Network::past_not_present(rel_name, past_ts, now_ts)` — дифф фактов, действовавших в прошлом и утративших силу к `now_ts`.
   - **Дискретный LTL-верификатор (`Network::verify_ltl`):**
     - Проверяет темпоральные свойства `ALWAYS(P)`, `EVENTUALLY(P)`, `NEVER(P)`, `UNTIL(P, Q)` и `IMPLIES_EVENTUALLY(P, Q)` по упорядоченному набору временных точек (автоматически собираемых из границ интервалов БД или переданных явно) с возвратом точного timestamp свидетеля/контрпримера.

---

## Блок 2. 5-факторная калибровка уверенности, каузальный `do`-calculus и авто-RCA (`A-9`, `A-28`, `B-28`, `A-29`, `B-16`)

1. **Модуль вероятностного и каузального вывода (`backend/crates/abrial-core/src/prob_causal.rs`):**
   - **5-факторная модель уверенности (`ConfidenceFactors`, `FactConfidence`):**
     - Хранится в `Network.fact_confidence: HashMap<FactId, FactConfidence>` (опциональная DDL-аннотация `@CONF(0.92)` + полная детализация по 5 осям через API и UKIF v1.0):
       1. `data_quality` (качество источника);
       2. `rule_validity` (валидность правила/вывода);
       3. `model_agreement` (согласованность правил/моделей);
       4. `data_freshness` (свежесть — автоматически пересчитывается с учётом возраста `TemporalMeta`);
       5. `semantic_coverage` (полнота заполнения обязательных аспектов).
     - Вычисляет калиброванный скор `score ∈ [0, 1]`, доверительный интервал `[ci_low, ci_high]` и cost-weighted решение об эскалации: **`APPROVE` / `MANUAL_REVIEW` / `DECLINE`**.
     - Распространяет уверенность вдоль цепочек вывода правил (`fact_provenance`).
   - **Каузальный DAG (`do`-оператор) и Root-Cause Analysis (`RCA`):**
     - `Network::intervene_predict(do_expr, target_query, is_event) -> InterventionReport`: выполняет интервенцию `do(X = x)` на изолированном клоне сети, сравнивает исходный (observational) и постинтервенционный результаты целевого запроса и выводит каузальную дельту.
     - `Network::root_cause_analysis(fact_id_or_expr) -> RcaReport`: объединяет `fact_provenance`, граф зависимостей `analyze_rules()`, 5-факторную уверенность и темпоральный порядок для ранжирования первопричин с полными путями влияния.

---

## Блок 3. Нейро-символические `EMBED`/`COSINE` и верифицируемый NL→DDL компилятор правил (`B-3`, `C3`, `C8`, `B-19`)

1. **Векторные эмбеддинги как данные БД (`backend/crates/abrial-core/src/neuro.rs`):**
   - Zero-dep детерминированный локальный эмбеддер (64-мерные L2-нормализованные векторы на базе символьных n-грамм + токенов, с возможностью загрузки произвольных внешних векторов `Vec<f32>` через API `PUT /embeddings/{oid}` для интеграции с OpenAI/Ollama).
   - **Встроенный нейро-символический примитив `COSINE(A, B, Sim)`** (отключён в `strict_v16`):
     - Вызывается напрямую в `query_str`, `VR`-клаузах и `RULE` LHS/RHS; вычисляет косинусное сходство `[-1.0, 1.0]` между объектами/текстами и связывает/проверяет переменную `Sim: NUM`.
   - `Network::semantic_nearest(query_text, class_filter, top_k, min_similarity)` — гибридный векторно-символьный поиск с детерминированным порогом (жёсткие логические `RULE` и контракты `REQUIRE`/`ENSURE` всегда имеют приоритет над мягкой близостью — `Gap 3a`).
2. **Верифицируемый NL→DDL компилятор правил (`compile_nl_to_rule`):**
   - Работает **полностью оффлайн и детерминированно** поверх живой схемы `Network` (поддержка RU/EN шаблонов «Если/If ... то/then ...», сравнений `>`/`<`/`>=`/`<=`, отрицаний `не`/`not`, приоритетов, извлечение классов/связей/аспектов из схемы БД с автовыводом ролей).
   - **Обязательный 4-шаговый шлюз верификации** (применяется к любому скомпилированному правилу — как локальному, так и от опционального внешнего LLM-адаптера):
     1. Парсинг (`parse_ddl`);
     2. Проверка схемы и типов на изолированном клоне (`load_ddl`);
     3. Статический анализ (`analyze_rules()`: стратификация, конфликты, циклы);
     4. Прогон на примерах и контрпримерах (`examples` / `counterexamples`) с отчётом о каждом тесте до применения в рабочую БЗ.

---

## Блок 4. AI2DTab: 2D-матрица карточек, скоринг `0..10` и композиция (`comparison_with_ai2dtab.md`)

1. **Проекция 2D-матрицы в ядре (`backend/crates/abrial-core/src/ai2dtab.rs`):**
   - `Network::project_2d_matrix(row_class, col_class, cell_link) -> AbrialResult<Matrix2D>`:
     - Проецирует семантическую сеть в двумерную таблицу карточек (`rows × cols`) по выбранным классам осей и связывающему отношению.
     - Рассчитывает для каждой карточки многофакторный **скор `0..10`**, калиброванную **уверенность**, число связанных фактов и превью зависимостей (**impact preview** — какие правила/VR затронет изменение ячейки).
   - `Network::combine_cards(card_a_oid, card_b_oid, strategy)` — композиция карточек через взвешенное по уверенности разрешение конфликтов с проверкой инвариантов `RULE`.

---

## Блок 5. Real-Time коллаборация: Lamport CRDT-дельта и SSE-стрим (`C4`, `B-2`, `A-18`)

1. **Zero-dep семантический CRDT (`backend/crates/abrial-core/src/crdt.rs`):**
   - `CrdtOp`: операции (`AssertFact`, `RetractFact`, `UpsertObject`, `LoadDdl`), помеченные часами Лампорта `(lamport_clock: u64, peer_id: String, op_id: String)`.
   - `CrdtLog` + `merge_crdt_ops(net, log, remote_ops) -> CrdtSyncReport`: детерминированное коммутативное/идемпотентное слияние дельт по полному порядку `(lamport_clock, peer_id, op_id)` с разрешением конфликтов через активные правила Абриаля (отклонённые правилами операции фиксируются в `conflicts`, валидные применяются и отдаются удалённым пирам в `delta_ops`).
2. **REST API, SSE-стрим, WASM и UI:**
   - Новые эндпоинты в [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs) (и [openapi.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/openapi.rs)):
     - `POST /api/v1/kb/{id}/temporal/query`, `POST /api/v1/kb/{id}/temporal/sweep`, `POST /api/v1/kb/{id}/temporal/ltl`
     - `PUT /api/v1/kb/{id}/facts/{fid}/meta` (установка `@VALID`/`@TTL`/`@CONF`), `GET /api/v1/kb/{id}/facts/{fid}/confidence`
     - `POST /api/v1/kb/{id}/causal/intervene`, `POST /api/v1/kb/{id}/causal/rca`
     - `PUT /api/v1/kb/{id}/embeddings/{oid}`, `POST /api/v1/kb/{id}/neuro/search`, `POST /api/v1/kb/{id}/neuro/compile-rule`
     - `GET /api/v1/kb/{id}/matrix2d`, `POST /api/v1/kb/{id}/matrix2d/combine`
     - `POST /api/v1/kb/{id}/crdt/sync`, `GET /api/v1/kb/{id}/crdt/state`, `GET /api/v1/kb/{id}/events/stream` (zero-dep Server-Sent Events `text/event-stream` для live-обновлений вкладок).
   - Поддержка ключевых операций 9D в [abrial-wasm/src/lib.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-wasm/src/lib.rs) (`temporal_query`, `ltl_verify`, `rca`, `neuro_search`, `compile_nl_rule`, `matrix2d`, `crdt_sync`).
   - Новая вкладка **Innovation Lab & AI2DTab** (`/lab`) в React ([InnovationLab.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/InnovationLab.tsx), [App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx)) с подвкладками: **AI2DTab 2D-Matrix**, **Temporal & LTL**, **Confidence & Causal RCA**, **Neuro-Symbolic & Rule Compiler**, **CRDT Live Sync**.

---

## План верификации

1. **Автоматические тесты:**
   - `backend/crates/abrial-core/tests/stage9d_innovations.rs`:
     - Темпоральные интервалы `@VALID`, `FACT_TTL`, `query_at_time`, `sweep_expired` (вкл. `on_expire_event`), `past_not_present` и LTL (`ALWAYS`, `EVENTUALLY`, `NEVER`, `UNTIL`, `IMPLIES_EVENTUALLY`);
     - 5-факторная калибровка уверенности (`APPROVE`/`MANUAL_REVIEW`/`DECLINE`), распространение по провенансу, каузальный `do`-calculus (`intervene_predict`) и `root_cause_analysis`;
     - Нейро-символический `COSINE(A, B, Sim)` внутри `VR`/`RULE`, загрузка внешних векторов, гибридный поиск `semantic_nearest`, оффлайн NL→DDL компилятор с проверкой на примерах и контрпримерах;
     - `AI2DTab` 2D-матрица карточек (`0..10` скоринг, impact preview, `combine_cards`);
     - Lamport CRDT коммутативное слияние двух независимых реплик + разрешение конфликта через правило Абриаля + изоляция всех новых синтаксисов в `strict_v16`.
   - `backend/crates/abrial-server/tests/stage9d_server.rs`: REST-тесты всех новых эндпоинтов (temporal/LTL, confidence/RCA, neuro/compiler, matrix2d, CRDT sync, SSE `text/event-stream` handshake + OpenAPI 3.1).
   - Расширенный тест `abrial-wasm` + пересборка `wasm32-unknown-unknown` и прогон через Node.js.
   - `frontend/src/App.test.tsx`: тесты новой вкладки **Innovation Lab & AI2DTab** (`/lab`).
2. **Контроль качества и деплой:**
   - `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
   - Docker `cargo test --workspace` с `RUSTFLAGS="-D warnings"`
   - Docker `wasm32-unknown-unknown --release` + Node.js smoke test
   - Frontend: `tsc --noEmit`, `eslint src --max-warnings 0`, `vitest run`, `npm run build`
   - Пересборка Docker Compose (`backend` на `8001->8000` + `frontend` на `3000->80`) и живая проверка новых эндпоинтов на `http://localhost:3000`.
