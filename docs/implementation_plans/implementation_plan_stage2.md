# Архитектурный план: Этап 2 — Веб-API (`abrial-server`) и реальный фронтенд (`frontend/`)

## 1. Цель и ключевые архитектурные решения Этапа 2

Поднять полноценный интерактивный стек поверх готового Rust-ядра `abrial-core` (коммит `ef82821`), заменив все заглушки фронтенда реальными возможностями подлинной модели «Абриаль»:

1. **Zero-dependency HTTP/JSON API (`backend/crates/abrial-server`):**
   - Работает на чистом Rust `std` (`std::net::TcpListener`, потокобезопасный реестр баз `Arc<RwLock<WorkspaceManager>>`, собственный RFC 8259 JSON-парсер и сериализатор в `abrial-core::json`, полноценный CORS и preflight `OPTIONS`).
   - **Почему без `actix-web`/`tokio` на этом этапе:** сохраняется 100%-я офлайн-сборка воркспейса за ~5 секунд (обходит локальную проблему сертификатов crates.io), ноль внешних зависимостей, а все HTTP-эндпоинты проверяются реальными живыми TCP-тестами внутри `cargo test --workspace`.
2. **Полная починка и оживление `frontend/` (`React 18 + TypeScript 5 + Vite 5 + D3.js + Vitest`):**
   - `npm ping` на хосте подтверждён (`PONG`), поэтому установим зависимости, сгенерируем воспроизводимый `frontend/package-lock.json`, починим все P0-блокеры сборки (`index.html`, `src/main.tsx`, `vite.config.ts`, `tsconfig.node.json`, конфиг ESLint + TS-плагины) и прогоним локально `type-check`, `lint`, `test` и `build`.
   - Уберём все захардкоженные моки (`KnowledgeGraph`, `SemanticSearch`, `FactList`) и реализуем интерфейс именно для модели Абриаля: n-арные гиперсвязи, рефлексивную метасхему `Nucleo`, двунаправленные VR-запросы с деревом вывода и живую трассировку backtracking-правил.
3. **Документация по-прежнему не затрагивается** (если не будет отдельной команды обновить `README.md`).

---

## 2. Backend: `abrial-core` (расширения) + `abrial-server`

### 2.1. Расширения в `backend/crates/abrial-core`
- **`src/json.rs`:** добавить компактный RFC 8259 JSON-парсер (`JsonValue`, `parse_json(&str) -> Result<JsonValue, String>`) и JSON-сериализаторы для `ClassDef`, `LinkDef`, `FactRecord`, `AspectSummary`, `TxReport` и `GraphPayload`.
- **`src/graph.rs` [NEW]:** проекция сети в граф `Network::to_graph(mode, include_nucleo, limit)`:
  - Режимы: `data` (объекты и факты), `schema` (классы, `ISA`, отношения `LINK`), `both`.
  - **Подлинная визуализация n-арности:** бинарные факты отображаются направленным ребром с подписями обоих аспектов, а факты арности $n \ge 3$ (например, `HeaPar(Head, Name, Parag)`) — через явный узел-гиперребро (`kind: "hyperedge"`) с $n$ аспектными рёбрами, вместо потери участников.

### 2.2. Новый крейт `backend/crates/abrial-server` (бинарник `abrial-server`)

```text
backend/crates/abrial-server/
├── Cargo.toml                 # Единственная зависимость: abrial-core
├── src/
│   ├── main.rs                # Конфигурация (API_HOST, API_PORT, CORS_ALLOW_ORIGIN, --no-demos, --static-dir)
│   ├── http.rs                # HTTP/1.1 парсер/ответчик (Content-Length, лимит 4 МиБ, CORS, OPTIONS, static files)
│   ├── state.rs               # WorkspaceManager (Arc<RwLock<...>>) + пресеты `calendar`, `family`, `roget` (class1.AB)
│   └── router.rs              # Маршрутизация и обработчики /api/v1/*
└── tests/
    └── http_api.rs            # Живые интеграционные TCP/HTTP-тесты на эфемерном порту 127.0.0.1:0
```

### 2.3. Спецификация REST API (`/api/v1`)

