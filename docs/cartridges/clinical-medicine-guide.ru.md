# Клиническая медицина в Abrial (`clinical-medicine-audit`): теория формализации, барьер противопоказаний и практикум

> [!CAUTION]
> **Граница клинической и правовой ответственности (*Decision Support Only*):** картридж `clinical-medicine-audit` и конвейер `clinical-medicine-4stage-audit` предназначены исключительно для формального аудита клинических протоколов, проверки противопоказаний на логической модели и поддержки принятия решений. Система **не является медицинским изделием**, не ставит диагнозы, не назначает лечение и **не заменяет лечащего врача**. Все встроенные примеры и сценарии ниже используют строго синтетические профили (например, `Profile_Synthetic_Cardio01`) и содержат **0 реальных персональных или медицинских данных (PII / PHI)**.

Навигация по семейству прикладных картриджей Этапа 19: [Обзор каталога картриджей (README.md)](./README.md).

---

## Содержание

1. [Теория формализации доказательной клинической медицины](#1-теория-формализации-доказательной-клинической-медицины)
   - [1.1. Почему вероятностные LLM недостаточны для клинической безопасности](#11-почему-вероятностные-llm-недостаточны-для-клинической-безопасности)
   - [1.2. Ось 1 (`Kernel Validity`): уровни доказательности и след аксиом в Abrial + Lean 4](#12-ось-1-kernel-validity-уровни-доказательности-и-след-аксиом-в-abrial--lean-4)
   - [1.3. Активный барьер безопасности в транзакционном ядре (`RuleMedNoContraindicatedRx`)](#13-активный-барьер-безопасности-в-транзакционном-ядре-rulemednocontraindicatedrx)
   - [1.4. Ось 2 (`Source Faithfulness`) и независимый лечащий врач (`RuleMedIndepClinician`)](#14-ось-2-source-faithfulness-и-независимый-лечащий-врач-rulemedindepclinician)
   - [1.5. Изоляция медицинских данных (HIPAA / Art. 9 DSGVO) и Google A2UI 1.0](#15-изоляция-медицинских-данных-hipaa--art-9-dsgvo-и-google-a2ui-10)
2. [Архитектура картриджа `clinical-medicine-audit`](#2-архитектура-картриджа-clinical-medicine-audit)
   - [2.1. Паспорт пакета `abrial-cartridge-v1`](#21-паспорт-пакета-abrial-cartridge-v1)
   - [2.2. Классы, связи, `VIRT`-граф и активные правила](#22-классы-связи-virt-граф-и-активные-правила)
   - [2.3. Схема доказательной трассировки, барьера противопоказаний и независимого аудита](#23-схема-доказательной-трассировки-барьера-противопоказаний-и-независимого-аудита)
   - [2.4. Эталонный DDL картриджа и расчёт двухосевого аудита](#24-эталонный-ddl-картриджа-и-расчёт-двухосевого-аудита)
   - [2.5. Встроенные декларативные тесты `:TEST(...)`](#25-встроенные-декларативные-тесты-test)
3. [Пошаговый практикум](#3-пошаговый-практикум)
   - [3.1. Работа в Web UI (`/cartridges`)](#31-работа-в-web-ui-cartridges)
   - [3.2. Работа через CLI (`abrial`)](#32-работа-через-cli-abrial)
   - [3.3. Образцы экспорта Lean 4 (`.lean`) и `formalization.yaml`](#33-образцы-экспорта-lean-4-lean-и-formalizationyaml)
   - [3.4. Вызовы REST API и Google A2UI 1.0 RPC (включая `INVALID_FUNCTION_CALL`)](#34-вызовы-rest-api-и-google-a2ui-10-rpc-включая-invalid_function_call)
4. [Создание собственного клинического картриджа по новому гайдлайну](#4-создание-собственного-клинического-картриджа-по-новому-гайдлайну)
   - [4.1. Инженерные инварианты и соглашения ядра](#41-инженерные-инварианты-и-соглашения-ядра)
   - [4.2. Шаблон DDL для нового клинического протокола (без PII)](#42-шаблон-ddl-для-нового-клинического-протокола-без-pii)
   - [4.3. Контроль версий гайдлайнов (`MedAnchor` / `SourceAnchor`) и дрейф (`stale`)](#43-контроль-версий-гайдлайнов-medanchor--sourceanchor-и-дрейф-stale)
   - [4.4. Тестирование, подпись Ed25519 и верификация пакета](#44-тестирование-подпись-ed25519-и-верификация-пакета)

---

## 1. Теория формализации доказательной клинической медицины

### 1.1. Почему вероятностные LLM недостаточны для клинической безопасности

В клинической практике цена ошибки асимметрична: одно пропущенное противопоказание (например, назначение нефротоксичного НПВП при сниженной скорости клубочковой фильтрации) перевешивает сотни удачных текстовых сводок. Классические языковые модели (LLM) генерируют наиболее правдоподобное продолжение текста — они **не обладают транзакционной памятью**, не различают лабораторно измеренный факт и неподтверждённую заметку из триажа и могут «сгладить» клиническое предупреждение под давлением формулировки промпта.

Abrial решает эту проблему не промпт-инжинирингом, а **архитектурным разделением вероятностного черновика и детерминированного ядра**:

| Критерий безопасности | Обычный LLM-ассистент | Abrial (`clinical-medicine-audit`) + Lean 4 + A2UI 1.0 |
|---|---|---|
| **Проверка противопоказаний** | Вероятностная текстовая подсказка; может пропустить риск в длинном контексте | Детерминированный **транзакционный откат** (`RuleMedNoContraindicatedRx` → `NE(D, D)`) ДО записи в базу |
| **Разделение уровней доказательности** | Смешивает измерения, допущения гайдлайнов и черновые заметки в одном абзаце | Жёсткая классификация каждого листа (`LeafFoundationKind`): `measured_pass` / `human_verified` vs `@[megatheorem]` vs `mentioned` vs `stale` vs `refuted` |
| **Аудит скрытых допущений** | Невозможно механически перечислить все принятые без доказательства посылки | Транзитивный след аксиом (`audit_axiom_footprint`) и экспорт в Lean 4 без `sorry` с явным `#print axioms` |
| **Защита от самопроверки ИИ** | Агент может сам «подтвердить» собственный вывод | Правило `RuleMedIndepClinician` (`NE(Auth, Aud)`) откатывает любую запись, где `author == auditor` |
| **Право утверждать канон** | Агент способен вызывать инструменты записи при слабом ограничении | A2UI 1.0 принудительно помечает критические функции `rendererOnly` + `requiresUserActivation: true` → `HTTP 403` (`INVALID_FUNCTION_CALL`) для LLM |
| **Защита чувствительных данных** | Риск утечки секретов и данных в контекст внешней модели | Синтетические профили + host-side data binding + `redact_data_model_for_agent` → `[REDACTED_HOST_ONLY]` |

---

### 1.2. Ось 1 (`Kernel Validity`): уровни доказательности и след аксиом в Abrial + Lean 4

Реализованный на Этапе 17 модуль `formal_audit.rs` переносит в клинический домен эпистемологическую модель верификации (в духе *Formal Papers / PaperLib* и команды `lake exe axioms` в Lean 4). Любое выводимое клиническое утверждение (например, связь назначения с основанием `MedEvidenceLink(I, F)`) раскладывается на **листовые факты** дерева вывода (`DerivationNode`), и каждый лист классифицируется функцией `classify_fact_foundation` в один из пяти уровней (`LeafFoundationKind`):

| Уровень (`LeafFoundationKind`) | Статусы в Abrial DDL | Клинический смысл | Отображение при экспорте в Lean 4 (`.lean`) |
|---|---|---|---|
| `kernel_proven` | `measured_pass`, `human_verified`, `verified`, `applicable`, `canon`, `aligned_human_verified`, `proven` | Инструментально/лабораторно подтверждённые находки (`Synthetic_ECG`, `Synthetic_eGFR` со статусом `measured_pass`) или верифицированные врачом рекомендации (`ESC_2024_ClassI`, `human_verified`) | `axiom verified_fact_<Rel>_<id> : ...` (подтверждённая база; не попадает в список недоказанных аксиом) |
| `megatheorem_axiom` | `megatheorem`, `axiom`, `assumed`, `assumed_axiom` (или имя связи содержит `megatheorem`/`axiom`/`assumed`) | Клинические допущения, локальные правила пересчёта доз или экспертные пороги (`Renal_Dosing_Axiom`, статус `megatheorem`), принятые **без независимого формального вывода** | `-- @[megatheorem] foundation=megatheorem_axiom ...`<br>`axiom megatheorem_<Rel>_<id> : ...` + явный вывод в `#print axioms` |
| `unverified_leaf` | `mentioned`, `extracted_code`, `declared`, `described`, `unmeasured`, `planned`, `draft`, `pending`, `cited` | Неподтверждённые заметки триажа или сырое извлечение из текста (`Unscored_ChartNote`, `Draft_Triage`, статус `mentioned`) | Экспортируется как недоказанный `axiom megatheorem_<Rel>_<id>` и увеличивает счётчик `unverified_leaves` |
| `stale_leaf` | `stale`, `needs_reverification`, `outdated` | Факт опирался на раздел клинического руководства, текст которого изменился (зафиксирован дрейф `SourceAnchor` / `MedAnchor`) | Экспортируется как `megatheorem_<Rel>_<id>` с пометкой `foundation=stale_leaf`, требует перепроверки |
| `refuted_leaf` | `refuted`, `measured_fail`, `failed`, `rejected`, `invalid` | Опровергнутая гипотеза или проваленная лабораторная/клиническая проверка | Немедленно переводит Ось 1 в статус **`KERNEL_FAILED`** |

По итогам прогона стратификации правил (`analyze_rules`), всех встроенных тестов (`run_tests`) и обхода листьев ядро присваивает Оси 1 один из трёх статусов (`kernel_status`):

1. **`KERNEL_PROVEN_INDEPENDENT`** — правила стратифицированы, все `:TEST(...)` пройдены, 0 `refuted`, 0 `megatheorem`, 0 `unverified`, 0 `stale`.
2. **`KERNEL_VALID_WITH_AXIOMS`** — логическое ядро и тесты валидны, но дерево вывода опирается на `@[megatheorem]`-допущения, `mentioned`-заметки триажа или `stale`-якоря. Ядро явно предупреждает: *успешная проверка ядра не означает независимого доказательства, пока не закрыты перечисленные аксиомы*.
3. **`KERNEL_FAILED`** — нарушена стратификация, провален хотя бы один `:TEST(...)`, обнаружен `refuted`/`measured_fail`-лист либо целевой запрос вернул 0 выводов.

> [!IMPORTANT]
> При экспорте в Lean 4 (`export_lean4_bundle`) модуль генерируется **без единого `sorry`** (`no_sorry: true`), но **не маскирует** недоказанные клинические допущения под доказанные теоремы: каждый `megatheorem`, `mentioned` и `stale` лист становится явной аксиомой `megatheorem_<Rel>_<id>` и выводится через `#print axioms`, поэтому любой внешний аудитор немедленно видит полную границу допущений.

---

### 1.3. Активный барьер безопасности в транзакционном ядре (`RuleMedNoContraindicatedRx`)

В Abrial продукционные правила `RULE` выполняются не как постфактум-логгер и не как «мягкое предупреждение в интерфейсе», а внутри **транзакционного движка с точками сохранения (`savepoint`) и откатом (`rollback_to`)**.

В картридже `clinical-medicine-audit` барьер противопоказаний объявлен строкой:

```abrial
RuleMedNoContraindicatedRx:RULE(
  MedPrescribed(P, D, Cl, St),
  MedObserved(P, F, Src, S2),
  MedContraindicated(F, D, Sev, S3)
  => NE(D, D)
)
```

Как работает этот механизм на уровне ядра (`abrial-core/src/rules.rs`):

1. При попытке добавить факт `MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, "auto_bot", "draft")` ядро открывает транзакцию (`assert_fact_tx`) и фиксирует `savepoint`.
2. По предикатному индексу `rules_by_predicate` мгновенно извлекаются активные правила, содержащие `MedPrescribed` в левой части (`LHS`) — без полного сканирования базы.
3. Движок унифицирует переменные:
   - `P = Profile_Synthetic_Cardio01`, `D = Rx_NSAID_Unsafe`;
   - находит подтверждённую находку `MedObserved(Profile_Synthetic_Cardio01, Find_RenalImpairment, "Synthetic_eGFR", "measured_pass")` → `F = Find_RenalImpairment`;
   - находит верифицированное противопоказание `MedContraindicated(Find_RenalImpairment, Rx_NSAID_Unsafe, "contraindicated_high", "human_verified")`.
4. Поскольку вся конъюнкция `LHS` истинна, ядро обязано удовлетворить правую часть (`RHS`): встроенный предикат **`NE(D, D)`** («объект `D` не равен самому себе»).
5. Предикат `NE(Rx_NSAID_Unsafe, Rx_NSAID_Unsafe)` **логически невыполним (всегда ложен)**. У правила нет альтернативных ветвей (`|`), поэтому транзакция гарантированно откатывается к `savepoint`.

Результат: опасное назначение **`Rx_NSAID_Unsafe` физически не попадает в базу знаний** — независимо от того, кто его отправил (LLM-агент, внешний скрипт, оператор или пакетный импорт).

---

### 1.4. Ось 2 (`Source Faithfulness`) и независимый лечащий врач (`RuleMedIndepClinician`)

Математическая непротиворечивость формальной модели (**Ось 1**) сама по себе не доказывает, что формализованное правило точно соответствует тексту клинического руководства (например, ESC 2024). ИИ-ассистент может построить идеально компилирующуюся модель, которая опустила важное клиническое условие или упростила шкалу оценки риска.

Поэтому Этап 17 вводит **ортогональную Ось 2 — `Source Faithfulness`** (верность первоисточнику), закреплённую в клиническом картридже через связь `MedFaithfulness` и активное правило `RuleMedIndepClinician`:

```abrial
MedFaithfulness:LINK(
  Claim:{&MedClaim},
  File:[STR],
  Anchor:[STR],
  Author:[STR],
  Auditor:[STR],
  Verdict:[STR],
  Note:[STR]
)
RuleMedIndepClinician:RULE(
  MedFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud)
)
```

Ключевые принципы Оси 2 в клинической медицине:

1. **Запрет самоподписания (`author != auditor`).** Если `clinical_ai_helper` создал формализацию правила дозирования, он не имеет права сам же записать `MedFaithfulness(..., "clinical_ai_helper", "clinical_ai_helper", ...)`. Правило `RuleMedIndepClinician` (и аналогичное глобальное правило `RuleFormalIndepAuditor` для `FormalFaithfulness`) выполняет `NE(Auth, Aud)` и немедленно откатывает транзакцию. Оценку обязан вносить независимый лечащий врач (в демо-картридже — синтетический идентификатор `dr_attending_petrov`).
2. **Структурированный журнал расхождений (`Discrepancy Notes`).** Поддерживаются шесть вердиктов (`FaithfulnessVerdict` в `formal_audit.rs`):
   - `aligned_human_verified` — формализация проверена независимым врачом и соответствует тексту руководства;
   - `oversimplified` — формальная модель упростила исходный критерий (например, в `MedClaim_GuidelineScope`: *«Formalization omits dynamic HAS-BLED score weighting; attending physician review mandatory.»*);
   - `dropped_condition` — при переводе из прозы/PDF в DDL пропущено клиническое условие;
   - `specialized_case` — правило отражает лишь частную подгруппу пациентов или локальный регламент;
   - `diverged_from_source` — прямое смысловое расхождение между DDL и первоисточником;
   - `unaligned` — проверка соответствия ещё не завершена.
3. **Разделение расхождения перевода и ошибки гайдлайна.** Для каждого `DiscrepancyEntry` ядро прикладывает явное предупреждение: расхождение относится к **переводу текста в формальную модель** (*translation discrepancy*) и не означает автоматически ошибку в оригинальном клиническом руководстве.
4. **Статусы Оси 2 (`source_faithfulness_status`):**
   - `ALIGNED_HUMAN_VERIFIED` — есть хотя бы одна независимая подтверждённая запись и 0 открытых расхождений;
   - `PARTIAL_OR_DISCREPANCY` — присутствуют открытые `Discrepancy Notes` (как в базовом `clinical-medicine-audit` из-за упрощения шкалы HAS-BLED);
   - `UNALIGNED_NEEDS_HUMAN_REVIEW` — ни одной независимой человеческой проверки не зафиксировано.

---

### 1.5. Изоляция медицинских данных (HIPAA / Art. 9 DSGVO) и Google A2UI 1.0

В клинической информатике данные о здоровье относятся к особой категории персональных данных (**Art. 9 DSGVO / GDPR**, **HIPAA Protected Health Information — PHI**). В архитектуре Abrial защита от утечки чувствительных сведений и несанкционированных действий ИИ опирается на три эшелона:

1. **Синтетическая изоляция и псевдонимизация на уровне БЗ.** В картридже и во всех экспортах (`.ab`, `.lean`, `formalization.yaml`, `.cartridge.json`) используются исключительно безличные синтетические идентификаторы профиля (`Profile_Synthetic_Cardio01`) и коды клинических состояний (`Find_AtrialFib`, `Find_RenalImpairment`) — без ФИО, дат рождения, номеров полисов, адресов и сырых выписок.
2. **Host-Side Data Binding & Secret Redaction в Google A2UI 1.0 (`a2ui.rs`).** Поверхности A2UI 1.0 (`application/a2ui+json`) передают агенту только декларативный JSON без исполняемого кода (любые `<script`, `javascript:`, `onerror=`, `dangerouslySetInnerHTML` блокируются кодом `UNSAFE_CODE_IN_UI`, а незарегистрированные виджеты — `UNREGISTERED_COMPONENT`). Перед передачей `dataModel` агенту функция `redact_data_model_for_agent` рекурсивно заменяет любые поля с ключами `secrets`, `*passphrase*`, `*seed_hex*`, `*private_key*`, `*api_key*`, `*secret*` на маркер **`"[REDACTED_HOST_ONLY]"`**. В результате ключи подписи врача (`localSignerPassphrase`, `guardianPassphrase`, `leanSigningPassphrase`) и локальные хост-привязки остаются строго на стороне клиента/хоста и никогда не попадают в контекст LLM.
3. **`HumanSignatureGate` и политика `allowedCallers` / `requiresUserActivation`.** Каждая функция каталогов A2UI 1.0 (`a2ui.basic` и `abrial.semantic`) имеет жёсткий профиль доступа. Компонент `HumanSignatureGate` связывает форму подписи с host-only путём `/secrets/*` и вызывает функции, для которых одновременно требуются `allowedCallers: "rendererOnly"` и `requiresUserActivation: true` (реальный пользовательский жест в браузере).

#### Матрица безопасности функций Google A2UI 1.0 (из `a2ui.rs`)

| Каталог | Функция | `allowedCallers` | `requiresUserActivation` | `mutatesKb` | `hostOnlySecrets` | Попытка вызова LLM-агентом (`caller="agent"`) |
|---|---|---|---|---|---|---|
| `abrial.semantic` | `abrial.queryKb` | `rendererOrAgent` | `false` | `false` | `false` | Разрешено (только чтение `REAL`/`VIRT`) |
| `abrial.semantic` | `abrial.dryRunFact` | `rendererOrAgent` | `false` | `false` | `false` | Разрешено (проверка правил на изолированном клоне) |
| `abrial.semantic` | `abrial.auditAxioms` | `rendererOrAgent` | `false` | `false` | `false` | Разрешено (только чтение отчёта Оси 1 × Оси 2) |
| `abrial.semantic` | `abrial.validateFaithfulness` | `rendererOrAgent` | `false` | `false` | `false` | Разрешено (сухая проверка `author != auditor`) |
| `abrial.semantic` | `abrial.plantL2Draft` | `rendererOrAgent` | `false` | `true` | `false` | Разрешено строго в **L2 Machine Draft** (никогда не меняет L3 Canon) |
| `abrial.semantic` | `abrial.acceptL3Canon` | **`rendererOnly`** | **`true`** | `true` | **`true`** | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |
| `abrial.semantic` | `abrial.recordHumanFaithfulness` | **`rendererOnly`** | **`true`** | `true` | `false` | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |
| `abrial.semantic` | `abrial.exportSignedLean4` | **`rendererOnly`** | **`true`** | `false` | **`true`** | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |
| `a2ui.basic` | `openUrl` | **`rendererOnly`** | **`true`** | `false` | `false` | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |
| `a2ui.basic` | `copyToClipboard` | **`rendererOnly`** | **`true`** | `false` | `false` | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |
| `a2ui.basic` | `formatDate` | **`rendererOnly`** | `false` | `false` | `false` | **Блокировка: HTTP 403 `INVALID_FUNCTION_CALL`** |

---

## 2. Архитектура картриджа `clinical-medicine-audit`

### 2.1. Паспорт пакета `abrial-cartridge-v1`

Источник в кодовой базе: `backend/crates/abrial-core/src/cartridge.rs` (встроенная функция `builtin_cartridge_catalog`).

| Поле пакета | Значение |
|---|---|
| `format` | `abrial-cartridge-v1` |
| `cartridge_id` | `clinical-medicine-audit` |
| `name` | `Clinical Medicine: Evidence-Based Protocols & Contraindication Guard` |
| `version` | `1.0.0` |
| `domain` | `clinical_medicine` |
| `author` / `signer_id` | `Abrial Core Team` / `abrial_official` (подпись RFC 8032 Ed25519 + SHA-256) |
| `tags` | `clinical-medicine`, `contraindications`, `evidence-based`, `lean4` |
| `default_matrix_row_class` | `MedIntervention` |
| `default_matrix_col_class` | `MedFinding` |
| `sample_queries` | `MedEvidenceLink(I, F)`, `MedContraindicated(F, D, Sev, St)`, `MedFaithfulness(C, F, A, Auth, Aud, V, N)` |
| `sample_dialog4_prompts` | `SAY Test contraindication guard on Rx_NSAID_Unsafe and audit @[megatheorem] renal dosing axiom for Rx_ReducedDoseProtocol.` |

Префикс `Med*` полностью изолирован от остальных встроенных картриджей (`Law*`, `Soc*`, `Paper*`, `Spec*`, `Code*`), поэтому `clinical-medicine-audit` можно устанавливать в одно рабочее пространство рядом с другими модулями без коллизий имён.

---

### 2.2. Классы, связи, `VIRT`-граф и активные правила

#### Классы (`CLASS`)

| Класс | Назначение | Встроенные синтетические объекты |
|---|---|---|
| `MedProfile` | Обезличенный клинический профиль случая (0 PII/PHI) | `Profile_Synthetic_Cardio01` |
| `MedFinding` | Клиническая/лабораторная находка, синдром или фактор риска | `Find_AtrialFib`, `Find_RenalImpairment`, `Find_BleedingRisk` |
| `MedIntervention` | Назначение, схема дозирования или фармакологическое вмешательство | `Rx_StandardAnticoag`, `Rx_ReducedDoseProtocol`, `Rx_NSAID_Unsafe` |
| `MedClaim` | Формализованное клиническое утверждение, подлежащее проверке по Оси 2 | `MedClaim_DoseAdjust`, `MedClaim_GuidelineScope` |

#### Связи (`REAL` и `VIRT`)

| Связь | Тип | Арность | Сигнатура аспектов | Назначение |
|---|---|---|---|---|
| `MedObserved` | `REAL` | 4 | `(Profile:{&MedProfile}, Finding:{&MedFinding}, Source:[STR], Status:[STR])` | Фиксирует наблюдаемую находку, источник (`Synthetic_ECG`, `Synthetic_eGFR`, `Unscored_ChartNote`) и статус (`measured_pass` / `mentioned`) |
| `MedContraindicated` | `REAL` | 4 | `(Finding:{&MedFinding}, Drug:{&MedIntervention}, Severity:[STR], Status:[STR])` | Хранит верифицированные противопоказания (`contraindicated_high`, `human_verified`) |
| `MedPrescribed` | `REAL` | 4 | `(Profile:{&MedProfile}, Drug:{&MedIntervention}, Clinician:[STR], Status:[STR])` | Регистрирует назначение протокола/препарата профилю; защищена правилом `RuleMedNoContraindicatedRx` |
| `MedProtocolStep` | `REAL` | 4 | `(Intervention:{&MedIntervention}, BasedOn:{&MedFinding}, Guideline:[STR], Status:[STR])` | Связывает вмешательство с клиническим основанием, ссылкой на гайдлайн/аксиому и уровнем доказательности |
| `MedAnchor` | `REAL` | 6 | `(Profile:{&MedProfile}, Drug:{&MedIntervention}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])` | Криптографический якорь первоисточника (файл, секция, версия, короткий хеш) для контроля дрейфа и трассировки аксиом |
| `MedFaithfulness` | `REAL` | 7 | `(Claim:{&MedClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])` | Запись Оси 2: сопоставление формализации с разделом PDF независимым врачом (`Author != Auditor`) и `Discrepancy Notes` |
| `MedEvidenceLink` | **`VIRT`** | 2 | `(Intervention(I):{&MedIntervention}, Finding(F):{&MedFinding})` | Виртуальный доказательный граф: `MedEvidenceLink(I, F) :- MedProtocolStep(I, F, G, S).` — проецируется в Матрицу `MedIntervention × MedFinding` и аудируется по листьям |

#### Активные правила (`RULE`)

| Правило | Формула | Триггер и эффект |
|---|---|---|
| `RuleMedNoContraindicatedRx` | `MedPrescribed(P, D, Cl, St), MedObserved(P, F, Src, S2), MedContraindicated(F, D, Sev, S3) => NE(D, D)` | Срабатывает при попытке записать `MedPrescribed` для профиля `P` с активной находкой `F`, противопоказанной для `D`. `NE(D, D)` невыполним → **немедленный транзакционный откат** до коммита |
| `RuleMedIndepClinician` | `MedFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud)` | Срабатывает при записи `MedFaithfulness`. Если `Auth == Aud` (самоподписание агентом или автором формализации), транзакция откатывается |

---

### 2.3. Схема доказательной трассировки, барьера противопоказаний и независимого аудита

```mermaid
flowchart LR
  subgraph S1["Синтетический профиль и находки (0 PII)"]
    P["Profile_Synthetic_Cardio01\n(MedProfile)"]
    F1["Find_AtrialFib\nSynthetic_ECG · measured_pass"]
    F2["Find_RenalImpairment\nSynthetic_eGFR · measured_pass"]
    F3["Find_BleedingRisk\nUnscored_ChartNote · mentioned"]
    P -->|"MedObserved"| F1
    P -->|"MedObserved"| F2
    P -->|"MedObserved"| F3
  end

  subgraph S2["Доказательные шаги и VIRT-граф (Ось 1)"]
    RX1["Rx_ReducedDoseProtocol\n(MedIntervention)"]
    RX2["Rx_StandardAnticoag\n(MedIntervention)"]
    VIRT["MedEvidenceLink(I, F)\nVIRT · Аудит аксиом"]
    RX1 -->|"ESC_2024_ClassI\nhuman_verified"| F1
    RX1 -->|"Renal_Dosing_Axiom\n@[megatheorem]"| F2
    RX2 -->|"Draft_Triage\nmentioned"| F3
    RX1 -.->|"MedProtocolStep"| VIRT
    RX2 -.->|"MedProtocolStep"| VIRT
  end

  subgraph S3["Активный барьер безопасности (RULE)"]
    RX3["Rx_NSAID_Unsafe\n(кандидат от auto_bot)"]
    CONTRA["MedContraindicated\nFind_RenalImpairment + Rx_NSAID_Unsafe\ncontraindicated_high"]
    GUARD{"RuleMedNoContraindicatedRx\nRHS: NE(D, D)"}
    RB["TRANSACTIONAL ROLLBACK\nЗапись отклонена до коммита"]
    RX3 -->|"ASSERT MedPrescribed"| GUARD
    F2 --> CONTRA
    CONTRA --> GUARD
    GUARD -->|"Противоречие"| RB
  end

  subgraph S4["Ось 2: Независимый врач и A2UI 1.0"]
    CL1["MedClaim_DoseAdjust\naligned_human_verified"]
    CL2["MedClaim_GuidelineScope\noversimplified (HAS-BLED)"]
    INDEP{"RuleMedIndepClinician\nNE(Auth, Aud)\n+ A2UI rendererOnly"}
    DOC["dr_attending_petrov\n!= clinical_ai_helper\nHumanSignatureGate"]
    LEAN["Zero-Sorry Lean 4 (.lean)\n+ formalization.yaml\n+ Ed25519"]
    CL1 --> INDEP
    CL2 --> INDEP
    INDEP -->|"Подпись врача"| DOC
    VIRT --> LEAN
    DOC --> LEAN
  end
```

---

### 2.4. Эталонный DDL картриджа и расчёт двухосевого аудита

Ниже приведён точный DDL картриджа `clinical-medicine-audit` из `backend/crates/abrial-core/src/cartridge.rs`:

```abrial
MedProfile:CLASS()
MedFinding:CLASS()
MedIntervention:CLASS()
MedClaim:CLASS()

Profile_Synthetic_Cardio01:MedProfile
Find_AtrialFib:MedFinding
Find_RenalImpairment:MedFinding
Find_BleedingRisk:MedFinding
Rx_StandardAnticoag:MedIntervention
Rx_ReducedDoseProtocol:MedIntervention
Rx_NSAID_Unsafe:MedIntervention
MedClaim_DoseAdjust:MedClaim
MedClaim_GuidelineScope:MedClaim

MedObserved:LINK(Profile:{&MedProfile}, Finding:{&MedFinding}, Source:[STR], Status:[STR])
MedContraindicated:LINK(Finding:{&MedFinding}, Drug:{&MedIntervention}, Severity:[STR], Status:[STR])
MedPrescribed:LINK(Profile:{&MedProfile}, Drug:{&MedIntervention}, Clinician:[STR], Status:[STR])
MedProtocolStep:LINK(Intervention:{&MedIntervention}, BasedOn:{&MedFinding}, Guideline:[STR], Status:[STR])
MedAnchor:LINK(Profile:{&MedProfile}, Drug:{&MedIntervention}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
MedEvidenceLink:LINK(Intervention(I):{&MedIntervention}, Finding(F):{&MedFinding})
MedEvidenceLink(I, F) :- MedProtocolStep(I, F, G, S).
MedFaithfulness:LINK(Claim:{&MedClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])

RuleMedNoContraindicatedRx:RULE(MedPrescribed(P, D, Cl, St), MedObserved(P, F, Src, S2), MedContraindicated(F, D, Sev, S3) => NE(D, D))
RuleMedIndepClinician:RULE(MedFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))

MedObserved(Profile_Synthetic_Cardio01, Find_AtrialFib, "Synthetic_ECG", "measured_pass")
MedObserved(Profile_Synthetic_Cardio01, Find_RenalImpairment, "Synthetic_eGFR", "measured_pass")
MedObserved(Profile_Synthetic_Cardio01, Find_BleedingRisk, "Unscored_ChartNote", "mentioned")
MedContraindicated(Find_RenalImpairment, Rx_NSAID_Unsafe, "contraindicated_high", "human_verified")
MedPrescribed(Profile_Synthetic_Cardio01, Rx_ReducedDoseProtocol, "dr_attending_petrov", "human_verified")
MedProtocolStep(Rx_ReducedDoseProtocol, Find_AtrialFib, "ESC_2024_ClassI", "human_verified")
MedProtocolStep(Rx_ReducedDoseProtocol, Find_RenalImpairment, "Renal_Dosing_Axiom", "megatheorem")
MedProtocolStep(Rx_StandardAnticoag, Find_BleedingRisk, "Draft_Triage", "mentioned")
MedAnchor(Profile_Synthetic_Cardio01, Rx_ReducedDoseProtocol, "cardio_guideline_2024.pdf", "sec-6.3-renal-dose", "v1", "e5a8c345")
MedFaithfulness(MedClaim_DoseAdjust, "cardio_guideline_2024.pdf", "sec-6.3-renal-dose", "clinical_ai_helper", "dr_attending_petrov", "aligned_human_verified", "Reduced-dose anticoagulation threshold matches ESC 2024 guideline section 6.3.")
MedFaithfulness(MedClaim_GuidelineScope, "cardio_guideline_2024.pdf", "sec-6.4-bleeding", "clinical_ai_helper", "dr_attending_petrov", "oversimplified", "Formalization omits dynamic HAS-BLED score weighting; attending physician review mandatory.")
```

#### Как ядро оценивает этот граф при запуске `audit_axiom_footprint`

- **При прицельном аудите `MedEvidenceLink(I, F)` (используется на Стадии 2 конвейера):**
  - Проверяются 3 выводимых строки (3 листовых факта `MedProtocolStep`):
    - `Rx_ReducedDoseProtocol → Find_AtrialFib` (`ESC_2024_ClassI`, `human_verified`) → **`proven_leaves = 1`**, `independent_of_axioms = true`;
    - `Rx_ReducedDoseProtocol → Find_RenalImpairment` (`Renal_Dosing_Axiom`, `megatheorem`) → **`axiom_leaves = 1`**, `independent_of_axioms = false`, с автоматической привязкой якоря `cardio_guideline_2024.pdf#sec-6.3-renal-dose` из `MedAnchor`;
    - `Rx_StandardAnticoag → Find_BleedingRisk` (`Draft_Triage`, `mentioned`) → **`unverified_leaves = 1`**, `independent_of_axioms = false`.
  - **Ось 1:** `KERNEL_VALID_WITH_AXIOMS` (`tests = 3/3`, `stratified = true`, `proven = 1`, `megatheorem = 1`, `unverified = 1`, `stale = 0`, `refuted = 0`).
  - **Ось 2:** `PARTIAL_OR_DISCREPANCY` (`aligned_claims_count = 1`, `discrepancy_count = 1` — заметка `oversimplified` по шкале HAS-BLED).
  - **Сводный вердикт:** `KERNEL_VALID_WITH_AXIOMS | PARTIAL_OR_DISCREPANCY`.
- **При полном аудите всей БЗ (без `--expr`):**
  - Аудируются 8 базовых фактов (`*Faithfulness` и `*Anchor` обрабатываются отдельно как метаданные Оси 2 и якоря): `proven = 5` (`2 measured_pass` + `3 human_verified`), `megatheorem = 1`, `unverified = 2` (`Unscored_ChartNote` и `Draft_Triage`).

---

### 2.5. Встроенные декларативные тесты `:TEST(...)`

Картридж поставляется с тремя самопроверяющимися тестами (`Name:TEST(...)`), каждый из которых исполняется на **изолированном клоне** сети (`Network::run_tests()`), не загрязняя рабочую БЗ:

```abrial
TestMedContraindicationRollback:TEST(
  ASSERT(MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, "auto_bot", "draft")),
  EXPECT_ROLLBACK
)

TestMedEvidenceTrace:TEST(
  EXPECT(MedEvidenceLink(Rx_ReducedDoseProtocol, Find_RenalImpairment)),
  EXPECT(MedEvidenceLink(Rx_ReducedDoseProtocol, Find_AtrialFib))
)

TestMedIndepClinicianRollback:TEST(
  ASSERT(MedFaithfulness(MedClaim_DoseAdjust, "cardio_guideline_2024.pdf", "sec-6.3", "clinical_ai_helper", "clinical_ai_helper", "aligned_human_verified", "Self-sign forbidden")),
  EXPECT_ROLLBACK
)
```

| Тест | Что проверяет | Ожидаемый исход |
|---|---|---|
| `TestMedContraindicationRollback` | Попытка бота `auto_bot` назначить `Rx_NSAID_Unsafe` профилю с подтверждённой почечной дисфункцией `Find_RenalImpairment` | `EXPECT_ROLLBACK` — срабатывает `RuleMedNoContraindicatedRx`, запись отклонена |
| `TestMedEvidenceTrace` | Корректность дедуктивного вывода `VIRT`-связи `MedEvidenceLink(I, F)` для сниженной дозы антикоагулянта по обоим основаниям | `EXPECT(...)` истинен для `Find_RenalImpairment` и `Find_AtrialFib` |
| `TestMedIndepClinicianRollback` | Попытка `clinical_ai_helper` подписать собственный перевод клинического утверждения `MedClaim_DoseAdjust` в роли `Auditor` | `EXPECT_ROLLBACK` — срабатывает `RuleMedIndepClinician`, самоподписание запрещено |

---

## 3. Пошаговый практикум

### 3.1. Работа в Web UI (`/cartridges`)

Предполагается, что `abrial-server` и фронтенд запущены локально (по умолчанию `http://localhost:3000/cartridges`, API-прокси `/api/v1`).

#### Шаг 1. Установка картриджа и проверка Ed25519
1. Создайте пустое рабочее пространство в шапке (например, `Clinical Cardio Demo`, пресет `empty`).
2. Откройте раздел `/cartridges` (**Docs & Domain Cartridges (Stage 14C)**) и перейдите на вкладку **«Предметные картриджи (8)»**.
3. Найдите карточку **`clinical-medicine-audit`** (`Clinical Medicine: Evidence-Based Protocols & Contraindication Guard`, v`1.0.0`, подпись `abrial_official`).
4. Нажмите **«Dry-Run»**, чтобы прогнать установку и все 3 теста `:TEST(...)` на изолированном клоне, затем нажмите **«Установить»**. Убедитесь в отчёте: `ed25519_verified: true`, `tests: 3/3 PASS`.

#### Шаг 2. Запуск 4-стадийного макро-конвейера `clinical-medicine-4stage-audit`
1. Перейдите на вкладку **«Pipeline Macro (4 Stages)»** и выберите пресет **`clinical-medicine-4stage-audit`**.
2. Нажмите **«Запустить конвейер»** (в режиме `Dry-Run` или `Apply`). Конвейер выполнит 5 декларативных шагов (`backend/crates/abrial-macro/src/pipeline.rs`):
   - **Стадия 1 · Картридж (`install_cartridge`):** устанавливает подписанный `clinical-medicine-audit` и проверяет `3/3 :TEST`.
   - **Стадия 2 · Axiom Audit (`formal_axiom_audit`):** запускает двухосевой аудит по `MedEvidenceLink(I, F)` (`open_scan: true`, `include_lean4: true`) — выявляет 1 `human_verified`, 1 `@[megatheorem]` (`Renal_Dosing_Axiom`), 1 `mentioned` (`Draft_Triage`), 1 расхождение `oversimplified` (HAS-BLED) и собирает Lean 4 бандл без `sorry`.
   - **Стадия 3 · Матрица (`matrix_project_verify`):** строит обратимую Матрицу `MedIntervention × MedFinding` (`include_derived: true`) и проверяет 5 инвариантов (`reversible_ok`, `unique_anchors_ok`, `paths_compatible_ok`, `independent_review_ok`, честный знаменатель).
   - **Стадия 4 · Граф протокола (`graph_query_trace`):** выводит все сквозные доказательные пары `MedEvidenceLink(I, F)`.
   - **Стадия 5 · Abris Macro (`eval_abris_macro`):** сохраняет в БД и исполняет макрос `ClinicalProtocolPassport`, формируя итоговый Markdown- и автономный HTML5-отчёт (zero-CDN) с контрольной суммой `report_sha256`.

#### Шаг 3. Двухосевой аудит и экспорт Lean 4
1. Откройте вкладку **«Formal Audit & Lean 4»**.
2. Укажите область `MedEvidenceLink(I, F)` (или оставьте пустой для аудита всей БЗ) и нажмите **«Запустить Formal Audit»**.
3. Оцените индикатор двух осей:
   - Ось 1: `KERNEL_VALID_WITH_AXIOMS` — таблица аксиом чётко выделяет `Renal_Dosing_Axiom` (`megatheorem`) и `Draft_Triage` (`mentioned`).
   - Ось 2: `PARTIAL_OR_DISCREPANCY` — в блоке `Discrepancy Notes` зафиксировано предупреждение об упрощении шкалы HAS-BLED от `dr_attending_petrov`.
4. Нажмите **«Экспорт Lean 4 (.lean + formalization.yaml)»** (при необходимости указав локального подписанта `dr_attending_petrov` и passphrase для подписи Ed25519).

#### Шаг 4. Живая проверка отказа опасного назначения в A2UI 1.0
1. Перейдите на вкладку **«A2UI 1.0 (Agent UI)»** и выберите пресет поверхности **`overview`** (*Live Rule Dry-Run & Query Surface*).
2. В карточке **«Instant Rule Dry-Run (Bidirectional callAgentFunction)»** введите в поле `Candidate Fact / DDL`:
   ```abrial
   MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, "auto_bot", "draft")
   ```
3. Нажмите кнопку **«Dry-Run Against Active RULEs»** (вызывает `abrial.dryRunFact` по `callAgentFunction`).
4. Виджет **`RuleDryRunIndicator`** мгновенно перейдёт в состояние `rollback` со сводкой:
   ```text
   DRY-RUN ROLLED BACK: ...
   ```
   При этом рабочая БЗ не изменится ни на один байт (`mutated: false`), так как проверка шла на изолированном клоне `self.clone()`.
5. Переключите поверхность на **`formal_audit`**:
   - В инспекторе вкладки **Redaction** убедитесь, что поле `secrets.leanSigningPassphrase` в объекте `redactedAgentDataModel` заменено на **`"[REDACTED_HOST_ONLY]"`**.
   - Попробуйте в карточке **Source Faithfulness Check** ввести одинаковые `authorId = clinical_ai_helper` и `auditorId = clinical_ai_helper` и нажать **«Live Dry-Run Rule Check»** (`abrial.validateFaithfulness`) — индикатор немедленно выдаст `rollback` с сообщением `RuleFormalIndepAuditor VIOLATION`.
   - Для фиксации легитимной оценки через `abrial.recordHumanFaithfulness` или подписанного экспорта через `HumanSignatureGate` (`abrial.exportSignedLean4`) требуется реальный жест пользователя в рендерере (`rendererOnly` + `requiresUserActivation: true`).

---

### 3.2. Работа через CLI (`abrial`)

Все команды ниже соответствуют точным флагам и подкомандам `backend/crates/abrial-cli/src/main.rs`:

```bash
# 1. Список встроенных 4-стадийных конвейеров (включая clinical-medicine-4stage-audit)
abrial pipeline list

# 2. Запуск конвейера clinical-medicine-4stage-audit с выгрузкой Markdown, HTML5 и .AB файла
abrial pipeline run clinical-medicine-4stage-audit \
  --out-md=clinical_report.md \
  --out-html=clinical_report.html \
  --out-ab=clinical_kb.ab

# 3. Прогон встроенных :TEST(...) и проверка обратимой Матрицы MedIntervention x MedFinding
abrial test clinical_kb.ab
abrial query clinical_kb.ab "MedEvidenceLink(I, F)" --open-scan --trace
abrial matrix check clinical_kb.ab --row-class=MedIntervention --col-class=MedFinding

# 4. Двухосевой формальный аудит (Ось 1: Axiom Footprint x Ось 2: Source Faithfulness)
abrial formal audit clinical_kb.ab --expr="MedEvidenceLink(I, F)"
abrial formal audit clinical_kb.ab --expr="MedEvidenceLink(I, F)" --json

# 5. Экспорт в Lean 4 (no_sorry=true) + formalization.yaml с подписью RFC 8032 Ed25519
abrial formal export-lean4 clinical_kb.ab \
  --out-lean=ClinicalCardio.lean \
  --out-yaml=formalization.yaml \
  --signer=dr_attending_petrov \
  --passphrase=local-demo-clinical-key

# 6. Инспекция каталогов Google A2UI 1.0, компиляция поверхности и валидация потока
abrial a2ui catalogs
abrial a2ui render clinical_kb.ab \
  --surface=formal_audit \
  --signer=abrial_kernel \
  --passphrase=local-a2ui-seal \
  --out=clinical_formal.a2ui.json
abrial a2ui validate clinical_formal.a2ui.json --caller=renderer --json

# 7. Экспорт собственного/обновлённого клинического картриджа с Ed25519 и его верификация
abrial cartridge export clinical_kb.ab \
  --id=clinical-medicine-local \
  --name="Clinical Cardiology Protocol v1.1" \
  --domain=clinical_medicine \
  --signer=dr_attending_petrov \
  --passphrase=local-demo-clinical-key \
  --out=clinical-medicine-local.cartridge.json

abrial cartridge verify clinical-medicine-local.cartridge.json --json
```

---

### 3.3. Образцы экспорта Lean 4 (`.lean`) и `formalization.yaml`

Ниже показана точная структура артефактов, которые генерирует функция `Network::export_lean4_bundle` (`backend/crates/abrial-core/src/formal_audit.rs`) для базы с установленным `clinical-medicine-audit`.

#### Фрагмент `ClinicalCardio.lean` (zero-`sorry` + явные `@[megatheorem]` аксиомы)

```lean
/-
  Auto-formalized from Abrial Semantic Active Database workspace `clinical_kb` (rev #0)
  Axis 1 (Kernel):       KERNEL_VALID_WITH_AXIOMS
  Axis 2 (Faithfulness): PARTIAL_OR_DISCREPANCY
  Guarantee boundary:    Proof-complete module (no unfinished proof holes). Any unverified/
                         megatheorem leaf is explicitly declared as a Lean `axiom` so `#print axioms`
                         and `lake exe axioms` expose every unproved dependency.
-/

namespace Abrial_clinical_kb

inductive MedClaim : Type where
  | MedClaim_DoseAdjust : MedClaim
  | MedClaim_GuidelineScope : MedClaim
  deriving DecidableEq, Repr

inductive MedFinding : Type where
  | Find_AtrialFib : MedFinding
  | Find_BleedingRisk : MedFinding
  | Find_RenalImpairment : MedFinding
  deriving DecidableEq, Repr

inductive MedIntervention : Type where
  | Rx_NSAID_Unsafe : MedIntervention
  | Rx_ReducedDoseProtocol : MedIntervention
  | Rx_StandardAnticoag : MedIntervention
  deriving DecidableEq, Repr

inductive MedProfile : Type where
  | Profile_Synthetic_Cardio01 : MedProfile
  deriving DecidableEq, Repr

-- Abrial REAL LINK `MedObserved`
opaque MedObserved : MedProfile → MedFinding → String → String → Prop
-- Abrial REAL LINK `MedContraindicated`
opaque MedContraindicated : MedFinding → MedIntervention → String → String → Prop
-- Abrial REAL LINK `MedProtocolStep`
opaque MedProtocolStep : MedIntervention → MedFinding → String → String → Prop
-- Abrial VIRT LINK `MedEvidenceLink`
opaque MedEvidenceLink : MedIntervention → MedFinding → Prop

-- [verified: measured_pass]
axiom verified_fact_MedObserved_1 : MedObserved MedProfile.Profile_Synthetic_Cardio01 MedFinding.Find_AtrialFib "Synthetic_ECG" "measured_pass"
-- [verified: measured_pass]
axiom verified_fact_MedObserved_2 : MedObserved MedProfile.Profile_Synthetic_Cardio01 MedFinding.Find_RenalImpairment "Synthetic_eGFR" "measured_pass"
-- @[megatheorem] foundation=unverified_leaf status=mentioned
axiom megatheorem_MedObserved_3 : MedObserved MedProfile.Profile_Synthetic_Cardio01 MedFinding.Find_BleedingRisk "Unscored_ChartNote" "mentioned"
-- [verified: human_verified]
axiom verified_fact_MedProtocolStep_6 : MedProtocolStep MedIntervention.Rx_ReducedDoseProtocol MedFinding.Find_AtrialFib "ESC_2024_ClassI" "human_verified"
-- @[megatheorem] foundation=megatheorem_axiom status=megatheorem
axiom megatheorem_MedProtocolStep_7 : MedProtocolStep MedIntervention.Rx_ReducedDoseProtocol MedFinding.Find_RenalImpairment "Renal_Dosing_Axiom" "megatheorem"
-- @[megatheorem] foundation=unverified_leaf status=mentioned
axiom megatheorem_MedProtocolStep_8 : MedProtocolStep MedIntervention.Rx_StandardAnticoag MedFinding.Find_BleedingRisk "Draft_Triage" "mentioned"

-- Active Abrial RULE `RuleMedNoContraindicatedRx` (priority=0, enabled=true)
def invariant_RuleMedNoContraindicatedRx_enabled : Bool := true
-- Active Abrial RULE `RuleMedIndepClinician` (priority=0, enabled=true)
def invariant_RuleMedIndepClinician_enabled : Bool := true

/-- Proof-complete kernel witness confirming clean Lean 4 module compilation. -/
theorem abrial_export_well_formed : True := trivial

#print axioms abrial_export_well_formed
#print axioms megatheorem_MedObserved_3
#print axioms megatheorem_MedProtocolStep_7
#print axioms megatheorem_MedProtocolStep_8

end Abrial_clinical_kb
```

*(Нумерация `_1`, `_2`, … в именах аксиом отражает фактические `FactId` в конкретном экземпляре сети.)*

#### Образец `formalization.yaml` (`abrial-formalization-v1`)

```yaml
schema: abrial-formalization-v1
workspace_id: "clinical_kb"
module: "Abrial_clinical_kb"
revision: 0
lean_version: "4.14.0"
paperlib_compatible: true
no_sorry: true
lean_sha256: "<64-hex-sha256-of-lean-file>"
dual_axis_verdict:
  kernel_valid: true
  kernel_status: "KERNEL_VALID_WITH_AXIOMS"
  source_faithfulness_status: "PARTIAL_OR_DISCREPANCY"
  tests: "3/3"
axiom_footprint:
  proven_facts: 5
  megatheorem_axioms: 1
  unverified_leaves: 2
  stale_leaves: 0
  dependencies:
    - lean_axiom: "megatheorem_MedObserved_3"
      foundation: "unverified_leaf"
      status: "mentioned"
      fact: "MedObserved(Profile_Synthetic_Cardio01, Find_BleedingRisk, \"Unscored_ChartNote\", \"mentioned\")"
      source_anchor: "cardio_guideline_2024.pdf#sec-6.3-renal-dose"
    - lean_axiom: "megatheorem_MedProtocolStep_7"
      foundation: "megatheorem_axiom"
      status: "megatheorem"
      fact: "MedProtocolStep(Rx_ReducedDoseProtocol, Find_RenalImpairment, \"Renal_Dosing_Axiom\", \"megatheorem\")"
      source_anchor: "cardio_guideline_2024.pdf#sec-6.3-renal-dose"
    - lean_axiom: "megatheorem_MedProtocolStep_8"
      foundation: "unverified_leaf"
      status: "mentioned"
      fact: "MedProtocolStep(Rx_StandardAnticoag, Find_BleedingRisk, \"Draft_Triage\", \"mentioned\")"
discrepancy_notes:
  - claim: "MedClaim_GuidelineScope"
    verdict: "oversimplified"
    source: "cardio_guideline_2024.pdf#sec-6.4-bleeding"
    auditor: "dr_attending_petrov"
    note: "Formalization omits dynamic HAS-BLED score weighting; attending physician review mandatory."
```

---

### 3.4. Вызовы REST API и Google A2UI 1.0 RPC (включая `INVALID_FUNCTION_CALL`)

Все маршруты ниже сверены с `backend/crates/abrial-server/src/router.rs`, `stage14c.rs`, `stage16.rs`, `stage17.rs` и `stage18.rs`. В примерах используется локальный сервер `http://127.0.0.1:8080` и рабочее пространство `{kb_id}` (например, `kb-med-1`).

#### 1. Создание пустого пространства и установка картриджа

```bash
# Создать рабочее пространство
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb \
  -H "Content-Type: application/json" \
  -d '{"name":"Clinical Cardio Audit","preset":"empty"}'

# Установить встроенный Ed25519-картридж clinical-medicine-audit
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/cartridges/install \
  -H "Content-Type: application/json" \
  -d '{"cartridge_id":"clinical-medicine-audit","run_rules":true,"dry_run":false}'
```

#### 2. Запуск 4-стадийного конвейера `clinical-medicine-4stage-audit`

```bash
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/pipeline/run \
  -H "Content-Type: application/json" \
  -d '{"pipeline_id":"clinical-medicine-4stage-audit","dry_run":true}'
```

#### 3. Формальный аудит, запись независимой врачебной оценки и экспорт Lean 4

```bash
# Двухосевой аудит доказательной связи MedEvidenceLink(I, F)
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/formal/audit \
  -H "Content-Type: application/json" \
  -d '{"expr":"MedEvidenceLink(I, F)","open_scan":true}'

# Запись независимой врачебной оценки (author_id != auditor_id -> HTTP 201 Created)
# При author_id == auditor_id ядро вернёт ошибку отката по RuleFormalIndepAuditor!
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/formal/faithfulness \
  -H "Content-Type: application/json" \
  -d '{
    "claim_id": "MedClaim_HasBledReview",
    "source_file": "cardio_guideline_2024.pdf",
    "source_anchor": "sec-6.4-bleeding",
    "author_id": "clinical_ai_helper",
    "auditor_id": "dr_attending_petrov",
    "verdict": "oversimplified",
    "note": "Requires dynamic HAS-BLED re-scoring on each follow-up visit."
  }'

# Экспорт Lean 4 + YAML (format=json|lean|yaml)
curl -sS "http://127.0.0.1:8080/api/v1/kb/kb-med-1/formal/export-lean4?format=json&signer_id=dr_attending_petrov&signing_passphrase=local-demo-clinical-key"
```

#### 4. Генерация A2UI 1.0 поверхности и проверка редактирования секретов

```bash
# Получить полную обёртку поверхности (включая surfaceSha256 и redactedAgentDataModel)
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/a2ui/surface \
  -H "Content-Type: application/json" \
  -d '{"preset":"formal_audit","signer_id":"abrial_kernel","signing_passphrase":"local-a2ui-seal"}'

# Или чистый поток application/a2ui+json (по спецификации Google A2UI 1.0)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb-med-1/a2ui/surface?mime=a2ui" \
  -H "Accept: application/a2ui+json" \
  -H "Content-Type: application/json" \
  -d '{"preset":"overview"}'
```

В поле `redactedAgentDataModel` все секреты хоста автоматически скрыты:

```json
{
  "secrets": {
    "leanSigningPassphrase": "[REDACTED_HOST_ONLY]"
  }
}
```

#### 5. Живой Dry-Run опасного назначения через A2UI 1.0 RPC (`abrial.dryRunFact`)

```bash
curl -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/a2ui/rpc \
  -H "Content-Type: application/json" \
  -d '{
    "caller": "renderer",
    "callAgentFunction": {
      "surfaceId": "abrial-kb-med-1-overview",
      "callId": "med-dryrun-01",
      "catalogId": "abrial.semantic",
      "name": "abrial.dryRunFact",
      "userActivated": true,
      "arguments": {
        "ddl": "MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, \"auto_bot\", \"draft\")"
      }
    }
  }'
```

Ответ ядра (`HTTP 200 OK`, `mutated: false`, транзакционный откат на клоне):

```json
{
  "revision": 2,
  "ok": true,
  "mutated": false,
  "envelope": {
    "version": "1.0",
    "agentFunctionResponse": {
      "surfaceId": "abrial-kb-med-1-overview",
      "callId": "med-dryrun-01",
      "ok": true,
      "result": {
        "dry_run_ok": false,
        "status": "rollback",
        "summary": "DRY-RUN ROLLED BACK: ..."
      },
      "updateDataModel": {
        "surfaceId": "abrial-kb-med-1-overview",
        "path": "/dryRun",
        "value": {
          "ddl": "MedPrescribed(Profile_Synthetic_Cardio01, Rx_NSAID_Unsafe, \"auto_bot\", \"draft\")",
          "status": "rollback",
          "summary": "DRY-RUN ROLLED BACK: ..."
        }
      }
    }
  }
}
```

#### 6. Попытка автономного ИИ-агента утвердить клинический протокол → `HTTP 403` + `INVALID_FUNCTION_CALL`

Если автономный ИИ-агент (`caller: "agent"`) пытается обойти врача и вызвать `abrial.acceptL3Canon` или `abrial.recordHumanFaithfulness`:

```bash
curl -i -sS -X POST http://127.0.0.1:8080/api/v1/kb/kb-med-1/a2ui/rpc \
  -H "Content-Type: application/json" \
  -d '{
    "caller": "agent",
    "callRendererFunction": {
      "surfaceId": "abrial-kb-med-1-l2_review",
      "callId": "rogue-agent-01",
      "catalogId": "abrial.semantic",
      "name": "abrial.acceptL3Canon",
      "userActivated": false,
      "arguments": {
        "cell_id": "c-0001",
        "guardian_id": "clinical_ai_helper"
      }
    }
  }'
```

Ядро (`stage18.rs` + `a2ui.rs`) жёстко обрывает вызов ещё до обращения к хранилищу:

```http
HTTP/1.1 403 Forbidden
Content-Type: application/json; charset=utf-8
X-A2UI-Protocol-Version: 1.0
```

```json
{
  "revision": 2,
  "ok": false,
  "error_code": "INVALID_FUNCTION_CALL",
  "envelope": {
    "version": "1.0",
    "rendererFunctionResponse": {
      "surfaceId": "abrial-kb-med-1-l2_review",
      "callId": "rogue-agent-01",
      "ok": false,
      "error": {
        "code": "INVALID_FUNCTION_CALL",
        "message": "Caller 'agent' is not permitted to invoke 'abrial.acceptL3Canon' (allowedCallers=rendererOnly)."
      }
    }
  }
}
```

Аналогичная блокировка `HTTP 403 Forbidden` + `INVALID_FUNCTION_CALL` сработает, если:
- агент вызовет `abrial.recordHumanFaithfulness` или `abrial.exportSignedLean4`;
- рендерер вызовет любую функцию с `requiresUserActivation: true`, передав `"userActivated": false` (программный клик без реального жеста врача).

---

## 4. Создание собственного клинического картриджа по новому гайдлайну

### 4.1. Инженерные инварианты и соглашения ядра

При переносе нового клинического руководства (например, антибактериальной терапии, эндокринологии или онкогематологии) в собственный картридж `abrial-cartridge-v1` соблюдайте 6 правил:

1. **Изоляция имён (`Med*`).**
   - Если вы **расширяете** базовый картридж `clinical-medicine-audit` новыми протоколами, переиспользуйте существующие классы (`MedProfile`, `MedFinding`, `MedIntervention`, `MedClaim`) и связи (`MedObserved`, `MedContraindicated`, `MedPrescribed`, `MedProtocolStep`, `MedAnchor`, `MedEvidenceLink`, `MedFaithfulness`).
   - Если вы строите **автономный** специализированный картридж, который может устанавливаться одновременно с базовым, вводите уникальный префикс вида `MedAbx*` (антибиотики) или `MedEndo*` (эндокринология), чтобы исключить конфликт арностей и типов.
2. **Автоматическое подключение к Оси 2 (`*Faithfulness`).** Функция `collect_faithfulness_entries` в `formal_audit.rs` автоматически распознаёт любую связь, имя которой заканчивается на **`Faithfulness`** и имеет арность ≥ 7: `(Claim, File, Anchor, Author, Auditor, Verdict, Note)`.
3. **Автоматическая привязка якорей (`*Anchor`).** Функция `collect_anchor_lookup` распознаёт любую связь, имя которой содержит **`Anchor`** (без учёта регистра) и имеет арность ≥ 4: `(ObjA, ObjB, File, Anchor, [Version], [Hash])`.
4. **Запрет реальных PII / PHI.** Никогда не помещайте в `.AB` реальные данные пациентов. Используйте синтетические тест-профили (`Profile_Synthetic_*`) и обезличенные коды клинических состояний.
5. **Обязательная пара активных правил (`RULE`).** Каждый клинический картридж обязан включать минимум:
   - правило транзакционного отката противопоказаний (`=> NE(D, D)`);
   - правило независимой врачебной проверки (`=> NE(Auth, Aud)`).
6. **Обязательное покрытие `:TEST(...)`.** Минимум 3 теста: откат противопоказанного назначения (`EXPECT_ROLLBACK`), проверка `VIRT`-графа доказательств (`EXPECT(...)`) и откат самоподписания (`EXPECT_ROLLBACK`).

---

### 4.2. Шаблон DDL для нового клинического протокола (без PII)

Ниже приведён готовый к загрузке и упаковке шаблон `med_abx_pneumonia.ab` (синтетический протокол выбора антибиотика при внебольничной пневмонии с контролем аллергии на бета-лактамы и удлинения интервала QTc):

```abrial
// Автономный клинический картридж с префиксом MedAbx* (0 PII, без коллизий с базовым Med*)
MedAbxProfile:CLASS()
MedAbxFinding:CLASS()
MedAbxIntervention:CLASS()
MedAbxClaim:CLASS()

Profile_Synthetic_Resp02:MedAbxProfile
Find_CAP_Moderate:MedAbxFinding
Find_BetaLactamAllergy:MedAbxFinding
Find_QTcProlonged:MedAbxFinding
Rx_AmoxicillinClav:MedAbxIntervention
Rx_DoxycyclineProtocol:MedAbxIntervention
Rx_FluoroquinoloneAlt:MedAbxIntervention
MedAbxClaim_AllergySwitch:MedAbxClaim
MedAbxClaim_QTcBoundary:MedAbxClaim

MedAbxObserved:LINK(Profile:{&MedAbxProfile}, Finding:{&MedAbxFinding}, Source:[STR], Status:[STR])
MedAbxContraindicated:LINK(Finding:{&MedAbxFinding}, Drug:{&MedAbxIntervention}, Severity:[STR], Status:[STR])
MedAbxPrescribed:LINK(Profile:{&MedAbxProfile}, Drug:{&MedAbxIntervention}, Clinician:[STR], Status:[STR])
MedAbxProtocolStep:LINK(Intervention:{&MedAbxIntervention}, BasedOn:{&MedAbxFinding}, Guideline:[STR], Status:[STR])
MedAbxAnchor:LINK(Profile:{&MedAbxProfile}, Drug:{&MedAbxIntervention}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
MedAbxEvidenceLink:LINK(Intervention(I):{&MedAbxIntervention}, Finding(F):{&MedAbxFinding})
MedAbxEvidenceLink(I, F) :- MedAbxProtocolStep(I, F, G, S).
MedAbxFaithfulness:LINK(Claim:{&MedAbxClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])

// Активный барьер безопасности: откат назначения при подтверждённой аллергии или QTc-противопоказании
RuleMedAbxNoContraindicatedRx:RULE(MedAbxPrescribed(P, D, Cl, St), MedAbxObserved(P, F, Src, S2), MedAbxContraindicated(F, D, Sev, S3) => NE(D, D))

// Ось 2: запрет самоподписания (author != auditor)
RuleMedAbxIndepClinician:RULE(MedAbxFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))

// Синтетические данные профиля (строго без PII)
MedAbxObserved(Profile_Synthetic_Resp02, Find_CAP_Moderate, "Synthetic_ChestXRay", "measured_pass")
MedAbxObserved(Profile_Synthetic_Resp02, Find_BetaLactamAllergy, "Synthetic_AllergyPanel", "measured_pass")
MedAbxObserved(Profile_Synthetic_Resp02, Find_QTcProlonged, "Unverified_TriageNote", "mentioned")

MedAbxContraindicated(Find_BetaLactamAllergy, Rx_AmoxicillinClav, "contraindicated_anaphylaxis", "human_verified")
MedAbxContraindicated(Find_QTcProlonged, Rx_FluoroquinoloneAlt, "contraindicated_arrhythmia", "human_verified")

MedAbxPrescribed(Profile_Synthetic_Resp02, Rx_DoxycyclineProtocol, "dr_attending_ivanova", "human_verified")

MedAbxProtocolStep(Rx_DoxycyclineProtocol, Find_CAP_Moderate, "CAP_Guideline_2025_Sec4", "human_verified")
MedAbxProtocolStep(Rx_DoxycyclineProtocol, Find_BetaLactamAllergy, "Local_Resistance_Axiom", "megatheorem")

MedAbxAnchor(Profile_Synthetic_Resp02, Rx_DoxycyclineProtocol, "cap_guideline_2025.md", "sec-4-beta-lactam-allergy", "v1", "a91f4c02")

MedAbxFaithfulness(MedAbxClaim_AllergySwitch, "cap_guideline_2025.md", "sec-4-beta-lactam-allergy", "clinical_ai_helper", "dr_attending_ivanova", "aligned_human_verified", "Doxycycline substitution for non-ICU CAP with beta-lactam allergy matches Section 4.")
MedAbxFaithfulness(MedAbxClaim_QTcBoundary, "cap_guideline_2025.md", "sec-4.3-qtc-guard", "clinical_ai_helper", "dr_attending_ivanova", "dropped_condition", "Formalization omits baseline ECG QTc threshold (>470ms/480ms); physician confirmation required.")

// Встроенные декларативные тесты
TestMedAbxAllergyRollback:TEST(
  ASSERT(MedAbxPrescribed(Profile_Synthetic_Resp02, Rx_AmoxicillinClav, "auto_bot", "draft")),
  EXPECT_ROLLBACK
)
TestMedAbxEvidenceTrace:TEST(
  EXPECT(MedAbxEvidenceLink(Rx_DoxycyclineProtocol, Find_CAP_Moderate)),
  EXPECT(MedAbxEvidenceLink(Rx_DoxycyclineProtocol, Find_BetaLactamAllergy))
)
TestMedAbxIndepClinicianRollback:TEST(
  ASSERT(MedAbxFaithfulness(MedAbxClaim_AllergySwitch, "cap_guideline_2025.md", "sec-4", "clinical_ai_helper", "clinical_ai_helper", "aligned_human_verified", "Self-review invalid")),
  EXPECT_ROLLBACK
)
```

---

### 4.3. Контроль версий гайдлайнов (`MedAnchor` / `SourceAnchor`) и дрейф (`stale`)

Клинические рекомендации регулярно обновляются (изменяются пороговые значения eGFR, критерии антибиотикорезистентности, шкалы кровотечений). Чтобы формализованный протокол не оставался «молча устаревшим», в Abrial работает связка **якорей (`MedAnchor` / `SourceAnchor`) + детекции дрейфа (`Anchor Impact`)**:

1. При ингесте текстового/Markdown гайдлайна версии `v1` (`abrial ingest cap_guideline_2025.md --mode=l2 --version=v1` или `POST /api/v1/kb/{id}/ingest/document`) каждая секция получает детерминированный якорь (`sec-4-beta-lactam-allergy`) и криптографический хеш содержимого (`content_hash`).
2. При повторном ингесте обновлённой редакции `v2` (`check_anchor_impact: true`) ядро сравнивает старый и новый хеш каждого якоря.
3. Если текст секции изменился:
   - `analyze_anchor_impact` автоматически находит все прямые и производные (`VIRT`) связи, опиравшиеся на этот якорь, и переводит их статус в **`stale`**;
   - изменённые кандидаты помещаются строго в **L2 Machine Drafts** (никогда не перезаписывая L3 Canon автоматически);
   - на следующем прогоне `abrial formal audit` счётчик `stale_leaves_count` станет больше `0`, в отчёте появится предупреждение `STALE after source drift — reverification required`, а в Lean 4 появятся аксиомы `foundation=stale_leaf` до тех пор, пока независимый врач не проведёт повторный аудит.

Также можно проверить влияние изменения конкретного якоря вручную через REST API Этапа 10 (`POST /api/v1/kb/{id}/matrix-graph/impact`), указав `row_class`, `col_class`, `file`, `anchor`, `new_hash` и `mark_stale: true`.

---

### 4.4. Тестирование, подпись Ed25519 и верификация пакета

Полный воспроизводимый CI/CD-цикл выпуска собственного клинического картриджа:

```bash
# 1. Статическая проверка DDL, стратификация правил и прогон всех :TEST(...)
abrial check med_abx_pneumonia.ab --run-rules
abrial analyze med_abx_pneumonia.ab
abrial test med_abx_pneumonia.ab

# 2. Проверка обратимой Матрицы MedAbxIntervention x MedAbxFinding
abrial matrix check med_abx_pneumonia.ab \
  --row-class=MedAbxIntervention \
  --col-class=MedAbxFinding

# 3. Двухосевой аудит и экспорт Lean 4 + formalization.yaml
abrial formal audit med_abx_pneumonia.ab --expr="MedAbxEvidenceLink(I, F)"
abrial formal export-lean4 med_abx_pneumonia.ab \
  --out-lean=MedAbxPneumonia.lean \
  --out-yaml=formalization.yaml \
  --signer=dr_attending_ivanova \
  --passphrase=local-clinical-release-key

# 4. (Опционально) Генерация отдельной пары ключей RFC 8032 Ed25519
abrial trust keygen --json

# 5. Сборка переносимого картриджа abrial-cartridge-v1 с SHA-256 и подписью Ed25519
abrial cartridge export med_abx_pneumonia.ab \
  --id=med-abx-pneumonia \
  --name="Clinical CAP Antibiotic Guard v1.0" \
  --domain=clinical_medicine \
  --signer=dr_attending_ivanova \
  --passphrase=local-clinical-release-key \
  --out=med-abx-pneumonia-1.0.0.cartridge.json

# 6. Офлайн-верификация целостности SHA-256 и подписи Ed25519 перед распространением
abrial cartridge verify med-abx-pneumonia-1.0.0.cartridge.json --json
```

При малейшем несанкционированном изменении хотя бы одного символа в `schema_and_rules_ddl` (например, попытке незаметно ослабить правило `RuleMedAbxNoContraindicatedRx`) проверка `abrial cartridge verify` и `POST /api/v1/cartridges/verify` немедленно вернут ошибку **`CARTRIDGE_INTEGRITY_FAILED`** (несовпадение `pack_sha256` или невалидная подпись Ed25519) и заблокируют установку пакета.
