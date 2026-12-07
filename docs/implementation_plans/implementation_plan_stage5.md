# План Этапа 5: Пошаговое укрепление ядра и сервера (от простого к сложному)

## Дорожная карта по этапам (от простого к сложному)

Чтобы двигаться безопасно, без больших «рискованных переписываний» и с зелёными тестами на каждом коммите, закрытие пробелов из [core_implementation_gap_audit.md](file:///C:/Users/stefan/.gemini/antigravity/brain/3e210744-b299-486d-bdcd-918019627257/core_implementation_gap_audit.md) разбито на 4 последовательных этапа:

| Этап | Фокус | Сложность и радиус изменений |
|---|---|---|
| **Этап 5 (текущий)** | **Простые точечные P0-исправления ядра и сервера (Quick Wins)** | Низкая сложность, локальные правки: `Nucleo`/примитивы, DDL-парсер, каскад `HOLD`, `GENLK`-факт, savepoint LHS и `~` в RHS, `ETag` + `ISA`/`CATEG` в `POST /facts` + `If-Match` в UI. |
| **Этап 6** | **Семантика VR и активных правил 2006** | Средняя сложность: динамическая перестановка атомов тела VR/LHS (`LR`, `SX`), аккумулятор `@` по ссылке, детектор циклов/tabling в рекурсивных VR, прозрачность `VIRT` в `nav.rs`, переработка `TxGuards` для ромбовидных DAG (`W1 -> {W2, W3} -> W4`) и глубокий бэктрекинг. |
| **Этап 7** | **Полные операции БД (Abris Core API) и строгость `Nucleo`** | Средняя сложность: REST + UI для `_DELI`/`_DELA`/`_TEXT`/`GET+POST /objects`, добавление `rename_object` (`RENAME`), `toggle_unary_fact` (`_SWAP`), удаление элементов схемы, проверка инвариантов `CATEG`, выборочный экспорт DDL, выравнивание сигнатур `Nucleo`. |
| **Этап 8** | **Эксплуатационная надёжность `abrial-server` и безопасность** | Средняя/высокая: пул воркеров вместо неограниченного `thread::spawn`, устранение `.unwrap()` на `RwLock`, базовая аутентификация + rate limiting + security headers, access logs + `/metrics`, OpenAPI-спека и Playwright E2E. |

---

## Детальный план Этапа 5 (Quick Wins — локальные P0-фиксы)

> [!NOTE]
> Ограничение из предыдущих этапов сохраняется: **не изменяем** существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`) и `backend/migrations/`. Меняем только исходный код в `backend/` и `frontend/`.

### Блок 5.1 — `Nucleo` и примитивы (`abrial-core`)
1. **[nucleo.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/nucleo.rs):**
   - Исправить `KEY` с `Categ::Data` на `Categ::Item` (`nucleo.htm:961`).
   - Добавить пропущенное ребро `ISA(VAR, AMEM)` (`nucleo.htm:996`, становится 14/14).
   - Зарегистрировать `MOD` и `STRLEN` как `LinkType::Prim` в `Nucleo` (для v3.0-режима `!strict_v16`), чтобы `add_rule` распознавал их как примитивы, а не как транзиентные `Event`-связи.
2. **[storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs):**
   - В `add_rule` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs#L898-L935)): пропускать примитивы `PrimitiveOp::from_name` (с проверкой арности для `NAME`) и **не** индексировать отрицаемые атомы `Quantifier::Neg` (`~Event(...)`, `~Rel(...)`) в `event_pred_ids` / `real_pred_ids` (исправляет критический баг потери `REAL`-триггеров).
   - В `insert_fact_raw` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs#L1320-L1340)): запрещать прямую вставку фактов в `LinkType::Virt` и `LinkType::Prim` (возвращать `AbrialError::Schema`), если это не bootstrap.
3. **[vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs) и [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs) — снятие коллизии `NAME` и баги примитивов:**
   - Вспомогательная функция `resolve_primitive(rel_name, arity) -> Option<PrimitiveOp>`: для `NAME` срабатывает **только при арности 2**, а 3-арный `NAME(Class, Str, Obj)` уходит в обычную Nucleo-связь `NAME` (`vr.rs`, `rules.rs`, `storage.rs`).
   - В [primitives.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/primitives.rs#L187-L222):
     - `NE`: возвращать `false`, если хотя бы один из аргументов не связан (`a_obj.is_none() && a_val.is_none()` или `b_obj.is_none() && b_val.is_none()`), а не `!false == true`.
     - `GT`/`GE`/`LT`/`LE`: если оба аргумента — не-`Value` сущности (`ITEM`), сравнивать их отображаемые имена (`display_object`), чтобы работал канонический пример `GT(T1, T)` на `Дата:CLASS()` (`ddl.htm:580`).
   - Во всех ветках примитивов в `vr.rs` и `rules.rs`: игнорировать запись в `env`, если имя целевой переменной `"_"` (чтобы несколько `_` оставались независимыми).
   - В [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs#L325-L343): учитывать `atom.quantifier == Quantifier::Neg` для примитивов в RHS (например `~GT(B, 0)` проходит, когда `GT(B, 0)` вернул `false` и откатывает побочные эффекты).
   - В [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs#L743-L748): при LHS-матчинге примитивов защищать БД от мутаций/утечек объектов — для чистых проверок (`EQ`/`NE`/`GT`/`GE`/`LT`/`LE`) не создавать объекты вообще, а для конструирующих (`INT`/`NUM`/`STR`/`ADD`/`SUB` как в `Rule3`) вычислять через savepoint или очищать временные объекты при откате ветки, запрещая `LET`/`SET`-мутации живой БД на этапе LHS.

### Блок 5.2 — DDL-парсер, транзитивный `HOLD`, `GENLK` и `UndoLog` (`abrial-core`)
4. **Безпотерьный `[T]` ([parser.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/parser.rs#L372-L377)):**
   - Убрать принудительное `is_ref = true` для `AspectType::Target` (строка 373 уже гарантирует `hold = false` для `Target`). Тогда `[T]`, `[&T]` и `[*T]` сохраняются и экспортируются через `format_ddl()` 1-в-1 без порчи.
5. **Многословные имена верхнего уровня в DDL ([parser.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/parser.rs#L94-L128)):**
   - Разрешить пробелы (`allow_spaces = true`) в `parse_path`/`parse_name` для объявлений объектов, классов, связей и фактов верхнего уровня, чтобы парсились официальные примеры `ddl.htm`: `Евгений Онегин:Роман`, `Санкт Петербург\Строителей\22:Дом`, `#42:My Class`.
6. **Транзитивный многоуровневый каскад `HOLD` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs#L1219-L1245)):**
   - Добавить внутренний `delete_object_with_visited(id, visited: &mut HashSet<ObjectId>)`, который вызывает `retract_fact_internal_visited(fid, true, visited)` — удаление `A` (или ретракция `A -> B`) корректно каскадно удаляет всю цепочку `HOLD`-зависимых объектов `A -> B -> C` без бесконечной рекурсии и с корректной записью в `UndoLog`.
7. **Материализация 3-арного факта `GENLK` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs#L1063-L1105)):**
   - В `resolve_or_create_path`: при создании/разрешении локального сегмента `Parent\Child` для класса `seg_cls` с `genlk_id = Some(lid)` (3-арная связь `(Parent, STR, Child)`), автоматически вставлять соответствующий 3-арный факт именования (если его ещё нет), чтобы запросы по `GENLK`-связи возвращали созданные объекты. Также исправить определение `parent_cls` для самоссылочных `GENLK` (когда два не-`STR` аспекта имеют домен `curr_cls`).
8. **Сохранение `old_class_id` в `UndoEntry::RestoreObjectValue` ([tx.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/tx.rs#L30-L33), [storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs#L1195-L1200,L1750-L1787)):**
   - Добавить поле `old_class_id: ObjectId` и восстанавливать его при откате.

### Блок 5.3 — Точечные исправления `abrial-server` и `frontend`
9. **Реальный HTTP-заголовок `ETag` ([http.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/http.rs#L58-L134), [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):**
   - Добавить `pub etag: Option<String>` + `.with_etag(rev)` в `HttpResponse` и выводить `ETag: "<rev>"` во всех workspace-ответах (`GET /kb/{id}`, мутации, `GET /facts`, `GET /graph`, `GET /export`), синхронизировав с уже объявленным `Access-Control-Expose-Headers: ETag`.
10. **Синхронизация `ISA`/`CATEG` в `POST /api/v1/kb/{id}/facts` ([router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs#L834-L865)):**
    - При получении `ISA(Sub, Super)` или `CATEG(Cls, Cat)` через `POST /facts` (когда `!is_event`) маршрутизировать вызов через `add_isa` / `set_class_categ` (аналогично CLI REPL), чтобы `ClassDef.parents` / `ClassDef.categ` оставались консистентны.
11. **Передача `If-Match` (`expectedRevision`) во всех UI-мутациях ([App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx), [FactList.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/FactList.tsx), [KnowledgeGraph.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/KnowledgeGraph.tsx)):**
    - Прокинуть `currentRevision?: number` из `App.tsx` в `FactList` и `KnowledgeGraph` и передавать его в `assertFact`, `assertEvent`, `deleteFact`, `moveListFact` для единой защиты от перезаписи устаревших ревизий во всём UI.

---

## План верификации Этапа 5

1. **Новые модульные и интеграционные тесты в `abrial-core` (`tests/stage5_core_fixes.rs`):**
   - `KEY` имеет `Categ::Item`, `is_subclass_of(VAR, AMEM) == true`.
   - Правила с `MOD`, `STRLEN` и `~Event` в LHS корректно срабатывают; 3-арный `NAME` не затеняется 2-арным примитивом `NAME`.
   - `NE` с несвязанной переменной возвращает `false`; `GT`/`LT` работают на `ITEM`-датах (`ddl.htm:580`); `_` в примитивах независим; `~GT(B, 0)` в RHS работает; LHS-проверка не утекает `INT`-объектами при откате.
   - Прямая вставка в `VIRT`/`PRIM` возвращает ошибку схемы.
   - `[T]`, `[&T]`, `[*T]` проходят lossless round-trip без порчи в `[&T]`.
   - Многословные имена `Евгений Онегин:Роман` и `Санкт Петербург\Строителей\22:Дом` парсятся и создают 3-арные `GENLK`-факты.
   - Многоуровневый каскад `HOLD` (`A -> B -> C`) удаляет всю цепочку при `delete_object(A)` и `retract_fact(A->B)` и полностью восстанавливается при `rollback_to`.
2. **Новые серверные тесты в `abrial-server`:**
   - Наличие заголовка `ETag: "<rev>"` в ответах API.
   - `POST /facts` с `ISA(Sub, Super)` обновляет `ClassDef.parents` в `GET /kb/{id}`.
3. **Frontend тесты (`App.test.tsx`) + статические проверки:**
   - Проверка проброса `If-Match` из `FactList` и `KnowledgeGraph`.
   - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (в `rust:latest`), плюс `tsc --noEmit`, `eslint --max-warnings 0`, `vitest run`, `vite build` и пересборка живого `docker compose`.