| Метод и путь | Назначение | Коды ответа |
|---|---|---|
| `GET /api/v1/health` | Статус сервера, версия движка, число баз | `200` |
| `GET /api/v1/kb` | Список баз знаний (workspaces) с живыми `NetworkStats` | `200` |
| `POST /api/v1/kb` | Создать базу (`name`, `description`, `strict_v16`, `preset`: `empty` / `calendar` / `family` / `roget`, или свой `ddl`) | `201`, `400`, `422` |
| `GET /api/v1/kb/{id}` | Инспекция базы: `stats`, `classes` (`CATEG`/`ISA`/`GENLK`), `links` (10 форм аспектов, `KEY`), `associations`, `rules` (`?include_nucleo=true`) | `200`, `404` |
| `DELETE /api/v1/kb/{id}` | Удалить базу | `204`, `404` |
| `POST /api/v1/kb/{id}/ddl` | Загрузить `.AB` DDL (`{ ddl, run_rules }`) → `LoadReport` + обновлённые `stats` | `200`, `400`, `404`, `409`, `422` |
| `GET /api/v1/kb/{id}/export` | Экспорт канонического `.AB` DDL (без неизменяемого `Nucleo`) | `200`, `404` |
| `GET /api/v1/kb/{id}/graph` | N-арный граф (`?mode=data\|schema\|both&include_nucleo=false&limit=300`) | `200`, `404` |
| `GET /api/v1/kb/{id}/facts` | Пагинированный список фактов (`?relation=...&limit=100&offset=0&include_nucleo=false`) | `200`, `404` |
| `POST /api/v1/kb/{id}/facts` | Добавить/обновить факт (`.AB`-выражение, напр. `Beg(W1, 10)` или `After(W1, W2)`) через транзакционный движок правил → `TxReport` + пошаговая трассировка backtracking | `201`, `400`, `404`, `409` (rollback trace), `422` |
| `DELETE /api/v1/kb/{id}/facts/{fid}` | Удалить факт с каскадом `HOLD` и защитой `Nucleo` | `204`, `404`, `409` |
| `POST /api/v1/kb/{id}/events` | Выпустить временное транзакционное событие (напр. `Transfer(Alice, Bob, 40)`) → `TxReport` (событие автоудаляется при коммите) | `200`, `400`, `404`, `409` |
| `POST /api/v1/kb/{id}/query` | Выполнить `REAL`/`VIRT`/`PRIM` запрос (`{ expr, trace, open_scan }`) → `columns` (вкл. 0-столбцовую проверку истинности), `rows`, дерево вывода `DerivationNode` | `200`, `400`, `404`, `422` (`UnboundAssociation`) |
| `GET /api/v1/kb/{id}/nav/{obj_id}` | Объектно-аспектная навигация (`FORALLASP`/`FORNEMPASP`, инцидентные факты и корреспонденты по каждому аспекту объекта) | `200`, `404` |

### 2.4. Предзагруженные интерактивные пресеты при старте
- **`calendar`** — канонический календарный график `Rule0..Rule4` из `ddl.htm:715–737` с работами `W1..W3` (позволяет в 1 клик проверить backtracking при `After(W1, W2)`, каскад сдвига `Beg(W1, 10)` и откат при `Beg(W1, 0)`).
- **`family`** — двунаправленная ассоциация `Брат(X, Y)` из `vr.htm:513–671` (запросы вперёд, назад, 0-столбцовая истинность, защита от открытого сканирования и дерево вывода).
- **`roget`** — реальный `class1.AB` (если найден на диске: 279 классов, 16 n-арных связей, 270 `ISA`, 3 `GENLK` — для демонстрации рефлексивной метасхемы).

---

## 3. Frontend: починка сборки и реальный UI (`frontend/`)

### 3.1. Исправление всех P0-блокеров сборки и tooling
- **[NEW]** `frontend/index.html`, `frontend/src/main.tsx`, `frontend/vite.config.ts` (React plugin + алиасы `@/*` + dev-прокси `/api` → `http://localhost:8000`), `frontend/tsconfig.node.json`, `frontend/.eslintrc.cjs` (`@typescript-eslint/*`, `eslint-plugin-react-hooks`), `frontend/Dockerfile` + `frontend/nginx.conf`, `frontend/package-lock.json`.
- **[MODIFY]** `frontend/package.json`: убрать неиспользуемые `zustand`/`axios`, добавить `vitest`, `@testing-library/react`, `@testing-library/jest-dom`, `jsdom`, `@typescript-eslint/parser`, `@typescript-eslint/eslint-plugin`, `eslint-plugin-react-hooks`, скрипт `"test": "vitest run"`.
- **[NEW]** `frontend/src/api/client.ts`: строго типизированный клиент поверх `fetch`, читающий `import.meta.env.VITE_API_BASE_URL` (по умолчанию `/api/v1` через прокси или `http://localhost:8000/api/v1`).

### 3.2. Реальные компоненты интерфейса (0 захардкоженных моков)
1. **`App.tsx` (оболочка + SPA-навигация):**
   - Замена `<a href>` на `NavLink` из `react-router-dom` (исчезают перезагрузки страниц, работает `.active`).
   - Верхняя панель с живым статусом API, переключателем активной базы знаний (`calendar`, `family`, `roget`, создание новой базы) и счётчиками `NetworkStats`.
