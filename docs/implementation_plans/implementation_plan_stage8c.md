# План реализации — Этап 8C: Макродвижок Abris 1 (`abrial-macro` + REST API + CLI + Macro Studio UI)

Закрывает финальный оставшийся блок концептуального ядра 2006 года ([abrisman.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisman.htm) и [abrisref.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisref.htm)) как чистый автономный модуль поверх `abrial-core` без единой внешней зависимости и без затрагивания `Nucleo` или существующей документации.

> [!IMPORTANT]
> **Ограничения сохраняются:** ни один файл документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и `backend/migrations/` не изменяются. Все изменения локализованы в `backend/` и `frontend/`. В серверном режиме опасные Win32/FS/Shell-примитивы (`EXEC`, чтение/запись произвольных файлов хоста, `DIAL_*`) заблокированы; поддерживаются только безопасные in-memory `FILE LIST`/`REC`/`NDX` и sandboxed-выполнение с лимитами шагов/глубины/вывода.

---

## 1. Архитектура: новый zero-dep крейт `backend/crates/abrial-macro`

Выносим макродвижок в отдельный workspace-крейт `abrial-macro` (зависит только от `abrial-core`), чтобы ядро семантической сети оставалось минималистичным, а макродвижок одинаково подключался в `abrial-server` и `abrial-cli`.

### Модули `backend/crates/abrial-macro/src/`
1. **[NEW] `ast.rs` & `parser.rs` — Двухуровневый парсер Abris 1** ([abrisman.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisman.htm)):
   - **Уровень шаблона:** произвольный внешний текст (HTML, Markdown, XML, SQL, кириллица) + макротеги `<#...>` со сбалансированными `(...)`, `<...>`, `<#...>` и строками `"..."` (с экранированием `""`).
   - **Комментарии:** `// ...`, `/* ... */`, `<#REM ...>`, составной `<#XXX> ... <#/>`.
   - **Составные операторы с телом до `<#/>` (или `<#/Label>`):** `MACRO`, `IF`, `IFNOT` (с веткой `<#ELSE>`), `FOR`, `WHILE`, `FORALLASP`, `FORNEMPASP`, `FOREACH`, `FORALLOBJ`, `FORASP`, `FORLINE`, `FORCLASSES`, `FOROBJ`, `FORDB`, `SCAN`, `PORTION`, `HREF`, `XXX` — с произвольной вложенностью и поддержкой функциональной формы без `<#/>` (`RET=...` или последний позиционный аргумент).
   - **Уровень выражений:**
     - Строковые литералы `"..."`, неэкранированные слова/числа в аргументах, специальный литерал переноса строки `\` (`("a" \ "b")` → `"a\nb"`).
     - Позиционные параметры `(1)`, `(2)`, `<#1>`, именованные параметры `Key=expr`.
     - Безымянная операция `TEXT`/`SET` при пропуске предиката (`(n=8 abc="hi")`, `("A=" (x))`, `()` → `""`).
     - Переменный предикат `<expr>` (вычисляемое имя метода/переменной/примитива) и динамический макрос `<#expr>` (вычисляемый текст шаблона).
     - Все 9 левоассоциативных бинарных конвейерных операций (`;`, `,`, `&`, `|`, `+`, `-`, `*`, `/`, `.` = `ON`) с правилом литеральных чисел после бинарного знака (`(X+2)` → `(SUM (X) "2")`).

2. **[NEW] `aggregate.rs` — Строковые агрегаты (списки, записи, упаковка, индексные цепочки)**:
   - Единственный runtime-тип — строка (`""` = ложь, непустая строка = истина, каноническая истина = `" "`).
   - Упаковка/распаковка вложенных списков и записей (`LIST`, `REC` с сортировкой и дедупликацией ключей, `TEXT=`/`REC=`).
   - Универсальная цепочка индексных параметров для переменных, `LOCALS`, `GLOBALS`, `ENV`, `RESULT`, `ERROR`, `VALUE`:
     - Чтение: `NUM=n`, `KEY=k`, безымянный индекс (цифры → `NUM`, `#`/`L#`/`#L` → число строк, `C#`/`#C` → длина в байтах, иначе `KEY`), `HAS=k`, `LINES=`, `SIZE=`.
     - Запись: `PUT=val`, `APP=val`, `DEL=idx_or_key`.

