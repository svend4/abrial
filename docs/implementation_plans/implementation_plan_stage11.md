# План реализации Этапа 11 (Вариант A): «Доверие, Крипто-управление и 5-уровневая Объяснимость»

> **Общая дорожная карта (3 последовательные итерации):**
> - **Этап 11 (текущий план — Вариант A):** Zero-dep криптография **Ed25519 (RFC 8032)** + жёсткий шлюз **`Human vs Machine` (`Draft → Review → Canon → Appeal`)** + **5-уровневый Provenance (`Executive → Manager → Analyst → Evidence → Auditor`)**.
> - **Этап 12 (следующий — Вариант B):** Браузерный **Offline-First (`abrial-wasm + IndexedDB + авто-CRDT sync`)** + 4-тактный ИИ-конвейер **`AI2DTab` (`L1 → PLANT → L2 → ACCEPT → L3 → RUN → L4`, `FETCH`)**, где ИИ физически ограничен шлюзом `Machine → Draft` из Этапа 11, а подписи выполняются локально в браузере через WASM Ed25519.
> - **Этап 13 (финальный — Вариант C):** Визуальный **Dataflow-конструктор правил (`AST ↔ блоки`)** + генератор **«Живой документации»** (самодостаточный HTML/Markdown-отчёт из Nucleo AST + правил + `Matrix ↔ Graph` + подписей `Ed25519` и 5-уровневого Provenance).

---

## 1. Цели и инварианты Этапа 11

1. **Zero-dep криптография (полная совместимость с `wasm32-unknown-unknown`):**
   - Никаких внешних Rust-крейтов во всех 5 крейтах бэкенда.
   - Бит-в-бит соответствие **FIPS 180-4 (SHA-512)** и **RFC 8032 (PureEdDSA / Ed25519)**, подтверждённое официальными тест-векторами RFC 8032 §7.1 (Test 1, 2, 3) и негативными тестами на подделку и malleability ($S \ge \ell$).
2. **Жёсткая граница `Human vs Machine (AI)` на уровне движка:**
   - Актор типа `Machine` **технически не может** получить роль `Guardian` или `Steward`, не может утверждать `Draft → Canon` и не может разрешать `Appeal` — только предлагать подписанные `Draft`-черновики.
   - Любой переход в `Canon` требует **независимой человеческой подписи** (`reviewer.kind == Human`, `reviewer.role >= Guardian`, `!reviewer.revoked`, `reviewer.actor_id != author.actor_id`, математически валидная подпись `Ed25519`).
   - При утверждении `Draft → Canon` DDL-изменения атомарно накатываются на `Network` через `load_ddl(..., true)`: если активные `:RULE` / `REQUIRE` / `ENSURE` откатывают транзакцию, утверждение отклоняется и канон не портится.
3. **5-уровневая объяснимость под разные аудитории:**
   - Единый механизм проецирования существующего вывода (`DerivationNode`, `FactProvenance`, `WhyNotReport`, 5-факторного `@CONF`, `@VALID`/`@TTL`, `SourceAnchor` из `Matrix ↔ Graph` и `Ed25519`-аттестаций) в 5 уровней (`Executive`, `Manager`, `Analyst`, `Evidence`, `Auditor`) на **русском (`ru`) и английском (`en`)** языках.
4. **100% обратная совместимость:**
   - Все существующие `.AB`-файлы, `strict_v16`, сохранённые на диске воркспейсы (`state.ab`, `journal.jsonl`) и 101 Rust / 21 UI тест продолжают проходить без изменений.
   - Никакие исторические документы/файлы документации не модифицируются.

---

## 2. Изменения по модулям и файлам

### Шаг 11.1 — Криптографический фундамент: `SHA-512` + `Ed25519 (RFC 8032)`

#### [NEW] `backend/crates/abrial-core/src/ed25519.rs`
- **SHA-512 (FIPS 180-4):**
  - `sha512_bytes(data: &[u8]) -> [u8; 64]` и `sha512_hex(data: &[u8]) -> String` (80 раундов `u64`, 128-битная длина сообщения).
- **Арифметика поля $\mathbb{F}_p$ ($p = 2^{255}-19$):**
  - Представление `Fe([u64; 5])` (5 лимбов по 51 биту) с `u128`-умножением без переполнений: `add`, `sub`, `mul`, `square`, `pow22523`, `invert`, `to_bytes` (полная каноническая редукция), `from_bytes_canonical` (отвергает $y \ge p$).
