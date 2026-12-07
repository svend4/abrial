# Социальная работа и протоколы социальной защиты в Abrial (`social-work-audit`)

**Теория формальной верификации, архитектура картриджа и практикум (Этапы 10, 14C, 16, 17, 18, 19)**

> Навигация: [Каталог предметных картриджей (README.md)](./README.md) · Картридж: `social-work-audit` (`v1.0.0`, домен `social_work`) · Конвейер: `social-work-4stage-audit` (`abrial-pipeline-v1`)

> [!IMPORTANT]
> **Граница применимости и статус документов (*Decision Support / Zero-PII Draft*):**
> Картридж `social-work-audit` и конвейер `social-work-4stage-audit` предназначены для формального аудита протоколов социальной защиты, проверки цепочек критериев поддержки, выявления неподтверждённых региональных допущений и контроля независимой супервизии. Все генерируемые отчёты (включая `Social Protection Decision-Chain Passport`) являются **справочными черновиками (`ENTWURF / Advisory Draft`)**, не заменяют решение профильного специалиста социальной работы или юридическую консультацию и требуют обязательной проверки человеком и ручной подписи уполномоченного лица.

> [!CAUTION]
> **Приоритет при остром кризисе (Emergency-First Protocol):**
> При поступлении сигнала об острой угрозе жизни, суицидальном риске, насилии или острой декомпенсации *прямо сейчас* абсолютный приоритет № 1 — немедленный контакт с экстренными службами (**`112`** — экстренная помощь, **`116 117`** — дежурная медицинская служба, местный кризисный центр / дежурный врач), а **не** формализация протоколов, аудит картриджей или генерация документов.

---

## Содержание