3. **[NEW] `runtime.rs` — Исполнитель, стек фреймов, ООП-диспетчеризация по `ISA` и библиотека БД `MACRO\MACRO`**:
   - **Стек вызовов:** локальные переменные, позиционные аргументы, динамические определения `FUNC`/`MACRO` (видны в текущем и вложенных вызовах, снимаются при выходе).
   - **Глобальное состояние:** `GLOBALS`, `ENV`, `RESULT`, `ERROR`, `MACNAME`, in-memory `FILE` (`LIST`/`REC`/`NDX`), курсоры БД (`current_obj`, `current_aspect`, активный курсор факта в цикле для `AT TO=`/`NEAR=`), стек `SCAN` (`KEY`/`VALUE`).
   - **Точный порядок поиска реализации метода `Foo`** ([abrisman.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisman.htm)):
     1. Встроенный примитив Abris 1.
     2. Локальная переменная / именованный параметр текущего фрейма.
     3. Глобальная переменная `GLOBALS`.
     4. Динамические `FUNC` / `MACRO` по **ООП-цепочке кандидатов** (сначала перебирается вся глубина стека для более специфичного имени, затем следующее имя):
        - `{Cla}_{Nam}_{Foo}` (для именованного текущего объекта)
        - `{Cla}_{Foo}`
        - `{Ancestor}_{Foo}` в **DFS-порядке обхода `ISA`** (`Base1 -> Super -> Base2`, с защитой от циклов)
        - `{Foo}`
     5. **Библиотека макросов в БД (`MACRO\MACRO`)** по той же ООП-цепочке (`Cla_Nam_Foo -> Cla_Foo -> Ancestor_Foo -> Foo`): ищет объект класса `MACRO` и читает его строковый атрибут по связи `MACRO` (`MACRO\MACRO`).
     6. Внешняя in-memory библиотека (передаваемая вызывающим кодом для `USE`).
   - **Хелперы библиотеки БД (`library.rs`):** `ensure_macro_schema(&mut Network)`, `list_db_macros(&Network)`, `get_db_macro(&Network, name)`, `upsert_db_macro(&mut Network, name, body)`, `delete_db_macro(&mut Network, name)`. Класс `MACRO` и связь `MACRO:LINK(OBJ:&MACRO, MACRO:[STR])` являются обычными пользовательскими дескрипторами (не меняют `Nucleo` и без потерь сериализуются в `.AB`).
   - **Лимиты безопасности:** `max_steps` (50 000 по умолчанию, cap 200 000), `max_depth` (64), `max_output_bytes` (2 MiB), `allow_mutations: bool` (по умолчанию `false`).