- **Скрученная кривая Эдвардса ($-x^2 + y^2 = 1 + d x^2 y^2$, $d = -121665/121666 \bmod p$):**
  - Расширенные проективные координаты `ExtPoint { x, y, z, t }`: `identity()`, `basepoint()`, `add()`, `double()`, `scalar_mul()` (константно-временный условный обмен по 256 битам), `encode() -> [u8; 32]`, `decode(&[u8; 32]) -> Result<ExtPoint, String>` (строгая проверка RFC 8032 §5.1.3).
- **Скалярная арифметика по модулю порядка группы $\ell = 2^{252} + 27742317777372353535851937790883648493$:**
  - `reduce_scalar_64(&[u8; 64]) -> [u8; 32]`, `scalar_mul_add(a, b, c) -> [u8; 32]`, строгая проверка каноничности $S < \ell$.
- **Публичный API:**
  - `Ed25519Keypair { seed: [u8; 32], public_key: [u8; 32] }`
  - `Ed25519Keypair::from_seed(seed: [u8; 32]) -> Self`
  - `Ed25519Keypair::from_passphrase(actor_id: &str, secret: &str) -> Self` (детерминированный 32-байтный seed через SHA-256 — удобно для CLI, воспроизводимых тестов и демо)
  - `Ed25519Keypair::generate() -> Self` (zero-dep генерация случайного seed на native из `/dev/urandom` с fallback на микс `SystemTime`/`RandomState`/счётчика через SHA-512)
  - `sign(&self, message: &[u8]) -> [u8; 64]`
  - `verify_signature(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> Result<(), String>`
  - Hex-утилиты: `bytes_to_hex`, `hex_to_bytes_32`, `hex_to_bytes_64`.

---

### Шаг 11.2 — Слой доверия, акторы и жизненный цикл `Draft → Review → Canon → Appeal`

#### [NEW] `backend/crates/abrial-core/src/trust.rs`
- **Типы данных:**
  - `ActorKind`: `Human`, `Machine`.
  - `TrustRole`: `Reader`, `Author`, `Guardian`, `Steward`.
  - `ActorRecord`: `actor_id`, `display_name`, `kind`, `role`, `public_key_hex`, `registered_at`, `revoked`, `revoked_at`, `revoked_reason`.
  - `ProposalStatus`: `Draft`, `Canon`, `Rejected`, `Appealed`.
  - `AppealOutcome`: `Upheld` (апелляция удовлетворена — канон помечен оспоренным / переведён в ревизию, либо отказ отменён в новый `Draft`), `Dismissed` (апелляция отклонена, прежний вердикт подтверждён).
  - `GovernanceProposal`:
    - `id: String` (e.g. `prop-0001`),
    - `title: String`,
    - `ddl: String` (предлагаемые факты / правила / рёбра матрицы),
    - `rationale: String`,
    - `source_anchors: Vec<SourceAnchor>`,
    - `author_id: String`,
    - `author_kind: ActorKind`,
    - `status: ProposalStatus`,
    - `created_at: u64`,
    - `author_signature_hex: String`,
    - `reviewer_id: Option<String>`,
    - `review_note: Option<String>`,
    - `reviewed_at: Option<u64>`,
    - `review_signature_hex: Option<String>`,
    - `applied_fact_ids: Vec<FactId>`,
    - `applied_tx_hash: Option<String>`,
    - `appeals: Vec<AppealRecord>`.
  - `SignedTrustEvent` (запись append-only `TrustLedger`):
    - `seq: u64`, `timestamp: u64`, `action: String` (`register_actor`, `revoke_actor`, `submit_draft`, `review_approve`, `review_reject`, `file_appeal`, `resolve_appeal`), `actor_id`, `actor_kind`, `proposal_id: Option<String>`, `summary`, `payload_hash` (SHA-256), `prev_hash`, `event_hash` (SHA-256), `public_key_hex`, `signature_hex` (Ed25519 над каноническим сообщением `abrial-trust-v1|...`).
  - `TrustStore` (встроен в `Network`, клонируется и сериализуется в `trust.json`):
    - `actors: BTreeMap<String, ActorRecord>`
    - `proposals: BTreeMap<String, GovernanceProposal>`
    - `ledger: Vec<SignedTrustEvent>`
    - `fact_proposal_index: HashMap<FactId, String>` (быстрый поиск канонизирующего предложения и подписей по `FactId` для 5-уровневого Provenance!).
