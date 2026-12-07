# План Этапа 8B: Полная рефлексивная материализация `Nucleo` (схема, ключи, UI-связи, AST `VR` и `RULE`)

**Цель этапа:** довести рефлексивность `Nucleo` до полного соответствия спецификации [nucleo.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/nucleo.htm#L827-L999), чтобы вся структура базы знаний — классы, слоты, составные ключи, именованные объекты, виртуальные ассоциации (`VR`) и активные правила (`RULE`) — была полноценно материализована в сети и доступна для мета-запросов через обычный движок запросов (`query_str` / `POST /query`) без засорения пользовательского `.AB`-экспорта, `GET /facts`, `GET /objects` и `GET /graph`.

> [!NOTE]
> Ограничение сохраняется: существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`) и `backend/migrations/` не модифицируются.

---

## Блок 8B.1 — Выравнивание метамодели `Nucleo` с `nucleo.htm` ([nucleo.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/nucleo.rs))

1. **Добавить 8 документированных UI-связей (`nucleo.htm:870-910`):**
   - `BODYATR:LINK(BODYATR:&CLASS, BODY_OF:{SLOT})`
   - `ROOTATR:LINK(ROOTATR:&CLASS, ROOT_OF:{SLOT})`
   - `TITLE:LINK(TITLE:&SLOT, TITLE_OF:STR)`
   - `TITLR:LINK(TITLER:&SLOT, TITLEROF:STR)`
   - `MASK:LINK(MASK:&SLOT, MASK_OF:STR)`
   - `NO_TXT:LINK(NO_TXT:&SLOT, NO_TXT_OF:STR)`
   - `WIDE:LINK(WIDE:&SLOT, WIDE_OF:INT)`
   - `WIDER:LINK(WIDER:&SLOT, WIDER_OF:INT)`
   - Итоговое число базовых связей `Nucleo`: **64** в режиме v3.0 (и **60** в `strict_v16`, без `NICKNAME`/`COMMENT`/`MOD`/`STRLEN`); обновить 2 точных счётчика в [nucleo_and_schema.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/tests/nucleo_and_schema.rs#L15-L51).
2. **Привести к точной арности и порядку аргументов по `nucleo.htm`:**
   - `ANAME:LINK(ASPECTS:{&LINK}, ANAM2:[STR], ASPOFLK:SLOT)` (3-арная, `GENLK` для `SLOT`).
   - `VNAME:LINK(VARIABLES:{&LINK}, VNAM2:[STR], VAR_OF_REL:VARI)` (3-арная, `GENLK` для `VARI`).
   - `RVARS:LINK(VARS:{&RULE}, VNAME:[STR], RULE:RVAR)` (3-арная, `GENLK` для `RVAR`).
   - `SL_LK:LINK(LINK_SLOTS:(&LINK), SLOT_LINK:SLOT)` (порядок `(LINK, SLOT)` вместо `(SLOT, LINK)`).
   - `ASPKEY:LINK(ASPKEY:{&SLOT}, KEYASP:(&KEY_))` (порядок `(SLOT, KEY_)` вместо `(KEY, SLOT)`).
   - `VARIS:LINK(VARIS:(&SLOT), VAR_OF:&VARI)` (домен 1-го аспекта `SLOT` вместо `LINK`).
   - Проставить `GENLK` у bootstrap-классов `SLOT` (`ANAME`), `VARI` (`VNAME`), `RVAR` (`RVARS`) и испустить соответствующие факты `GENLK`/`LOCAL`/`POLY(NAME\ITEMS)` при бутстрапе `emit_nucleo_reflexive_facts`.
3. **Единые предикаты фильтрации метаданных на `NucleoIds` и `Network`:**
   - `NucleoIds::is_meta_class(cid)` (`CLASS`, `LINK`, `SLOT`, `RULE`, `KEY_`, `ALT`, `COND`, `RALT`, `RCOND`, `VARI`, `RVAR`, `REF`, `LITER`).
   - `NucleoIds::is_auto_reflexive_link(lid)` (33 авто-материализуемых мета-отношения `NAME`..`REP`, **исключая** пользовательские метаданные `NICKNAME`, `COMMENT` и 8 UI-связей — чтобы факты пользователя в `TITLE`/`MASK`/`NICKNAME`/`COMMENT` сохранялись в `.AB`-экспорте и видны в `GET /facts`).
   - `Network::is_meta_object(oid)` (отличает мета-дескрипторы и служебные `STR`/`AVAL`-литералы, привязанные *только* к авто-рефлексивным фактам, от пользовательских данных).
   - Подключить эти хелперы в [serializer.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/ddl/serializer.rs), [graph.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/graph.rs) и [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs), чтобы убрать дублирование списков `skip_reflexive` и гарантировать 100% чистый round-trip `.AB`, `GET /facts`, `GET /objects` и `GET /graph`.

---

## Блок 8B.2 — Материализация `NAME`, `ANAME`, `KEYS` и `ASPKEY` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs))

1. **`NAME(Class, "ObjName", Obj)`**:
   - Автоматически материализуется при создании пользовательского глобального именованного `ITEM`-объекта (`get_or_create_item`).
   - При `rename_object` синхронно обновляет `STR`-значение в факте `NAME` (с записью `RestoreObjectValue` в `UndoLog`, чтобы `rollback_to` восстанавливал и `NAME`!).
   - При `delete_object` факт `NAME` автоматически ретрагируется вместе со всеми инцидентными фактами.
2. **`ANAME(Link, "AspectName", Slot)`**:
   - Материализуется в `emit_nucleo_reflexive_facts` для системных связей и в `define_link` для всех пользовательских связей.
3. **`KEYS(Link, KeyObj)` и `ASPKEY(Slot, KeyObj)`**:
   - В `define_link` для каждого объявленного составного ключа `KEY(a1, a2, ...)` создаётся дескриптор `key_id: KEY_` (`Categ::Data`), материализуется `KEYS(link_id, key_id)` и для каждого слота ключа — `ASPKEY(slot_id, key_id)`.
   - При `delete_link` все созданные `KEY_`-дескрипторы этой связи аккуратно удаляются (с отслеживанием в `link_key_objects: HashMap<ObjectId, Vec<ObjectId>>`).

---

## Блок 8B.3 — Полная рефлексивная материализация AST для `VR` и `RULE` ([storage.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/storage.rs))

1. **Виртуальные ассоциации (`add_association_clause` / `delete_association` / `delete_link`):**
   - Для каждой Horn-клаузы `Rel(h1, ..., hn) :- a1, ..., am.`:
     - Создаётся объект `alt_id: ALT` (`Categ::Data`), факт `ALTS(link_id, alt_id)`.
     - Для каждой переменной `v` в голове/теле создаётся (или переиспользуется в области видимости `link_id`) локальный объект `vari_id: VARI` с фактом `VNAME(link_id, "v", vari_id)` и связью с клаузой `ALVA(alt_id, vari_id)`.
     - Для переменных головы `h_i` (и параметров аспектов `param_names`) создаётся `VARIS(slot_i, vari_id)`.
     - Для каждого атома тела `a_j`:
       - Создаётся `cond_id: COND` (`Categ::Data`), `CONDI(alt_id, cond_id)`, `PRED(cond_id, pred_link_id)` (при разрешении предиката учитывать 2-арный `NAME` / `MOD` / `STRLEN` / пользовательские связи).
       - Кванторы: `NEG(cond_id)` / `ONCE(cond_id)` / `REP(cond_id)`.
       - Аргументы атома в порядке `LIST` через `MEMS(cond_id, arg_amem)`:
         - переменная → `vari_id` (`VARI` ⊂ `AMEM`);
         - литерал (`Int`/`Num`/`Str`) → создаётся `lit_id: LITER` + `LVAL(lit_id, val_oid)` (`LITER` ⊂ `AMEM`);
         - константный объект (`Obj:Class` / `#id`) → создаётся `ref_id: REF` + `ROBJ(ref_id, target_oid)` (`REF` ⊂ `AMEM`).
   - Все созданные объекты AST (`ALT`, `COND`, `VARI`, `REF`, `LITER`) регистрируются в `vr_ast_objects: HashMap<ObjectId, Vec<ObjectId>>` и полностью удаляются при `delete_association` и `delete_link`.

2. **Активные правила (`add_rule` / `delete_rule`):**
   - Для каждого правила `RuleName: RULE(lhs_1, ... => alt1 | alt2)`:
     - Для каждой переменной `v` в LHS/RHS создаётся локальный объект `rvar_id: RVAR` с `RVARS(rule_id, "v", rvar_id)`.
     - Для каждого LHS-атома создаётся `rcond_id: RCOND`, `RCONDS(rule_id, rcond_id)`, `RPRED(rcond_id, pred_link_id)`, квантор `NEG`/`ONCE`/`REP` и аргументы в `LIST`-порядке через `RARGS(rcond_id, rvar_id | liter_id | ref_id)`.
     - Для каждой `|`-альтернативы RHS создаётся `ralt_id: RALT`, `RALTS(rule_id, ralt_id)`, и для каждого действия в ветке — `rcond_id: RCOND`, `RACTS(ralt_id, rcond_id)`, `RPRED(rcond_id, pred_link_id)`, квантор `NEG`/`ONCE`/`REP` и `RARGS(...)`.
   - Все созданные объекты AST правила регистрируются в `rule_ast_objects: HashMap<ObjectId, Vec<ObjectId>>` и полностью удаляются при `delete_rule`.

---

## План верификации Этапа 8B

1. **Новые тесты ядра (`backend/crates/abrial-core/tests/stage8b_reflexive_nucleo.rs`):**
   - Проверка 8 UI-связей (`TITLE`, `MASK`, `WIDE`, `BODYATR`, ...): пользовательские аннотации `TITLE(slot, "Заголовок")` загружаются, запрашиваются и **сохраняются** в `.AB`-экспорте!
   - Мета-запросы по схеме:
     - `NAME(Person, ObjName, Obj)` находит всех именованных `Person`, обновляется после `rename_object` и откатывается по `Savepoint`.
     - `ANAME(Supply, AspName, Slot)` и `SL_LK(Supply, Slot)` возвращают все слоты связи в правильном порядке.
     - `KEYS(Enrollment, K), ASPKEY(S, K), ANAME(Enrollment, AspName, S)` возвращает точный состав составного ключа `KEY(Student, Course)`.
   - **Мета-запросы по AST виртуальных ассоциаций (`VR`)**:
     - Запрос *«какие предикаты вызываются в определении `Брат`»*: `ALTS(Брат, A), CONDI(A, C), PRED(C, P)` возвращает `Родитель`, `Пол`, `NE`!
     - `VNAME(Брат, VarName, V)` возвращает `X`, `Y`, `Z`; `ROBJ`/`LVAL` возвращают константы/литералы; `NEG`/`ONCE`/`REP` фиксируют кванторы в теле VR!
     - `delete_association("Брат")` полностью очищает все `ALTS`/`CONDI`/`VNAME`/`VARIS`/`MEMS` факты и объекты AST.
   - **Мета-запросы по AST активных правил (`RULE`)**:
     - Запрос *«какие правила проверяют предикат `Beg` в LHS и сколько альтернатив `|` у `Rule1`»*: `RCONDS(R, C), RPRED(C, Beg)` и `RALTS(Rule1, Alt), RACTS(Alt, Act), RPRED(Act, P)` + `RVARS`, `RARGS`, `LVAL`, `NEG`/`ONCE`/`REP`!
     - `delete_rule` полностью очищает все `RCONDS`/`RALTS`/`RACTS`/`RVARS`/`RARGS` факты и объекты AST.
   - Проверка чистоты вывода: `export_ddl` (lossless round-trip на `class1.AB`, `TestDB.ab`, `family`, `calendar`) и `to_graph(Data, false)` **не засоряются** служебными мета-объектами и фактами AST!
2. **Серверный интеграционный тест (`backend/crates/abrial-server/tests/stage8b_api.rs`):**
   - `POST /api/v1/kb/calendar/query` с мета-запросами `RALTS(Rule1, A)`, `RCONDS(R, C)`, `VNAME(Брат, Name, V)` на `family`, проверка что `GET /objects` и `GET /facts` (при `include_nucleo=false`) остаются чистыми, а `GET /facts?include_nucleo=true&relation=RPRED` возвращает мета-факты правил!
3. **Полный прогон:**
   - `cargo fmt --check`, все Rust-тесты в Docker `rust:latest` (`-D warnings`), `vitest` / `tsc` / `eslint` / `vite build`, пересборка живого `docker compose` + живой HTTP smoke-test мета-запроса на `http://localhost:3000`.
