# План реализации — Этап 4: Интерактивный граф, редактирование из навигатора, диффы ревизий и полнота языка v3.0

> **Точка отсчёта:** Этапы 1–3 (`ef82821`, `ead90e9`, `a5b8cec`) завершены и проверены; живой персистентный стек работает на `http://localhost:3000`.  
> **Ограничение области (без изменений):** никакие файлы документации (`.md`, `.htm`, `.zip`, `class1.AB`, `TestDB.ab`, `out_*.txt`, `remarks.ab`) и `backend/migrations/` не модифицируются.

---

## Обзор архитектуры Этапа 4

```mermaid
flowchart TB
    subgraph CORE["abrial-core (Rust std)"]
        G["graph.rs: GraphQuery (search, relation, class, BFS ego-graph 1..3 hops)"]
        VR["vr.rs: DerivationNode + fact_id / object_ids + true _ wildcards"]
        V3["v3.0 completeness: TestDB.ab round-trip, NAME/STRLEN/MOD, RULE LHS/RHS quantifiers"]
    end

    subgraph SRV["abrial-server (Rust std)"]
        LIST["POST /kb/:id/list/move (LIST MOVE + undo + persist)"]
        REV["revisions/rev-N.ab + GET /revisions + GET /diff + POST /revisions/:n/restore"]
        DIFF["diff.rs: zero-dep LCS unified line diff"]
    end

    subgraph UI["frontend (React + D3)"]
        KG["KnowledgeGraph.tsx: search, filters, Ego-Graph, VR path highlight, SVG/PNG export"]
        NAV["Object-Aspect Navigator: inline +Fact, ×Retract, LIST ↑/↓ MOVE"]
        HIST["WorkspaceOverview.tsx History tab: rev diff viewer + Restore rev #N"]
        SS["SemanticSearch.tsx: button 'Highlight on Graph'"]
    end

    CORE --> SRV --> UI
```

---

## Подэтапы реализации

### 4.1. Умный граф, Ego-Graph и подсветка путей вывода VR (`abrial-core` + `abrial-server`)

