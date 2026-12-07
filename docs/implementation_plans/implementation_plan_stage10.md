# План реализации Этапа 10: Графо-матричная система спецификаций и доказательств (`Matrix ↔ Graph Workbench`)

## Цель

Объединить работу с **матрицами** и **графами** в **едином синхронном двуедином представлении** поверх ядра `abrial-core`, перенеся ключевые принципы [matrix-graph-method.ru.md](file:///C:/xampp/htdocs/01/pflege/calm-preview/docs/matrix-graph-method.ru.md) в нативную семантическую архитектуру Abrial:

1. **Единый источник истины и обратимость без потерь (`edges_to_cells ↔ cells_to_edges`):** матрица и граф отражают одну и ту же совокупность типизированных ориентированных связей, включая **мультирёбра** между одной парой узлов, обратные направления и изолированные узлы (оси `row_ids` / `col_ids`).
2. **Прямые (`direct` / `REAL`) и составные (`derived` / `VIRT`) пути в одной матрице:** составная ячейка `A → D` автоматически выводится из виртуальной ассоциации Abrial (`VIRT`) с точным списком промежуточных узлов `via` и рёбер `via_edges` из `DerivationNode` и проверкой совместимости роли/версии на стыках.
3. **Эпистемическая строгость и честный знаменатель:** пустая ячейка `·` ≠ запрет; строгое разделение `Declared`, `Described`, `Mentioned`, `Unmeasured`, `MeasuredPass`, `MeasuredFail`, `NeedsReverification`, `HumanVerified`, `Refuted`; при нулевом числе измерений выводится явное `"нет измерений"`.
4. **Устойчивые якоря (`file + anchor + hash + version`) и обратное влияние изменений:** изменение исходного файла или цитаты автоматически вычисляет все зависимые прямые рёбра, транзитивные пути и карточки и (по запросу) переводит их в `NeedsReverification` с сохранением прежнего прогона.
5. **Парное сравнение версий/веток (`Branch A vs Branch B` или `ts A vs ts B`):** единая матрица с вердиктами `Match` / `Improved` / `Regression` / `BothDiverged` / `Unmeasured` / `OnlyLeft` / `OnlyRight`.
6. **Два пилотных картриджа из коробки:** техническая спецификация маршрута ПО (`spec-matrix`) и информационный картридж «материалы × нормы» с жёстким правилом **`Mentioned` ≠ `Applicable`** (`doc-cartridge`).

> [!IMPORTANT]
> **Ограничения сохраняются:**
> - **Никаких изменений** в существующей документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и в `backend/migrations/`.
> - **Ноль внешних Rust-зависимостей** во всех 5 крейтах `backend/`.
> - **100% обратная совместимость** со всеми классическими `.AB`-файлами, `strict_v16: true` и существующими 95 Rust + 20 UI тестами.

---

## Архитектурная схема

```mermaid
flowchart LR
    CORE["abrial-core<br/>REAL facts + VIRT + DerivationNode + RULE"]
    MG["matrix_graph.rs<br/>edges_to_cells ↔ cells_to_edges<br/>path verifier · denominators · anchor impact · branch compare"]
    API["abrial-server (stage10.rs)<br/>/matrix-graph/{project,verify,impact,compare}<br/>+ Presets: spec-matrix, doc-cartridge"]
    CLIW["abrial-cli (abrial matrix check)<br/>abrial-wasm (matrix_graph_*)"]
    UI["MatrixGraphWorkbench.tsx (/matrix-graph)<br/>Синхронный Split-Screen: Матрица ↔ Граф + Карточка"]

    CORE --> MG
    MG --> API
    MG --> CLIW
    API --> UI
```

---

## Предлагаемые изменения

### Блок 1 — Ядро `abrial-core`: обратимый движок `matrix_graph.rs`

#### [NEW] [matrix_graph.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/matrix_graph.rs)
- **Структуры данных:**
  - `EdgeKind`: `Direct` | `Derived`
  - `EpistemicStatus`: `Declared`, `Described`, `Mentioned`, `Unmeasured`, `MeasuredPass`, `MeasuredFail`, `NeedsReverification`, `HumanVerified`, `Refuted`
  - `SourceAnchor`: `file`, `anchor`, `content_hash: Option<String>`, `version`, `note: Option<String>`
  - `MatrixGraphEdge`: `id`, `fact_id`, `from_id`, `from_label`, `to_id`, `to_label`, `relation`, `action`, `kind`, `status`, `scope_edition`, `scope_version`, `role`, `condition`, `author`, `reviewer`, `via`, `via_edges`, `sources`, `observation`, `confidence`, `position`, `path_warnings`
  - `CoverageDenominator`: `in_scope`, `discovered`, `planned`, `executed`, `measured`, `passed`, `failed`, `unmeasured`, `stale`, `human_verified`, `coverage_summary` (при `measured == 0` — `"нет измерений"`)
  - `MatrixGraphFilter`: `row_class`, `col_class`, `relations: Vec<String>`, `include_derived: bool`, `role`, `edition`, `version`, `status`, `hide_empty_axes: bool`
  - `MatrixGraphProjection`: `title`, `row_class`, `col_class`, `rows`, `cols`, `cells: BTreeMap<String, Vec<MatrixGraphEdge>>`, `edges: Vec<MatrixGraphEdge>`, `empty_meaning`, `denominator`, `warnings`
  - `MatrixVerifyReport`: `reversible_ok`, `unique_ids_ok`, `unique_anchors_ok`, `paths_compatible_ok`, `independent_review_ok`, `errors: Vec<String>`, `warnings: Vec<String>`
  - `AnchorImpactReport`: `file`, `anchor`, `affected_edge_ids`, `affected_derived_ids`, `affected_cards`, `marked_stale_count`
  - `PairwiseCellDiff` & `PairwiseCompareReport`: `left_label`, `right_label`, `rows`, `cols`, `diffs` (`Match`, `Improved`, `Regression`, `BothDiverged`, `Unmeasured`, `OnlyLeft`, `OnlyRight`), сводные счётчики.
- **Ключевые алгоритмы:**
  - `edges_to_cells(&[MatrixGraphEdge]) -> BTreeMap<String, Vec<MatrixGraphEdge>>` — группировка по `"{from_id}:{to_id}"` с сохранением всех мультирёбер и исходных позиций `position`.
  - `cells_to_edges(&BTreeMap<String, Vec<MatrixGraphEdge>>) -> AbrialResult<Vec<MatrixGraphEdge>>` — валидация соответствия ячейки `(from_id, to_id)`, проверка уникальности `(id, scope_edition, scope_version)`, контроль позиций и точное восстановление исходного порядка независимо от порядка обхода ячеек.
  - `Network::project_matrix_graph(&self, filter: &MatrixGraphFilter) -> AbrialResult<MatrixGraphProjection>`:
    - собирает оси `rows` и `cols` по `row_class` и `col_class` (с опциональным `hide_empty_axes` для борьбы с разреженностью больших графов);
    - проецирует прямые `REAL`-связи (`kind = Direct`) между `row_class` и `col_class` (поддерживаются квадратные матрицы `Component × Component` и прямоугольные `Material × Norm` / `Action × Role`);
    - при `include_derived == true` исполняет подходящие `VIRT`-ассоциации с `record_trace: true`, извлекает из `DerivationNode` цепочку `via` + `via_edges` (`fact:<id>`) и проверяет непрерывность и совместимость `role` / `scope_version` на каждом стыке;
    - подтягивает метаданные свидетельств, статусы, якоря (`SourceAnchor`), авторов/ревьюеров из конвенционных связей БД (если они заданы в схеме) и считает `CoverageDenominator`.
  - `verify_matrix_graph(&self, proj: &MatrixGraphProjection) -> MatrixVerifyReport` — проверяет обратимость `cells_to_edges(edges_to_cells(edges)) == edges`, уникальность якорей `(file, anchor)` на версию, стыковку составных путей и правило независимости проверяющего (`author != reviewer` для `HumanVerified`).
  - `Network::analyze_anchor_impact(&mut self, file: &str, anchor: Option<&str>, new_hash: Option<&str>, mark_stale: bool) -> AbrialResult<AnchorImpactReport>` — находит все затронутые прямые рёбра, транзитивные `Derived`-пути (по `via_edges`) и зависимые карточки; при `mark_stale: true` переводит их статус в `NeedsReverification` через транзакционный механизм Abrial.
  - `compare_matrix_graphs(left_label, left_proj, right_label, right_proj) -> PairwiseCompareReport` — парное сравнение двух снимков (веток `branch_a` vs `branch_b` или моментов времени `ts_a` vs `ts_b`).

#### [MODIFY] [lib.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/lib.rs) и [json.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/json.rs)
- Экспорт модуля `matrix_graph` и его типов.
- Zero-dep JSON-сериализаторы: `matrix_graph_projection_to_json`, `matrix_verify_report_to_json`, `anchor_impact_report_to_json`, `pairwise_compare_report_to_json`.

---

### Блок 2 — Два пилотных картриджа-пресета, REST API, OpenAPI, CLI и WASM

#### [MODIFY] [state.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/state.rs)
Добавить два готовых пилотных пресета на чистом Abrial DDL (без изменения Nucleo):
1. **`spec-matrix`** — учебная техническая спецификация маршрута сохранения срока (`UI_SaveBtn → HTTP_Proxy → API_Handler → SaveOp → DB_Record`):
   - прямые рёбра (`StepFlow`, `VerifiedBy`) с мультисвязями и якорями `SourceAnchor(edge, file, anchor, version)`;
   - транзитивная `VIRT`-ассоциация `ReachesVia(A, B)` (рекурсивная с tabling!), автоматически выводящая составной путь `UI_SaveBtn → DB_Record` через промежуточные шаги;
   - статусы (`EdgeStatus`), роли (`EdgeRole`), авторы/проверяющие (`EdgeAuthor`, `EdgeReviewer`) и активные правила целостности (`RuleIndependentReviewer`, `RuleNoPassWithoutCriterion`) + встроенные `:TEST(...)`.
2. **`doc-cartridge`** — пилотный информационный картридж «материалы × нормы»:
   - классы `Material`, `Norm`, `ServiceOption`, `Anchor`;
   - раздельные связи `MentionsNorm(Material, Norm)` (подтверждается цитатой/якорем) и `NormApplicable(Material, Norm)` (требует отдельного условия применимости и независимого проверяющего);
   - активное правило `RuleApplicableRequiresEvidence`: запрещает переводить связь в `NormApplicable`, если нет зафиксированной цитаты-якоря или если проверяющий совпадает с автором;
   - `VIRT`-цепочка `ServiceNormChain(Service, Norm)` (`Service → Material → Norm`).

#### [NEW] [stage10.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/stage10.rs)
4 новых REST-эндпоинта (зарегистрированных в [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs), [security.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/security.rs) и [openapi.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/openapi.rs)):
- `POST /api/v1/kb/{id}/matrix-graph/project` (`Viewer`) — построение синхронной обратимой проекции `MatrixGraphProjection` (`REAL` + `VIRT`, фильтры, честные знаменатели).
- `POST /api/v1/kb/{id}/matrix-graph/verify` (`Viewer`) — прогон проверок обратимости `edges ↔ cells`, уникальности якорей, совместимости составных путей и независимости ревьюера.
- `POST /api/v1/kb/{id}/matrix-graph/impact` (`Viewer` при `mark_stale=false`, `Editor` при `mark_stale=true` + `If-Match`) — анализ обратного влияния изменения файла/цитаты и (опционально) транзакционная пометка затронутых рёбер статусом `NeedsReverification`.
- `POST /api/v1/kb/{id}/matrix-graph/compare` (`Viewer`) — парное сравнение двух веток (`left_branch` vs `right_branch`) или двух временных срезов (`left_ts` vs `right_ts`).

#### [MODIFY] [abrial-cli/src/main.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-cli/src/main.rs) и [abrial-wasm/src/lib.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-wasm/src/lib.rs)
- CLI-команда `abrial matrix check <file.ab> [--row-class=...] [--col-class=...] [--json]` — CI-гейт обратимости матрицы/графа, уникальности якорей и честного отчёта знаменателей (ненулевой exit code при ошибках инвариантов).
- WASM-операции `matrix_graph_project`, `matrix_graph_verify`, `matrix_graph_impact`.

---

### Блок 3 — Синхронный Split-Screen UI (`Matrix ↔ Graph Workbench`)

#### [NEW] [MatrixGraphWorkbench.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/MatrixGraphWorkbench.tsx)
Новая вкладка **`Matrix ↔ Graph`** (`/matrix-graph`), реализующая одновременную двустороннюю работу с матрицей и графом:
1. **Панель среза и честных знаменателей:**
   - выбор `Row Class`, `Col Class`, тумблер `Include Derived (VIRT paths)`, `Hide empty axes`, фильтры по `Role`, `Version`, `Status`;
   - полоса знаменателей: `In scope`, `Discovered`, `Measured`, `Passed`, `Failed`, `Stale`, `Human verified` (явное отображение `"нет измерений"` при `measured == 0`).
2. **Синхронный Split-Screen (Матрица слева ↔ Интерактивный граф справа):**
   - **Матрица:** занятая ячейка показывает счётчик рёбер, бейджи `direct`/`derived` и цвет статуса; пустая ячейка показывает `·` с подсказкой *«В выбранном срезе связь не записана (не означает запрет)»*. Клавиатурная навигация (`Tab`/`Enter`) и сохранение выделенной строки при переключениях.
   - **Граф (SVG/интерактивная раскладка того же среза):** отображает все вершины и стрелки выбранного среза (`direct` — сплошная стрелка, `derived` — пунктирная).
   - **Двусторонняя синхронизация:**
     - клик по ячейке матрицы `(A, B)` выделяет на графе соответствующее прямое ребро **или всю цепочку `via_edges` (`A → B → C → D`)** для составного пути и открывает карточку свидетельства (тип, `via`, `SourceAnchor`, статус, предупреждения стыков);
     - клик по стрелке или узлу на графе подсвечивает точную ячейку матрицы `(row, col)` и открывает ту же карточку без потери фильтров и версии.
3. **Встроенные панели проверки и эволюции:**
   - **Verify Gate** — кнопка запуска `matrix-graph/verify` с индикаторами `Reversible`, `Unique IDs`, `Unique Anchors`, `Paths Compatible`, `Independent Review`.
   - **Impact Simulator («Изменился файл / цитата»)** — выбор файла/якоря подсвечивает затронутые ячейки и стрелки янтарным (`NeedsReverification`) с кнопкой `Mark Stale` (фиксируется в истории ревизий).
   - **Pairwise Compare (`Branch A vs Branch B` / `Time A vs Time B`)** — таблица парного сравнения с вердиктами `Match`, `Improved`, `Regression`, `BothDiverged`, `Unmeasured`.

#### [MODIFY] [client.ts](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/api/client.ts), [App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx), [App.test.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.test.tsx)
- Типизированные методы `projectMatrixGraph`, `verifyMatrixGraph`, `analyzeAnchorImpact`, `compareMatrixGraphs`.
- Добавление `spec-matrix` и `doc-cartridge` в `BUILTIN_PRESETS` (доступны сразу через `+ New KB`), вкладка `<NavLink to="/matrix-graph">Matrix ↔ Graph</NavLink>` и маршрут `/matrix-graph`.

---

## План верификации

1. **Юнит- и интеграционные тесты Rust (`RUSTFLAGS="-D warnings"` в Docker):**
   - [NEW] `backend/crates/abrial-core/tests/stage10_matrix_graph.rs`:
     - обратимость `edges_to_cells ↔ cells_to_edges` на мультирёбрах, обратных связях, составных путях, перестановке ячеек и отклонении дубликата ID в одной версии;
     - вывод `derived`-пути из рекурсивного `VIRT` с проверкой `via` / `via_edges` и обнаружением несовместимости ролей/версий;
     - честный знаменатель (включая `measured == 0 → "нет измерений"`);
     - правило `Mentioned ≠ Applicable` и `author != reviewer`;
     - обратное влияние изменения якоря (`mark_stale: true`) с сохранением истории;
     - парное сравнение двух состояний (`Improved`, `Regression`, `Match`, `Unmeasured`).
   - [NEW] `backend/crates/abrial-server/tests/stage10_server.rs`:
     - сквозная проверка пресетов `spec-matrix` и `doc-cartridge`, всех 4 REST-эндпоинтов, OpenAPI 3.1 и RBAC.
   - Расширение `abrial-cli/tests/cli_smoke.rs` (`abrial matrix check`) и `abrial-wasm` + Node.js `WebAssembly.instantiate`.
2. **Frontend-проверка:** `npx tsc --noEmit`, `npx eslint src --max-warnings 0`, `npx vitest run` (с новыми тестами на синхронное выделение Матрица ↔ Граф, отображение `"нет измерений"`, Impact и Pairwise Compare), `npm run build`.
3. **Live Docker Compose (`http://localhost:3000/matrix-graph`):** пересборка `abrial_server` + `abrial_frontend` (`ABRIAL_API_PORT=8001`), live smoke-тест создания воркспейсов `spec-matrix` и `doc-cartridge` и вызова всех 4 новых эндпоинтов через Nginx.