- **Жёсткие инварианты, проверяемые в коде `Network`:**
  1. `register_actor`: запрещает `ActorKind::Machine` с ролью `Guardian` или `Steward` (`AbrialError::RuleViolation` / `Validation`), валидирует корректность 32-байтного Ed25519 публичного ключа.
  2. `submit_draft`: проверяет, что актор зарегистрирован, не отозван, имеет роль `>= Author` и **реальную валидную Ed25519-подпись** над каноническим payload (либо подписанную клиентом `signature_hex`, либо вычисленную из переданного `signing_seed_hex`). Не меняет факты `Network`!
  3. `review_proposal` (`approve: bool`):
     - проверяет, что `reviewer.kind == ActorKind::Human` (иначе ошибка `MACHINE_CANNOT_APPROVE_CANON`);
     - проверяет, что `reviewer.role >= TrustRole::Guardian` и `!reviewer.revoked`;
     - проверяет независимость: `reviewer.actor_id != proposal.author_id` (`SELF_REVIEW_FORBIDDEN`);
     - проверяет валидность Ed25519-подписи ревьюера;
     - если `approve == true`: **атомарно применяет `proposal.ddl` к `Network` через `load_ddl(self, &ddl, true)`** на транзакционном снимке/клоне; при откате правил (`TransactionRollback`) отменяет переход и возвращает точную диагностику! При успехе фиксирует новые `FactId`, `tx_hash`, статус `Canon` и добавляет подписанное событие в `TrustLedger`.
  4. `file_appeal` / `resolve_appeal`:
     - подавать и разрешать апелляцию может только `Human` (при разрешении — `Guardian`/`Steward`, не совпадающий с подателем апелляции и с прежним ревьюером, если доступен другой, либо `Steward`), с обязательной Ed25519-подписью.
  5. `verify_trust_ledger() -> TrustVerificationReport`:
     - пересчитывает `prev_hash` и `event_hash` (SHA-256) для всей цепочки;
     - математически проверяет **каждую Ed25519-подпись** в `ledger` и в `proposals`;
     - возвращает `valid`, `checked_events`, `valid_signatures`, `invalid_events`, `head_hash`.
  6. `query_audit_ledger(&AuditFilter)` — фильтрация по `performed_by` (`actor_id`), `actor_kind`, `action`, `proposal_id`, `since`, `until`.

---

### Шаг 11.3 — 5-уровневый Provenance с проекциями под аудитории

#### [NEW] `backend/crates/abrial-core/src/explain_levels.rs`
- **Вход (`ProvenanceLevelsRequest`):**
  - цель (ровно один из вариантов): `fact_id: Option<FactId>`, `query: Option<String>`, `why_not_expr: Option<String>` (+ `is_event: bool`);
  - `level: Option<AudienceLevel>` (`Executive` | `Manager` | `Analyst` | `Evidence` | `Auditor`, либо `None` = вернуть все 5 уровней сразу);
  - `locale: String` (`"ru"` | `"en"`, по умолчанию `"ru"`);
  - опциональный `signing_seed_hex: Option<String>` для криптографического заверения итогового Auditor-пакета.