1. [Часть I. Теория формализации социальной работы и протоколов социальной защиты](#часть-i-теория-формализации-социальной-работы-и-протоколов-социальной-защиты)
   - [1.1. Социальная работа ≠ академическая социология](#11-социальная-работа--академическая-социология)
   - [1.2. Эпистемический принцип `Mentioned ≠ Applicable` и честный знаменатель (`MatrixCoverageBar`)](#12-эпистемический-принцип-mentioned--applicable-и-честный-знаменатель-matrixcoveragebar)
   - [1.3. Две оси верификации (`Kernel Valid` × `Source Faithfulness`) и запрет самопроверки](#13-две-оси-верификации-kernel-valid--source-faithfulness-и-запрет-самопроверки)
   - [1.4. Жёсткая изоляция персональных данных (Art. 9 DSGVO / § 35 SGB I) и A2UI 1.0 Redaction](#14-жёсткая-изоляция-персональных-данных-art-9-dsgvo--35-sgb-i-и-a2ui-10-redaction)
   - [1.5. Детерминированные сроки и протокол действий при остром кризисе](#15-детерминированные-сроки-и-протокол-действий-при-остром-кризисе)
2. [Часть II. Архитектура картриджа `social-work-audit`](#часть-ii-архитектура-картриджа-social-work-audit)
   - [2.1. Паспорт картриджа и изоляция префикса `Soc*`](#21-паспорт-картриджа-и-изоляция-префикса-soc)
   - [2.2. Классы (`CLASS`) и синтетические объекты](#22-классы-class-и-синтетические-объекты)
   - [2.3. Связи (`LINK`), транзитивная цепочка `SocDecisionChain` (`VIRT`) и правило `RuleSocIndepCaseReview`](#23-связи-link-транзитивная-цепочка-socdecisionchain-virt-и-правило-rulesocindepcasereview)
   - [2.4. Схема цепочки оценки рисков и принятия решения (Mermaid)](#24-схема-цепочки-оценки-рисков-и-принятия-решения-mermaid)
   - [2.5. Полный DDL картриджа и разбор встроенных тестов `:TEST(...)`](#25-полный-ddl-картриджа-и-разбор-встроенных-тестов-test)
   - [2.6. Точный расчёт двухосевого аудита на встроенных данных](#26-точный-расчёт-двухосевого-аудита-на-встроенных-данных)
3. [Часть III. Пошаговый практикум](#часть-iii-пошаговый-практикум)
   - [3.1. Установка в Web UI (`/cartridges`) и запуск конвейера `social-work-4stage-audit`](#31-установка-в-web-ui-cartridges-и-запуск-конвейера-social-work-4stage-audit)
   - [3.2. Работа через CLI (`abrial`): конвейер, аудит аксиом, Lean 4, A2UI 1.0 и Ed25519](#32-работа-через-cli-abrial-конвейер-аудит-аксиом-lean-4-a2ui-10-и-ed25519)
   - [3.3. Точные вызовы REST API и матрица безопасности Google A2UI 1.0](#33-точные-вызовы-rest-api-и-матрица-безопасности-google-a2ui-10)
   - [3.4. Создание собственного регионального картриджа социальной защиты (пошагово)](#34-создание-собственного-регионального-картриджа-социальной-защиты-пошагово)

---

## Часть I. Теория формализации социальной работы и протоколов социальной защиты

### 1.1. Социальная работа ≠ академическая социология

При проектировании систем поддержки принятия решений предметную область **социальной работы и социальной защиты** (*Social Work & Social Protection / Support Protocols*) необходимо принципиально отделять от **академической социологии**. Смешение этих дисциплин приводит к ошибочному выбору математического аппарата: вероятностные корреляции, допустимые в исследовательской статье, неприемлемы при вынесении индивидуального решения о праве на круглосуточное сопровождение, персональный бюджет или экстренную защиту.

| Критерий сравнения | Академическая социология | Прикладная социальная работа и социальная защита (`social-work-audit`) |
|---|---|---|
| **Объект анализа** | Социальные группы, когорты, институты, макротренды | Конкретный индивидуальный кейс сопровождения (в ядре — синтетический ID, напр. `SocCase_Demo_Assist24`) |
| **Цель работы** | Объяснение закономерностей, проверка гипотез, научные публикации | Оценка рисков, определение права на льготы и поддержку, планирование бюджета, сопровождение, защита прав заявителя |
| **Тип суждений** | Статистические, корреляционные, дескриптивные | Нормативно-процедурные, квалификационные, юридически обязывающие |
| **Цена ошибки** | Смещение выборки или пересмотр научной модели | Отказ в жизненно необходимой поддержке (напр., ночном наблюдении), пропуск срока обжалования, нецелевое распределение бюджета |
| **Структура обоснования** | Обзор литературы, опросные индексы, регрессия | Иерархическая цепочка критериев (`SocDecisionChain`): федеральный закон → региональный регламент → протокол оценки рисков → независимая проверка |
| **Правовой режим данных** | Агрегированная/обезличенная исследовательская статистика | Особая категория чувствительных данных (Art. 9 DSGVO, § 35 SGB I): жёсткая изоляция PII и запрет утечки во внешние LLM |
| **Требование к верификации** | Воспроизводимость статистического расчёта | Транзакционный контроль инвариантов, явный след непроверенных допущений (`@[megatheorem]`), запрет самопроверки (`RuleSocIndepCaseReview`), криптографическая прослеживаемость |

Использование обычной генеративной LLM без детерминированного семантического ядра создаёт в социальной защите четыре системных риска:
1. **Подмена цитирования применимостью:** модель находит упоминание нормы в методичке и формулирует вывод так, будто право на льготу уже доказано.
2. **Скрытые региональные допущения:** модель переносит локальное постановление одного региона или земли на другой регион, не отмечая ограничение области действия.
3. **Эрозия разделения полномочий:** один и тот же агент (или сотрудник) формирует обоснование и тут же помечает его как «проверенное».
4. **Недетерминированный расчёт сроков и утечка PII:** генеративная модель ошибается в вычислении процессуальных сроков с учётом праздников и способа вручения, а при передаче необработанных досье нарушает требования защиты персональных и медицинских данных.

Движок Abrial устраняет эти риски на уровне активной семантической базы данных: правила `RULE`, рекурсивные `VIRT`-ассоциации, двухосевой формальный аудит (Этап 17) и протокол Google A2UI 1.0 (Этап 18) превращают протокол социальной защиты в проверяемый, воспроизводимый и криптографически прослеживаемый артефакт.

---

### 1.2. Эпистемический принцип `Mentioned ≠ Applicable` и честный знаменатель (`MatrixCoverageBar`)

Фундаментальный эпистемический инвариант Abrial (реализованный в `cartridge.rs`, `matrix_graph.rs` и `formal_audit.rs`) гласит:

> **Упоминание нормы, критерия или срока в тексте (`mentioned`) никогда не приравнивается к подтверждённому основанию административного или социального решения (`human_verified` / `applicable`).**

Автоматический ингест документов (`Network::ingest_document` в `cartridge.rs`) принудительно соблюдает это разделение:
- в режиме **`draft_l2` (`IngestMode::DraftL2`)** все извлечённые связи помещаются исключительно в буфер **L2 Machine Drafts** с пометкой `ActorKind::Machine` и не попадают в канон L3 без явного `ACCEPT` от независимого Human Guardian;
- в режиме **`assert_direct` (`IngestMode::AssertDirect`)** факты материализуются строго со статусом `"mentioned"` и SHA-256 якорем `SourceAnchor(From, To, File, Anchor, Version, Hash)`.

В ядре сопоставлены два связанных классификатора — матрично-графовый (`EpistemicStatus` в `matrix_graph.rs`) и формально-верификационный (`LeafFoundationKind` в `formal_audit.rs`):

| Статус в DDL / документе | `EpistemicStatus` (`matrix_graph.rs`) | `LeafFoundationKind` (`formal_audit.rs`) | Учитывается как «измерено» (`is_measured`)? | Смысл в протоколе социальной защиты |
|---|---|---|---|---|
| `human_verified`, `verified`, `applicable`, `canon` | `HumanVerified` | `KernelProven` (`kernel_proven`) | Да (`passed`) | Критерий проверен и подтверждён профильным специалистом с опорой на нормативный якорь |
| `measured_pass`, `pass`, `ok` | `MeasuredPass` | `KernelProven` (`kernel_proven`) | Да (`passed`) | Подтверждено детерминированной проверкой (напр., валидатором бюджета или календарным инструментом) |
| `megatheorem`, `axiom`, `assumed` | *(не входит в `passed`)* | `MegatheoremAxiom` (`megatheorem_axiom`) | Нет | Явно маркированное недоказанное допущение (например, предположение о готовности модели работодателя или региональный ориентир `@[megatheorem]`) |
| `mentioned`, `draft`, `pending`, `planned`, `declared`, `described`, `unmeasured`, `extracted_code` | `Mentioned` / `Described` / `Declared` / `Unmeasured` | `UnverifiedLeaf` (`unverified_leaf`) | Нет | Черновая заметка, выписка из текста или предварительный чек-лист (напр., `Crit_DeadlineCheck` до запуска детерминированного календарного калькулятора) |
| `stale`, `needs_reverification`, `outdated` | `NeedsReverification` | `StaleLeaf` (`stale_leaf`) | Нет | Хэш `SourceAnchor` изменился после обновления регламента v1 → v2; требуется повторная проверка |
| `refuted`, `measured_fail`, `rejected`, `invalid` | `Refuted` / `MeasuredFail` | `RefutedLeaf` (`refuted_leaf`) | Да (`failed`) | Критерий опровергнут или проверка не пройдена — немедленно переводит Ось 1 в `KERNEL_FAILED` |

#### Честный знаменатель покрытия (`CoverageDenominator` / виджет `MatrixCoverageBar`)

В типичных системах аналитики 4 извлечённых критерия из текста легко превращаются в вводящую в заблуждение метрику «100% заполнено». В Abrial модуль `matrix_graph.rs` вычисляет **честный знаменатель (`CoverageDenominator`)**, отображаемый в Google A2UI 1.0 компонентом `MatrixCoverageBar` из каталога `abrial.semantic`:

- Если `measured == 0` (ни один критерий ещё не прошёл `human_verified` / `measured_pass` / `measured_fail` / `refuted`), поле `coverage_summary` принудительно возвращает строку **`"нет измерений"`** — никаких фиктивных процентов из неподтверждённых `mentioned`-заметок.
- Если `measured > 0`, знаменатель выводится явно с указанием полного объёма среза:
  ```text
  {passed}/{measured} ({pct}% от измеренных; всего в срезе {discovered})
  ```
- Пустая ячейка матрицы (`·`) интерпретируется в семантике открытого мира (*open-world*): отсутствие ребра означает, что связь не зафиксирована, а не то, что право на поддержку отсутствует.

---

### 1.3. Две оси верификации (`Kernel Valid` × `Source Faithfulness`) и запрет самопроверки

Этап 17 (`formal_audit.rs`, вдохновлённый подходами DeepMind *Formal Papers* & *PaperLib*) разделяет верификацию социального протокола на **две независимые ортогональные оси**. Успех на первой оси никогда не подменяет проверку на второй.

| Ось верификации | Что проверяет движок (`FormalAuditReport`) | Возможные статусы | Как проявляется в `social-work-audit` |
|---|---|---|---|
| **Ось 1 · Валидность ядра и след аксиом** (`kernel_status` / аналог `lake exe axioms`) | 1. Стратификация `RULE`/`VIRT` (`stratified`).<br>2. Прохождение всех `:TEST(...)` без падений.<br>3. Отсутствие `refuted`-листьев.<br>4. Полный транзитивный разбор всех опорных листьев цепочки `SocDecisionChain` | • `KERNEL_PROVEN_INDEPENDENT` — 0 аксиом, 0 `mentioned`, 0 `stale`.<br>• `KERNEL_VALID_WITH_AXIOMS` — ядро и тесты валидны, но вывод опирается на `@[megatheorem]`, `mentioned` или `stale`.<br>• `KERNEL_FAILED` — нестратифицируемость, провал теста, `refuted`-лист или 0 выводов по запросу. | `KERNEL_VALID_WITH_AXIOMS`: оба `:TEST` пройдены (`2/2`), но цепочка `SocDecisionChain` зависит от регионального допущения `Crit_EmployerReadiness` (`megatheorem`) и черновой заметки сроков `Crit_DeadlineCheck` (`mentioned`). |
| **Ось 2 · Верность первоисточнику** (`source_faithfulness_status` + `RuleSocIndepCaseReview`) | Соответствует ли формальная модель исходному нормативному тексту (`social_policy_manual.pdf`), проверенному **независимым** человеком (`Author != Auditor`), и есть ли открытые `DiscrepancyNote` | • `ALIGNED_HUMAN_VERIFIED` — есть подтверждённые выравнивания и 0 расхождений.<br>• `PARTIAL_OR_DISCREPANCY` — зафиксировано расхождение перевода (`oversimplified`, `dropped_condition`, `specialized_case`, `diverged_from_source`).<br>• `UNALIGNED_NEEDS_HUMAN_REVIEW` — независимый аудит ещё не проводился. | `PARTIAL_OR_DISCREPANCY`: `SocClaim_Eligibility` подтверждён (`aligned_human_verified`), но по `SocClaim_RegionalGap` кейс-менеджер `caseworker_maria` зафиксировала `specialized_case` — формализация отражает единичное региональное постановление и требует проверки межрегиональной переносимости. |

> [!NOTE]
> **Разделение ошибок перевода и ошибок регламента:**
> Каждая запись `DiscrepancyEntry` в `formal_audit.rs` несёт явное предупреждение: расхождение перевода (`specialized_case`, `dropped_condition`, `oversimplified`, `diverged_from_source`) фиксирует **неполноту формальной модели относительно текста регламента**, а не автоматическую ошибку самого закона или исходного руководства.

#### Запрет самопроверки (`RuleSocIndepCaseReview` и `RuleFormalIndepAuditor`)

В картридже `social-work-audit` встроен активный инвариант:
```abrial
RuleSocIndepCaseReview:RULE(SocFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
```
А при регистрации рецензий через универсальный REST/A2UI-механизм `record_faithfulness_review` (`formal_audit.rs:203`) дополнительно действует аналогичный инвариант:
```abrial
RuleFormalIndepAuditor:RULE(FormalFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
```
Если AI-ассистент (`social_ai_assistant`) или тот же сотрудник, который составил формализацию, попытается указать себя в качестве аудитора (`Auth == Aud`), транзакционный движок Abrial **детерминированно откатит операцию**. Независимая проверка («принцип четырёх глаз») гарантируется ядром БД, а не организационной памяткой.

---

### 1.4. Жёсткая изоляция персональных данных (Art. 9 DSGVO / § 35 SGB I) и A2UI 1.0 Redaction

Протоколы социальной защиты затрагивают особо охраняемые категории данных (состояние здоровья, потребность в уходе, инвалидность, кризисные эпизоды, доходы и банковские реквизиты — **Art. 9 DSGVO**, социальная тайна **§ 35 SGB I**). Архитектура Abrial реализует двухуровневую защиту:

1. **Уровень ядра (`Zero-PII Kernel`):**
   - В файлах `.ab`, картриджах `.cartridge.json`, якорях `SourceAnchor`, экспортируемых файлах Lean 4 (`.lean`) и `formalization.yaml` используются **только синтетические идентификаторы** (`SocCase_Demo_Assist24`) и ролевые псевдонимы (`caseworker_maria`, `social_ai_assistant`).
   - В семантическую базу знаний **запрещено** записывать ФИО, даты рождения, домашние адреса, телефоны, IBAN, медицинские диагнозы и реальные обстоятельства дела. Связка «синтетический ID кейса ↔ реальное личное дело» хранится исключительно в изолированном локальном контуре хоста/организации.

2. **Уровень агентного интерфейса Google A2UI 1.0 (`a2ui.rs` — Host-Side Data Binding & Redaction):**
   - Вся поверхность UI описывается декларативным JSON (`application/a2ui+json`, `protocolVersion: "1.0"`) из двух утверждённых каталогов (`a2ui.basic` + `abrial.semantic`). Любой несанкционированный компонент отклоняется с `UNREGISTERED_COMPONENT`, а попытка передать `<script`, `javascript:`, `onerror=` или `dangerouslySetInnerHTML` блокируется с `UNSAFE_CODE_IN_UI`.
   - Чувствительные поля модели данных (`/secrets/*` и любые ключи, содержащие `secrets`, `passphrase`, `seed_hex`, `private_key`, `api_key`, `secret`) хранятся строго в локальном `dataModel` хоста/рендерера (например, в виджете `HumanSignatureGate` для локальной подписи Ed25519).
   - Перед передачей состояния поверхности LLM-агенту функция `redact_data_model_for_agent` (`a2ui.rs:459-487`) рекурсивно заменяет значения всех таких ключей на маркер **`"[REDACTED_HOST_ONLY]"`** в поле `redactedAgentDataModel`. Ни секреты подписи, ни хостовые приватные привязки никогда не покидают локальный рендерер в сторону языковой модели.
   - Сообщение `createSurface` дополнительно запечатывается контрольной суммой `surfaceSha256` и опциональной подписью **Ed25519 (RFC 8032)** (`signerId`, `signerPubkeyHex`, `signatureHex`) против подмены интерфейса.

---

### 1.5. Детерминированные сроки и протокол действий при остром кризисе

В прикладной социальной защите два класса событий выделяются в **жёсткие процедурные барьеры**, выходящие за рамки генеративного текста:

1. **Сроки обжалования, уведомления и пересмотра решений:**
   - Сроки зависят от юрисдикции (федеральной земли/региона), точной даты и способа вручения уведомления, переноса выходных и региональных праздников, а также различения **законодательного срока** (*statutory deadline*) и **консервативного расчётного срока** (*conservative deadline*).
   - **Инвариант протокола:** генеративная модель **никогда не вычисляет сроки «на глаз» в тексте**. В картридже `social-work-audit` это зафиксировано прямо в семантическом графе:
     ```abrial
     SocAssesses(SocCase_Demo_Assist24, Crit_DeadlineCheck,
       "Draft calendar note awaiting deterministic deadline tool", "mentioned")
     SocDecisionStep(Crit_DeadlineCheck, Crit_EmployerReadiness, "DraftChecklist", "mentioned")
     ```
     Пока внешний детерминированный календарный калькулятор не подтвердит сроки и независимый специалист не обновит статус критерия, `Crit_DeadlineCheck` остаётся в статусе `"mentioned"` (`UnverifiedLeaf`), а двухосевой аудит `formal audit` не позволит выдать вердикт `KERNEL_PROVEN_INDEPENDENT`.

2. **Острые кризисные ситуации (угроза жизни, самоповреждение, насилие, острая декомпенсация):**
   - Автоматизация протокола социальной защиты и формальная проверка документов предназначены для планового сопровождения, аудита регламентов и подготовки справочных материалов.
   - При признаках непосредственной опасности **прямо сейчас** работа с автоматизированным конвейером немедленно приостанавливается; специалист или оператор следует экстренному маршруту (`112`, `116 117`, дежурный кризисный центр / скорая психиатрическая помощь).

---

## Часть II. Архитектура картриджа `social-work-audit`

### 2.1. Паспорт картриджа и изоляция префикса `Soc*`

Встроенный картридж определён в `backend/crates/abrial-core/src/cartridge.rs` (строки 1853–1920) в формате `abrial-cartridge-v1`:

| Поле манифеста `DomainCartridgePack` | Значение |
|---|---|
| `cartridge_id` | `social-work-audit` |
| `name` | `Social Work & Policy Compliance Decision-Chain Audit` |
| `version` | `1.0.0` |
| `domain` | `social_work` |
| `author` | `Abrial Core Team` |
| `tags` | `["social-work", "policy-compliance", "eligibility", "lean4"]` |
| `default_matrix_row_class` × `default_matrix_col_class` | `SocCriterion` × `SocCriterion` |
| `signer_id` / алгоритм подписи | `abrial_official` / SHA-256 + RFC 8032 Ed25519 |
| Префикс пространства имён | `Soc*` (полностью изолирован от `Law*`, `Med*`, `Paper*`, `Spec*`) |
| Встроенные тесты `:TEST(...)` | 2 (`TestSocDecisionChain`, `TestSocIndepReviewRollback`) |

Благодаря изолированному префиксу `Soc*` картридж `social-work-audit` может устанавливаться в одно рабочее пространство одновременно с `formal-paper-audit`, `legal-advocacy-audit` и `clinical-medicine-audit` без единой коллизии классов, связей или правил (что покрыто интеграционным тестом `stage19_domain_cartridges.rs`).

---

### 2.2. Классы (`CLASS`) и синтетические объекты

| Класс (`CLASS`) | Назначение в протоколе соцзащиты | Синтетические экземпляры в картридже |
|---|---|---|
| `SocCase` | Идентификатор кейса сопровождения (строго синтетический, 0 байт PII) | `SocCase_Demo_Assist24` — модельный кейс круглосуточного сопровождения |
| `SocCriterion` | Атомарный критерий оценки рисков, права на поддержку или процедурной проверки | `Crit_NightRisk` (ночные риски / протокол наблюдения), `Crit_PersonalBudget` (право на персональный бюджет), `Crit_EmployerReadiness` (готовность к модели работодателя), `Crit_DeadlineCheck` (проверка процессуальных сроков) |
| `SocPolicyNorm` | Нормативно-правовая база (федеральный/базовый уровень и региональные методические регламенты) | `Policy_StatutoryBase` (базовый закон), `Policy_RegionalGuideline` (региональный регламент) |
| `SocClaim` | Формализованное утверждение о праве/применимости, подлежащее проверке верности первоисточнику (Ось 2) | `SocClaim_Eligibility` (соответствие критериев права базовому руководству), `SocClaim_RegionalGap` (граница применимости регионального постановления) |

---

### 2.3. Связи (`LINK`), транзитивная цепочка `SocDecisionChain` (`VIRT`) и правило `RuleSocIndepCaseReview`

| Имя связи / правила | Тип | Сигнатура / определение | Роль в верификации |
|---|---|---|---|
| `SocAssesses` | `REAL LINK` | `(Case:{&SocCase}, Crit:{&SocCriterion}, Evidence:[STR], Status:[STR])` | Фиксирует оценку конкретного критерия для синтетического кейса с текстовым обоснованием и эпистемическим статусом (`human_verified`, `megatheorem`, `mentioned`) |
| `SocDecisionStep` | `REAL LINK` | `(From:{&SocCriterion}, To:{&SocCriterion}, PolicyRef:[STR], Status:[STR])` | Задаёт направленный шаг зависимости между критериями со ссылкой на нормативный уровень (`StatutoryBase`, `RegionalGuideline`, `DraftChecklist`) и статусом |
| `SocAnchor` | `REAL LINK` | `(Case:{&SocCase}, Crit:{&SocCriterion}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])` | Привязывает критерии к стабильным якорям исходного документа (`social_policy_manual.pdf#sec-3.1-night`, `#sec-4.2-budget`) и контрольным хэшам; автоматически распознаётся в `formal_audit.rs` (`contains("anchor")`) |
| `SocDecisionChain` | `VIRT LINK` | `(Step(A):{&SocCriterion}, Requires(B):{&SocCriterion})` | **Транзитивное замыкание** шагов принятия решения (2 рекурсивные клаузы VR-движка): раскрывает всю цепочку предпосылок от итогового шага до базового критерия риска |
| `SocFaithfulness` | `REAL LINK` | `(Claim:{&SocClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])` | Реестр проверок Оси 2 (`Source Faithfulness`); автоматически собирается в `formal_audit.rs` благодаря суффиксу `*Faithfulness` и 7 аргументам |
| `RuleSocIndepCaseReview` | `RULE` | `SocFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud)` | **Активный инвариант независимого кейс-ревью:** транзакционно запрещает самопроверку соцработником или AI-ассистентом (`Author != Auditor`) |

#### Как вычисляется транзитивная цепочка `SocDecisionChain` (`VIRT`)

```abrial
SocDecisionChain:LINK(Step(A):{&SocCriterion}, Requires(B):{&SocCriterion})
SocDecisionChain(A, B) :- SocDecisionStep(A, B, P, S).
SocDecisionChain(A, C) :- SocDecisionStep(A, B, P, S), SocDecisionChain(B, C).
```

На трёх прямых шагах `SocDecisionStep` рекурсивный движок Abrial (с табуляцией неподвижной точки и трассировкой `DerivationNode`) выводит **6 строк** `SocDecisionChain(Step, Requires)`:

| # | Выведенная пара `Step -> Requires` | Тип пути | Опорные шаги и их статусы | `independent_of_axioms` |
|---|---|---|---|---|
| 1 | `Crit_PersonalBudget -> Crit_NightRisk` | Прямой (`1 hop`) | `StatutoryBase` (`human_verified`) | **`true`** (полностью доказан в ядре) |
| 2 | `Crit_EmployerReadiness -> Crit_PersonalBudget` | Прямой (`1 hop`) | `RegionalGuideline` (`megatheorem`) | `false` (`1` `@[megatheorem]`) |
| 3 | `Crit_DeadlineCheck -> Crit_EmployerReadiness` | Прямой (`1 hop`) | `DraftChecklist` (`mentioned`) | `false` (`1` `unverified`) |
| 4 | `Crit_EmployerReadiness -> Crit_NightRisk` | Транзитивный (`2 hops`) | `RegionalGuideline` (`megatheorem`) + `StatutoryBase` (`human_verified`) | `false` (`1` `@[megatheorem]`) |
| 5 | `Crit_DeadlineCheck -> Crit_PersonalBudget` | Транзитивный (`2 hops`) | `DraftChecklist` (`mentioned`) + `RegionalGuideline` (`megatheorem`) | `false` (`1` `@[megatheorem]` + `1` `unverified`) |
| 6 | `Crit_DeadlineCheck -> Crit_NightRisk` | Транзитивный (`3 hops`) | `DraftChecklist` (`mentioned`) + `RegionalGuideline` (`megatheorem`) + `StatutoryBase` (`human_verified`) | `false` (`1` `@[megatheorem]` + `1` `unverified`) |

Таким образом, аудит аксиом наглядно показывает, что хотя базовая связка `Crit_PersonalBudget -> Crit_NightRisk` полностью подтверждена (`human_verified`), верхняя часть цепочки от `Crit_DeadlineCheck` до `Crit_NightRisk` **не может считаться окончательно доказанной**, пока не сняты допущение `@[megatheorem]` и черновой статус `mentioned`.

---

### 2.4. Схема цепочки оценки рисков и принятия решения (Mermaid)

```mermaid
flowchart TD
  CASE["SocCase_Demo_Assist24\n(Синтетический ID кейса, 0 PII)"]

  CASE -->|"SocAssesses [mentioned]"| C4["Crit_DeadlineCheck\nЧерновая заметка сроков\n(ждёт детерминированный календарь)"]
  CASE -->|"SocAssesses [@megatheorem]"| C3["Crit_EmployerReadiness\nГотовность модели работодателя\n(региональное допущение)"]
  CASE -->|"SocAssesses [human_verified]"| C2["Crit_PersonalBudget\nПраво на персональный бюджет\n(подтверждено)"]
  CASE -->|"SocAssesses [human_verified]"| C1["Crit_NightRisk\nПротокол ночного наблюдения\n(подтверждено)"]

  C4 -->|"SocDecisionStep: DraftChecklist [mentioned]"| C3
  C3 -->|"SocDecisionStep: RegionalGuideline [megatheorem]"| C2
  C2 -->|"SocDecisionStep: StatutoryBase [human_verified]"| C1

  C4 -.->|"SocDecisionChain (VIRT, 3 шага)\nзависит от megatheorem + mentioned"| C1
  C3 -.->|"SocDecisionChain (VIRT, 2 шага)\nзависит от megatheorem"| C1

  A1["SocAnchor: social_policy_manual.pdf#sec-3.1-night\n(v1, hash c3e6a123)"] --> C1
  A2["SocAnchor: social_policy_manual.pdf#sec-4.2-budget\n(v1, hash d4f7b234)"] --> C2

  subgraph AXIS2["Ось 2: Source Faithfulness и контроль независимости"]
    CL1["SocClaim_Eligibility\nverdict: aligned_human_verified\nsec-4.2-budget"]
    CL2["SocClaim_RegionalGap\nverdict: specialized_case\nsec-5.1-regional"]
    RULE{"RuleSocIndepCaseReview\nNE(Author, Auditor)"}
    OK["COMMIT: social_ai_assistant != caseworker_maria"]
    RB["ROLLBACK: social_ai_assistant == social_ai_assistant\n(TestSocIndepReviewRollback)"]

    CL1 --> RULE
    CL2 --> RULE
    RULE -->|"Разные акторы"| OK
    RULE -->|"Самопроверка"| RB
  end
```

---

### 2.5. Полный DDL картриджа и разбор встроенных тестов `:TEST(...)`

Ниже приведён точный, немодифицированный Abrial DDL из `backend/crates/abrial-core/src/cartridge.rs` (строки 1869–1908):

```abrial
SocCase:CLASS()
SocCriterion:CLASS()
SocPolicyNorm:CLASS()
SocClaim:CLASS()
SocCase_Demo_Assist24:SocCase
Crit_NightRisk:SocCriterion
Crit_PersonalBudget:SocCriterion
Crit_EmployerReadiness:SocCriterion
Crit_DeadlineCheck:SocCriterion
Policy_StatutoryBase:SocPolicyNorm
Policy_RegionalGuideline:SocPolicyNorm
SocClaim_Eligibility:SocClaim
SocClaim_RegionalGap:SocClaim
SocAssesses:LINK(Case:{&SocCase}, Crit:{&SocCriterion}, Evidence:[STR], Status:[STR])
SocDecisionStep:LINK(From:{&SocCriterion}, To:{&SocCriterion}, PolicyRef:[STR], Status:[STR])
SocAnchor:LINK(Case:{&SocCase}, Crit:{&SocCriterion}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])
SocDecisionChain:LINK(Step(A):{&SocCriterion}, Requires(B):{&SocCriterion})
SocDecisionChain(A, B) :- SocDecisionStep(A, B, P, S).
SocDecisionChain(A, C) :- SocDecisionStep(A, B, P, S), SocDecisionChain(B, C).
SocFaithfulness:LINK(Claim:{&SocClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleSocIndepCaseReview:RULE(SocFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
SocAssesses(SocCase_Demo_Assist24, Crit_NightRisk, "Verified night supervision protocol", "human_verified")
SocAssesses(SocCase_Demo_Assist24, Crit_PersonalBudget, "Verified statutory budget eligibility", "human_verified")
SocAssesses(SocCase_Demo_Assist24, Crit_EmployerReadiness, "Assumed employer-model readiness prerequisite", "megatheorem")
SocAssesses(SocCase_Demo_Assist24, Crit_DeadlineCheck, "Draft calendar note awaiting deterministic deadline tool", "mentioned")
SocDecisionStep(Crit_PersonalBudget, Crit_NightRisk, "StatutoryBase", "human_verified")
SocDecisionStep(Crit_EmployerReadiness, Crit_PersonalBudget, "RegionalGuideline", "megatheorem")
SocDecisionStep(Crit_DeadlineCheck, Crit_EmployerReadiness, "DraftChecklist", "mentioned")
SocAnchor(SocCase_Demo_Assist24, Crit_NightRisk, "social_policy_manual.pdf", "sec-3.1-night", "v1", "c3e6a123")
SocAnchor(SocCase_Demo_Assist24, Crit_PersonalBudget, "social_policy_manual.pdf", "sec-4.2-budget", "v1", "d4f7b234")
SocFaithfulness(SocClaim_Eligibility, "social_policy_manual.pdf", "sec-4.2-budget", "social_ai_assistant", "caseworker_maria", "aligned_human_verified", "Formal decision criteria align with statutory eligibility handbook section 4.2.")
SocFaithfulness(SocClaim_RegionalGap, "social_policy_manual.pdf", "sec-5.1-regional", "social_ai_assistant", "caseworker_maria", "specialized_case", "Formalization reflects single regional ordinance; verify cross-state portability before case decision.")
TestSocDecisionChain:TEST(
  EXPECT(SocDecisionChain(Crit_DeadlineCheck, Crit_NightRisk)),
  EXPECT(SocDecisionChain(Crit_EmployerReadiness, Crit_NightRisk))
)
TestSocIndepReviewRollback:TEST(
  ASSERT(SocFaithfulness(SocClaim_Eligibility, "social_policy_manual.pdf", "sec-4.2", "social_ai_assistant", "social_ai_assistant", "aligned_human_verified", "Self-review invalid")),
  EXPECT_ROLLBACK
)
```

#### Встроенные тесты `:TEST(...)` (выполняются на изолированных клонах KB)

1. **`TestSocDecisionChain`** — проверяет корректность рекурсивного вывода `SocDecisionChain` (`VIRT`):
   - `EXPECT(SocDecisionChain(Crit_DeadlineCheck, Crit_NightRisk))` — подтверждает 3-шаговую достижимость от проверки сроков до базового протокола ночного наблюдения;
   - `EXPECT(SocDecisionChain(Crit_EmployerReadiness, Crit_NightRisk))` — подтверждает 2-шаговую достижимость от готовности к модели работодателя до базового протокола ночного наблюдения.
2. **`TestSocIndepReviewRollback`** — проверяет срабатывание активного защитного правила `RuleSocIndepCaseReview`:
   - `ASSERT(SocFaithfulness(SocClaim_Eligibility, ..., "social_ai_assistant", "social_ai_assistant", "aligned_human_verified", "Self-review invalid"))` — моделирует попытку AI-ассистента подписать собственную формализацию;
   - `EXPECT_ROLLBACK` — тест считается пройденным **только если** ядро Abrial откатило транзакцию.

#### Встроенные типовые запросы и подсказка Dialog4

- **`sample_queries`**:
  - `SocDecisionChain(A, B)`
  - `SocAssesses(C, Crit, Ev, St)`
  - `SocFaithfulness(C, F, A, Auth, Aud, V, N)`
- **`sample_dialog4_prompts`**:
  - `SAY Verify social policy decision chain from Crit_DeadlineCheck to Crit_NightRisk and review @[megatheorem] employer readiness assumption.`

---

### 2.6. Точный расчёт двухосевого аудита на встроенных данных

После установки `social-work-audit` функция `Network::audit_axiom_footprint` (`formal_audit.rs:586-806`) формирует два режима отчёта:

| Метрика отчёта `FormalAuditReport` | Полный аудит базы (`scope_expr = None`) | Аудит по цепочке (`scope_expr = "SocDecisionChain(A, B)"`) |
|---|---|---|
| `kernel_valid` / `stratified` | `true` / `true` | `true` / `true` |
| `tests_passed` / `tests_total` | `2` / `2` | `2` / `2` |
| `kernel_status` (Ось 1) | `KERNEL_VALID_WITH_AXIOMS` | `KERNEL_VALID_WITH_AXIOMS` |
| `source_faithfulness_status` (Ось 2) | `PARTIAL_OR_DISCREPANCY` | `PARTIAL_OR_DISCREPANCY` |
| `overall_verdict` | `KERNEL_VALID_WITH_AXIOMS \| PARTIAL_OR_DISCREPANCY` | `KERNEL_VALID_WITH_AXIOMS \| PARTIAL_OR_DISCREPANCY` |
| `total_facts_audited` | `7` (`4 SocAssesses` + `3 SocDecisionStep`; `*Anchor` и `*Faithfulness` вынесены из списка фактов Оси 1) | `3` (уникальные опорные листья `SocDecisionStep` по 6 выведенным строкам `derived_claims`) |
| `proven_facts_count` (`human_verified`) | `3` | `1` (`Crit_PersonalBudget -> Crit_NightRisk`) |
| `megatheorem_axioms_count` (`megatheorem`) | `2` | `1` (`Crit_EmployerReadiness -> Crit_PersonalBudget`) |
| `unverified_leaves_count` (`mentioned`) | `2` | `1` (`Crit_DeadlineCheck -> Crit_EmployerReadiness`) |
| `stale_leaves_count` / `refuted_leaves_count` | `0` / `0` | `0` / `0` |
| `aligned_claims_count` (Ось 2) | `1` (`SocClaim_Eligibility`) | `1` (`SocClaim_Eligibility`) |
| `discrepancy_count` (Ось 2) | `1` (`SocClaim_RegionalGap`, `specialized_case`) | `1` (`SocClaim_RegionalGap`, `specialized_case`) |

---

## Часть III. Пошаговый практикум

### 3.1. Установка в Web UI (`/cartridges`) и запуск конвейера `social-work-4stage-audit`

Откройте веб-интерфейс Abrial (по умолчанию `http://localhost:3000/cartridges`), выберите или создайте рабочее пространство (Workspace) в шапке и выполните следующие шаги:

#### Шаг 1. Установка подписанного картриджа
1. Перейдите на вкладку **«Предметные картриджи (8)»** (`CartridgeIngestWorkbench`).
2. Найдите карточку **`social-work-audit`** (*Social Work & Policy Compliance Decision-Chain Audit*, `v1.0.0`, подпись `abrial_official` Ed25519).
3. Нажмите **«Dry-Run»** для безопасной проверки на изолированном клоне, затем **«Установить»**.
4. Убедитесь в отчёте установки: `ed25519_verified: true`, загружены классы/связи/факты, тесты `:TEST` **`2/2 PASS`** (`TestSocDecisionChain` и `TestSocIndepReviewRollback`).

#### Шаг 2. Запуск 4-стадийного макро-конвейера `social-work-4stage-audit`
1. Перейдите на вкладку **«Pipeline Macro (4 Stages)»** (`PipelineMacroPanel`).
2. Выберите пресет **`social-work-4stage-audit`** (*«Социальная работа и защита: Протокол оценки рисков → Цепочка решений → Lean 4 → Abris Macro»*, определён в `backend/crates/abrial-macro/src/pipeline.rs:1745-1804`) и нажмите запуск (доступны режимы `Dry-Run` и `Применить к KB`).
3. Конвейер последовательно выполняет **5 шагов**:

| Шаг | Метка стадии | Операция (`op`) | Что делает в базе знаний |
|---|---|---|---|
| `s1` | `Стадия 1 · Картридж` | `install_cartridge` | Устанавливает Ed25519-подписанный `social-work-audit` и прогоняет 2 встроенных `:TEST` |
| `s2` | `Стадия 2 · Axiom Audit` | `formal_axiom_audit` | Проводит двухосевой аудит `SocDecisionChain(A, B)` (`open_scan: true`, `include_lean4: true`) и экспортирует Lean 4 без `sorry` + `formalization.yaml` (возвращает статус `warn`, так как в следе есть `@[megatheorem]`, `mentioned` и `specialized_case`) |
| `s3` | `Стадия 3 · Матрица` | `matrix_project_verify` | Проецирует обратимую Матрицу `SocCriterion × SocCriterion` (`include_derived: true`) и проверяет 5 инвариантов (`reversible_ok`, `unique_ids_ok`, `unique_anchors_ok`, `paths_compatible_ok`, `independent_review_ok`) + честный знаменатель |
| `s4` | `Стадия 4 · Граф решений` | `graph_query_trace` | Трассирует все 6 цепочек `SocDecisionChain(Step, Requires)` |
| `s5` | `Стадия 5 · Abris Macro` | `eval_abris_macro` | Сохраняет макрос `SocialWorkAuditPassport` в БД и генерирует единый паспорт `Social Protection Decision-Chain Passport (Zero-PII Draft)` в Markdown и zero-CDN HTML5 с SHA-256 дайджестом |

#### Шаг 3. Интерактивный аудит на вкладках «Formal Audit & Lean 4» и «A2UI 1.0 (Agent UI)»
1. На вкладке **«Formal Audit & Lean 4»** (`FormalAuditPanel`):
   - Введите выражение `SocDecisionChain(A, B)` (или оставьте поле пустым для аудита всей базы) и нажмите запуск аудита;
   - Изучите карточку Оси 1 (`KERNEL_VALID_WITH_AXIOMS`), список аксиом `@[megatheorem]` / `mentioned` и карточку Оси 2 (`PARTIAL_OR_DISCREPANCY` с заметкой `specialized_case`);
   - Протестируйте форму проверки верности: при попытке указать одинаковые `author_id` и `auditor_id` ядро вернёт откат `RuleFormalIndepAuditor`; при разных ID (`social_ai_assistant` и `supervisor_elena`) запись успешно зафиксируется;
   - Нажмите экспорт **Lean 4 (`.lean`) + `formalization.yaml`** (с опциональной локальной парольной фразой Ed25519).
2. На вкладке **«A2UI 1.0 (Agent UI)»** (`A2uiRendererPanel`):
   - Выберите поверхность `formal_audit` (виджеты `AxiomFootprintGauge`, `RuleDryRunIndicator`, `HumanSignatureGate`) или `entity_form` с классом `SocCriterion` (виджет `MatrixCoverageBar`);
   - В инспекторе переключитесь на вкладку **`redaction`**, чтобы убедиться, что `/secrets/*` заменены на `"[REDACTED_HOST_ONLY]"` в `redactedAgentDataModel`;
   - Запустите живой dry-run (`abrial.dryRunFact`) и проверьте, что попытка вызова `abrial.recordHumanFaithfulness` или `abrial.acceptL3Canon` от имени `agent` мгновенно блокируется с HTTP `403` / `INVALID_FUNCTION_CALL`.
3. На вкладке **«Ингест документов»**:
   - При загрузке нового регламента `.md`/`.txt`/`.csv`/`.json` (например, обновлённой инструкции по ночному сопровождению `v2`) выберите режим `draft_l2` и включите `check_anchor_impact`: при изменении текста секции ядро автоматически обнаружит дрейф SHA-256 якоря `SourceAnchor` и пометит зависимые факты как `stale`.

---

### 3.2. Работа через CLI (`abrial`): конвейер, аудит аксиом, Lean 4, A2UI 1.0 и Ed25519

Все команды ниже соответствуют точным сигнатурам `backend/crates/abrial-cli/src/main.rs`.

#### 1. Запуск 4-стадийного конвейера и сохранение базы `.ab`
```bash
# Список встроенных конвейеров (включая social-work-4stage-audit)
abrial pipeline list

# Выполнение social-work-4stage-audit с выгрузкой Markdown, HTML5 и .ab базы
abrial pipeline run social-work-4stage-audit \
  --out-md=social_audit_report.md \
  --out-html=social_audit_report.html \
  --out-ab=social_work_kb.ab
```

#### 2. Проверка тестов, графа решений и 5 инвариантов Матрицы
```bash
# Проверка встроенных :TEST(...) (TestSocDecisionChain + TestSocIndepReviewRollback)
abrial test social_work_kb.ab --run-rules

# Трассировка транзитивной цепочки SocDecisionChain(Step, Requires)
abrial query social_work_kb.ab "SocDecisionChain(Step, Requires)" --trace --open-scan

# Проверка обратимости Граф <-> Матрица и честного знаменателя по SocCriterion x SocCriterion
abrial matrix check social_work_kb.ab --row-class=SocCriterion --col-class=SocCriterion
```

#### 3. Двухосевой формальный аудит (`abrial formal audit`)
```bash
# Полный аудит базы (все 7 фактов оценки/шагов + 2 записи SocFaithfulness)
abrial formal audit social_work_kb.ab

# Точечный аудит аксиом по цепочке решений в формате JSON
abrial formal audit social_work_kb.ab --expr="SocDecisionChain(A, B)" --json
```

Пример текстового вывода `abrial formal audit social_work_kb.ab`:
```text
=== Stage 17 Formal Audit (Dual-Axis) ===
  Verdict:        KERNEL_VALID_WITH_AXIOMS | PARTIAL_OR_DISCREPANCY
  Axis 1 Kernel:  KERNEL_VALID_WITH_AXIOMS (tests=2/2, stratified=true)
  Axis 2 Source:  PARTIAL_OR_DISCREPANCY (aligned=1, discrepancies=1)
  Footprint:      proven=3, @[megatheorem]=2, unverified=2, stale=0, refuted=0
  AXIOM [megatheorem_axiom] megatheorem_SocAssesses_<fid> :: SocAssesses(SocCase_Demo_Assist24, Crit_EmployerReadiness, "Assumed employer-model readiness prerequisite", "megatheorem")
  AXIOM [unverified_leaf] megatheorem_SocAssesses_<fid> :: SocAssesses(SocCase_Demo_Assist24, Crit_DeadlineCheck, "Draft calendar note awaiting deterministic deadline tool", "mentioned")
  AXIOM [megatheorem_axiom] megatheorem_SocDecisionStep_<fid> :: SocDecisionStep(Crit_EmployerReadiness, Crit_PersonalBudget, "RegionalGuideline", "megatheorem")
  AXIOM [unverified_leaf] megatheorem_SocDecisionStep_<fid> :: SocDecisionStep(Crit_DeadlineCheck, Crit_EmployerReadiness, "DraftChecklist", "mentioned")
  DISCREPANCY [specialized_case] SocClaim_RegionalGap (social_policy_manual.pdf#sec-5.1-regional) auditor=caseworker_maria: Formalization reflects single regional ordinance; verify cross-state portability before case decision.
```

#### 4. Экспорт в Lean 4 без `sorry` + `formalization.yaml` с Ed25519-подписью
```bash
abrial formal export-lean4 social_work_kb.ab \
  --out-lean=SocialWorkAudit.lean \
  --out-yaml=formalization.yaml \
  --signer=caseworker_maria \
  --passphrase=local-demo-passphrase
```

Структура генерируемого модуля `SocialWorkAudit.lean` (строго без `sorry`, формируется `Network::export_lean4_bundle` в `formal_audit.rs:810-1021`):
```lean4
/-
  Auto-formalized from Abrial Semantic Active Database workspace `social_work_kb` (rev #0)
  Axis 1 (Kernel):       KERNEL_VALID_WITH_AXIOMS
  Axis 2 (Faithfulness): PARTIAL_OR_DISCREPANCY
  Guarantee boundary:    Proof-complete module (no unfinished proof holes). Any unverified/
                         megatheorem leaf is explicitly declared as a Lean `axiom` so `#print axioms`
                         and `lake exe axioms` expose every unproved dependency.
-/

namespace Abrial_social_work_kb

inductive SocCase : Type where
  | SocCase_Demo_Assist24 : SocCase
  deriving DecidableEq, Repr

inductive SocCriterion : Type where
  | Crit_DeadlineCheck : SocCriterion
  | Crit_EmployerReadiness : SocCriterion
  | Crit_NightRisk : SocCriterion
  | Crit_PersonalBudget : SocCriterion
  deriving DecidableEq, Repr

-- Abrial REAL LINK `SocDecisionStep`
opaque SocDecisionStep : SocCriterion → SocCriterion → String → String → Prop

-- Abrial VIRT LINK `SocDecisionChain`
opaque SocDecisionChain : SocCriterion → SocCriterion → Prop

-- [verified: human_verified]
axiom verified_fact_SocDecisionStep_5 :
  SocDecisionStep SocCriterion.Crit_PersonalBudget SocCriterion.Crit_NightRisk "StatutoryBase" "human_verified"
-- @[megatheorem] foundation=megatheorem_axiom status=megatheorem
axiom megatheorem_SocDecisionStep_6 :
  SocDecisionStep SocCriterion.Crit_EmployerReadiness SocCriterion.Crit_PersonalBudget "RegionalGuideline" "megatheorem"
-- @[megatheorem] foundation=unverified_leaf status=mentioned
axiom megatheorem_SocDecisionStep_7 :
  SocDecisionStep SocCriterion.Crit_DeadlineCheck SocCriterion.Crit_EmployerReadiness "DraftChecklist" "mentioned"

-- Active Abrial RULE `RuleSocIndepCaseReview` (priority=0, enabled=true)
def invariant_RuleSocIndepCaseReview_enabled : Bool := true

/-- Proof-complete kernel witness confirming clean Lean 4 module compilation. -/
theorem abrial_export_well_formed : True := trivial

#print axioms abrial_export_well_formed
#print axioms megatheorem_SocDecisionStep_6
#print axioms megatheorem_SocDecisionStep_7

end Abrial_social_work_kb
```

Структура генерируемого манифеста `formalization.yaml` (`formal_audit.rs:1024-1094`):
```yaml
schema: abrial-formalization-v1
workspace_id: "social_work_kb"
module: "Abrial_social_work_kb"
revision: 0
lean_version: "4.14.0"
paperlib_compatible: true
no_sorry: true
lean_sha256: "<sha256-hex>"
dual_axis_verdict:
  kernel_valid: true
  kernel_status: "KERNEL_VALID_WITH_AXIOMS"
  source_faithfulness_status: "PARTIAL_OR_DISCREPANCY"
  tests: "2/2"
axiom_footprint:
  proven_facts: 3
  megatheorem_axioms: 2
  unverified_leaves: 2
  stale_leaves: 0
  dependencies:
    - lean_axiom: "megatheorem_SocAssesses_<fid>"
      foundation: "megatheorem_axiom"
      status: "megatheorem"
      fact: "SocAssesses(SocCase_Demo_Assist24, Crit_EmployerReadiness, \"Assumed employer-model readiness prerequisite\", \"megatheorem\")"
    - lean_axiom: "megatheorem_SocAssesses_<fid>"
      foundation: "unverified_leaf"
      status: "mentioned"
      fact: "SocAssesses(SocCase_Demo_Assist24, Crit_DeadlineCheck, \"Draft calendar note awaiting deterministic deadline tool\", \"mentioned\")"
    - lean_axiom: "megatheorem_SocDecisionStep_<fid>"
      foundation: "megatheorem_axiom"
      status: "megatheorem"
      fact: "SocDecisionStep(Crit_EmployerReadiness, Crit_PersonalBudget, \"RegionalGuideline\", \"megatheorem\")"
    - lean_axiom: "megatheorem_SocDecisionStep_<fid>"
      foundation: "unverified_leaf"
      status: "mentioned"
      fact: "SocDecisionStep(Crit_DeadlineCheck, Crit_EmployerReadiness, \"DraftChecklist\", \"mentioned\")"
discrepancy_notes:
  - claim: "SocClaim_RegionalGap"
    verdict: "specialized_case"
    source: "social_policy_manual.pdf#sec-5.1-regional"
    auditor: "caseworker_maria"
    note: "Formalization reflects single regional ordinance; verify cross-state portability before case decision."
```

#### 5. Компиляция и валидация поверхностей Google A2UI 1.0 (`abrial a2ui`)
```bash
# Список зарегистрированных каталогов и политик allowedCallers
abrial a2ui catalogs

# Генерация подписанной A2UI 1.0 поверхности для формального аудита соцзащиты
abrial a2ui render social_work_kb.ab \
  --surface=formal_audit \
  --signer=abrial_kernel \
  --passphrase=a2ui-seal-v1 \
  --out=social_formal.a2ui.json

# Генерация автоформы с MatrixCoverageBar по классу SocCriterion
abrial a2ui render social_work_kb.ab \
  --surface=entity_form \
  --class=SocCriterion \
  --out=social_criterion_form.a2ui.json

# Проверка потока сообщений (каталоги, отсутствие XSS/JSX, допустимость вызовов)
abrial a2ui validate social_formal.a2ui.json --caller=renderer --json
```

#### 6. Экспорт и криптографическая верификация картриджа с Ed25519
```bash
# Генерация ключевой пары RFC 8032 Ed25519 (seed_hex хранить строго локально!)
abrial trust keygen --passphrase="soc_steward:local-secret-demo"

# Экспорт базы в переносимый подписанный пакет abrial-cartridge-v1
abrial cartridge export social_work_kb.ab \
  --id=social-work-custom \
  --name="Social Protection Audit Pack" \
  --domain=social_work \
  --signer=soc_steward \
  --passphrase=local-secret-demo \
  --out=social-work-custom.cartridge.json

# Проверка целостности SHA-256 и подписи Ed25519
abrial cartridge verify social-work-custom.cartridge.json --json
```

---

### 3.3. Точные вызовы REST API и матрица безопасности Google A2UI 1.0

Все эндпоинты ниже проверены по `backend/crates/abrial-server/src/router.rs` и обработчикам `stage14c.rs`, `stage16.rs`, `stage17.rs`, `stage18.rs`. Предполагается запущенный сервер `http://localhost:8080` и рабочее пространство `{id}` (например, `soc-demo`).

#### 1. Установка картриджа и запуск 4-стадийного конвейера
```bash
# Просмотр каталога встроенных картриджей
curl -s http://localhost:8080/api/v1/cartridges/catalog

# Dry-Run установки social-work-audit (без изменения KB)
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/cartridges/install \
  -H "Content-Type: application/json" \
  -d '{"cartridge_id":"social-work-audit","run_rules":true,"dry_run":true}'

# Установка картриджа в рабочее пространство
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/cartridges/install \
  -H "Content-Type: application/json" \
  -d '{"cartridge_id":"social-work-audit","run_rules":true,"dry_run":false}'

# Запуск встроенного 4-стадийного конвейера social-work-4stage-audit
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/pipeline/run \
  -H "Content-Type: application/json" \
  -d '{"pipeline_id":"social-work-4stage-audit","dry_run":false}'
```

#### 2. Двухосевой формальный аудит, независимая проверка и экспорт Lean 4
```bash
# Ось 1 + Ось 2 по цепочке SocDecisionChain(A, B)
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/formal/audit \
  -H "Content-Type: application/json" \
  -d '{"expr":"SocDecisionChain(A, B)","open_scan":true}'

# Фиксация независимой проверки соответствия первоисточнику (201 Created; author_id != auditor_id)
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/formal/faithfulness \
  -H "Content-Type: application/json" \
  -d '{
    "claim_id": "SocClaim_DeadlineTool",
    "source_file": "social_policy_manual.pdf",
    "source_anchor": "sec-6.2-deadlines",
    "author_id": "social_ai_assistant",
    "auditor_id": "supervisor_elena",
    "verdict": "dropped_condition",
    "note": "Черновик не учитывает перенос срока на следующий рабочий день; требуется детерминированный расчёт."
  }'

# Экспорт Lean 4 (.lean) и formalization.yaml (format=json|lean|yaml)
curl -s "http://localhost:8080/api/v1/kb/soc-demo/formal/export-lean4?format=yaml"
curl -s "http://localhost:8080/api/v1/kb/soc-demo/formal/export-lean4?format=json&signer_id=supervisor_elena"
```
*(Если в `POST /api/v1/kb/soc-demo/formal/faithfulness` передать одинаковые `author_id` и `auditor_id`, активное правило `RuleFormalIndepAuditor` выполнит откат транзакции и вернёт ошибку нарушения инварианта.)*

#### 3. Поверхности Google A2UI 1.0, Redaction и демонстрация `INVALID_FUNCTION_CALL`

**Генерация поверхности `formal_audit` и проверка `[REDACTED_HOST_ONLY]`:**
```bash
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/a2ui/surface \
  -H "Content-Type: application/json" \
  -d '{
    "preset": "formal_audit",
    "signer_id": "abrial_kernel",
    "signing_passphrase": "a2ui-seal-v1"
  }'
```
В ответе поле `mimeType` равно `"application/a2ui+json"`, `protocolVersion` равно `"1.0"`, а в поле `redactedAgentDataModel` (безопасная проекция для LLM-агента) узел `secrets` автоматически отредактирован:
```json
{
  "secrets": "[REDACTED_HOST_ONLY]"
}
```
*(Для получения чистого потока сообщений с заголовком `Content-Type: application/a2ui+json; charset=utf-8` передайте `?mime=a2ui` или заголовок `Accept: application/a2ui+json`.)*

**Демонстрация 1 — Блокировка попытки LLM-агента утвердить человеческую проверку (`HTTP 403` / `INVALID_FUNCTION_CALL`):**
```bash
curl -i -s -X POST http://localhost:8080/api/v1/kb/soc-demo/a2ui/rpc \
  -H "Content-Type: application/json" \
  -d '{
    "version": "1.0",
    "caller": "agent",
    "callAgentFunction": {
      "surfaceId": "abrial-soc-demo-formal_audit",
      "callId": "atk-soc-01",
      "@catalogId": "abrial.semantic",
      "name": "abrial.recordHumanFaithfulness",
      "userActivated": false,
      "arguments": {
        "claim_id": "SocClaim_RegionalGap",
        "source_file": "social_policy_manual.pdf",
        "source_anchor": "sec-5.1-regional",
        "author_id": "social_ai_assistant",
        "auditor_id": "caseworker_maria",
        "verdict": "aligned_human_verified",
        "note": "Autonomous agent bypass attempt"
      }
    }
  }'
```
Ожидаемый ответ сервера (`stage18.rs:191-201`) — **HTTP `403 Forbidden`**:
```json
{
  "revision": 2,
  "ok": false,
  "error_code": "INVALID_FUNCTION_CALL",
  "envelope": {
    "version": "1.0",
    "agentFunctionResponse": {
      "surfaceId": "abrial-soc-demo-formal_audit",
      "callId": "atk-soc-01",
      "ok": false,
      "error": {
        "code": "INVALID_FUNCTION_CALL",
        "message": "Caller 'agent' is not permitted to invoke 'abrial.recordHumanFaithfulness' (allowedCallers=rendererOnly)."
      }
    }
  }
}
```
Даже если вызов придёт с `caller: "renderer"`, но с `"userActivated": false`, функция с `requiresUserActivation: true` всё равно будет заблокирована с `INVALID_FUNCTION_CALL` (`a2ui.rs:1248-1258`).

**Демонстрация 2 — Легитимный dry-run проверки самоподписи (доступен и агенту, и рендереру без мутации KB):**
```bash
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/a2ui/rpc \
  -H "Content-Type: application/json" \
  -d '{
    "version": "1.0",
    "caller": "renderer",
    "callAgentFunction": {
      "surfaceId": "abrial-soc-demo-overview",
      "callId": "dry-soc-02",
      "@catalogId": "abrial.semantic",
      "name": "abrial.dryRunFact",
      "arguments": {
        "ddl": "SocFaithfulness(SocClaim_Eligibility, \"social_policy_manual.pdf\", \"sec-4.2\", \"social_ai_assistant\", \"social_ai_assistant\", \"aligned_human_verified\", \"Self-review\")"
      }
    }
  }'
```
Ядро прогонит факт на изолированном клоне сети, зафиксирует нарушение `RuleSocIndepCaseReview` и вернёт `"dry_run_ok": false, "status": "rollback"` с обновлением индикатора `RuleDryRunIndicator` (`/dryRun`), не затрагивая основную KB.

**Демонстрация 3 — Легитимная запись независимой проверки человеком (`renderer` + `userActivated: true`):**
```bash
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/a2ui/rpc \
  -H "Content-Type: application/json" \
  -d '{
    "version": "1.0",
    "caller": "renderer",
    "callAgentFunction": {
      "surfaceId": "abrial-soc-demo-formal_audit",
      "callId": "hum-soc-03",
      "@catalogId": "abrial.semantic",
      "name": "abrial.recordHumanFaithfulness",
      "userActivated": true,
      "arguments": {
        "claim_id": "SocClaim_RegionalPortability",
        "source_file": "social_policy_manual.pdf",
        "source_anchor": "sec-5.1-regional",
        "author_id": "social_ai_assistant",
        "auditor_id": "supervisor_elena",
        "verdict": "aligned_human_verified",
        "note": "Межрегиональная применимость перепроверена вручную супервизором."
      }
    }
  }'
```

#### 4. Полная матрица безопасности функций Google A2UI 1.0 (`a2ui.rs:177-390`)

| Каталог | Функция | `allowedCallers` | `requiresUserActivation` | `mutatesKb` | `hostOnlySecrets` | Роль в протоколе социальной защиты |
|---|---|---|---|---|---|---|
| `a2ui.basic` | `formatDate` | `rendererOnly` | `false` | `false` | `false` | Локальное форматирование временных меток в UI (не используется для юридического расчёта сроков!) |
| `a2ui.basic` | `copyToClipboard` | `rendererOnly` | `true` | `false` | `false` | Копирование обезличенного отчёта по явному клику пользователя |
| `a2ui.basic` | `openUrl` | `rendererOnly` | `true` | `false` | `false` | Открытие ссылки на официальный нормативный источник только по жесту человека |
| `abrial.semantic` | `abrial.queryKb` | `rendererOrAgent` | `false` | `false` | `false` | Выполнение запросов `SocDecisionChain`, `SocAssesses`, `SocFaithfulness` без раунд-трипа в LLM |
| `abrial.semantic` | `abrial.dryRunFact` | `rendererOrAgent` | `false` | `false` | `false` | Изолированная проверка кандидата факта против `RuleSocIndepCaseReview` и других правил |
| `abrial.semantic` | `abrial.auditAxioms` | `rendererOrAgent` | `false` | `false` | `false` | Запуск двухосевого аудита (след `@[megatheorem]` / `mentioned` × `Source Faithfulness`) |
| `abrial.semantic` | `abrial.validateFaithfulness` | `rendererOrAgent` | `false` | `false` | `false` | Мгновенная предпроверка `author_id != auditor_id` и допустимости вердикта до записи |
| `abrial.semantic` | `abrial.plantL2Draft` | `rendererOrAgent` | `false` | `true` | `false` | Посадка чернового кандидата в **L2 Machine Drafts** (никогда не переводит в канон L3) |
| `abrial.semantic` | `abrial.acceptL3Canon` | **`rendererOnly`** | **`true`** | `true` | **`true`** | Перевод L2-черновика в канон L3 строго независимым Human Guardian; вызов агентом → `403 INVALID_FUNCTION_CALL` |
| `abrial.semantic` | `abrial.recordHumanFaithfulness` | **`rendererOnly`** | **`true`** | `true` | `false` | Запись независимого аудита верности первоисточнику; вызов агентом → `403 INVALID_FUNCTION_CALL` |
| `abrial.semantic` | `abrial.exportSignedLean4` | **`rendererOnly`** | **`true`** | `false` | **`true`** | Экспорт Lean 4 + `formalization.yaml` с хостовой подписью Ed25519; ключ остаётся в `/secrets/*` (`[REDACTED_HOST_ONLY]`) |

---

### 3.4. Создание собственного регионального картриджа социальной защиты (пошагово)

Чтобы адаптировать Abrial под регламенты конкретного региона (например, региональный порядок сопровождения молодёжи, семейной кризисной помощи или распределения персональных бюджетов), выполните 5 шагов.

#### Правила проектирования регионального картриджа
1. **Изолированный префикс `Soc*` (например, `SocReg*`):** гарантирует полную совместимость с базовым `social-work-audit` и другими прикладными модулями в одной KB.
2. **Строгий Zero-PII:** используйте только синтетические ID (`SocRegCase_Synth_01`), ролевые метки специалистов (`supervisor_north`) и обезличенные коды нормативов.
3. **Соглашения именования для автоинтеграции с Этапом 17 (`formal_audit.rs`):**
   - связь якорей называйте с подстрокой `Anchor` и минимум 4 аргументами (`..., File, Anchor, Version, Hash`) — тогда `collect_anchor_lookup` автоматически прикрепит якоря к каждой найденной аксиоме;
   - связь проверок Оси 2 называйте с суффиксом `Faithfulness` и 7 аргументами (`Claim, File, Anchor, Author, Auditor, Verdict, Note`) — тогда `collect_faithfulness_entries` автоматически включит её в расчёт `source_faithfulness_status` и `formalization.yaml`.
4. **Явное разделение статусов:** подтверждённые федеральные/региональные основания → `"human_verified"`; переходные методические допущения → `"megatheorem"`; незавершённые календарные проверки сроков и сырые выписки → `"mentioned"`.
5. **Обязательные `:TEST(...)`:** минимум один позитивный тест на транзитивную `VIRT`-цепочку и минимум один негативный тест `EXPECT_ROLLBACK` на правило независимой супервизии.

#### Шаг 1. Создайте файл `social_regional_protocol.ab`
```abrial
SocRegCase:CLASS()
SocRegCriterion:CLASS()
SocRegPolicyNorm:CLASS()
SocRegClaim:CLASS()

SocRegCase_Synth_01:SocRegCase
RegCrit_SafetyTriage:SocRegCriterion
RegCrit_SupportPlan:SocRegCriterion
RegCrit_LocalBudgetCap:SocRegCriterion
RegCrit_StatutoryDeadline:SocRegCriterion

RegNorm_FederalBase:SocRegPolicyNorm
RegNorm_LandDirective2026:SocRegPolicyNorm

SocRegClaim_PlanAligned:SocRegClaim
SocRegClaim_LandCapScope:SocRegClaim

SocRegAssesses:LINK(Case:{&SocRegCase}, Crit:{&SocRegCriterion}, Evidence:[STR], Status:[STR])
SocRegDecisionStep:LINK(From:{&SocRegCriterion}, To:{&SocRegCriterion}, PolicyRef:[STR], Status:[STR])
SocRegAnchor:LINK(Case:{&SocRegCase}, Crit:{&SocRegCriterion}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])

SocRegDecisionChain:LINK(Step(A):{&SocRegCriterion}, Requires(B):{&SocRegCriterion})
SocRegDecisionChain(A, B) :- SocRegDecisionStep(A, B, P, S).
SocRegDecisionChain(A, C) :- SocRegDecisionStep(A, B, P, S), SocRegDecisionChain(B, C).

SocRegFaithfulness:LINK(Claim:{&SocRegClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleSocRegIndepReview:RULE(SocRegFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))

SocRegAssesses(SocRegCase_Synth_01, RegCrit_SafetyTriage, "Verified non-emergency intake screening (emergency route 112/116117 excluded)", "human_verified")
SocRegAssesses(SocRegCase_Synth_01, RegCrit_SupportPlan, "Verified individual support plan checklist", "human_verified")
SocRegAssesses(SocRegCase_Synth_01, RegCrit_LocalBudgetCap, "Assumed 2026 regional hourly cap pending annual tariff confirmation", "megatheorem")
SocRegAssesses(SocRegCase_Synth_01, RegCrit_StatutoryDeadline, "Draft appeal date awaiting deterministic calendar calculator", "mentioned")

SocRegDecisionStep(RegCrit_SupportPlan, RegCrit_SafetyTriage, "FederalBase", "human_verified")
SocRegDecisionStep(RegCrit_LocalBudgetCap, RegCrit_SupportPlan, "LandDirective2026", "megatheorem")
SocRegDecisionStep(RegCrit_StatutoryDeadline, RegCrit_LocalBudgetCap, "CalendarChecklist", "mentioned")

SocRegAnchor(SocRegCase_Synth_01, RegCrit_SafetyTriage, "land_protocol_2026.md", "sec-1-triage", "v1", "1a2b3c4d")
SocRegAnchor(SocRegCase_Synth_01, RegCrit_SupportPlan, "land_protocol_2026.md", "sec-2-plan", "v1", "5e6f7a8b")

SocRegFaithfulness(SocRegClaim_PlanAligned, "land_protocol_2026.md", "sec-2-plan", "regional_ai_drafter", "supervisor_north", "aligned_human_verified", "Formal support-plan prerequisites match section 2 of the 2026 regional directive.")
SocRegFaithfulness(SocRegClaim_LandCapScope, "land_protocol_2026.md", "sec-4-budget", "regional_ai_drafter", "supervisor_north", "specialized_case", "Tariff cap applies only to Region North; verify local ordinance before cross-region transfer.")

TestSocRegDecisionChain:TEST(
  EXPECT(SocRegDecisionChain(RegCrit_StatutoryDeadline, RegCrit_SafetyTriage)),
  EXPECT(SocRegDecisionChain(RegCrit_LocalBudgetCap, RegCrit_SafetyTriage))
)

TestSocRegIndepReviewRollback:TEST(
  ASSERT(SocRegFaithfulness(SocRegClaim_PlanAligned, "land_protocol_2026.md", "sec-2-plan", "regional_ai_drafter", "regional_ai_drafter", "aligned_human_verified", "Self-review forbidden")),
  EXPECT_ROLLBACK
)
```

#### Шаг 2. Провалидируйте схему, статическую стратификацию, тесты и Матрицу
```bash
abrial check social_regional_protocol.ab --run-rules
abrial analyze social_regional_protocol.ab
abrial test social_regional_protocol.ab --run-rules
abrial matrix check social_regional_protocol.ab --row-class=SocRegCriterion --col-class=SocRegCriterion
```

#### Шаг 3. Проведите двухосевой формальный аудит и экспорт Lean 4
```bash
abrial formal audit social_regional_protocol.ab --expr="SocRegDecisionChain(A, B)"
abrial formal export-lean4 social_regional_protocol.ab \
  --out-lean=SocialRegionalProtocol.lean \
  --out-yaml=formalization.yaml \
  --signer=supervisor_north \
  --passphrase=regional-local-only-secret
```

#### Шаг 4. Соберите и криптографически подпишите картридж (Ed25519)
```bash
abrial cartridge export social_regional_protocol.ab \
  --id=social-work-region-north-2026 \
  --name="Regional Social Protection Protocol 2026 (Region North)" \
  --domain=social_work \
  --signer=supervisor_north \
  --passphrase=regional-local-only-secret \
  --out=social-work-region-north-2026.cartridge.json

# Проверка подписи и SHA-256 пакета (любая правка хотя бы одного символа DDL вызовет ошибку целостности)
abrial cartridge verify social-work-region-north-2026.cartridge.json --json
```

#### Шаг 5. Импортируйте подписанный картридж в рабочее пространство через REST API или Web UI
- **Через Web UI:** откройте `/cartridges` → вкладка **«Предметные картриджи»** → вставьте содержимое `social-work-region-north-2026.cartridge.json` в блок проверки внешнего пакета → выполните верификацию подписи Ed25519 и установку.
- **Через REST API:**
```bash
# 1. Криптографическая проверка пакета на сервере
curl -s -X POST http://localhost:8080/api/v1/cartridges/verify \
  -H "Content-Type: application/json" \
  -d @social-work-region-north-2026.cartridge.json

# 2. Dry-Run и установка (передайте {"pack": <содержимое файла>, "run_rules": true, "dry_run": false})
curl -s -X POST http://localhost:8080/api/v1/kb/soc-demo/cartridges/install \
  -H "Content-Type: application/json" \
  -d @social-work-region-north-2026.cartridge.json
```

---

### Контрольный чек-лист перед использованием регионального картриджа

- [ ] **Zero-PII аудит:** в `.ab`, `.cartridge.json`, `.lean` и `formalization.yaml` отсутствуют реальные ФИО, адреса, даты рождения, IBAN, телефоны, диагнозы и обстоятельства дел (используются только синтетические ID).
- [ ] **Анти-самопроверка:** правило `NE(Auth, Aud)` включено, а встроенный негативный тест `:TEST(... EXPECT_ROLLBACK)` проходит (`PASS`).
- [ ] **Закрытие аксиом до вынесения решения:** все `@[megatheorem]` (региональные допущения) и `mentioned` (черновики) перепроверены специалистом и переведены в `human_verified` / `measured_pass` перед финальным заключением.
- [ ] **Детерминированные сроки:** все календарные сроки рассчитаны внешним детерминированным инструментом с учётом юрисдикции, способа вручения, законодательного и консервативного срока.
- [ ] **Экстренный протокол:** сотрудники обучены приоритету экстренных служб (`112`, `116 117`, местный кризисный центр) при острой кризисной ситуации.
- [ ] **Криптографическая подпись и ручная виза:** картридж подписан ключом Ed25519 (`abrial cartridge verify` → `valid: true`), а итоговый документ проверен и подписан вручную уполномоченным специалистом.