4. **[NEW] `builtins.rs` — Полный набор примитивов Abris 1 (~72 примитива)**:
   - **Макросы и функции (5):** `MACRO` (включая заголовочные параметры `<#MACRO Name p1 p2=def>`), `FUNC`, `PARAM`, `USE` (выполнение библиотечного макроса в *текущем* фрейме), `MACNAME`.
   - **Переменные и агрегаты (13):** `SET`, `TEXT`, `DO`, `GLOB`, `LOCALS`, `GLOBALS`, `ENV`, `RESULT`, `ERROR`, `LIST`, `REC`, `REM`, `XXX`, in-memory `FILE`.
   - **Управление потоком и табличный вывод (7):** `IF`, `IFNOT` (`<#ELSE>`), `COND`, `FOR`, `WHILE`, `PORTION` (включая вложенные порции и «холостые» ячейки неполного блока), `BREAK` (подавление разделителя на последнем шаге цикла).
   - **Сканирование текста (3):** `SCAN` (`AS=WORDS` + `WORDSABC`/`DIV`, `CHARS`, `LINES`, `LIST`, `REC`, `NAMES`; все модификаторы `TEXT`, `VAR`, `POS`, `NUM`, `BY`, `INIT`, `FROM`, `IF`, `ITER`, `WHILE`, `UNTIL`, `RET`), `KEY`, `VALUE`.
   - **Арифметика, логика, сравнения и строки (31):** `SUM`, `ADD`, `SUB`, `MUL`, `DIV`, `NEG`, `AND`, `OR`, `NOT`, `EQ`, `NE`, `LT`, `LE`, `GT`, `GE`, `IS`, `NI`, `BEF`, `AFT`, `NA`, `NB` (все 12 сравнений с полной 2/3/4/многоветвевой switch-семантикой), `COMP`, `COMPIC`, `APP`, `CAT`, `LEN`, `FIND`, `SUBSTR`, `ASLITERAL`, `CONV` (`UPP`, `LOW`, `SORT`, `ARRANGE`, `ENCODE`, `DECODE`, `NAMECHK`, `IDCHK`, `NAMEVER`, `MATCH`+`MASK`).
   - **Навигация и инспекция БД (21):** `OBJ`, `NAME`, `CLASS`, `ASPID`, `ASPSIZE`, `EMPTY`, `NEMPTY`, `AT` (`TO=`, `NEAR=FIRST|LAST|PREV|NEXT|ISFIRST|ISLAST|POS|TOTAL|offset`), `ON`, `FOROBJ`, `FORALLASP`, `FORNEMPASP`, `FOREACH`/`FORALLOBJ` (прозрачно работают и по `VIRT`-ассоциациям через `nav.rs`, с `TO`/`POS`/`NUM`/`BY`/`INIT`/`FROM`/`FROMOBJ`/`IF`/`ITER`/`WHILE`/`UNTIL`/`RET`/`PORTION`/`BREAK`), `FORASP`/`FORLINE`, `FORCLASSES`, `CODE` (`TYPE=ALL|DATA|STRUCT|OBJ|CLA|REL`), `ASP`, `ASPECT`, `OBJFORM`, `REFER`, `URL`, `_HREF`, `HREF`, `ROOTREF`.
   - **Мутации БД (12, только при `allow_mutations: true`):** `_NITM`, `_LINK`, `_BLNK`, `_DELK`, `_DELA`, `_DELI`, `_EDIT`, `_TEXT`, `_SWAP`, `RENAME`, `MOVE`, `_LOAD` (`TEXT=...`).

---

## 2. Интеграция с `abrial-server`, `abrial-cli` и `frontend`

### `backend/crates/abrial-server`
- Подключить зависимость `abrial-macro` в `Cargo.toml`.
- Добавить 4 REST-эндпоинта в [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs):
  - `POST /api/v1/kb/{id}/macro/eval` — выполнить шаблон `template` или хранимый/ООП-метод `macro_name` в заданном контексте (`object_id` или `object_name`+`class_name`, `aspect`, `env`, `args`, `allow_mutations`, `max_steps`). При `allow_mutations: true`: проверяет `If-Match`, работает на транзакционной копии/с откатом при ошибке, при фактических изменениях сохраняет Undo-снапшот, увеличивает `revision`, сохраняет на диск и возвращает `ETag` + `stats`.
  - `GET /api/v1/kb/{id}/macros` — список макросов библиотеки `MACRO\MACRO` в текущей БЗ.
  - `PUT /api/v1/kb/{id}/macros/{name}` — создать/обновить макрос в `MACRO\MACRO` (с поддержкой `If-Match`, Undo и персистентностью).
  - `DELETE /api/v1/kb/{id}/macros/{name}` — удалить макрос из `MACRO\MACRO`.

### `backend/crates/abrial-cli`
- Подключить `abrial-macro` и добавить подкоманду:
  - `abrial macro <file.ab> "<template>" [--object Name:Class] [--method Name] [--allow-mutations]`