- **Структура ответа (`ProvenanceLevelsReport`):**
  - `target_kind`, `target_summary`, `locale`, `verdict` (`VERIFIED_CANON` | `DERIVED_VERIFIED` | `STORED_FACT` | `REJECTED_ROLLBACK` | `UNVERIFIED_OR_DRAFT` | `APPEALED`),
  - `executive: Option<ExecutiveProjection>` — 2–3 предложения вывода, итоговый балл `@CONF` + решение эскалации (`APPROVE`/`MANUAL_REVIEW`/`DECLINE`), статус человеческой подписи и апелляций, 1–2 конкретные рекомендации;
  - `manager: Option<ManagerProjection>` — сработавшие правила/контракты, альтернативные отклонённые ветки, контрафактические фиксы `Why-Not`, цепочка «кто автор (`Human`/`Machine`) → кто независимый ревьюер → статус канона»;
  - `analyst: Option<AnalystProjection>` — дерево вывода `DerivationNode` (включая `via` для рекурсивного `VIRT`), разложение 5 факторов `@CONF`, темпоральные рамки `@VALID`/`@TTL`, шаги трассы правил;
  - `evidence: Option<EvidenceProjection>` — все связанные `SourceAnchor` (`file`, `anchor`, `version`, `hash`), базовые `REAL`-факты с явным разграничением эпистемического статуса (`Mentioned ≠ Applicable`), ссылки на предложения и аргументацию ревью/апелляций;
  - `auditor: Option<AuditorProjection>` — самодостаточный комплаенс-пакет:
    - `bundle_version: "abrial-audit-v1"`,
    - `bundle_sha256` (детерминированный хэш полезной нагрузки),
    - `tx_hash`, `trust_ledger_head_hash`,
    - `ed25519_all_valid`, `checked_signatures`, список относящихся `SignedTrustEvent` с индивидуальным статусом верификации,
    - `bundle_signature_hex` + `bundle_signer_pubkey_hex` (если запрошена подпись пакета),
    - готовый структурированный `markdown_report` для мгновенного экспорта.
- **Автономная функция верификации:** `verify_auditor_bundle_json(&JsonValue) -> AuditorBundleCheck` (используется и на сервере, и в CLI `abrial trust verify-bundle`, и в WASM).

#### [MODIFY] `backend/crates/abrial-core/src/lib.rs`, `storage.rs`, `json.rs`
- Подключить модули `ed25519`, `trust`, `explain_levels` и реэкспортировать публичные типы.
- Добавить поле `pub(crate) trust: TrustStore` в `Network` (инициализируется пустым в `Network::with_config`).
- Добавить JSON-сериализаторы/парсеры для `TrustStore`, `ActorRecord`, `GovernanceProposal`, `SignedTrustEvent`, `TrustVerificationReport`, `ProvenanceLevelsReport` в `json.rs`.

---

### Шаг 11.4 — Сервер (`abrial-server`), персистентность, OpenAPI 3.1 и RBAC

#### [MODIFY] `backend/crates/abrial-server/src/persistence.rs` & `state.rs`
- Расширить `JournalEntry` обратно-совместимыми опциональными полями: `actor_id`, `actor_kind`, `public_key_hex`, `signature_hex` (старые записи без этих полей остаются 100% валидными в `verify_journal_chain`).
- Добавить сохранение/загрузку `trust.json` в `DiskStore` (`save_trust` / `load_trust`), вызываемое при старте и после каждой trust-мутации, чтобы акторы, ключи, предложения и подписанный `TrustLedger` переживали перезапуск Docker-контейнера.
- Поддержать опциональный заголовок `X-Abrial-Actor` на мутациях для атрибуции в `journal.jsonl`.

#### [NEW] `backend/crates/abrial-server/src/stage11.rs`
- Реализовать 10 REST-эндпоинтов:
  1. `GET  /api/v1/kb/{id}/trust/actors`
  2. `POST /api/v1/kb/{id}/trust/actors` (поддерживает и передачу внешнего `public_key_hex`, и генерацию/деривацию нового Ed25519 ключа для быстрого старта)
  3. `POST /api/v1/kb/{id}/trust/actors/{actor_id}/revoke`
  4. `GET  /api/v1/kb/{id}/trust/proposals`
  5. `POST /api/v1/kb/{id}/trust/proposals`
  6. `POST /api/v1/kb/{id}/trust/proposals/{pid}/review`
  7. `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal`
  8. `POST /api/v1/kb/{id}/trust/proposals/{pid}/appeal/resolve`
  9. `GET  /api/v1/kb/{id}/trust/audit` (фильтрация по `performed_by`, `actor_kind`, `action`, `proposal_id` + живая проверка SHA-256 + Ed25519)
  10. `POST /api/v1/kb/{id}/provenance/levels`
- Плюс удобный helper-эндпоинт для демо/пилотов `POST /api/v1/kb/{id}/trust/demo-seed` (создаёт 3 реальных Ed25519-актора: `analyst_alice` (`Human`/`Author`), `ai_extractor` (`Machine`/`Author`), `guardian_bob` (`Human`/`Guardian`) + 1 черновик от ИИ и 1 утверждённый канон с реальными RFC 8032 подписями, чтобы в UI всё проверялось за один клик!).

