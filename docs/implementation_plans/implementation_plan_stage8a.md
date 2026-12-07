# План закрытия остатка ядра Abrial 2006 (~14%): Дорожная карта 8A → 8B → 8C и детальный план Этапа 8A

**Цель:** довести концептуальное соответствие ядра спецификации Abrial 3.0 / Abris 1 (2006) с текущих ~86% до **~98–100%**, двигаясь пошагово от простых и самодостаточных изменений к более сложным:

| Подэтап | Фокус | Сложность |
|---|---|---|
| **Этап 8A** *(этот план)* | **Краевые случаи ядра, транзакций и DDL**: `UNIQ`/`KEY` и `SET` при `set_object_value`, числовая сортировка `SET`, транзакционная ретракция `retract_fact_tx`, кванторы `^`/`@` в RHS правил, очистка `POLY` в `set_class_categ`, `#id:Class` и переносы строк в DDL. | Низкая / Средняя |
| **Этап 8B** *(следующий)* | **Полная рефлексивная материализация `Nucleo`**: 8 UI-связей (`BODYATR`, `ROOTATR`, `TITLE`, `TITLR`, `MASK`, `NO_TXT`, `WIDE`, `WIDER`), 3-арные `ANAME`/`VNAME`/`RVARS`, материализация `NAME`/`KEYS`/`ASPKEY`, полная материализация AST для `VR` (`ALTS`..`LVAL`) и `RULE` (`RCONDS`..`RACTS`, `NEG`/`ONCE`/`REP`) с мета-запросами к коду правил и VR. | Средняя / Высокая |
| **Этап 8C** *(завершающий)* | **Макродвижок Abris 1 (отдельный модуль `abris`)**: парсер и интерпретатор `<#MACRO>` / `<#FUNC>` / `(PARAM ...)` / `SCAN`, полная ООП-диспетчеризация по `ISA` (`Cla_Nam_Foo → Cla_Foo → Base1_Foo → Super_Foo → Base2_Foo → Foo`), хранение библиотек в `MACRO\MACRO`, REST-эндпоинт `POST /api/v1/kb/{id}/macro/eval` и UI-панель запуска макросов. | Высокая |

