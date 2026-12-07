# План Этапа 6: Глубокая семантика VR, навигации и активных правил (Abrial 2006)

**Цель этапа:** довести движок виртуальных отношений (`vr.rs`), объектно-аспектной навигации (`nav.rs`) и продукционных правил (`rules.rs`) до прохождения канонических сложных сценариев из спецификаций [ddl.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/ddl.htm), [vr.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/vr.htm), [rules.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/rules.htm) и [abrisman.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/abrisman.htm) — без внешних зависимостей и с сохранением 100% обратной совместимости всех 28 Rust- и 11 Vitest-тестов.

> [!NOTE]
> Ограничение сохраняется: существующие файлы документации (`.md`, `.htm`, `.AB`, `TestDB.ab`) и `backend/migrations/` не модифицируются.

---

## Блок 6.1 — Динамическое упорядочивание атомов и `TARGET` в `VR` (`vr.rs`)

1. **Корректная обработка чистых `TARGET`-аспектов (`[T]`, `!is_source`) при наземных запросах:**
   - В [vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs#L337-L367): при вызове `VIRT` со связанным значением в чистом `TARGET`-слоте (`aspect_type == Target && !is_source`, например `LR(W1, 5)`) **не** предсвязывать переменную заголовка в `local_frame` до выполнения тела — значение вычисляется телом (`INT(R, 1), ADD(R, E), SUB(R, B)`) и сверяется с ожидаемым `5` на этапе выходной проекции (`vr.rs:412-488`).
   - Для комбинированных `[*T]` (`Target + Source`, как `S:[*INT]` в `Sm`) входное значение передаётся внутрь, как требует спецификация.
2. **Динамический планировщик атомов тела (`ddl.htm:523-530`):**
   - В `eval_body` заменить жёсткий проход `idx = 0..body.len()` на выбор очередного **готового** атома из `pending: &[CondAtomAst]` по приоритету связанности:
     1. Готовые `PRIM`-конструкторы / сравнения / мутации (RHS связан; для `ADD`/`SUB`/`MUL`/`DIV`/`MOD`/`CAT` также связана переменная LHS) — с сохранением исходного синтаксического порядка при равном приоритете, чтобы `INT(R,1)` → `ADD(R,E)` → `SUB(R,B)` не нарушали порядок операций;
     2. `REAL`-атомы с максимальной долей связанных аргументов (устраняет полные сканы в обратных запросах вроде `Брат(X, Пётр)`);
     3. Готовые `VIRT`-атомы (все `*`-источники связаны и ≥1 non-target связан, либо `allow_open_scan`);
     4. Отрицания `~` и `^` (выполняются после связывания переменных).
   - Исправляет канонические формулы [ddl.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/ddl.htm#L559-L563): `LR(O,R):-E(O,E),ADD(R,E),INT(R,1),SUB(R,B),B(O,B).` и `SX(O,S):-@Sm(O,S),INT(S,0).`.
3. **Семантика `TOINT`/`TONUM`/`TOSTR` при уже связанной целевой переменной (`vr.htm:345-370`):**
   - В `vr.rs`: если переменная `X` уже связана, `TOINT`/`TONUM`/`TOSTR` обновляют её локальное `Temp`-значение (перезапись), в отличие от конструкторов `INT`/`NUM`/`STR`.
4. **Контроль `allow_open_scan` для `REAL`-запросов (`vr.htm:430-463`):**
   - Оставить безопасное поведение для системных/внутренних вызовов, но аккуратно проверять `eval_real_call` при явных запросах, не ломая существующие тесты (проверить все вызовы `query_str` в тестах и UI, чтобы не сломать `End(W3, E)` и `ISA(Sub, List)` — в обоих есть ≥1 связанный аргумент!).

---

## Блок 6.2 — Передача аккумулятора по ссылке для `@` (Rep) в `VR` (`vr.rs`)

- **Спецификация (`ddl.htm:534-563`):**
  ```ab
  Sm:LINK(O:*Obj, S:[*INT])
  SX:LINK(O:*Obj, S:[INT])
  Sm(O, S) :- ORD(O, Nx), LR(Nx, L), ADD(S, L).
  SX(O, S) :- @Sm(O, S), INT(S, 0).
  ```
- **Реализация в [vr.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/vr.rs#L599-L672):**
  - Когда `@Rel(...)` вызывает `LinkType::Virt`, у которого есть `Target + Source` (`[*T]`) аспекты, вызываем специализированный `eval_virt_rep(...)`:
    - Передаём текущее `Temp`-значение переменной-аккумулятора `S` по мутабельной ссылке (`&mut Vec<(usize, Value)>`).
    - Выполняем тело каждого дизъюнкта `Rel`, **последовательно прокидывая обновлённый аккумулятор** от одного решения генераторов (например `ORD(O, Nx)`) к следующему и не отбрасывая решение на выходной проекции за то, что `S` изменился!
    - По завершении всех итераций (включая 0 итераций) `@Rel(...)` всегда возвращает успех и записывает итоговое накопленное значение обратно в `frame.temps[tidx]` вызывающего VR.
  - Сохраняем существующую поддержку инлайн-аккумуляции `@Real(O, V), ADD(S, V)` для обратной совместимости с [virtual_associations.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/tests/virtual_associations.rs).

---

## Блок 6.3 — Детектор циклов и fixpoint-таблирование для рекурсивных `VR` (`vr.rs`)

- Добавить в `VrEvaluator` стек активных целей `active_goals: HashSet<GoalKey>`, множество сработавших циклов `hit_cycles: HashSet<GoalKey>` и кэш таблирования `memo: HashMap<GoalKey, Vec<EvalFrame>>`, где `GoalKey = (ObjectId, Vec<CanonicalArg>)` (`Obj(oid) | Val(v) | Free`).
- При входе в `eval_virt_call(link_id, args)`:
  - Если `active_goals` уже содержит `key` → фиксируем `hit_cycles.insert(key)` и возвращаем накопленные на текущем проходе решения из `memo.get(&key)` (на 1-м проходе — пустой список), предотвращая бесконечную рекурсию и `StepLimitExceeded(64)`.
  - Если во время вычисления внешнего вызова `key` в него пришёл цикл (`hit_cycles.remove(&key)`), выполняем **итеративный fixpoint-цикл**: сохраняем уникальные проекции в `memo[key]` и повторяем, пока множество уникальных решений растёт (в пределах `max_steps`).
- **Результат:** работают и **циклические графы** (`A -> B -> A`), и **леворекурсивные VR** (`Reach(X,Y) :- Reach(X,Z), Edge(Z,Y).`), при нулевых накладных расходах на обычные ациклические VR.

---

## Блок 6.4 — Прозрачность виртуальных аспектов в `nav.rs`, REST API и `KnowledgeGraph`

- **[nav.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/nav.rs):**
  - Добавить `pub is_virtual: bool` в `AspectSummary` и `NavVirtualTuple` для представления вычисленных строк виртуального аспекта.
  - Добавить `nav_aspect_virtual_rows(obj_id, link_name, aspect_name)` — безопасно запускает `Network::query` с привязанным `obj_id` в `asp.index`, если остальные аспекты не требуют дополнительных `*`-входов (иначе возвращает пусто без ошибки `UnboundAssociation`).
  - Обновить `nav_all_aspects`, `nav_non_empty_aspects`, `nav_aspect_targets` и `nav_at`: для `LinkType::Virt` они прозрачно вычисляют кортежи и количество через `VR` (`abrisman.htm:3275-3281`, `vr.htm:641-666`).
- **[json.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/json.rs) и [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs#L1040-L1101):**
  - Выводить `is_virtual` в `AspectSummary` и возвращать виртуальные кортежи в `facts` ответа `GET /api/v1/kb/{id}/nav/{obj_id}` с полем `"is_virtual": true` (и `id: 0`).
- **[client.ts](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/api/client.ts) и [KnowledgeGraph.tsx](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/frontend/src/components/KnowledgeGraph.tsx):**
  - В правой панели Object-Aspect Navigator показывать бейдж `VIRT` для виртуальных аспектов и скрывать кнопку `Retract` / стрелки `LIST MOVE` на вычисленных фактах (например, клик по `Анна` в пресете `family` сразу покажет виртуальный аспект `Брат → Пётр, Иван`).

---

## Блок 6.5 — Динамический LHS, ромбовидные DAG в `TxGuards` и глубокий бэктрекинг (`rules.rs`)

1. **Динамическое упорядочивание LHS правил (`rules.htm:170-177`):**
   - В `match_lhs_atoms` заменить линейный проход `idx` на выбор наиболее ограниченного готового атома (связанные `REAL` → готовые `PRIM` → готовые `VIRT` → `~`/`^`), сохраняя savepoint-откат неудачных веток. Устраняет полный скан `Beg(W2, B)` в `Rule4`.
2. **Ромбовидные DAG в `TxGuards` (`rules.htm:71-74`):**
   - Заменить жёсткую блокировку «1 мутация за транзакцию» (`touched_values` / `touched_slots`) на **двухуровневую защиту**:
     - `root_values: HashSet<ObjectId>` и `root_slots: HashSet<(ObjectId, usize, ObjectId)>` — фиксируют корневую пользовательскую мутацию транзакции, которую правила не имеют права отменить;
     - `value_history: HashMap<ObjectId, Vec<Value>>` и `slot_history: HashMap<(ObjectId, usize, ObjectId), Vec<Vec<ObjectId>>>` — запрещают **возврат к уже пройденному состоянию** (мгновенно отсекая ping-pong циклы вроде `10 -> 15 -> 10`) и ограничивают число повторных обновлений одного объекта в одной ветке (`MAX_UPDATES_PER_OBJECT = 8`).
   - В каноническом ромбе `W1 -> {W2, W3} -> W4` сдвиг `W1` сначала сдвигает `W4` через `W2` (например `11 -> 17`), а затем корректно досдвигает `W4` через `W3` (`17 -> 20`) без ложного `LET conflict`!
3. **Истинный глубокий бэктрекинг через очередь продолжений `PendingWork` (`rules.htm:178-202`):**
   - Ввести клонируемую очередь `VecDeque<PendingWork>` (`Actions { actions, idx, env, depth }` и `Activation { act, depth }`) и единый рекурсивный исполнитель `run_work(net, queue, guards)`:
     - При выполнении `actions[idx]` в начало очереди кладётся хвост `actions[idx + 1..]`, а перед ним — все дочерние активации `Activation`, вызванные мутацией.
     - Каждая точка ветвления `|` в `Activation` запускает `run_work` на **полной оставшейся очереди транзакции** (`branch_queue`).
     - Если отказ произошёл в следующем действии родительского правила или в соседней/дочерней активации, управление откатывает `net.rollback_to(sp)` и переходит к следующей `|`-альтернативе **именно дочернего правила**, реализуя полный глубокий бэктрекинг по спецификации `rules.htm`.

---

## План верификации Этапа 6

1. **Новые интеграционные тесты ядра (`backend/crates/abrial-core/tests/stage6_vr_nav_rules.rs`):**
   - Канонические `LR(O, R)` и `SX(O, S) :- @Sm(O, S), INT(S, 0)` из [ddl.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/ddl.htm#L559-L563) (включая наземную проверку `LR(O, 5)` = `true` / `LR(O, 99)` = `false` и пустой набор для `@Sm` = `0`).
   - Рекурсивные VR на циклическом графе (`A -> B -> C -> A`) — **и праворекурсивные, и леворекурсивные** завершаются с точным множеством `{A, B, C}` без `StepLimitExceeded`.
   - Прозрачная навигация `nav_all_aspects`, `nav_non_empty_aspects`, `nav_aspect_targets`, `nav_at` по виртуальному отношению `Брат` на объекте `Анна`.
   - Канонический **ромбовидный DAG `W1 -> {W2, W3} -> W4`** из [rules.htm](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/abrial_doc-2006-12-17/doc/rules.htm#L71-L74): сдвиг `Beg(W1, 10)` сходится к `W1=[10..13], W2=[14..16], W3=[14..19], W4=[20..21]`.
   - **Глубокий бэктрекинг через вложенное дочернее правило:** родительское правило запускает дочернее с `Alt1 | Alt2`; `Alt1` дочернего правила локально успешно, но последующее действие родительского правила не проходит проверку инварианта → движок откатывается в `Alt2` дочернего правила и успешно коммитит транзакцию!
2. **Серверный и UI-тест:**
   - В `abrial-server`: `GET /api/v1/kb/family/nav/{anna_id}` возвращает виртуальный аспект `Брат` (`is_virtual: true`) с 2 кортежами (`Пётр`, `Иван`).
   - В `frontend/src/App.test.tsx`: `KnowledgeGraph` рендерит `VIRT`-бейдж и скрывает кнопку `Retract` для виртуальных аспектов.
3. **Полный прогон проверок:** `cargo fmt --check`, все Rust-тесты в `rust:latest` с `RUSTFLAGS="-D warnings"`, `tsc --noEmit`, `eslint --max-warnings 0`, `vitest run`, `vite build`, пересборка живого `docker compose` и проверка `GET http://localhost:3000/api/v1/kb/family/nav/...`.