#### [MODIFY] `backend/crates/abrial-server/src/router.rs`, `security.rs`, `openapi.rs`
- Зарегистрировать все маршруты Stage 11 в `router.rs`.
- Прописать роли RBAC в `security.rs`:
  - `GET /trust/*`, `POST /provenance/levels` → `Viewer`;
  - `POST /trust/actors`, `POST /trust/proposals*`, `POST /trust/demo-seed` → `Editor`;
  - `POST /trust/actors/{actor_id}/revoke` → `Admin`.
- Полностью описать новые маршруты в `openapi.rs` (OpenAPI 3.1).

---

### Шаг 11.5 — CLI (`abrial-cli`) и WebAssembly (`abrial-wasm`)

#### [MODIFY] `backend/crates/abrial-cli/src/main.rs`
- Новая группа подкоманд `abrial trust`:
  - `abrial trust keygen [--passphrase <actor:secret>]`
  - `abrial trust sign --seed-hex <hex> --message <text>`
  - `abrial trust verify --pubkey <hex> --message <text> --sig <hex>`
  - `abrial trust verify-bundle <bundle.json>` (возвращает exit code 0 при валидности SHA-256 + всех Ed25519-подписей, иначе ненулевой код с указанием сломанной записи)
- Новая команда `abrial explain-levels <file.ab> [--fact-id <n> | --query <expr> | --why-not <expr>] [--level executive|manager|analyst|evidence|auditor|all] [--locale ru|en]`.

#### [MODIFY] `backend/crates/abrial-wasm/src/lib.rs`
- Добавить 5 WASM-операций (закладывают прямую основу для локальных браузерных подписей в Этапе 12):
  - `ed25519_keygen`
  - `ed25519_sign`
  - `ed25519_verify`
  - `trust_verify_ledger`
  - `provenance_levels`
- Пересобрать `frontend/public/wasm/abrial_wasm.wasm` и добавить обёртки в `frontend/src/api/wasmBridge.ts`.

---

### Шаг 11.6 — Frontend UI (`Trust & Provenance` + интеграция в `/matrix-graph`)

#### [MODIFY] `frontend/src/api/client.ts` & `frontend/src/api/wasmBridge.ts`
- Строго типизированные TypeScript-интерфейсы и методы клиента для всех 11 маршрутов Stage 11 (`listTrustActors`, `registerTrustActor`, `revokeTrustActor`, `listTrustProposals`, `submitTrustProposal`, `reviewTrustProposal`, `fileTrustAppeal`, `resolveTrustAppeal`, `getTrustAudit`, `seedTrustDemo`, `getProvenanceLevels`).

#### [NEW] `frontend/src/components/TrustGovernanceWorkbench.tsx`
- Новая вкладка **`Trust & Provenance` (`/trust`)** с 3 логическими секциями:
  1. **Крипто-реестр акторов (`Human` vs `Machine` + Ed25519):**
     - Кнопка **«Заполнить демо-контур Ed25519»** (`analyst_alice`, `ai_extractor`, `guardian_bob` с реальными ключами и подписями).
     - Форма регистрации актора (`Human`/`Machine`, `Author`/`Guardian`/`Steward`), автоматическая индикация запрета `Machine -> Guardian`, отображение отпечатка публичного ключа и кнопка отзыва ключа.
  2. **Шлюз `Draft → Review → Canon → Appeal` + Живой Audit Log:**
     - Подача черновика DDL от имени любого выбранного актора (`Human` или `Machine`) с реальной Ed25519-подписью.
     - Карточки предложений со статусами (`Draft` / `Canon` / `Rejected` / `Appealed`), форма независимого ревью (`Approve → Canon` / `Reject`) с наглядным отображением блокировки при попытке подписать канон от `Machine` или от самого автора!
     - Форма подачи и разрешения апелляций (`Appeal → Upheld / Dismissed`).
     - Фильтруемая таблица **Audit Ledger** (`performed_by`, `actor_kind`, `action`) с зелёным/красным индикатором живой математической верификации `SHA-256 chain + Ed25519 signatures`.
  3. **5-уровневый инспектор Provenance:**
     - Выбор цели: `Fact ID`, `Query (REAL/VIRT)` или `Why-Not (Counterfactual)` + переключатель языка `RU / EN`.
     - 5 вкладок аудитории: **`1. Executive`** · **`2. Manager`** · **`3. Analyst`** · **`4. Evidence`** · **`5. Auditor (Ed25519 + SHA-256)`**.
     - Кнопка скачивания/копирования самодостаточного `Auditor JSON` и `Markdown`-отчёта.