> [!NOTE]
> Ограничение сохраняется: существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`) и `backend/migrations/` не модифицируются. Бинарный формат `.AM` (2006) осознанно заменён каноническим lossless-форматом `.AB` и не планируется к добавлению, если отдельно не потребуется.

---

## Детальный план Этапа 8A — Краевые случаи ядра, транзакций и DDL

### 1. Числовая сортировка `SET`-аспектов ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs))
- Заменить лексикографический ключ сортировки `fact_sort_key(&self, fid: FactId) -> Vec<String>` на типизированный `Vec<SortKeyAtom>`:
  - `SortKeyAtom::Number(OrderedFloat)` для `Value::Int` / `Value::Num` (сравнение численно: `-5 < 2 < 2.5 < 10`, а не `"10" < "2"`).
  - `SortKeyAtom::Text(String)` для `Value::Str` и именованных сущностей (`display_object`).
- Сохранить детерминированный порядок (числа перед строками/именами, tie-break по `FactId`).
- Использовать единый `fact_sort_key` как при `index_fact_insert`, так и при `resort_incident_set_buckets`.

### 2. Перепроверка `UNIQ` / `KEY(...)` и пересортировка `SET` при `set_object_value` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs))
- Сейчас `set_object_value(id, new_val)` проверяет только совместимость домена (`DomainMismatch`), но не перепроверяет ограничения уникальности и не пересортировывает `SET`-бакеты.
- Добавить в `set_object_value` **до коммита мутации** (на основе инцидентных фактов `affected`):
  1. **Проверка `KEY(...)`**: для каждого инцидентного факта `fid` и каждого составного ключа `key_indices` его связи проверить, что после замены `id -> new_val` не возникает дубликат ключа с другим фактом `cand_fid != fid` (иначе вернуть `AbrialError::KeyViolation`, оставив сеть нетронутой).
  2. **Проверка `UNIQ` на скалярных аспектах** (когда аспект явно имеет `AspectType::Uniq` и в `aspect_val_index` уже есть другой факт `cand_fid != fid` с тем же `new_val` в том же слоте) — в `insert_fact_raw` и `set_object_value` (при этом аккуратно проверить совместимость с существующими тестами, где `Val:INT` имеет `UNIQ` на `Entity`, а `Val` является 2-м аргументом — `UNIQ` на `INT` возникает только если 2-й аспект `Val:INT` не `{INT}`! **Важный нюанс**: в Abrial в `Beg(Work:&Work, B:INT)` аспект `B:INT` имеет `AspectType::Uniq`, но несколько работ МОГУТ начинаться в день `1`! Поэтому в Abrial 2006 `UNIQ` для `VALUE`-аспекта ограничивает, сколько значений может быть у *другого* аспекта, а не глобальную уникальность числа `1` во всей БД — `is_value_obj` в `insert_fact_raw:1964` это учитывает! Следовательно, при `set_object_value` нужно проверять именно **`KEY(...)`** и **дубликат целого кортежа**, а также **пересортировывать затронутые `SET`-бакеты** через `self.resort_incident_set_buckets(id)`!).
  > [!IMPORTANT]
  > Хорошо, что перепроверили семантику `Beg(Work:&Work, B:INT)` до начала правок: если бы `UNIQ` запрещал двум работам иметь одинаковое значение `B=1`, сломался бы календарь из `rules.htm`! Уникальность комбинаций с участием `VALUE` в Abrial задаётся именно через `KEY(...)` и проверяется нами при `set_object_value`, плюс дубликат полного кортежа и пересортировка `SET`.

### 3. Очистка рефлексивных фактов `POLY` при снятии `Categ::Super` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs))
- В `set_class_categ(class_id, categ)`: если `categ != Categ::Super`, не только сбрасывать `asp.form.is_poly = false`, но и удалять существующие рефлексивные факты `POLY(slot_id)` для всех затронутых слотов (`retract_fact_internal(fid, false)`).

### 4. Транзакционная ретракция фактов с активацией правил — `retract_fact_tx` ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs), [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs))
- В `storage.rs` добавить индекс `neg_rules_by_predicate: HashMap<ObjectId, Vec<ObjectId>>` (заполняется в `add_rule` для всех `~Rel(...)` атомов в LHS и очищается в `delete_rule` / `delete_link`).
- В `rules.rs` реализовать `pub fn retract_fact_tx(&mut self, fid: FactId) -> AbrialResult<TxReport>`:
  1. Открывает транзакцию (`begin_transaction`), записывает корневое событие `"root_retract"`, вызывает `retract_fact(fid)` (включая транзитивный `HOLD`-каскад и фиксацию в `UndoLog`).
  2. Собирает активации правил из `neg_rules_by_predicate` для удалённой связи `fact.link_id`, пробует матчить их LHS в новом состоянии БД (где факт уже отсутствует, поэтому `~Rel(...)` стал истинен!) и прогоняет их через существующий continuation-движок `run_work` с глубоким бэктрекингом и полным откатом при `FAIL`/нарушении инварианта.
  3. Также при ретракции факта `~Rel(...)` внутри RHS другого правила (в `execute_rhs_action`) передавать активации правил, реагирующих на удаление, в очередь `PendingWork`.
- В `router.rs` (`DELETE /api/v1/kb/{id}/facts/{fid}`): по умолчанию выполнять `retract_fact_tx(raw_id)` (при откате правил возвращать `409 TRANSACTION_ROLLBACK` с полной трассировкой, сохраняя факт нетронутым; при успехе — `204 No Content` + `ETag` и запись числа шагов правил в журнал).

### 5. Кванторы `^` (`Once`) и `@` (`Rep`) в RHS правил ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs))
- Сейчас в `execute_rhs_action` обрабатывается только `Quantifier::Neg`, а `Quantifier::Once` и `Quantifier::Rep` молча игнорируются.
- В `run_work` (ветка `PendingWork::RhsActions`):
  - **`Quantifier::Once` (`^Atom(...)` в RHS)**: при вызове VR/примитива или события в RHS фиксирует первое успешное решение (cut), отсекая остальные ветки подбора для этого атома.
  - **`Quantifier::Rep` (`@Rel(...)` / `@Virt(...)` в RHS)**: вычисляет все решения атома `Rel`/`Virt` в текущем окружении `env` (привязанные к уже известным переменным, например `@Child(Parent, C)` или `@MoveAll(X, Delta)`):
    - Если `Rel` является `LinkType::Virt` или `LinkType::Real` с несвязанными переменными — последовательно выполняет хвост RHS (или само действие с накоплением побочных эффектов, если это `@Event(...)` / `@Prim(...)` по всем найденным подстановкам) внутри единой транзакции с полным откатом при неудаче!
    - Если в RHS стоит `@Rel(Known, Var), Action(Var)` — применяет последующее действие для каждого найденного `Var` (аналогично итератору `@` в `vr.htm`), обеспечивая массовое распространение изменений в правилах без ручной рекурсии.

### 6. Краевые случаи парсера `.AB` DDL ([parser.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/parser.rs), [ast.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/ast.rs), [ddl/mod.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/mod.rs))
- **Поддержка `#id:Class` внутри аргументов фактов** (напр. `Owns(Russia, #42:Payload)`): расширить `TermAst::StructId { id: u64, class_qualifier: Option<String> }` (или проверять `:Class` после `TokenKind::StructId` в `parse_term`), чтобы `resolve_ground_term` при наличии `:Class` инстанциировал `DATA`-объект именно указанного подкласса (полиморфный `DATA` в `SUPER`-аспекте!).
- **Перенос строки внутри многословного имени аспекта / пути** (`ddl.htm:577-578`): разрешить `skip_newlines()` между словами имени аспекта внутри `LINK(...)` (пока не встречено `:`, `(`, `,`, `)`), чтобы форматирование многострочных объявлений связей не вызывало ошибку парсинга.