### `frontend/`
- Расширить [client.ts](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/api/client.ts) типами и методами `evalMacro`, `listMacros`, `saveMacro`, `deleteMacro`.
- Добавить новый компонент **[NEW] `frontend/src/components/MacroStudio.tsx`** и вкладку **`Abris Macro`** (`/macro`) в [App.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/App.tsx):
  - Редактор макрошаблона + быстрые примеры для текущего пресета (ООП-диспетчеризация по `ISA`, обход `VIRT` `Брат\Брат`, табличный отчёт с `<#PORTION>`/`<#BREAK>`, сканер `<#SCAN>`, рефлексивная документация схемы через `<#FORCLASSES>`).
  - Панель контекста: выбор текущего объекта (из `GET /objects`), переключение `Allow DB mutations` (выкл. по умолчанию), запуск (`Run Macro` / `Ctrl+Enter`).
  - Панель вывода: переключение **Raw Text** / **Sandboxed HTML Preview** (`<iframe sandbox="" srcDoc={output} />` — без скриптов), телеметрия (`steps`, `resolved_method`, `mutated`, `warnings`).
  - Боковая библиотека **`MACRO\MACRO`**: просмотр, загрузка в редактор, запуск по имени, сохранение в БД (`PUT /macros/{name}` с `If-Match`), удаление.

---

## 3. План верификации

1. **Юнит- и интеграционные тесты `abrial-macro` (`backend/crates/abrial-macro/tests/abris_macro_engine.rs`):**
   - Канонические примеры дословно из `abrisman.htm`: `MacroName`, `FUNC`/`PARAM` (`Function1..4`, `Max`/`Min`/`MaxS`/`MinS`), 9 бинарных операторов (`(X+2)`), 2D `chequerboard` `LIST`, `REC`, и **канонический ООП-пример `Speak`** (`Animal`/`Dog`/`Cat`/`Bird`/`Parrot`/`Croc`/`River`, `Cat_Barsik_Speak`, `Dog_Mumu_Speak`, приоритет внешнего `Cla_Foo` над внутренним `Foo`).
   - Библиотека `MACRO\MACRO` в БД + `USE` (сохранение области видимости `FUNC`/`MACRO`) + `<expr>` / `<#expr>`.
   - Все режимы `SCAN` (`WORDS`+`WORDSABC`+`DIV`, `CHARS`, `LINES`, `LIST`, `REC`, `NAMES`), `KEY`, `VALUE`, `POS`/`NUM`/`BY`/`INIT`/`FROM`/`IF`/`ITER`/`WHILE`/`UNTIL`.
   - Циклы БД (`FORCLASSES`, `FORALLASP`, `FORNEMPASP`, `FOREACH` по `REAL` и `VIRT`, `FORASP` n-ary + `AT TO=` + `NEAR=*`), вложенный `<#PORTION>`, `<#BREAK>`, `CONV`, `CODE`.
   - Мутации БД (`_NITM`, `_LINK`, `_BLNK`, `_DELK`, `_DELA`, `_DELI`, `_EDIT`, `_TEXT`, `_SWAP`, `RENAME`, `MOVE`, `_LOAD`) при `allow_mutations=false` (отказ) и `allow_mutations=true` (успех) + лимиты `max_steps`/`max_depth`.
2. **HTTP API тест (`backend/crates/abrial-server/tests/stage8c_macro_api.rs`):**
   - `POST /macro/eval` на пресете `family` (обход `VIRT` `Брат\Брат`), CRUD `/macros/{name}` (`MACRO\MACRO` + ООП-диспетчеризация + `If-Match` 409), атомарный коммит и откат при ошибке с `allow_mutations=true`.
3. **CLI smoke-тест** (`abrial macro` на `class1.AB`).
4. **Проверки качества:**
   - `cargo fmt --all -- --check`
   - `cargo test --workspace` в Docker с `RUSTFLAGS="-D warnings"` (все старые 54 теста + новые Stage 8C)
   - `npm run type-check`, `npm run lint`, `npm test` (включая новый `MacroStudio.test.tsx`), `npm run build`
   - Пересборка обоих Docker-контейнеров (`backend` и `frontend`) и живая проверка на `http://localhost:3000`.