#### [MODIFY] `frontend/src/components/MatrixGraphWorkbench.tsx`, `frontend/src/App.tsx`, `frontend/src/App.css`, `frontend/src/App.test.tsx`
- Добавить вкладку `Trust & Provenance` (`/trust`) в навигацию `App.tsx`.
- В `MatrixGraphWorkbench.tsx` (в карточке инспектора выбранной ячейки/ребра) добавить встроенную кнопку **«5-уровневый Provenance»**, которая мгновенно запрашивает и раскрывает 5-уровневое объяснение для выбранного `fact_id` или производного `VIRT`-запроса прямо рядом с матрицей и графом!
- Добавить Vitest-тесты для `TrustGovernanceWorkbench` и интеграции в `MatrixGraphWorkbench`.

---

## 3. План верификации Этапа 11

1. **Криптографические и юнит-тесты `abrial-core` (`tests/stage11_trust_provenance.rs`):**
   - Официальные векторы **FIPS 180-4 SHA-512** (3 вектора) и **RFC 8032 §7.1 Ed25519** (Test 1, Test 2, Test 3) — бит-в-бит совпадение ключей и 64-байтных подписей.
   - Негативные крипто-тесты: подмена 1 бита сообщения, подмена 1 бита подписи, неканоничный скаляр $S \ge \ell$, чужой публичный ключ.
   - Инварианты `Human vs Machine`:
     - попытка зарегистрировать `Machine` как `Guardian` → отклонено;
     - `Machine` подаёт `Draft` → принято, канон не изменён;
     - `Machine` пытается утвердить `Draft → Canon` → отклонено (`MACHINE_CANNOT_APPROVE_CANON`);
     - `Human`-автор пытается сам утвердить свой `Draft` → отклонено (`SELF_REVIEW_FORBIDDEN`);
     - независимый `Human` `Guardian` подписывает `Approve` → атомарно применяется к `Network`, создаётся `Canon` и проверяется `verify_trust_ledger().valid == true`;
     - нарушение активного `:RULE` при утверждении `Draft → Canon` → полный откат, статус остаётся `Draft`;
     - отозванный ключ (`revoke_actor`) больше не может подписывать новые действия;
     - цикл `Canon → Appeal → Resolve (Upheld / Dismissed)` с независимой подписью.
   - 5-уровневый Provenance для всех 3 режимов (`fact_id`, `VIRT`-запрос `ReachesVia`, контрафактический `Why-Not` `Transfer(Alice, Bob, 500)`) на `ru` и `en`, + проверка подделки `Auditor`-пакета (`verify_auditor_bundle_json` обнаруживает изменение 1 символа!).
2. **Интеграционные тесты сервера (`backend/crates/abrial-server/tests/stage11_server.rs`):**
   - Сквозной HTTP-цикл всех 11 эндпоинтов + RBAC (`Viewer`/`Editor`/`Admin`) + перезапуск `DiskStore` (проверка персистентности `trust.json` и `journal.jsonl`).
3. **CLI и WASM smoke-тесты:**
   - `cargo test --workspace` в Docker с `RUSTFLAGS="-D warnings"` и `cargo fmt --check`.
   - Сборка `abrial_wasm.wasm` (`wasm32-unknown-unknown`) + проверка в Node.js (`WebAssembly.instantiate`): `ed25519_keygen`, `ed25519_sign`, `ed25519_verify` (сверка с RFC 8032 Test 1 прямо внутри WASM!) и `provenance_levels`.
   - CLI-проверка `abrial trust keygen / sign / verify / verify-bundle` и `abrial explain-levels`.
4. **Frontend и живой Docker Compose стенд:**
   - `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run`, `npm run build`.
   - Пересборка и запуск Docker Compose (`http://localhost:8001` + `http://localhost:3000/trust` и `/matrix-graph`), живая проверка через API-запросы на `spec-matrix-pilot` и `doc-cartridge-pilot`.
   - Чистый коммит Этапа 11 в `spectral_dust_launches_22h15`, после чего сразу переходим к плану **Этапа 12 (Вариант B)**.