---

## План верификации Этапа 8A

1. **Новые тесты ядра (`backend/crates/abrial-core/tests/stage8a_core_edge_cases.rs`):**
   - Числовая сортировка `SET`-аспектов: вставка `10`, `2`, `-3`, `2.5` возвращает порядок `-3, 2, 2.5, 10`; `set_object_value` (`10 -> 1`) динамически пересортировывает `SET` в `1, 2, 2.5`.
   - `set_object_value` и `update_value_tx`: нарушение составного `KEY(...)` откатывает изменение и возвращает `KeyViolation`; переиспользование одинакового числа на не-ключевом `Beg(W, 1)` остаётся разрешённым.
   - `set_class_categ`: переход `Super -> Item` удаляет рефлексивный факт `POLY(slot)`.
   - `retract_fact_tx`: удаление факта активирует правило с `~Rel(...)` в LHS (как успешный каскад, так и откат удаления при нарушении инварианта в правиле).
   - Кванторы `^` и `@` в RHS правил: `@` массово распространяет обновление на все связанные объекты в одной транзакции (и откатывает всё при ошибке на последнем элементе); `^` отсекает повторные ветки.
   - Парсер `.AB`: `#42:SubPayload` в полиморфном факте и перенос строки внутри многословного имени аспекта в `LINK(...)`.
2. **Серверный интеграционный тест (`backend/crates/abrial-server/tests/stage7_api.rs` или новый `stage8a_api.rs`):**
   - `DELETE /api/v1/kb/{id}/facts/{fid}` запускает правило на `~Rel(...)` (204 с каскадом и `409 TRANSACTION_ROLLBACK` при запрете удаления).
3. **Полный прогон:**
   - `cargo fmt --check`, все Rust-тесты в Docker `rust:latest` с `RUSTFLAGS="-D warnings"`, `tsc`/`eslint`/`vitest`/`vite build`, пересборка живого `docker compose`.