1. **Фильтрация и BFS Ego-Graph на сервере** ([graph.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/graph.rs), [json.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/json.rs), [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):
   - Добавить структуру `GraphQuery` и метод `Network::to_graph_filtered(&self, query: &GraphQuery)`:
     - `search: Option<String>` — регистронезависимый поиск узлов по `label` / `class_name` (плюс сохранение смежных рёбер и гиперрёбер).
     - `relation: Option<String>` — фильтр по имени `LINK` (или `ISA`).
     - `class_filter: Option<String>` — фильтр по классу узлов.
     - `focus_object_id: Option<u64>` и `hops: usize` (`1..=3`) — **локальная окрестность (ego-graph)**: BFS от `focus_object_id` (прозрачно шагая через `hyperedge`-хабы `n`-арных связей как через 1 логический шаг!).
   - Расширить `GraphPayload` полями `total_nodes`, `total_edges`, `focus_object_id`, `hops`.
   - Поддержать query-параметры в `GET /api/v1/kb/{id}/graph`: `search`, `relation`, `class`, `focus`, `hops`, сохранив обратную совместимость с существующими `mode`, `include_nucleo`, `limit`.

2. **Точная привязка дерева вывода VR к графу** ([vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs), [json.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/json.rs)):
   - Добавить в `DerivationNode` поля `fact_id: Option<FactId>` и `object_ids: Vec<ObjectId>` (заполняются автоматически при сопоставлении базовых `REAL`-фактов в `vr.rs`).
   - Добавить в JSON-ответ `POST /api/v1/kb/{id}/query` поля `fact_id` и `object_ids` у каждого узла дерева `trace` (полная обратная совместимость).

---

### 4.2. Прямое редактирование из навигатора и `LIST MOVE` API (`abrial-server`)

1. **Эндпоинт переупорядочивания `LIST`-аспектов** ([router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):
   - `POST /api/v1/kb/{id}/list/move` — тело `{ "link_name", "aspect_name", "object_id", "fact_id", "new_pos" }` с поддержкой `If-Match`.
   - Вызывает `Network::move_list_fact(...)`, фиксирует запись `"move_list"` в `undo_stack` и `journal.jsonl`, атомарно обновляет `snapshot.ab` и ревизионный снимок.
   - Убедиться, что `GET /api/v1/kb/{id}/nav/{oid}` возвращает факты в точном текущем порядке `LIST`-аспекта (через `nav_aspect_facts`).

---

### 4.3. Снимки ревизий, `.AB` Diff и откат к любой ревизии (`abrial-server`)

1. **Новый модуль `backend/crates/abrial-server/src/diff.rs`** (чистый Rust `std`, 0 зависимостей):
   - Алгоритм LCS-диффа по строкам `.AB` (с быстрым отсечением общих префикса/суффикса), возвращающий `DiffSummary { from_rev, to_rev, added, removed, unchanged, lines: Vec<DiffLine> }`.
2. **Хранение ревизионных снимков** ([persistence.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/persistence.rs), [state.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/state.rs)):
   - При каждом создании и коммите КБ сохранять неизменяемый снимок ревизии в `<data_dir>/<kb_id>/revisions/rev-<N>.ab` (атомарно, храня последние `MAX_SAVED_REVISIONS = 100` ревизий) + дублировать в `ws.revision_snapshots: BTreeMap<u64, String>` (чтобы диффы и восстановление работали одинаково и в in-memory режиме, и на диске после рестарта!).
3. **Новые эндпоинты `/api/v1`:**
   - `GET /api/v1/kb/{id}/revisions` — список доступных ревизий `{ id, current_revision, revisions: [1, 2, ...] }`.
   - `GET /api/v1/kb/{id}/diff?from=<R1>&to=<R2>` — структурированный построчный дифф `.AB` между двумя ревизиями.
   - `POST /api/v1/kb/{id}/revisions/{rev}/restore` (с `If-Match`) — восстанавливает состояние КБ из снимка `rev-<N>.ab` (с `run_rules=false`), сохраняя текущее состояние в `undo_stack`, увеличивая номер ревизии и дописывая `"restore_rev"` в `journal.jsonl`.

---

### 4.4. Полнота языка Abrial 2006 / v3.0 (`abrial-core`)

1. **Истинные анонимные wildcard-переменные `_`** ([vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs), [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs)):
   - Сейчас `_` в `Родитель(X, _), Родитель(Y, _)` интерпретируется как одна и та же переменная `"_"` и попадает в колонки ответа.
   - Каждое вхождение `_` будет разворачиваться в независимую анонимную переменную (`__wild_0`, `__wild_1`, ...), исключённую из колонок `QueryResult.columns`.
2. **Добивка примитивов и метаданных v3.0** ([primitives.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/primitives.rs), [vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs), [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs), [nucleo.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/nucleo.rs)):
   - Добавить `MOD` (остаток от деления) и `STRLEN` (длина строки) + `NAME(Obj, Str)` (извлечение имени объекта в строковую переменную в VR/правилах) как встроенные `PRIM`-операции.
   - Убедиться в 100%-ном round-trip для `TestDB.ab` (`NICKNAME(CLASS:CLASS, ...)` и `COMMENT(CLASS:CLASS, ...)`) и отдавать метаданные `nickname`/`comment` в `GET /api/v1/kb/{id}` и в инспекторе `WorkspaceOverview`.
   - Покрыть отдельным интеграционным тестом все квантификаторы (`~` отрицание в LHS и ретракция в RHS, `^` cut/once, `@` universal rep) в правилах `RULE` и ассоциациях `VR`, а также встроенный пресет/сниппет `Playlist (LIST + MOVE)` для демонстрации переупорядочивания в UI.

---

### 4.5. Обновление веб-интерфейса (`frontend/`)

1. **Умный граф и редактирование в навигаторе** ([KnowledgeGraph.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/KnowledgeGraph.tsx)):
   - **Панель поиска и фильтров:** поле поиска узлов (`Search node/class...`), выпадающий фильтр по `relation`, ползунок/переключатель **Ego-Graph** (`Full | 1 hop | 2 hops | 3 hops` вокруг выбранного объекта с кнопкой `Clear focus`).
   - **Подсветка путей вывода VR на графе:**
     - Поле **Highlight VR Query** прямо в `/graph` (или переход по кнопке **Highlight on Graph** со страницы `/query`!) — собирает все `fact_id` и `object_ids` из `DerivationNode` и подсвечивает их на D3-графе контрастным золотисто-изумрудным контуром, приглушая остальные узлы/рёбра.
   - **Экспорт графа:** кнопки **Export SVG** и **Export PNG** (чистый клиентский `XMLSerializer` + offscreen `<canvas>` 2x, 0 внешних библиотек).
   - **Интерактивный Object-Aspect Navigator:**
     - Кнопки **↑ / ↓** для каждого факта внутри `LIST`-аспекта (вызывают `POST /list/move` и обновляют порядок).
     - Кнопка **×** для быстрого удаления (retract) не-Nucleo факта прямо из карточки объекта.
     - Мини-форма **+ Assert fact** внизу навигатора для быстрого добавления факта с участием выбранного объекта + кнопка **Focus Ego-Graph** и переход в `/query`.

2. **Переход на граф из VR-запросов** ([SemanticSearch.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/SemanticSearch.tsx)):
   - Кнопка **Highlight on Graph** в строках результата (и для 0-колоночных `TRUE`-доказательств), передающая набор `fact_ids` и `object_ids` через React Router `location.state` прямо на `/graph`.

3. **Диффы и восстановление ревизий** ([WorkspaceOverview.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/WorkspaceOverview.tsx)):
   - Вкладка **History**: селекторы сравнения `From rev` ↔ `To rev` + кнопка **Compare**, отображающая построчный `.AB`-дифф (`+` зелёные / `-` красные строки с номерами строк), а также кнопка **Restore** на каждой сохранённой ревизии (с обновлением `rev #N`, `Undo` и всех вкладок).
   - Блок отображения `NICKNAME` / `COMMENT` (v3.0 метаданные из `TestDB.ab`), если они заданы в КБ.

---

## План верификации

1. **Backend (`rust:latest`, `RUSTFLAGS="-D warnings"`):**
   - Тесты `abrial-core`: BFS ego-graph (включая шаг через 3-арный hyperedge), поиск и фильтр по отношениям, независимые wildcard `_`, `MOD`/`STRLEN`/`NAME`, `TestDB.ab` idempotent round-trip, `DerivationNode` `fact_id`/`object_ids`.
   - Тесты `abrial-server`: `POST /list/move` + рестарт с диска (порядок `LIST` сохраняется), `GET /revisions`, `GET /diff?from=1&to=2`, `POST /revisions/1/restore` (и `Undo` после restore), `GET /graph?focus=...&hops=1&search=...`.
2. **Frontend (`tsc`, `eslint --max-warnings 0`, `Vitest`, `vite build` в `node:22-alpine`):**
   - Новые тесты для: ego-graph/search фильтров, подсветки VR-пути на графе, кнопок `↑`/`↓` `LIST MOVE` и inline-ретракции в навигаторе, сравнения `.AB`-диффа и `Restore rev #N` во вкладке `History`.
3. **Живая проверка в Docker Compose:**
   - Пересобрать контейнеры (`ABRIAL_API_PORT=8001 docker compose up --build -d --wait`), проверить живые эндпоинты `/graph?focus=...&hops=1`, `/list/move`, `/diff`, `/revisions/1/restore` и подтвердить работоспособность на `http://localhost:3000`.

---

## Вопрос перед стартом

Всё вышеперечисленное укладывается в единый связный Этап 4 без внешних зависимостей. Есть ли пожелания по корректировке объёма (например, добавить ли встроенный 5-й пресет `playlist` для быстрой проверки `LIST MOVE` в браузере, или оставить текущие 4 пресета `calendar`, `family`, `banking`, `roget` и добавить шаблон `Playlist (LIST)` в кнопки сниппетов DDL)? *(Рекомендую оставить 4 основных пресета + добавить кнопку сниппета `+ LIST Playlist`, чтобы не перегружать список КБ.)*
