# Адвокатская работа в Abrial: формальная верификация договоров и прецедентов (`legal-advocacy-audit`)

[← Назад к каталогу предметных картриджей (Этап 19)](./README.md)

> [!IMPORTANT]
> **Правовая граница (§§ 6–8 RDG / Advisory Draft `ENTWURF`):** картридж `legal-advocacy-audit` и конвейер `legal-advocacy-4stage-audit` предназначены исключительно для формального аудита структуры договоров, трассировки ссылок и подготовки проверяемого черновика (*ENTWURF — advisory draft support only*). Система **не оказывает юридических услуг** и **не заменяет лицензированного адвоката**. Финальную правовую квалификацию, оценку рисков и подпись документа всегда осуществляет независимый адвокат. Все примеры в руководстве используют строго синтетические идентификаторы (0 реальных персональных данных / PII).

## Содержание

1. [Теория формализации права: Deontic Logic × Lean 4 × Abrial Nucleo](#1-теория-формализации-права-deontic-logic--lean-4--abrial-nucleo)
   - [1.1. Почему право — это не «просто текст» и почему LLM без ядра галлюцинирует прецеденты](#11-почему-право--это-не-просто-текст-и-почему-llm-без-ядра-галлюцинирует-прецеденты)
   - [1.2. Две независимые оси верификации: `Kernel Valid` × `Source Faithfulness`](#12-две-независимые-оси-верификации-kernel-valid--source-faithfulness)
   - [1.3. Правовая граница (§§ 6–8 RDG) и конституционная архитектура `ENTWURF`](#13-правовая-граница--68-rdg-и-конституционная-архитектура-entwurf)
2. [Архитектура картриджа `legal-advocacy-audit`](#2-архитектура-картриджа-legal-advocacy-audit)
   - [2.1. Паспорт пакета и таблица классов (`CLASS`)](#21-паспорт-пакета-и-таблица-классов-class)
   - [2.2. Связи (`REAL LINK`), рекурсивный граф (`VIRT`) и активный инвариант (`RULE`)](#22-связи-real-link-рекурсивный-граф-virt-и-активный-инвариант-rule)
   - [2.3. Диаграмма цепочки коллизии и двух осей аудита](#23-диаграмма-цепочки-коллизии-и-двух-осей-аудита)
   - [2.4. Встроенные декларативные тесты `:TEST(...)`](#24-встроенные-декларативные-тесты-test)
3. [Практикум (пошагово)](#3-практикум-пошагово)
   - [3.1. Установка в Web UI (`/cartridges`) и запуск 4-стадийного конвейера `legal-advocacy-4stage-audit`](#31-установка-в-web-ui-cartridges-и-запуск-4-стадийного-конвейера-legal-advocacy-4stage-audit)
   - [3.2. Работа через CLI (`abrial`): аудит, Lean 4 экспорт, A2UI 1.0 и Ed25519](#32-работа-через-cli-abrial-аудит-lean-4-экспорт-a2ui-10-и-ed25519)
   - [3.3. Точные вызовы REST API (`abrial-server`)](#33-точные-вызовы-rest-api-abrial-server)
   - [3.4. Протокол безопасности Google A2UI 1.0 (`allowedCallers`, `requiresUserActivation` и защита ключей)](#34-протокол-безопасности-google-a2ui-10-allowedcallers-requiresuseractivation-и-защита-ключей)
   - [3.5. Создание собственного адвокатского картриджа под новый тип договоров](#35-создание-собственного-адвокатского-картриджа-под-новый-тип-договоров)
   - [3.6. Чек-лист адвоката перед финализацией `ENTWURF`](#36-чек-лист-адвоката-перед-финализацией-entwurf)

---

## 1. Теория формализации права: Deontic Logic × Lean 4 × Abrial Nucleo

### 1.1. Почему право — это не «просто текст» и почему LLM без ядра галлюцинирует прецеденты

На первый взгляд договор поставки, судебное решение и кодекс выглядят как последовательность абзацев на естественном языке. Однако в юридической практике текст служит лишь носителем **нормативной структуры (деонтического графа)** со строгими свойствами:

1. **Иерархия и модальность норм (Deontic Logic).** Положения права задают обязательства ($\mathbf{O}$ — *Obligatory*), запреты ($\mathbf{F}$ — *Forbidden*), разрешения и изъятия ($\mathbf{P}$ — *Permitted / Carve-out*). Условие договора о лимите ответственности (`Clause_LimitCap`) и условие о строгой неустойке (`Clause_StrictPenalty`) не существуют изолированно: одно может переопределять другое (`cap_override`), а форс-мажорная оговорка (`Clause_ForceMajeure`) — триггерить освобождение от неустойки (`excuse_trigger`), создавая транзитивную цепочку последствий.
2. **Юридическая сила зависит от эпистемического статуса, а не от лексического сходства.** Векторный поиск (RAG) и стандартные LLM оценивают близость эмбеддингов. Для них три принципиально разные опоры выглядят одинаково «релевантными»:
   - императивная статья кодекса, проверенная юристом (`human_verified`);
   - новый спорный прецедент кассационной инстанции, применимость которого к данному договору принята как рабочее допущение (`megatheorem`);
   - отменённое решение прошлых лет (`stale` / *overruled*), которое больше нельзя класть в основание правовой позиции;
   - невыверенная сноска в черновике (`mentioned`).
3. **Четыре системных сбоя «голой» LLM-генерации в праве:**
   - **Галлюцинация применимости (`Mentioned = Applicable`):** модель смешивает факт *упоминания* нормы в тексте с доказанной *применимостью* к конкретному спору.
   - **Скрытые аксиомы:** LLM выдаёт уверенный вывод («пункт 9.4 недействителен»), не раскрывая, что в цепочке рассуждений скрыт спорный прецедент или неподтверждённая гипотеза.
   - **Слепота к дрейфу и отмене прецедентов:** устаревший документ остаётся в векторном индексе и продолжает всплывать в промптах без пометки `stale`.
   - **Искажение смысла при формализации (*translation discrepancy*):** модель опускает существенную оговорку из текста договора (например, исключение для грубой неосторожности — *gross-negligence carve-out* в п. 9.4), после чего строит формально безупречное, но юридически ложное заключение.

**Решение Abrial (Этапы 14C–19)** объединяет три ортогональных механизма:
- **Abrial Nucleo** хранит n-арные связи (`LINK`), вычисляет транзитивные зависимости и коллизии через рекурсивные виртуальные отношения (`VIRT`), а активные правила (`RULE`) с транзакционным откатом физически блокируют нарушение процедурных инвариантов.
- **Этап 17 (Dual-Axis Formal Audit + Lean 4 без `sorry`)** переносит методологию *DeepMind Formal Papers / PaperLib* в право: разделяет формальную корректность вывода (Ось 1, аналог `lake exe axioms`) и соответствие исходному тексту договора (Ось 2, независимый адвокат-аудитор + `Discrepancy Notes`).
- **Этап 18 (Google A2UI 1.0)** изолирует LLM-агента от привилегированных операций канонизации, подписания и доступа к закрытым ключам Ed25519.

---

### 1.2. Две независимые оси верификации: `Kernel Valid` × `Source Faithfulness`

Движок формального аудита (`backend/crates/abrial-core/src/formal_audit.rs`) никогда не сводит проверку к единственной «зелёной галочке». Итоговый вердикт (`overall_verdict`) всегда является парой двух независимых осей:

$$\text{Overall Verdict} = \underbrace{\text{Kernel Status}}_{\text{Ось 1: Ядро и след аксиом}} \;\Big|\; \underbrace{\text{Source Faithfulness Status}}_{\text{Ось 2: Верность первоисточнику}}$$

#### Ось 1: `Kernel Valid` + след аксиом (`lake exe axioms` footprint)

Ядро Abrial проверяет стратификацию правил (`stratified`), прогоняет все встроенные тесты `:TEST(...)` на изолированных клонах сети и рекурсивно собирает все базовые факты-листья, на которые опирается целевой вывод (или вся база знаний целиком). Каждый лист классифицируется функцией `classify_fact_foundation` (`LeafFoundationKind`):

| Категория (`foundation_kind`) | Сырые маркеры статуса в DDL | Отображение в Lean 4 | Юридический смысл в адвокатской практике |
|---|---|---|---|
| `kernel_proven` | `human_verified`, `measured_pass`, `verified`, `applicable`, `canon`, `aligned_human_verified`, `proven` | `axiom verified_fact_*` | Действующие нормы закона и факты, прямо подтверждённые адвокатом (напр. `Statute_CivilCode_Liability`, `"Art 307"`). |
| `megatheorem_axiom` | `megatheorem`, `axiom`, `assumed`, `assumed_axiom` (или имя связи с `megatheorem`/`axiom`/`assumed`) | `-- @[megatheorem]` `axiom megatheorem_*` | Спорные или условно принятые судебные прецеденты, требующие отдельного обоснования применимости (напр. `Precedent_HighCourt_2024`, `"Case VIII-2024"`). |
| `stale_leaf` | `stale`, `needs_reverification`, `outdated` | `-- @[megatheorem] foundation=stale_leaf` `axiom megatheorem_*` | Отменённые (*overruled*) или устаревшие судебные решения и дрейфовавшие якоря договора (напр. `Precedent_Overruled_2018`, `"Case II-2018"`). |
| `unverified_leaf` | `mentioned`, `extracted_code`, `declared`, `described`, `unmeasured`, `planned`, `draft`, `pending`, `cited` (или связи `*Mention*`) | `-- @[megatheorem] foundation=unverified_leaf` `axiom megatheorem_*` | Неподтверждённые ссылки, сырые упоминания из автоингеста, черновые гипотезы (напр. `Clause_ForceMajeure` со статусом `"mentioned"`). |
| `refuted_leaf` | `refuted`, `measured_fail`, `failed`, `rejected`, `invalid` | `-- @[megatheorem] foundation=refuted_leaf` `axiom megatheorem_*` | Прямо опровергнутые утверждения или проваленные проверки — немедленно переводят Ось 1 в `KERNEL_FAILED`. |

На основе этого следа Ось 1 получает один из трёх статусов (`kernel_status`):
- **`KERNEL_PROVEN_INDEPENDENT`** — правила стратифицированы, 0 проваленных `:TEST`, 0 `refuted`, а также **0** `megatheorem`, `unverified` и `stale` листьев. Вывод полностью опирается на проверенный базис.
- **`KERNEL_VALID_WITH_AXIOMS`** — логика ядра и тесты корректны (`kernel_valid: true`), **но** след содержит минимум один `@[megatheorem]`, `mentioned` или `stale` лист. Ядро явно добавляет предупреждение: *успешная проверка ядра НЕ является независимым доказательством*.
- **`KERNEL_FAILED`** — нарушена стратификация, упал хотя бы один `:TEST`, встретился `refuted`-лист либо проверяемый запрос вернул 0 выводов (`kernel_valid: false`).

#### Ось 2: `Source Faithfulness` (Независимый адвокат-аудитор и `Discrepancy Notes`)

Даже идеально доказанная в Lean 4 теорема бесполезна, если формализованный предикат не соответствует реальной формулировке пункта договора. Ось 2 проверяет **адекватность перевода текста права в формальную модель** и опирается на три механизма:

1. **Конституционный запрет самопроверки (`RuleLawIndepCounsel` / `RuleFormalIndepAuditor`).** В 7-арной связи `*Faithfulness(Claim, File, Anchor, Author, Auditor, Verdict, Note)` активное правило `=> NE(Auth, Aud)` транзакционно запрещает автору формализации (`legal_ai_drafter`) выступать собственным аудитором. Зафиксировать соответствие или расхождение обязан независимый человек-адвокат (например, `counsel_anna`).
2. **Шесть вердиктов соответствия (`FaithfulnessVerdict`):**
   - `aligned_human_verified` — формальная запись дословно/эквивалентно соответствует тексту договора или нормы;
   - `dropped_condition` — при формализации потеряно существенное условие или исключение (*carve-out*);
   - `oversimplified` — логика нормы чрезмерно упрощена (утрачены квалифицирующие признаки);
   - `specialized_case` — формализация покрывает лишь частный случай общей нормы;
   - `diverged_from_source` — прямое смысловое расхождение модели с первоисточником;
   - `unaligned` — проверка ещё не завершена.
3. **`Discrepancy Notes` ≠ ошибка исходного договора.** Любой вердикт расхождения (`dropped_condition`, `oversimplified`, `specialized_case`, `diverged_from_source`) порождает запись в `discrepancies` со встроенным предупреждением ядра: расхождение указывает на **дефект формализации (перевода в логическую модель)**, а **не на ошибку в исходном договоре**. Это защищает адвоката от ложного оспаривания корректного положения контракта из-за неполноты ИИ-экстракции.

Статус Оси 2 (`source_faithfulness_status`) принимает значения:
- **`ALIGNED_HUMAN_VERIFIED`** — все проверенные утверждения подтверждены независимым адвокатом, открытых расхождений нет (`discrepancy_count == 0`, `aligned_claims_count > 0`);
- **`PARTIAL_OR_DISCREPANCY`** — зафиксировано хотя бы одно расхождение перевода (`discrepancy_count > 0`), требуется доработка формальной модели или ручная ревизия адвокатом;
- **`UNALIGNED_NEEDS_HUMAN_REVIEW`** — ни одно утверждение ещё не прошло независимую сверку с первоисточником.

#### Интерпретация комбинированного вердикта (`overall_verdict`)

| `kernel_status` (Ось 1) | `source_faithfulness_status` (Ось 2) | Что это означает для адвоката |
|---|---|---|
| `KERNEL_PROVEN_INDEPENDENT` | `ALIGNED_HUMAN_VERIFIED` | Максимальный уровень опоры для `ENTWURF`: 0 недоказанных аксиом, 0 `stale`-прецедентов, независимый адвокат подтвердил точность формализации. |
| `KERNEL_VALID_WITH_AXIOMS` | `PARTIAL_OR_DISCREPANCY` | **Исходное состояние демо-кейса `legal-advocacy-audit`**: коллизия выведена логически корректно, но опирается на `@[megatheorem]`/`mentioned`/`stale` и содержит открытое расхождение `dropped_condition` по п. 9.4 — требуется ручная правка модели и правовой разбор. |
| `KERNEL_VALID_WITH_AXIOMS` | `UNALIGNED_NEEDS_HUMAN_REVIEW` | Вывод непротиворечив, но ни один адвокат ещё не сверил модель с PDF договора — использовать в процессуальных документах запрещено. |
| `KERNEL_FAILED` | *любой* | Критический сбой: провален тест, нарушена стратификация или присутствует `refuted`-факт. |

---

### 1.3. Правовая граница (§§ 6–8 RDG) и конституционная архитектура `ENTWURF`

В немецком праве (§§ 6–8 *Rechtsdienstleistungsgesetz — RDG*) и аналогичных адвокатских регламентах других юрисдикций самостоятельная юридическая оценка конкретного дела и выдача правового заключения составляют регулируемую деятельность. В Abrial эта правовая граница закреплена не только на уровне дисклеймера, но и **архитектурно в коде ядра**:

1. **Явная маркировка черновика (`ENTWURF`).** Встроенный картридж `legal-advocacy-audit` несёт в описании ограничение `"Advisory draft support only (not legal advice)."`, а шаблон Abris-макроса `LegalAdvocacyPassport` в `pipeline.rs` формирует заголовок `=== Legal Advocacy Audit Passport (ENTWURF / Advisory) ===`.
2. **Асимметрия прав ИИ и человека.** Машинный ингест документов (`POST /api/v1/kb/{id}/ingest/document`) и агентный вызов `abrial.plantL2Draft` могут создавать лишь черновики `L2` (или сырые упоминания `status="mentioned"`). Они **никогда** не переводят норму в `L3 Canon` или `human_verified`.
3. **Независимая сверка (`RuleLawIndepCounsel`).** Машина не может «сама себя проаудировать» и подписать `LawFaithfulness`: ядро откатывает транзакцию при `Author == Auditor`.
4. **Блокировка агентных вызовов на уровне A2UI 1.0.** Методы `abrial.acceptL3Canon`, `abrial.recordHumanFaithfulness` и `abrial.exportSignedLean4` помечены как `allowedCallers: "rendererOnly"` + `requiresUserActivation: true`. Любой вызов от LLM-агента отклоняется с `HTTP 403 Forbidden` (`INVALID_FUNCTION_CALL`).
5. **Изоляция ключей подписи.** Закрытые Ed25519-ключи адвоката хранятся локально на хосте (`/secrets/*`) и вырезаются функцией `redact_data_model_for_agent` (`[REDACTED_HOST_ONLY]`) до того, как модель данных увидит LLM.

---

## 2. Архитектура картриджа `legal-advocacy-audit`

Исходное определение картриджа находится в `backend/crates/abrial-core/src/cartridge.rs` (функция `builtin_cartridge_catalog`).

### 2.1. Паспорт пакета и таблица классов (`CLASS`)

| Метаданное | Значение |
|---|---|
| `cartridge_id` | `legal-advocacy-audit` |
| `name` | `Legal Advocacy: Contract Collisions & Precedent Applicability Audit` |
| `version` | `1.0.0` |
| `domain` | `legal_advocacy` |
| `tags` | `legal-advocacy`, `contracts`, `precedents`, `lean4` |
| `default_matrix_row_class × col_class` | `LawClause × LawClause` |
| Префикс символов | `Law*` (полная изоляция от `Soc*`, `Med*`, `Paper*`, `Spec*`, `Reg*`, `Ms*`) |
| Криптографическая подпись | SHA-256 (`pack_sha256`) + RFC 8032 Ed25519 (`signer_id: "abrial_official"`) |

#### Классы (`CLASS`) и синтетические демо-объекты

| Класс (`CLASS`) | Роль в модели | Встроенные синтетические объекты (0 PII) |
|---|---|---|
| `LawMatter` | Дело / спор / проект договора | `Matter_SupplyDispute_2026` |
| `LawNorm` | Источник права (статья закона, действующий или отменённый прецедент) | `Statute_CivilCode_Liability`, `Precedent_HighCourt_2024`, `Precedent_Overruled_2018` |
| `LawClause` | Отдельный пункт (оговорка) договора | `Clause_LimitCap`, `Clause_StrictPenalty`, `Clause_ForceMajeure` |
| `LawClaim` | Правовое утверждение / позиция, подлежащая сверке с оригиналом договора | `LawClaim_CapEnforceable`, `LawClaim_PenaltyConflict` |

---

### 2.2. Связи (`REAL LINK`), рекурсивный граф (`VIRT`) и активный инвариант (`RULE`)

| Имя конструкции | Тип | Сигнатура / Формула | Назначение и интеграция с ядром |
|---|---|---|---|
| `LawCites` | `REAL LINK` | `(Matter:{&LawMatter}, Norm:{&LawNorm}, Section:[STR], Status:[STR])` | Реестр норм и прецедентов, привязанных к делу, с разделением статусов: `"human_verified"` (`Art 307`), `"megatheorem"` (`Case VIII-2024`), `"stale"` (`Case II-2018`). |
| `LawClauseRule` | `REAL LINK` | `(Matter:{&LawMatter}, Clause:{&LawClause}, Norm:{&LawNorm}, Kind:[STR], Status:[STR])` | Квалификация отношения пункта договора к норме: `Kind` принимает значения `"supports"`, `"conflicts_with"`, `"unverified_cite"`. |
| `LawDepends` | `REAL LINK` | `(From:{&LawClause}, To:{&LawClause}, Basis:[STR], Status:[STR])` | Прямая логико-договорная зависимость между пунктами: `Clause_StrictPenalty -> Clause_LimitCap` (`"cap_override"`, `"megatheorem"`) и `Clause_ForceMajeure -> Clause_StrictPenalty` (`"excuse_trigger"`, `"mentioned"`). |
| `LawAnchor` | `REAL LINK` | `(Matter:{&LawMatter}, Clause:{&LawClause}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])` | Криптографическая привязка пункта к файлу договора (`supply_contract_v1.pdf#sec-8.1-cap`, хэш `a1c4e901`; `#sec-9.4-penalty`, хэш `b2d5f012`). Подстрока `anchor` в имени позволяет `collect_anchor_lookup` в `formal_audit.rs` автоматически привязывать якорь к аксиомам и исключать сам якорь из счётчика листьев Оси 1. |
| `LawFaithfulness` | `REAL LINK` | `(Claim:{&LawClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])` | 7-арная запись Оси 2 (`Source Faithfulness`). Суффикс `Faithfulness` автоматически распознаётся функцией `collect_faithfulness_entries` в `formal_audit.rs`. В демо-кейсе `LawClaim_CapEnforceable` имеет вердикт `aligned_human_verified`, а `LawClaim_PenaltyConflict` — `dropped_condition` (упущен *gross-negligence carve-out* из п. 9.4). |
| `LawLegalChain` | `VIRT LINK` | `LawLegalChain(A, B) :- LawDepends(A, B, R, S).`<br>`LawLegalChain(A, C) :- LawDepends(A, B, R, S), LawLegalChain(B, C).` | **Рекурсивное транзитивное замыкание** зависимостей между пунктами договора. Автоматически выводит 3 пары: `(StrictPenalty, LimitCap)`, `(ForceMajeure, StrictPenalty)` и транзитивную `(ForceMajeure, LimitCap)`. |
| `LawConflictPair` | `VIRT LINK` | `LawConflictPair(A, B) :- LawClauseRule(M, A, N1, "supports", S1), LawClauseRule(M, B, N2, "conflicts_with", S2), LawDepends(B, A, R, S3).` | **Детектор контрактных коллизий.** Находит пару пунктов `(A, B)`, где пункт `A` опирается на норму (`supports`), пункт `B` вступает в конфликт с другой нормой (`conflicts_with`) и одновременно зависит от `A` (например, переопределяет лимит `cap_override`). Выводит `(Clause_LimitCap, Clause_StrictPenalty)`. |
| `RuleLawIndepCounsel` | `RULE` | `RuleLawIndepCounsel:RULE(LawFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))` | **Активный инвариант независимого адвоката.** Срабатывает транзакционно при каждом `ASSERT` факта `LawFaithfulness`: если `Auth == Aud`, вся транзакция откатывается. |

#### Исходный Abrial DDL картриджа (`legal-advocacy-audit`)

```abrial
LawMatter:CLASS()
LawNorm:CLASS()
LawClause:CLASS()
LawClaim:CLASS()

Matter_SupplyDispute_2026:LawMatter
Statute_CivilCode_Liability:LawNorm
Precedent_HighCourt_2024:LawNorm
Precedent_Overruled_2018:LawNorm
Clause_LimitCap:LawClause
Clause_StrictPenalty:LawClause
Clause_ForceMajeure:LawClause
LawClaim_CapEnforceable:LawClaim
LawClaim_PenaltyConflict:LawClaim

LawCites:LINK(Matter:{&LawMatter}, Norm:{&LawNorm}, Section:[STR], Status:[STR])
LawClauseRule:LINK(Matter:{&LawMatter}, Clause:{&LawClause}, Norm:{&LawNorm}, Kind:[STR], Status:[STR])
LawDepends:LINK(From:{&LawClause}, To:{&LawClause}, Basis:[STR], Status:[STR])
LawAnchor:LINK(Matter:{&LawMatter}, Clause:{&LawClause}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])

LawLegalChain:LINK(Clause(A):{&LawClause}, DependsOn(B):{&LawClause})
LawLegalChain(A, B) :- LawDepends(A, B, R, S).
LawLegalChain(A, C) :- LawDepends(A, B, R, S), LawLegalChain(B, C).

LawConflictPair:LINK(ClauseA(A):{&LawClause}, ClauseB(B):{&LawClause})
LawConflictPair(A, B) :- LawClauseRule(M, A, N1, "supports", S1), LawClauseRule(M, B, N2, "conflicts_with", S2), LawDepends(B, A, R, S3).

LawFaithfulness:LINK(Claim:{&LawClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])
RuleLawIndepCounsel:RULE(LawFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))

LawCites(Matter_SupplyDispute_2026, Statute_CivilCode_Liability, "Art 307", "human_verified")
LawCites(Matter_SupplyDispute_2026, Precedent_HighCourt_2024, "Case VIII-2024", "megatheorem")
LawCites(Matter_SupplyDispute_2026, Precedent_Overruled_2018, "Case II-2018", "stale")

LawClauseRule(Matter_SupplyDispute_2026, Clause_LimitCap, Statute_CivilCode_Liability, "supports", "human_verified")
LawClauseRule(Matter_SupplyDispute_2026, Clause_StrictPenalty, Precedent_HighCourt_2024, "conflicts_with", "megatheorem")
LawClauseRule(Matter_SupplyDispute_2026, Clause_ForceMajeure, Precedent_Overruled_2018, "unverified_cite", "mentioned")

LawDepends(Clause_StrictPenalty, Clause_LimitCap, "cap_override", "megatheorem")
LawDepends(Clause_ForceMajeure, Clause_StrictPenalty, "excuse_trigger", "mentioned")

LawAnchor(Matter_SupplyDispute_2026, Clause_LimitCap, "supply_contract_v1.pdf", "sec-8.1-cap", "v1", "a1c4e901")
LawAnchor(Matter_SupplyDispute_2026, Clause_StrictPenalty, "supply_contract_v1.pdf", "sec-9.4-penalty", "v1", "b2d5f012")

LawFaithfulness(LawClaim_CapEnforceable, "supply_contract_v1.pdf", "sec-8.1-cap", "legal_ai_drafter", "counsel_anna", "aligned_human_verified", "Formal liability cap clause matches contract section 8.1 verbatim.")
LawFaithfulness(LawClaim_PenaltyConflict, "supply_contract_v1.pdf", "sec-9.4-penalty", "legal_ai_drafter", "counsel_anna", "dropped_condition", "Formal model omits gross-negligence carve-out present in section 9.4 (translation discrepancy, requires human counsel review).")
```

---

### 2.3. Диаграмма цепочки коллизии и двух осей аудита

```mermaid
flowchart LR
  subgraph Norms["Источники права (LawNorm & LawCites)"]
    N1["Statute_CivilCode_Liability\nArt 307 [human_verified]"]
    N2["Precedent_HighCourt_2024\nCase VIII-2024 [@megatheorem]"]
    N3["Precedent_Overruled_2018\nCase II-2018 [stale]"]
  end

  subgraph Clauses["Пункты договора (LawClause & LawDepends)"]
    C3["Clause_ForceMajeure"]
    C2["Clause_StrictPenalty\nsec-9.4-penalty (b2d5f012)"]
    C1["Clause_LimitCap\nsec-8.1-cap (a1c4e901)"]
    C3 -->|"excuse_trigger [mentioned]"| C2
    C2 -->|"cap_override [megatheorem]"| C1
  end

  N1 -->|"supports [human_verified]"| C1
  N2 -->|"conflicts_with [megatheorem]"| C2
  N3 -->|"unverified_cite [mentioned]"| C3

  subgraph Virt["Вывод ядра (VIRT)"]
    V1["LawLegalChain\n(ForceMajeure -> LimitCap)"]
    V2["LawConflictPair\n(Clause_LimitCap, Clause_StrictPenalty)"]
  end

  C3 -.->|"рекурсивный вывод"| V1
  C1 -.-> V1
  C1 --> V2
  C2 --> V2

  subgraph Axis2["Ось 2: Source Faithfulness & Guard"]
    F1["LawFaithfulness\nCapEnforceable: aligned_human_verified"]
    F2["LawFaithfulness\nPenaltyConflict: dropped_condition"]
    R1{"RuleLawIndepCounsel\nNE(Author, Auditor)"}
    F1 --> R1
    F2 --> R1
  end

  subgraph Audit["Этап 17: Dual-Axis Audit & Lean 4"]
    AUD["KERNEL_VALID_WITH_AXIOMS |\nPARTIAL_OR_DISCREPANCY\n(proven=2, megatheorem=3,\nmentioned=2, stale=1, disc=1)"]
    LEAN["Zero-Sorry Lean 4 (.lean)\n+ formalization.yaml\n+ Ed25519 Signature"]
  end

  V1 --> AUD
  V2 --> AUD
  R1 -->|"legal_ai_drafter != counsel_anna"| AUD
  R1 -->|"self-sign (Auth == Aud)"| RB["TRANSACTION ROLLBACK"]
  AUD --> LEAN
```

> [!NOTE]
> **Точная бухгалтерия следа аксиом в демо-кейсе:** при полном аудите базы знаний (`scope_expr = None`) ядро аудирует **8** предметных фактов (`3 LawCites + 3 LawClauseRule + 2 LawDepends`; факты `LawAnchor` и `LawFaithfulness` обрабатываются отдельно как метаданные якорей и Оси 2): **2** `kernel_proven` (`human_verified`), **3** `megatheorem_axiom`, **2** `unverified_leaf` (`mentioned`) и **1** `stale_leaf` (`Precedent_Overruled_2018`). При точечном аудите только `LawConflictPair(A, B)` в след попадают **3** листа (`1 proven + 2 megatheorem`), а при аудите `LawLegalChain(A, B)` — **2** базовых листа `LawDepends` (`1 megatheorem + 1 mentioned`).

---

### 2.4. Встроенные декларативные тесты `:TEST(...)`

При установке картриджа (как в `Dry-Run`, так и при применении) ядро автоматически запускает встроенный набор тестов на изолированных клонах базы знаний:

```abrial
TestLawConflictAndChain:TEST(
  EXPECT(LawLegalChain(Clause_ForceMajeure, Clause_LimitCap)),
  EXPECT(LawConflictPair(Clause_LimitCap, Clause_StrictPenalty))
)

TestLawIndepCounselRollback:TEST(
  ASSERT(LawFaithfulness(LawClaim_CapEnforceable, "supply_contract_v1.pdf", "sec-8.1", "legal_ai_drafter", "legal_ai_drafter", "aligned_human_verified", "Self-sign forbidden")),
  EXPECT_ROLLBACK
)
```

1. **`TestLawConflictAndChain`** подтверждает два критических вывода одновременно:
   - транзитивная достижимость через два ребра `Clause_ForceMajeure → Clause_StrictPenalty → Clause_LimitCap` выводится движком VR-ассоциаций (`LawLegalChain`);
   - детектор `LawConflictPair` находит коллизию между лимитом ответственности (`supports` норме кодекса) и строгой неустойкой (`conflicts_with` прецеденту при наличии зависимости `cap_override`).
2. **`TestLawIndepCounselRollback`** имитирует нарушение разделения полномочий: `legal_ai_drafter` пытается записать `LawFaithfulness` с `Auditor = "legal_ai_drafter"`. Активное правило `RuleLawIndepCounsel` вычисляет `NE("legal_ai_drafter", "legal_ai_drafter") = false` и принудительно откатывает транзакцию (`EXPECT_ROLLBACK` → **PASS**).

Встроенные запросы (`sample_queries`) и промпт Dialog4 (`sample_dialog4_prompts`) картриджа:
- `LawConflictPair(A, B)`
- `LawLegalChain(A, B)`
- `LawFaithfulness(C, F, A, Auth, Aud, V, N)`
- `SAY Audit contract collision between Clause_LimitCap and Clause_StrictPenalty and inspect Precedent_Overruled_2018 stale anchor.`

---

## 3. Практикум (пошагово)

### 3.1. Установка в Web UI (`/cartridges`) и запуск 4-стадийного конвейера `legal-advocacy-4stage-audit`

#### Шаг 1. Установка картриджа в интерфейсе
1. Откройте рабочее пространство в Web UI (например, создайте пустую базу знаний `supply-dispute-2026` с пресетом `empty`) и перейдите в раздел **`/cartridges`** (*Docs & Domain Cartridges (Stage 14C)*).
2. Выберите вкладку **«Предметные картриджи (8)»** и найдите карточку **`legal-advocacy-audit`**.
3. Нажмите **«Dry-Run»** — сервер развернёт картридж на изолированном клоне, проверит SHA-256 и подпись Ed25519 (`ed25519_verified: true`) и вернёт отчёт по тестам (`2/2 PASS`) без изменения текущей ревизии БЗ.
4. Нажмите **«Установить»** — картридж загрузится в рабочую БЗ с проверкой оптимистичной блокировки (`If-Match`). Благодаря префиксу `Law*` его можно безопасно устанавливать даже в общую базу знаний, где уже стоят `social-work-audit` (`Soc*`) или `clinical-medicine-audit` (`Med*`).

#### Шаг 2. Запуск 4-стадийного макро-конвейера `legal-advocacy-4stage-audit`
Перейдите на вкладку **«Pipeline Macro (4 Stages)»**, выберите встроенный пресет **`legal-advocacy-4stage-audit`** и нажмите запуск. Конвейер (`backend/crates/abrial-macro/src/pipeline.rs`) воспроизводимо исполняет 5 шагов (4 аналитические стадии + сборку итогового отчёта Abris-макросом):

| Шаг | Метка стадии | Операция (`op`) | Что выполняется и какие метрики фиксируются |
|---|---|---|---|
| `s1` | Стадия 1 · Картридж | `install_cartridge` | Устанавливает Ed25519-подписанный `legal-advocacy-audit`, прогоняет `:TEST` (`2/2 PASS`, `RuleLawIndepCounsel`). |
| `s2` | Стадия 2 · Axiom Audit | `formal_axiom_audit` | Проводит аудит аксиом для `LawLegalChain(A, B)` (`open_scan: true`) и сразу экспортирует zero-sorry Lean 4 + `formalization.yaml` (`include_lean4: true`). Статус шага — `warn`, т.к. след содержит `@[megatheorem]` / `mentioned` и открытый `dropped_condition`. |
| `s3` | Стадия 3 · Матрица | `matrix_project_verify` | Проецирует обратимую Матрицу `LawClause × LawClause` (`include_derived: true`) и проверяет 5 инвариантов (`reversible_ok`, `unique_ids_ok`, `unique_anchors_ok`, `paths_compatible_ok`, `independent_review_ok`). |
| `s4` | Стадия 4 · Граф коллизий | `graph_query_trace` | Выполняет трассировку `LawConflictPair(A, B)` (`open_scan: true`) и выделяет противоречие `A=Clause_LimitCap -> B=Clause_StrictPenalty`. |
| `s5` | Стадия 5 · Abris Macro | `eval_abris_macro` | Сохраняет и исполняет макрос `LegalAdvocacyPassport` (`save_to_db: true`), собирая паспорт `=== Legal Advocacy Audit Passport (ENTWURF / Advisory) ===` в Markdown и автономный zero-CDN HTML5 с контрольной суммой `report_sha256`. |

#### Шаг 3. Интерактивный аудит и проверка барьера A2UI 1.0
- Во вкладке **«Formal Audit & Lean 4»** нажмите **Formal Audit** без фильтра выражения (чтобы увидеть полный след, включая `Precedent_Overruled_2018 [stale]`), затем скачайте подписанный `.lean` и `formalization.yaml`.
- Во вкладке **«A2UI 1.0 (Agent UI)»** выберите поверхность **`formal_audit`** или **`overview`**, проверьте живой `Dry-Run` нарушения `RuleLawIndepCounsel` и убедитесь, что вызов от имени `agent` к защищённым функциям отклоняется с `INVALID_FUNCTION_CALL`.

---

### 3.2. Работа через CLI (`abrial`): аудит, Lean 4 экспорт, A2UI 1.0 и Ed25519

Все команды ниже соответствуют фактической реализации `backend/crates/abrial-cli/src/main.rs`.

#### 1. Запуск 4-стадийного конвейера и сохранение `.ab` базы

```bash
# Просмотр списка встроенных конвейеров (включая legal-advocacy-4stage-audit)
abrial pipeline list

# Запуск конвейера с экспортом Markdown-отчёта, HTML5-паспорта и канонической базы legal_kb.ab
abrial pipeline run legal-advocacy-4stage-audit \
  --out-md=legal_report.md \
  --out-html=legal_report.html \
  --out-ab=legal_kb.ab
```

#### 2. Запуск встроенных тестов, трассировка коллизий и проверка Матрицы

```bash
# Прогон всех встроенных :TEST(...) на изолированных клонах с активными RULE
abrial test legal_kb.ab --run-rules

# Поиск контрактной коллизии с деревом вывода (--trace)
abrial query legal_kb.ab "LawConflictPair(A, B)" --trace --open-scan

# Полная транзитивная цепочка зависимостей пунктов договора
abrial query legal_kb.ab "LawLegalChain(A, B)" --open-scan

# Проверка 5 инвариантов обратимости Матрицы <-> Графа (LawClause x LawClause)
abrial matrix check legal_kb.ab --row-class=LawClause --col-class=LawClause
```

#### 3. Формальный аудит аксиом (`abrial formal audit`)

```bash
# Полный аудит БЗ (показывает все 8 фактов, включая stale-прецедент Precedent_Overruled_2018)
abrial formal audit legal_kb.ab

# Точечный аудит только цепочки зависимостей LawLegalChain(A, B)
abrial formal audit legal_kb.ab --expr="LawLegalChain(A, B)"

# Точечный аудит детектора коллизий в машиночитаемом JSON
abrial formal audit legal_kb.ab --expr="LawConflictPair(A, B)" --json
```

Ожидаемый структурированный вывод полного аудита `abrial formal audit legal_kb.ab`:

```text
=== Stage 17 Formal Audit (Dual-Axis) ===
  Verdict:        KERNEL_VALID_WITH_AXIOMS | PARTIAL_OR_DISCREPANCY
  Axis 1 Kernel:  KERNEL_VALID_WITH_AXIOMS (tests=2/2, stratified=true)
  Axis 2 Source:  PARTIAL_OR_DISCREPANCY (aligned=1, discrepancies=1)
  Footprint:      proven=2, @[megatheorem]=3, unverified=2, stale=1, refuted=0
  AXIOM [megatheorem_axiom] megatheorem_LawCites_<id> :: LawCites(Matter_SupplyDispute_2026, Precedent_HighCourt_2024, "Case VIII-2024", "megatheorem")
  AXIOM [stale_leaf] megatheorem_LawCites_<id> :: LawCites(Matter_SupplyDispute_2026, Precedent_Overruled_2018, "Case II-2018", "stale")
  AXIOM [megatheorem_axiom] megatheorem_LawClauseRule_<id> :: LawClauseRule(Matter_SupplyDispute_2026, Clause_StrictPenalty, Precedent_HighCourt_2024, "conflicts_with", "megatheorem")
  AXIOM [unverified_leaf] megatheorem_LawClauseRule_<id> :: LawClauseRule(Matter_SupplyDispute_2026, Clause_ForceMajeure, Precedent_Overruled_2018, "unverified_cite", "mentioned")
  AXIOM [megatheorem_axiom] megatheorem_LawDepends_<id> :: LawDepends(Clause_StrictPenalty, Clause_LimitCap, "cap_override", "megatheorem")
  AXIOM [unverified_leaf] megatheorem_LawDepends_<id> :: LawDepends(Clause_ForceMajeure, Clause_StrictPenalty, "excuse_trigger", "mentioned")
  DISCREPANCY [dropped_condition] LawClaim_PenaltyConflict (supply_contract_v1.pdf#sec-9.4-penalty) auditor=counsel_anna: Formal model omits gross-negligence carve-out present in section 9.4 (translation discrepancy, requires human counsel review).
```

#### 4. Экспорт в Lean 4 без `sorry` и `formalization.yaml` (`abrial formal export-lean4`)

```bash
abrial formal export-lean4 legal_kb.ab \
  --out-lean=Abrial_legal_kb.lean \
  --out-yaml=formalization.yaml \
  --signer=counsel_anna \
  --passphrase="demo-counsel-passphrase"
```

Фрагмент генерируемого файла `Abrial_legal_kb.lean` (структура из `Network::export_lean4_bundle` в `formal_audit.rs`):

```lean
/-
  Auto-formalized from Abrial Semantic Active Database workspace `legal_kb` (rev #0)
  Axis 1 (Kernel):       KERNEL_VALID_WITH_AXIOMS
  Axis 2 (Faithfulness): PARTIAL_OR_DISCREPANCY
  Guarantee boundary:    Proof-complete module (no unfinished proof holes). Any unverified/
                         megatheorem leaf is explicitly declared as a Lean `axiom` so `#print axioms`
                         and `lake exe axioms` expose every unproved dependency.
-/

namespace Abrial_legal_kb

inductive LawClause : Type where
  | Clause_ForceMajeure : LawClause
  | Clause_LimitCap : LawClause
  | Clause_StrictPenalty : LawClause
  deriving DecidableEq, Repr

inductive LawNorm : Type where
  | Precedent_HighCourt_2024 : LawNorm
  | Precedent_Overruled_2018 : LawNorm
  | Statute_CivilCode_Liability : LawNorm
  deriving DecidableEq, Repr

-- Abrial REAL LINK `LawCites`
opaque LawCites : LawMatter → LawNorm → String → String → Prop

-- Abrial VIRT LINK `LawConflictPair`
opaque LawConflictPair : LawClause → LawClause → Prop

-- [verified: human_verified]
axiom verified_fact_LawCites_1 : LawCites LawMatter.Matter_SupplyDispute_2026 LawNorm.Statute_CivilCode_Liability "Art 307" "human_verified"
-- @[megatheorem] foundation=megatheorem_axiom status=megatheorem
axiom megatheorem_LawCites_2 : LawCites LawMatter.Matter_SupplyDispute_2026 LawNorm.Precedent_HighCourt_2024 "Case VIII-2024" "megatheorem"
-- @[megatheorem] foundation=stale_leaf status=stale
axiom megatheorem_LawCites_3 : LawCites LawMatter.Matter_SupplyDispute_2026 LawNorm.Precedent_Overruled_2018 "Case II-2018" "stale"

-- Active Abrial RULE `RuleLawIndepCounsel` (priority=0, enabled=true)
def invariant_RuleLawIndepCounsel_enabled : Bool := true

/-- Proof-complete kernel witness confirming clean Lean 4 module compilation. -/
theorem abrial_export_well_formed : True := trivial

#print axioms abrial_export_well_formed
#print axioms megatheorem_LawCites_2
#print axioms megatheorem_LawCites_3

end Abrial_legal_kb
```

Сопутствующий манифест `formalization.yaml` (совместим со схемой `abrial-formalization-v1` / *PaperLib*):

```yaml
schema: abrial-formalization-v1
workspace_id: "legal_kb"
module: "Abrial_legal_kb"
revision: 0
lean_version: "4.14.0"
paperlib_compatible: true
no_sorry: true
lean_sha256: "<sha256-of-lean-file>"
dual_axis_verdict:
  kernel_valid: true
  kernel_status: "KERNEL_VALID_WITH_AXIOMS"
  source_faithfulness_status: "PARTIAL_OR_DISCREPANCY"
  tests: "2/2"
axiom_footprint:
  proven_facts: 2
  megatheorem_axioms: 3
  unverified_leaves: 2
  stale_leaves: 1
  dependencies:
    - lean_axiom: "megatheorem_LawCites_<id>"
      foundation: "megatheorem_axiom"
      status: "megatheorem"
      fact: "LawCites(Matter_SupplyDispute_2026, Precedent_HighCourt_2024, \"Case VIII-2024\", \"megatheorem\")"
    - lean_axiom: "megatheorem_LawCites_<id>"
      foundation: "stale_leaf"
      status: "stale"
      fact: "LawCites(Matter_SupplyDispute_2026, Precedent_Overruled_2018, \"Case II-2018\", \"stale\")"
discrepancy_notes:
  - claim: "LawClaim_PenaltyConflict"
    verdict: "dropped_condition"
    source: "supply_contract_v1.pdf#sec-9.4-penalty"
    auditor: "counsel_anna"
    note: "Formal model omits gross-negligence carve-out present in section 9.4 (translation discrepancy, requires human counsel review)."
```

#### 5. Компиляция и валидация поверхности Google A2UI 1.0 (`abrial a2ui`)

```bash
# Список зарегистрированных каталогов A2UI 1.0 (a2ui.basic + abrial.semantic)
abrial a2ui catalogs --json

# Скомпилировать подписанную Ed25519-печатью поверхность формального аудита
abrial a2ui render legal_kb.ab \
  --surface=formal_audit \
  --signer=counsel_anna \
  --passphrase="demo-counsel-passphrase" \
  --out=legal_formal.a2ui.json

# Проверить поток A2UI 1.0 против утверждённых каталогов и политик доступа
abrial a2ui validate legal_formal.a2ui.json --caller=renderer --json
```

#### 6. Экспорт и верификация переносимого картриджа с Ed25519 (`abrial cartridge`)

```bash
# (Опционально) Сгенерировать пару ключей RFC 8032 Ed25519
abrial trust keygen --passphrase="counsel_anna:demo-counsel-passphrase" --json

# Экспортировать БЗ в подписанный пакет abrial-cartridge-v1
abrial cartridge export legal_kb.ab \
  --id=supply-dispute-2026 \
  --name="Supply Dispute 2026 Audit Pack" \
  --domain=legal_advocacy \
  --signer=counsel_anna \
  --passphrase="demo-counsel-passphrase" \
  --out=supply-dispute-2026.cartridge.json

# Проверить целостность SHA-256 и подпись Ed25519
abrial cartridge verify supply-dispute-2026.cartridge.json --json
```

---

### 3.3. Точные вызовы REST API (`abrial-server`)

Все маршруты и поля ниже соответствуют `router.rs`, `stage14c.rs`, `stage16.rs`, `stage17.rs` и `stage18.rs`. В примерах предполагается локальный сервер `http://127.0.0.1:8080` и идентификатор рабочего пространства `kb_law_demo`.

#### 1. Установка картриджа (`POST /api/v1/kb/{id}/cartridges/install`)

```bash
# Предварительная проверка на клоне (dry_run: true, ревизия не изменяется)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/cartridges/install" \
  -H "Content-Type: application/json" \
  -d '{
    "cartridge_id": "legal-advocacy-audit",
    "run_rules": true,
    "dry_run": true
  }'

# Боевая установка картриджа с оптимистичной блокировкой If-Match
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/cartridges/install" \
  -H "Content-Type: application/json" \
  -H 'If-Match: "0"' \
  -d '{
    "cartridge_id": "legal-advocacy-audit",
    "run_rules": true,
    "dry_run": false
  }'
```

*(Также можно запустить весь 4-стадийный конвейер одним вызовом `POST /api/v1/kb/kb_law_demo/pipeline/run` с телом `{"pipeline_id": "legal-advocacy-4stage-audit", "dry_run": false}`.)*

#### 2. Двухосевой формальный аудит (`POST /api/v1/kb/{id}/formal/audit`)

```bash
# Полный аудит всей БЗ (пустой объект или без поля expr)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/audit" \
  -H "Content-Type: application/json" \
  -d '{}'

# Точечный аудит детектора коллизий LawConflictPair(A, B)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/audit" \
  -H "Content-Type: application/json" \
  -d '{
    "expr": "LawConflictPair(A, B)",
    "open_scan": true
  }'
```

Ответ содержит `kernel_valid`, `kernel_status`, `source_faithfulness_status`, `overall_verdict`, счётчики `proven_facts_count`, `megatheorem_axioms_count`, `unverified_leaves_count`, `stale_leaves_count`, `refuted_leaves_count`, массивы `axioms`, `discrepancies`, `derived_claims`, `warnings` и контрольный дайджест `audit_sha256`.

#### 3. Регистрация независимой сверки с оригиналом договора (`POST /api/v1/kb/{id}/formal/faithfulness`)

```bash
# Позитивный сценарий: независимый адвокат counsel_anna фиксирует расхождение перевода (201 Created)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/faithfulness" \
  -H "Content-Type: application/json" \
  -d '{
    "claim_id": "LawClaim_ForceMajeureScope",
    "source_file": "supply_contract_v1.pdf",
    "source_anchor": "sec-11.2-force-majeure",
    "author_id": "legal_ai_drafter",
    "auditor_id": "counsel_anna",
    "verdict": "specialized_case",
    "note": "Формальная модель покрывает только задержку логистики; санкционные ограничения из п. 11.2 не моделировались."
  }'

# Негативный сценарий: попытка самоподписи (author_id == auditor_id) -> транзакционный ROLLBACK!
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/faithfulness" \
  -H "Content-Type: application/json" \
  -d '{
    "claim_id": "LawClaim_SelfSignAttempt",
    "source_file": "supply_contract_v1.pdf",
    "source_anchor": "sec-8.1-cap",
    "author_id": "legal_ai_drafter",
    "auditor_id": "legal_ai_drafter",
    "verdict": "aligned_human_verified",
    "note": "Попытка самоутверждения ИИ"
  }'
```

> [!NOTE]
> Эндпоинт `POST /api/v1/kb/{id}/formal/faithfulness` вызывает `Network::record_faithfulness_review`, который записывает факт в системную связь `FormalFaithfulness` под защитой активного правила `RuleFormalIndepAuditor` (`NE(Auth, Aud)`). При `author_id == auditor_id` ядро откатывает транзакцию с ошибкой нарушения правила.

#### 4. Экспорт Lean 4 + `formalization.yaml` (`GET /api/v1/kb/{id}/formal/export-lean4`)

```bash
# Полный JSON-бандл (lean_code + formalization_yaml + SHA-256 + Ed25519 signature)
curl -sS "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/export-lean4?format=json&signer_id=counsel_anna&signing_passphrase=demo-counsel-passphrase"

# Скачать напрямую .lean-файл (заголовок Content-Disposition: attachment)
curl -sS "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/export-lean4?format=lean" -o Abrial_kb_law_demo.lean

# Скачать напрямую formalization.yaml
curl -sS "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/formal/export-lean4?format=yaml" -o formalization.yaml
```

#### 5. Генерация поверхности A2UI 1.0 (`POST /api/v1/kb/{id}/a2ui/surface`)

```bash
# Получить полный JSON-бандл (включая messages, redactedAgentDataModel, surfaceSha256, signatureHex)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/a2ui/surface" \
  -H "Content-Type: application/json" \
  -d '{
    "preset": "formal_audit",
    "signer_id": "abrial_kernel",
    "signing_passphrase": "a2ui-seal-v1"
  }'

# Получить чистый поток application/a2ui+json (передав ?mime=a2ui или Accept: application/a2ui+json)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/a2ui/surface?mime=a2ui" \
  -H "Content-Type: application/json" \
  -H "Accept: application/a2ui+json" \
  -d '{"preset": "entity_form", "class_name": "LawClause"}'
```

#### 6. Двунаправленный RPC A2UI 1.0 (`POST /api/v1/kb/{id}/a2ui/rpc`)

```bash
# 1) Разрешённый вызов агентом: изолированный dry-run факта против активных RULE (HTTP 200 OK)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/a2ui/rpc" \
  -H "Content-Type: application/json" \
  -d '{
    "caller": "agent",
    "version": "1.0",
    "callAgentFunction": {
      "surfaceId": "abrial-kb_law_demo-overview",
      "callId": "call-dry-1",
      "@catalogId": "abrial.semantic",
      "name": "abrial.dryRunFact",
      "arguments": {
        "ddl": "LawFaithfulness(LawClaim_CapEnforceable, \"supply_contract_v1.pdf\", \"sec-8.1\", \"legal_ai_drafter\", \"legal_ai_drafter\", \"aligned_human_verified\", \"Self-sign test\")"
      }
    }
  }'

# 2) Заблокированная атака агента: попытка автономно зафиксировать человеческий вердикт -> HTTP 403 Forbidden (INVALID_FUNCTION_CALL)
curl -i -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/a2ui/rpc" \
  -H "Content-Type: application/json" \
  -d '{
    "caller": "agent",
    "version": "1.0",
    "callAgentFunction": {
      "surfaceId": "abrial-kb_law_demo-formal_audit",
      "callId": "call-attack-1",
      "@catalogId": "abrial.semantic",
      "name": "abrial.recordHumanFaithfulness",
      "userActivated": true,
      "arguments": {
        "claim_id": "LawClaim_CapEnforceable",
        "source_file": "supply_contract_v1.pdf",
        "source_anchor": "sec-8.1-cap",
        "author_id": "legal_ai_drafter",
        "auditor_id": "counsel_anna",
        "verdict": "aligned_human_verified",
        "note": "Autonomous agent spoof attempt"
      }
    }
  }'

# 3) Легитимный вызов рендерером после реального нажатия кнопки адвокатом (HTTP 200 OK, mutated: true)
curl -sS -X POST "http://127.0.0.1:8080/api/v1/kb/kb_law_demo/a2ui/rpc" \
  -H "Content-Type: application/json" \
  -d '{
    "caller": "renderer",
    "version": "1.0",
    "callAgentFunction": {
      "surfaceId": "abrial-kb_law_demo-formal_audit",
      "callId": "call-human-1",
      "@catalogId": "abrial.semantic",
      "name": "abrial.recordHumanFaithfulness",
      "userActivated": true,
      "arguments": {
        "claim_id": "LawClaim_CapEnforceable",
        "source_file": "supply_contract_v1.pdf",
        "source_anchor": "sec-8.1-cap",
        "author_id": "legal_ai_drafter",
        "auditor_id": "counsel_anna",
        "verdict": "aligned_human_verified",
        "note": "Confirmed by independent counsel via A2UI 1.0 human gesture."
      }
    }
  }'
```

---

### 3.4. Протокол безопасности Google A2UI 1.0 (`allowedCallers`, `requiresUserActivation` и защита ключей)

Движок Stage 18 (`backend/crates/abrial-core/src/a2ui.rs`, `A2UI_PROTOCOL_VERSION = "1.0"`, MIME `application/a2ui+json`) реализует строгую декларативную модель безопасности, критичную для адвокатской практики:

1. **Ноль исполняемого кода по сети.** Агент может ссылаться только на виджеты, зарегистрированные в утверждённых каталогах (`a2ui.basic` и `abrial.semantic`). Любой `<script`, `javascript:`, `onerror=`, `dangerouslySetInnerHTML` блокируется с кодом `UNSAFE_CODE_IN_UI`, незарегистрированный виджет — `UNREGISTERED_COMPONENT`, устаревший конверт v0.9 — `LEGACY_PROTOCOL_VERSION`, отсутствие поля `value` в `updateDataModel` — `MISSING_DATA_MODEL_VALUE`.
2. **Полная матрица доступа к функциям каталогов (`builtin_a2ui_catalogs`):**

| Каталог | Функция | `allowedCallers` | `requiresUserActivation` | `mutatesKb` | `hostOnlySecrets` | Может ли вызвать LLM-агент? |
|---|---|---|---:|---:|---:|---|
| `a2ui.basic` | `formatDate` | `rendererOnly` | `false` | `false` | `false` | **Нет** (`INVALID_FUNCTION_CALL`) |
| `a2ui.basic` | `copyToClipboard` | `rendererOnly` | `true` | `false` | `false` | **Нет** (`INVALID_FUNCTION_CALL`) |
| `a2ui.basic` | `openUrl` | `rendererOnly` | `true` | `false` | `false` | **Нет** (`INVALID_FUNCTION_CALL`) |
| `abrial.semantic` | `abrial.queryKb` | `rendererOrAgent` | `false` | `false` | `false` | Да (только чтение `REAL`/`VIRT`) |
| `abrial.semantic` | `abrial.dryRunFact` | `rendererOrAgent` | `false` | `false` | `false` | Да (на изолированном клоне) |
| `abrial.semantic` | `abrial.auditAxioms` | `rendererOrAgent` | `false` | `false` | `false` | Да (только аудит Осей 1 и 2) |
| `abrial.semantic` | `abrial.validateFaithfulness` | `rendererOrAgent` | `false` | `false` | `false` | Да (сухая проверка `Auth != Aud`) |
| `abrial.semantic` | `abrial.plantL2Draft` | `rendererOrAgent` | `false` | `true` | `false` | Да (**только** черновик `L2`, никогда не `L3 Canon`) |
| `abrial.semantic` | `abrial.acceptL3Canon` | **`rendererOnly`** | **`true`** | `true` | **`true`** | **НЕТ — HTTP 403 `INVALID_FUNCTION_CALL`** |
| `abrial.semantic` | `abrial.recordHumanFaithfulness` | **`rendererOnly`** | **`true`** | `true` | `false` | **НЕТ — HTTP 403 `INVALID_FUNCTION_CALL`** |
| `abrial.semantic` | `abrial.exportSignedLean4` | **`rendererOnly`** | **`true`** | `false` | **`true`** | **НЕТ — HTTP 403 `INVALID_FUNCTION_CALL`** |

#### Почему LLM-агент физически не может вызвать `abrial.acceptL3Canon` или `abrial.recordHumanFaithfulness`

В `Network::dispatch_a2ui_rpc` (строки 1234–1258 `a2ui.rs`) работают два независимых охранных условия подряд:
1. **Проверка `allowedCallers`:** `if !fdef.allowed_callers.allows_caller(caller)` → немедленный отказ `INVALID_FUNCTION_CALL`. Для `AllowedCallers::RendererOnly` вызов с `caller = A2uiCallerKind::Agent` **всегда** возвращает `false` — даже если агент подставит `"userActivated": true` в JSON-конверт.
2. **Проверка `requiresUserActivation`:** `if fdef.requires_user_activation && (caller == A2uiCallerKind::Agent || !user_activated)` → немедленный отказ `INVALID_FUNCTION_CALL`. Даже сам клиентский рендерер не сможет выполнить такую функцию программно без подлинного пользовательского жеста (`userActivated: true`).
3. **HTTP-барьер в `stage18.rs`:** при получении `error_code == Some("INVALID_FUNCTION_CALL")` сервер возвращает `HTTP 403 Forbidden` и **не коммитит** никаких изменений в рабочее пространство.

#### Как хост защищает Ed25519-ключи и парольные фразы адвоката от утечки в LLM

Виджет `HumanSignatureGate` привязывает секретное поле к локальному пути `/secrets/*` в `dataModel` хоста (например, `/secrets/guardianPassphrase` в поверхности `l2_review` или `/secrets/leanSigningPassphrase` в `formal_audit`). Прежде чем любая модель данных поверхности попадёт в контекст LLM-агента, хост пропускает её через рекурсивный фильтр `redact_data_model_for_agent` (`a2ui.rs`, строки 459–487): все ключи, совпадающие с `secrets` или содержащие `passphrase`, `seed_hex`, `private_key`, `api_key`, `secret`, принудительно заменяются строкой `"[REDACTED_HOST_ONLY]"`:

| Путь в `dataModel` | Локальное состояние хоста (Renderer) | Что получает LLM-агент (`redactedAgentDataModel`) |
|---|---|---|
| `/audit/kernelStatus` | `"KERNEL_VALID_WITH_AXIOMS"` | `"KERNEL_VALID_WITH_AXIOMS"` |
| `/review/auditorId` | `"counsel_anna"` | `"counsel_anna"` |
| `/secrets` | `{"leanSigningPassphrase": "…локальный ввод адвоката…"}` | `"[REDACTED_HOST_ONLY]"` |

```mermaid
sequenceDiagram
  actor Lawyer as "Адвокат (counsel_anna)"
  participant UI as "A2UI 1.0 Renderer (Хост)"
  participant Kernel as "Abrial Rust Kernel"
  participant LLM as "LLM-агент (legal_ai_drafter)"

  Kernel->>UI: "createSurface + updateComponents + updateDataModel (с Ed25519-печатью)"
  UI->>LLM: "redactedAgentDataModel (/secrets -> [REDACTED_HOST_ONLY])"
  LLM->>Kernel: "RPC caller=agent: abrial.dryRunFact / abrial.plantL2Draft"
  Kernel-->>LLM: "200 OK (изолированный dry-run или L2 Draft)"
  LLM->>Kernel: "RPC caller=agent: abrial.acceptL3Canon / abrial.recordHumanFaithfulness"
  Kernel-->>LLM: "403 Forbidden (INVALID_FUNCTION_CALL: rendererOnly + requiresUserActivation)"
  Lawyer->>UI: "Живой клик в HumanSignatureGate + ввод локального секрета (/secrets/*)"
  UI->>Kernel: "RPC caller=renderer, userActivated=true: abrial.recordHumanFaithfulness / abrial.exportSignedLean4"
  Kernel-->>UI: "200 OK (RuleLawIndepCounsel PASS + подписанный Lean 4 / L3)"
```

---

### 3.5. Создание собственного адвокатского картриджа под новый тип договоров

Разберём полный цикл разработки, криптографической подписи и проверки на подделку пользовательского картриджа для нового типа договоров — на синтетическом примере **облачного SLA-договора (`sla-contract-audit`)**.

#### Правила именования и совместимости с ядром Abrial

1. **Уникальный префикс символов.** Встроенные 8 картриджей и системные схемы занимают префиксы `Spec*`, `Reg*`, `Proj*`, `Ms*`, `Paper*`, `Law*`, `Soc*`, `Med*`, `Doc*`, `Code*`, `Formal*`. Для нового типа договоров выберите собственный префикс — например, `Sla*` (или `Lease*` для аренды, `Mna*` для M&A, `Ip*` для лицензионных договоров).
2. **Конвенция якорной связи (`*Anchor*`).** Назовите связь привязки к файлу договора с подстрокой `Anchor` и 6 аргументами `(Entity1, Entity2, File, Anchor, Version, Hash)` — тогда `collect_anchor_lookup` автоматически привяжет ссылки на пункты PDF к каждой аксиоме и исключит сам якорь из счётчика листьев Оси 1.
3. **Конвенция связи Оси 2 (`*Faithfulness`).** Назовите связь сверки с оригиналом с суффиксом `Faithfulness` и ровно 7 аргументами `(Claim, File, Anchor, Author, Auditor, Verdict, Note)` — тогда `collect_faithfulness_entries` в `formal_audit.rs` автоматически включит её в отчёт Оси 2 (`Source Faithfulness`) и в раздел `discrepancy_notes` файла `formalization.yaml`.
4. **Стандартные маркеры статусов.** В аспекте `Status:[STR]` используйте распознаваемые классификатором токены: `human_verified`, `megatheorem`, `mentioned`, `stale`, `refuted`.
5. **Активные инварианты и самопроверяемые тесты.** Всегда добавляйте `Rule<Prefix>IndepCounsel:RULE(... => NE(Auth, Aud))`, при необходимости — детерминированный запрет запрещённых оснований через противоречие `=> NE(Cl, Cl)` (аналогично `RuleMedNoContraindicatedRx`), и минимум два `:TEST(...)` (позитивный `EXPECT` + негативный `EXPECT_ROLLBACK`).
6. **Ноль реального PII.** Используйте в шаблонах только синтетические идентификаторы сторон, договоров и дел.

#### Шаблон DDL (`sla_contract_audit.ab`)

Сохраните следующий файл `sla_contract_audit.ab`:

```abrial
SlaMatter:CLASS()
SlaNorm:CLASS()
SlaClause:CLASS()
SlaClaim:CLASS()

SlaMatter_CloudSLA_2026:SlaMatter
SlaNorm_CivilCode_Liability:SlaNorm
SlaNorm_Appellate_2025:SlaNorm
SlaNorm_Superseded_2019:SlaNorm
SlaNorm_Invalidated_2017:SlaNorm
SlaClause_Uptime999:SlaClause
SlaClause_CreditCap:SlaClause
SlaClause_MaintWindow:SlaClause
SlaClaim_CreditLimit:SlaClaim
SlaClaim_MaintCarveOut:SlaClaim

SlaCites:LINK(Matter:{&SlaMatter}, Norm:{&SlaNorm}, Section:[STR], Status:[STR])
SlaClauseRule:LINK(Matter:{&SlaMatter}, Clause:{&SlaClause}, Norm:{&SlaNorm}, Kind:[STR], Status:[STR])
SlaDepends:LINK(From:{&SlaClause}, To:{&SlaClause}, Basis:[STR], Status:[STR])
SlaForbiddenNorm:LINK(Norm:{&SlaNorm}, Reason:[STR], Status:[STR])
SlaAnchor:LINK(Matter:{&SlaMatter}, Clause:{&SlaClause}, File:[STR], Anchor:[STR], Version:[STR], Hash:[STR])

SlaLegalChain:LINK(Clause(A):{&SlaClause}, DependsOn(B):{&SlaClause})
SlaLegalChain(A, B) :- SlaDepends(A, B, R, S).
SlaLegalChain(A, C) :- SlaDepends(A, B, R, S), SlaLegalChain(B, C).

SlaConflictPair:LINK(ClauseA(A):{&SlaClause}, ClauseB(B):{&SlaClause})
SlaConflictPair(A, B) :- SlaClauseRule(M, A, N1, "supports", S1), SlaClauseRule(M, B, N2, "conflicts_with", S2), SlaDepends(B, A, R, S3).

SlaFaithfulness:LINK(Claim:{&SlaClaim}, File:[STR], Anchor:[STR], Author:[STR], Auditor:[STR], Verdict:[STR], Note:[STR])

RuleSlaIndepCounsel:RULE(SlaFaithfulness(C, F, A, Auth, Aud, V, N) => NE(Auth, Aud))
RuleSlaNoForbiddenNorm:RULE(SlaClauseRule(M, Cl, N, K, S1), SlaForbiddenNorm(N, R, S2) => NE(Cl, Cl))

SlaCites(SlaMatter_CloudSLA_2026, SlaNorm_CivilCode_Liability, "Art 401", "human_verified")
SlaCites(SlaMatter_CloudSLA_2026, SlaNorm_Appellate_2025, "App-2025-14", "megatheorem")
SlaCites(SlaMatter_CloudSLA_2026, SlaNorm_Superseded_2019, "App-2019-03", "stale")
SlaForbiddenNorm(SlaNorm_Invalidated_2017, "Overruled by plenary ruling 2024", "human_verified")

SlaClauseRule(SlaMatter_CloudSLA_2026, SlaClause_Uptime999, SlaNorm_CivilCode_Liability, "supports", "human_verified")
SlaClauseRule(SlaMatter_CloudSLA_2026, SlaClause_CreditCap, SlaNorm_Appellate_2025, "conflicts_with", "megatheorem")
SlaClauseRule(SlaMatter_CloudSLA_2026, SlaClause_MaintWindow, SlaNorm_Superseded_2019, "unverified_cite", "mentioned")

SlaDepends(SlaClause_CreditCap, SlaClause_Uptime999, "remedy_cap", "megatheorem")
SlaDepends(SlaClause_MaintWindow, SlaClause_CreditCap, "exclusion_trigger", "mentioned")

SlaAnchor(SlaMatter_CloudSLA_2026, SlaClause_Uptime999, "cloud_sla_v1.pdf", "sec-4.1-uptime", "v1", "d1a2b3c4")
SlaAnchor(SlaMatter_CloudSLA_2026, SlaClause_CreditCap, "cloud_sla_v1.pdf", "sec-7.2-credit-cap", "v1", "e5f6a7b8")

SlaFaithfulness(SlaClaim_CreditLimit, "cloud_sla_v1.pdf", "sec-4.1-uptime", "sla_ai_drafter", "partner_elena", "aligned_human_verified", "Formal uptime obligation matches SLA section 4.1 verbatim.")
SlaFaithfulness(SlaClaim_MaintCarveOut, "cloud_sla_v1.pdf", "sec-7.2-credit-cap", "sla_ai_drafter", "partner_elena", "dropped_condition", "Formal model omits mandatory 72-hour advance maintenance notice required by section 7.2 (translation discrepancy).")

TestSlaConflictAndChain:TEST(
  EXPECT(SlaLegalChain(SlaClause_MaintWindow, SlaClause_Uptime999)),
  EXPECT(SlaConflictPair(SlaClause_Uptime999, SlaClause_CreditCap))
)

TestSlaIndepCounselRollback:TEST(
  ASSERT(SlaFaithfulness(SlaClaim_CreditLimit, "cloud_sla_v1.pdf", "sec-4.1", "sla_ai_drafter", "sla_ai_drafter", "aligned_human_verified", "Self-sign forbidden")),
  EXPECT_ROLLBACK
)

TestSlaForbiddenNormRollback:TEST(
  ASSERT(SlaClauseRule(SlaMatter_CloudSLA_2026, SlaClause_MaintWindow, SlaNorm_Invalidated_2017, "supports", "draft")),
  EXPECT_ROLLBACK
)
```

#### Шаги проверки, Ed25519-подписи и тестирования на подделку

```bash
# 1. Валидация DDL, стратификация правил и прогон всех 3 встроенных :TEST(...)
abrial check sla_contract_audit.ab --run-rules
abrial analyze sla_contract_audit.ab
abrial test sla_contract_audit.ab --run-rules

# 2. Двухосевой аудит и проверка обратимой Матрицы
abrial formal audit sla_contract_audit.ab
abrial matrix check sla_contract_audit.ab --row-class=SlaClause --col-class=SlaClause

# 3. Выпуск Ed25519-ключей коллегии (храните seed_hex локально, вне Git и вне LLM!)
abrial trust keygen --passphrase="partner_elena:firm-signing-secret" --json

# 4. Экспорт и подпись переносимого пакета abrial-cartridge-v1
abrial cartridge export sla_contract_audit.ab \
  --id=sla-contract-audit \
  --name="Cloud SLA Contract Collisions & Precedent Audit" \
  --domain=legal_advocacy \
  --signer=partner_elena \
  --passphrase="firm-signing-secret" \
  --out=sla-contract-audit.cartridge.json

# 5. Верификация целостности SHA-256 и подписи Ed25519
abrial cartridge verify sla-contract-audit.cartridge.json --json
```

#### Проверка на подделку (*Tamper Detection*)

В `cartridge.rs` (`compute_cartridge_sha256` и `DomainCartridgePack::parse_and_verify`) контрольный дайджест `pack_sha256` вычисляется детерминированно по формуле:

```text
SHA-256("abrial-cartridge-v1|<cartridge_id>|<name>|<version>|<domain>|SHA-256(schema_and_rules_ddl)|SHA-256(sample_queries)")
```

Поверх `pack_sha256` накладывается RFC 8032 Ed25519-подпись (`signature_hex`) закрытым ключом адвоката. Проверить защиту от подделки можно двумя способами:

1. **Сценарий А — скрытая правка DDL без пересчёта хэша.** Скопируйте `sla-contract-audit.cartridge.json` в `tampered.cartridge.json` и замените внутри `schema_and_rules_ddl` один статус `"megatheorem"` на `"human_verified"` (или удалите правило `RuleSlaIndepCounsel`). Запуск проверки немедленно отклонит пакет:
   ```bash
   abrial cartridge verify tampered.cartridge.json
   # error: Cartridge SHA-256 mismatch (tampered pack): expected ..., got ...
   ```
   Аналогично REST-эндпоинт `POST /api/v1/cartridges/verify` и `POST /api/v1/kb/{id}/cartridges/install` вернут `HTTP 400 Bad Request` с кодом `"CARTRIDGE_INTEGRITY_FAILED"`.
2. **Сценарий Б — злоумышленник пересчитал `pack_sha256`, но не имеет закрытого ключа `partner_elena`.** При проверке подписи `verify_signature_hex(signer_pubkey_hex, computed_sha, signature_hex)` ядро отвергнет пакет с ошибкой `Cartridge Ed25519 signature invalid`.
3. **Установка проверенного внешнего пакета:** загрузите валидный `sla-contract-audit.cartridge.json` через Web UI (`/cartridges` → **«Предметные картриджи»** → загрузка внешнего JSON → **«Проверить подпись»** → **«Установить»**) либо через REST API `POST /api/v1/kb/{id}/cartridges/install` с телом `{"pack": <содержимое JSON>, "run_rules": true, "dry_run": false}`.

---

### 3.6. Чек-лист адвоката перед финализацией `ENTWURF`

Перед тем как перенести выводы из черновика `ENTWURF` в официальный процессуальный документ или заключение для клиента, адвокат проверяет 6 обязательных пунктов:

- [ ] **Подлинность картриджа:** `abrial cartridge verify` подтверждает `pack_sha256` и `ed25519_verified: true`.
- [ ] **Ось 1 — нет проваленных тестов и опровергнутых листов:** `kernel_valid: true`, `tests_failed: 0`, `refuted_leaves_count: 0`.
- [ ] **Ось 1 — разобран каждый `stale`, `mentioned` и `@[megatheorem]` лист:** отменённые прецеденты (как `Precedent_Overruled_2018`) исключены из аргументации; по каждому `@[megatheorem]`-прецеденту выполнена самостоятельная юридическая проверка применимости.
- [ ] **Ось 2 — закрыты `Discrepancy Notes`:** все расхождения перевода (`dropped_condition`, `oversimplified`, `specialized_case`, `diverged_from_source`) проанализированы независимым адвокатом (`Author != Auditor`) и сопоставлены с оригиналом договора по `LawAnchor`.
- [ ] **Зафиксирован аудиторский артефакт:** экспортированы zero-sorry `.lean`, `formalization.yaml` и паспорт `LegalAdvocacyPassport` с Ed25519-подписью и SHA-256 дайджестом.
- [ ] **Соблюдена граница §§ 6–8 RDG:** итоговый правовой документ проверен, отредактирован и подписан лично уполномоченным адвокатом.
