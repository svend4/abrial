# План Этапа 7: Полные операции БД (Abris Core API), инварианты `CATEG` и управление схемой

**Цель этапа:** закрыть разрыв между возможностями `abrial-core`, спецификацией операций БД из [abrisref.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisref.htm) / [ddl.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/ddl.htm) и внешним REST/UI-слоем — добавить недостающие CRUD-операции над объектами и схемой, обеспечить строгость категорий `CATEG`, реализовать выборочный экспорт `.AB` и вывести всё это в API и браузерный интерфейс.

> [!NOTE]
> Ограничение сохраняется: существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`) и `backend/migrations/` не модифицируются.

---

## Блок 7.1 — Core-операции БД, инварианты `CATEG` и выборочный экспорт (`abrial-core`)

1. **Переименование объекта — `rename_object` (`RENAME`, `abrisref.htm:5826-5869`):**
   - В [storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs) и [tx.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/tx.rs):
     - Добавить `pub fn rename_object(&mut self, id: ObjectId, new_name: &str) -> AbrialResult<()>` + запись `UndoEntry::RenameObject { id, old_name }` в `UndoLog`.
     - Запретить переименование Nucleo-объектов, анонимных `DATA`/`Value`-объектов, пустых имён и конфликтующих имён в том же словаре (`global_dict` или `local_dict`).
     - Переиндексировать `global_dict`/`local_dict`, обновить `GENLK`-факт именования (если это локальный объект) и пересортировать затронутые `SET`-аспекты.
2. **Переключение унарного аспекта — `toggle_unary_fact` (`_SWAP`, `abrisref.htm:7526-7578`):**
   - В `storage.rs`: `pub fn toggle_unary_fact(&mut self, link_id: ObjectId, obj_id: ObjectId) -> AbrialResult<bool>` — проверяет `arity == 1 && ltype == LinkType::Real`; если факт существует — удаляет и возвращает `false`, иначе вставляет и возвращает `true`.
3. **Полиморфный список объектов и очистка локальных детей (`storage.rs`):**
   - Добавить `pub fn objects_of_class(&self, class_id: ObjectId, include_subclasses: bool) -> AbrialResult<Vec<ObjectId>>`.
   - Исправить `find_item`: при поиске в конкретном `ITEM`-классе с подклассами тоже учитывать `ISA` (а не только для `SUPER`/`TOBJ`).
   - В `delete_object_visited`: каскадно удалять локальных детей (`local_dict` с `parent_scope == Some(id)`), чтобы не оставалось осиротевших записей в `local_dict`.
4. **Инварианты `CATEG` (`ITEM` / `DATA` / `SUPER` / `VALUE`) (`ddl.htm:325-339`, `nucleo.htm:198`):**
   - В `get_or_create_item` и `get_or_create_local_item`: если существующий объект не найден, запрещать **создание нового** экземпляра в классах категорий `Categ::Super` (абстрактный суперкласс), `Categ::Data` (только анонимные `#id`) и `Categ::Value` (только скалярные литералы).
   - В `create_data_object`: требовать `Categ::Data` (отвергать `ITEM`/`SUPER`/`VALUE`).
5. **Удаление пользовательских элементов схемы (`storage.rs`):**
   - `delete_rule(&mut self, name: &str)` — удаляет правило, его `RULE`-объект и записи в `rules_by_predicate`.
   - `delete_association(&mut self, link_name: &str)` — удаляет VR-клаузы и возвращает `LTYPE` связи в `REAL`.
   - `delete_link(&mut self, link_name: &str)` — удаляет пользовательскую связь, все её факты, `SLOT`-дескрипторы, VR и ссылки в `rules_by_predicate` (отвергая Nucleo).
   - `delete_class(&mut self, class_name: &str)` — удаляет пользовательский класс (отвергая Nucleo, классы с подклассами и классы, используемые как домены пользовательских связей; удаляя оставшиеся экземпляры).
   - `remove_isa(&mut self, sub: ObjectId, sup: ObjectId)` — снимает пользовательское `ISA`-наследование и его рефлексивный факт.
6. **Выборочный экспорт `.AB` DDL (`CODE`/`SAVE TYPE=...`, `abrisref.htm:1299, 6052`):**
   - В [serializer.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/serializer.rs) и [lib.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/lib.rs):
     - Добавить `pub enum ExportScope { All, Struct, Data, Classes, Links }` и `export_ddl_scoped(net, scope)`.
     - Сохранить `export_ddl(net)` как синоним `ExportScope::All` для 100% обратной совместимости.

---

## Блок 7.2 — Расширение REST API (`abrial-server`)

Все новые эндпоинты в [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs) поддерживают `If-Match`, `ETag`, `Undo`/`Redo`, `journal.jsonl` и снапшоты ревизий:

| Метод и путь | Операция (Abris 1 / Core) | Детали |
|---|---|---|
| `GET /api/v1/kb/{id}/objects` | `OBJ` / `objects_of_class` | Фильтры `?class=&search=&include_subclasses=true&limit=&offset=`, возвращает список объектов (`object_id`, `display`, `name`, `class_name`, `categ`, `value`, `is_nucleo`) + `ETag`. |
| `POST /api/v1/kb/{id}/objects` | `_NITM` | Создаёт `ITEM` (`{class, name}`), локальный путь (`{class, path}`) или анонимный `DATA` (`{class, anonymous: true}`) → `201 Created` + `object_id` + `ETag`. |
| `PATCH /api/v1/kb/{id}/objects/{oid}` | `RENAME` / `_TEXT` | `{name: "..."}` → `rename_object`; `{value: 42\|"txt"\|3.5}` → `update_value_tx` с полным прогоном правил и трассировкой! |
| `DELETE /api/v1/kb/{id}/objects/{oid}` | `_DELI` | Удаляет объект с транзитивным `HOLD`-каскадом → `204 No Content` + `ETag`. |
| `DELETE /api/v1/kb/{id}/nav/{oid}/aspects/{link}/{aspect}` | `_DELA` | Удаляет все не-`HOLD` факты данного аспекта (возвращает `409 HOLDING_ASPECT_PROTECTED` на `HOLD`-аспектах). |
| `POST /api/v1/kb/{id}/unary/toggle` | `_SWAP` | `{link_name, object_id}` → переключает унарный факт и возвращает `{present: true|false, revision}`. |
| `DELETE /api/v1/kb/{id}/schema/{kind}/{name}` | Удаление схемы | `kind` ∈ `class \| link \| rule \| association` → вызывает `delete_*` (защита Nucleo `409`). |
| `GET /api/v1/kb/{id}/export?scope=...` | `CODE` / `SAVE TYPE=...` | Параметр `scope=all\|struct\|data\|classes\|links` (по умолчанию `all`). |
| `GET /api/v1/kb/{id}/nav/{oid}?include_empty=true` | `FORALLASP` | Опционально возвращает также пустые применимые аспекты (`nav_all_aspects`), включая унаследованные по `ISA`. |

---

## Блок 7.3 — Обновление UI (`frontend`)

1. **[client.ts](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/api/client.ts):**
   - Добавить методы `listObjects`, `createObject`, `updateObject`, `deleteObject`, `clearAspectLinks`, `toggleUnary`, `deleteSchemaItem`, плюс `scope` в `exportDdl` и `includeEmpty` в `navigateObject`.
2. **[KnowledgeGraph.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/KnowledgeGraph.tsx) (Object-Aspect Navigator):**
   - Inline-форма **Rename / Edit Value** (`PATCH /objects/{oid}` с `If-Match`) и кнопка **Delete Object** (`DELETE /objects/{oid}` с `If-Match`) для пользовательских объектов.
   - Чекбокс **Show empty aspects (`FORALLASP`)** в панели навигатора.
   - Кнопка **Clear (`_DELA`)** у непустых не-виртуальных аспектов (корректно отображает `HOLD`-ошибку при защите).
3. **[WorkspaceOverview.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/WorkspaceOverview.tsx):**
   - Селектор области экспорта `.AB` (`All` / `Struct` / `Data` / `Classes` / `Links`) рядом с кнопкой Export.
   - Кнопка удаления (`×`) в таблицах пользовательских классов, связей, виртуальных ассоциаций и правил (с пробросом `If-Match` и обновлением ревизии).

---

## План верификации Этапа 7

1. **Новые тесты ядра (`backend/crates/abrial-core/tests/stage7_db_ops_and_categ.rs`):**
   - `rename_object` (глобальный и локальный `GENLK`-объект, защита от коллизии имён, откат в `UndoLog`).
   - `toggle_unary_fact` (`_SWAP`: false→true→false, ошибка на не-унарной связи).
   - `objects_of_class` (с `include_subclasses = false` и `true`) + полиморфный `find_item` на `ITEM`-суперклассе.
   - Инварианты `CATEG`: запрет создания экземпляра `SUPER`, запрет именования `DATA`/`VALUE`, запрет `create_data_object` на `ITEM`/`SUPER`.
   - `delete_rule`, `delete_association`, `delete_link`, `delete_class`, `remove_isa` + защита Nucleo.
   - `export_ddl_scoped` для всех 5 режимов (`All`, `Struct`, `Data`, `Classes`, `Links`).
2. **Новый серверный интеграционный тест (`backend/crates/abrial-server/tests/stage7_api.rs`):**
   - Полный сквозной прогон `POST /objects` (`_NITM`), `GET /objects`, `PATCH /objects/{oid}` (`RENAME` и `_TEXT` с запуском правил!), `POST /unary/toggle` (`_SWAP`), `DELETE /nav/{oid}/aspects/...` (`_DELA` + `409` на `HOLD`), `DELETE /objects/{oid}` (`_DELI`), `DELETE /schema/...`, `GET /export?scope=struct|data`, `GET /nav/{oid}?include_empty=true` и проверка `Undo` после мутаций!
3. **Новые UI-тесты (`frontend/src/App.test.tsx`) + полный прогон:**
   - Rename + Delete Object + Clear Aspect + `FORALLASP` в `KnowledgeGraph`; Scoped Export + Delete Schema Item в `WorkspaceOverview`.
   - `cargo fmt --check`, все Rust-тесты в `rust:latest` (`-D warnings`), `tsc`, `eslint`, `vitest`, `vite build`, пересборка живого `docker compose` и живой HTTP smoke-test.