2. **Вкладка «Overview & DDL» (`/` — `WorkspaceOverview.tsx`):**
   - Рефлексивный инспектор метасхемы (переключатель `Show Nucleo`): таблицы классов (`CATEG`, `ISA`, `GENLK`), n-арных связей (все формы аспектов), ассоциаций `VR` и правил `RULE`.
   - Живой редактор `.AB` DDL: вставка/загрузка DDL с опцией `Run rules`, кнопка `Export canonical .AB`.
3. **Вкладка «Knowledge Graph» (`/graph` — `KnowledgeGraph.tsx`):**
   - Строго типизированный D3 force-граф (`d3.forceLink<GraphNode, GraphLink>`) с `zoom`/`pan`, корректным data-join и обязательным `simulation.stop()` в cleanup `useEffect`.
   - Переключатели `Data / Schema / Both` и `Include Nucleo`.
   - Визуальное различие сущностей, классов, значений и **гиперрёбер** ($n \ge 3$).
   - Клик по узлу открывает панель **Object-Aspect Navigator** (`GET /kb/{id}/nav/{obj_id}`) со всеми непустыми аспектами и связанными объектами.
4. **Вкладка «VR Query & Provenance» (`/query` — `SemanticSearch.tsx`):**
   - Выполнение реальных запросов к `POST /kb/{id}/query` + быстрые примеры под выбранную базу.
   - Корректное отображение 0-столбцовых ответов (`TRUE` / `FALSE`), переключатели `Record derivation trace` и `Allow open scan` (показывает ошибку `UnboundAssociation` при закрытом режиме).
   - Интерактивное рекурсивное дерево вывода `DerivationNode` вместо нерабочей кнопки `Show Provenance`.
5. **Вкладка «Facts & Rules» (`/facts` — `FactList.tsx`):**
   - Реальная таблица фактов с фильтром по отношению, пагинацией и удалением (`DELETE /facts/{id}` с понятным отображением ошибок `HOLD`/`Nucleo`).
   - Форма транзакционного ввода факта (`POST /facts`) или временного события (`POST /events`) с живым журналом **Rule Execution / Backtracking / Rollback Trace** (зелёный при коммите, красный с полной трассой откатов при `409 Conflict`).

---

## 4. Обновление инфраструктуры, Docker и CI

| Файл | Изменение |
|---|---|
| `backend/Cargo.toml` | Добавить `crates/abrial-server` в `members` |
| `backend/Dockerfile` | Собрать оба бинарника (`abrial` CLI + `abrial-server`), по умолчанию запускать `abrial-server` (`EXPOSE 8000`, чистый healthcheck без отсутствующего `curl` — через встроенный флаг `abrial-server --healthcheck`!) |
| `frontend/Dockerfile` & `frontend/nginx.conf` | **[NEW]** Multi-stage сборка Vite → `nginx:alpine`, SPA fallback + прокси `/api/` → `backend:8000` |
| `docker-compose.yml` | Чистый стек из 2 сервисов: `backend` (`abrial-server:8000`) + `frontend` (`nginx:3000`); убрать неиспользуемые PostgreSQL/Redis/ES, баг двойной миграции и устаревшее `version: '3.9'` |
| `Makefile` | Добавить `dev-server`, `dev-frontend`, `test-frontend`, `lint-frontend`, `build-all`, `docker-up`/`docker-down` (`docker compose`) |
| `.github/workflows/ci.yml` | Включить оба пайплайна: `test-backend` (`abrial-core` + `abrial-cli` + живые HTTP-тесты `abrial-server`) и `test-frontend` (Node 22, `npm ci`, `type-check`, `lint`, `test`, `build`), плюс `docker-build` для обоих образов |

---

## 5. План верификации Этапа 2

1. **Backend (в `rust:latest` + сборка на Windows с `RUSTFLAGS="-D warnings"`):**
   - `cargo test --workspace`: все 12 прежних тестов `abrial-core`/`abrial-cli` + новые unit-тесты JSON-парсера и `to_graph` + полный набор живых TCP/HTTP-тестов `abrial-server` (CRUD баз, DDL load/export, n-ary graph, VR query + provenance + `422 UnboundAssociation`, calendar backtracking + `409` rollback trace, transient events, object nav, `Nucleo` immutability, CORS `OPTIONS`).
2. **Frontend (локально на Windows через Node 24 / npm 11):**
   - `npm install` (генерация `frontend/package-lock.json`)
   - `npm run type-check` (`tsc --noEmit`, 0 ошибок)
   - `npm run lint` (`eslint --max-warnings 0`, 0 предупреждений)
   - `npm test` (Vitest + React Testing Library — все тесты зелёные)
   - `npm run build` (чистая сборка `frontend/dist/`)
3. **End-to-end проверка связки:**
   - Поднять `abrial-server` в Docker-контейнере `rust:latest` и прогнать реальные HTTP-запросы (`health`, `kb`, `graph`, `query`, `facts` с backtracking и rollback).
