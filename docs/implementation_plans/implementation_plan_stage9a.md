# План реализации — Этап 9A: Стабилизация и Hardening ядра, макродвижка и сервера

Закрывает все подтверждённые построчным аудитом `eb1814d` дефекты корректности, безопасности, конкурентности и производительности в `abrial-core`, `abrial-macro` и `abrial-server` — до перехода к новым языковым/плагинным фичам (Этапы 9B/9C).

> [!IMPORTANT]
> **Ограничения сохраняются:** ни один существующий файл документации (`.md`, `.htm`, `.AB`, `TestDB.ab`, `LICENSE`) и `backend/migrations/` не затрагиваются. Все изменения строго в `backend/` (плюс, при необходимости, 0 изменений во фронтенде, так как HTTP-контракты полностью обратно совместимы).

---

## Блок 1. `abrial-core` — корректность транзакций, VR, `RULE`, `GENLK`, `.AB` и очистка памяти

1. **Утечка `tx_active` и осиротевших `Value`-объектов в `rules.rs` / `storage.rs` (`K1`, `K6`):**
   - В [rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs#L1635-L1684) (`assert_fact_tx_with_options`, `assert_event_tx`, `update_value_tx`, `retract_fact_tx`): валидировать `link_def` до `begin_transaction()`, а любую ошибку `set_object_value` / `assert_fact` перехватывать с обязательным `self.abort_transaction(root_sp)` перед возвратом `Err`.
   - При in-place обновлении `UNIQ`-факта (`assert_fact_tx_with_options` и `exec_single_action`) удалять временный `Value`-объект `args[1]` / `resolved_args[1]`, если у него 0 инцидентных фактов (`obj_facts`), а при `commit_transaction` / окончании `collect_fact_activations` (при временной проверке LHS-примитивов) откатывать/подчищать временные неприкреплённые `Value`, чтобы `stats().user_objects` не рос на каждом срабатывании правила.

2. **Корректность `~Rel(...)`, `TxGuards`, `replace_fact` и бэктрекинга в `rules.rs` (`K4`, `K5`, `K9`):**
   - В `replace_fact` ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs#L867-L925)) возвращать `retracted: vec![(link_id, old_fact.args.clone())]` при замене `UNIQ`-факта, чтобы срабатывали `~Rel(...)`-правила.
   - В RHS `~Rel(...)` ([rules.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-core/src/rules.rs#L744-L781)):
     - Проверять `guards.is_fact_root_locked` / `root_values` (правило не может ретрактировать root-заблокированный факт пользователя);
     - В `retract_fact_tx` фиксировать удалённый кортеж в `guards.root_retracted: HashSet<(ObjectId, Vec<ObjectId>)>`, чтобы правило не могло тут же перевставить только что удалённый пользователем факт;
     - Запретить создание объектов при резолвинге аргументов `Quantifier::Neg`: для wildcard `_` или несвязанной переменной выполнять **матчинг существующих фактов** (как в `find_matching_fact` с wildcard-фильтром) вместо вызова `resolve_rule_term_mut` (который создавал объект с именем `"_"`!).
   - Ошибки `retract_fact` и `set_object_value` внутри RHS (`KeyViolation`, `HoldingAspectProtected`, `UniqViolation`, `DomainMismatch`) превращать в отказ ветки `Ok(None)` с сохранением `self.last_failure`, чтобы движок пробовал следующую `|`-альтернативу вместо аварийного обрыва всей транзакции.
   - В LHS правил (`rules.rs`): поддержать триггер по `^Rel(...)` (`Quantifier::Once`), не игнорировать `path[1..]` (локальные пути `A\B` в LHS), и поддержать `Quantifier::Rep` (`@`) в LHS через `eval_query_atom`/накопление.

3. **Разблокировка `GENLK` и защита мета-объектов в `storage.rs` (`K2`, `K3`, `K10`, `K12`):**
   - Добавить `clear_class_genlk(&mut self, class_id: ObjectId)` (снимает `genlk_id`/`genlk_name`, ретрактирует `GENLK(cid, old_lid)` и `LOCAL(slot)`), и переиспользовать его внутри `set_class_genlk` (с предварительной проверкой существования целевой связи до мутации `ClassDef`!) — тем самым снимается дедлок удаления `GENLK`-класса/связи и чинится переназначение `GENLK`.
   - В `define_link`: валидировать все `domain_class` и `key_names` **до** вставки `LINK`/`SLOT` в `objects`/`global_dict`/`local_dict`.
   - В `rename_object`: выполнять проверку `set_object_value` до фиксации переименования (или откатывать `apply_rename_raw` при ошибке); запретить `delete_object`/`rename_object`/`set_object_value` напрямую на авто-материализованных AST-объектах (`ALT`/`COND`/`RALT`/`RCOND`/`VARI`/`RVAR`/`REF`/`LITER`/`KEY_`) и их служебных `STR`/`AVAL`-значениях.
   - В `retract_fact_internal_visited`: удалять опустевшие корзины из `aspect_obj_index`, `aspect_val_index` и `obj_facts` (устраняет утечку ключей на долгоживущем сервере).
   - В `find_item`: кэшировать или использовать прямой обход подклассов без лишнего `is_subclass_of` на каждый класс (быстрый проход по прямым потомкам `subclasses` или пропуск классов без записей).

4. **Исправления `vr.rs`, `strict_v16`, `nav.rs`, `graph.rs` и DDL round-trip (`K7`, `K8`, `K11`):**
   - **`strict_v16`:** передавать `net.config().strict_v16` в `PrimitiveOp::resolve_for_call` (или `resolve_for_call_with_config`) во всех точках вызова (`vr.rs`, `rules.rs`, `storage.rs`), чтобы `MOD`, `STRLEN` и 2-арный `NAME` не перехватывали пользовательские связи в строгом режиме v1.6.
   - **`vr.rs`:**
     - `eval_term_readonly` для `TermAst::StructId`: извлекать `self.net.object(id).and_then(|o| o.value.clone())`;
     - Строгая унификация `Binding::Obj` vs `Binding::Temp` (несовпадение типов/значений даёт отказ ветки, а не тихую перезапись);
     - В `eval_real_call` при поиске по `Value::Int(n)` / `Value::Num(f)` учитывать числовую эквивалентность (`Int(5)` ↔ `Num(5.0)`);
     - В `try_eval_virt_rep` проверять равенство констант в голове `[*T]`-VR против аргумента вызова;
     - В `query_str` поддержать квалифицированные локальные пути `A\B:Class`.
   - **`ddl/mod.rs` + `serializer.rs` + `primitives.rs`:**
     - Перенумеровывать `TermAst::StructId` через `struct_id_map` внутри `Association` и `Rule` (Pass 2B);
     - В `primitives.rs` (`apply_mutating_op`): проверять `f64::is_finite()` (отказ на `inf`/`NaN` вместо непарсящихся `inf.0`/`NaN.0`);
     - В `serializer.rs` (`format_ddl` / `escape_str`): экранировать `\n`, `\r`, `\t`, `\"`, `\\` в строковых литералах (и декодировать в `lexer.rs`), а `export_ddl` не сканировать весь `aspect_obj_index` для каждой `LIST`-связи;
     - В `nav.rs` (`nav_aspect_targets`): при `to_idx == from_idx` на `LinkType::Virt` возвращать `obj_id` (когда VR-строка найдена);
     - В `graph.rs` (`bfs_ego`): не добавлять в эго-граф «однорукие» хабы на самой границе `d == max_hops` и уважать `include_nucleo == true` на строке 244.

---

## Блок 2. `abrial-macro` — исправление критичных багов парсера, `_DELA`, `PORTION` и защиты от DoS

1. **Критичный баг `_DELA`:** в [db_builtins.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-macro/src/db_builtins.rs#L1478) исправить порядок аргументов на `rt.net.delete_aspect_links(oid, lid, src_idx)?`.
2. **Парсер ([parser.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-macro/src/parser.rs)):**
   - Исправить `has_matching_close_tag` / различение составного и однострочного функционального тега: внутри шаблона для `<#IF ...>` / `<#FOR ...>` не увеличивать глубину закрытия, если тег имеет явные функциональные аргументы тела (например, `IF` с ≥2 позиционными аргументами или `FOR` с 4 аргументами или `RET=`), либо использовать сбалансированный подсчёт закрывающих `<#/>` так, чтобы `<#FOREACH ...><#IF (cond) "a" "b"><#/>` всегда парсился корректно!
   - Поддержать отрицательные числовые литералы `-5` / `-3.14` в позиции значения аргумента (`x=-5`, `NEAR=-1`, `(ADD x -1)`) и дробные литералы после бинарной операции (`(X + 3.14)`).
   - Поддержать запятые в `CAT` (`abrisref.htm` 2.13): внутри вызова `CAT` запятая `,` интерпретируется как разделитель перевода строки `\n`, а не обрывает список аргументов `CAT`.
3. **Защита от DoS и переполнения стека ([builtins.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-macro/src/builtins.rs)):**
   - В `eval_use`: ввести счётчик глубины `use_depth` с проверкой `rt.frames.len() + rt.use_depth >= rt.max_depth` → возвращает `MacroError::DepthLimitExceeded` вместо переполнения стека на циклическом `<#USE A>`.
   - В `glob_match_ci`: заменить рекурсивный `glob_rec` на линейный итеративный two-pointer / DP алгоритм (O(N×M) в худшем случае, 0 риска ReDoS!).
   - В `eval_app_var` и `eval_mem_file`: проверять `rt.check_output_len(...)`.
4. **Циклы, `PORTION`, `BREAK`, `AT` и атомарность мутаций:**
   - В `eval_for` и `eval_while`: пушить `LoopMeta` на `rt.loop_stack` (чтобы работал `<#BREAK>`).
   - В `eval_aspect_link_loop` и `eval_scan`: применять фильтры `FROM`, `IF`, `WHILE`, `UNTIL` до передачи элементов в `run_portion_loop` (или внутри потока порций).
   - В `eval_at` ([db_builtins.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-macro/src/db_builtins.rs#L407-L433)): внутри `FOREACH`, когда передан `AN=` совпадающий с `fc.link_id`/`fc.src_aspect_idx` и без явного `O=`, использовать `fc` напрямую (не подменяя `src_obj` на target-объект).
   - Для скалярных `VIRT`-результатов (`object_id: None`, `display` заполнен): возвращать `display` в `AT`/`ASP`/`ASPECT`.
   - В `eval_template` / `eval_method`: при `allow_mutations: true` сохранять клон (или откатывать при ошибке), чтобы прямой вызов библиотеки был атомарным, а в `_LINK`/`_BLNK`/`_EDIT` подчищать свежесозданный `Value` при откате `assert_fact_tx`.

---

## Блок 3. `abrial-server` и `DiskStore` — пул потоков, снятие `RwLock::unwrap()`, TOCTOU, HTTP-безопасность и скорость

1. **Ограниченный пул воркеров (`ThreadPool`) и graceful shutdown** ([lib.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/lib.rs)):
   - Заменить неограниченный `thread::spawn` на встроенный zero-dep `ThreadPool` (напр., `16` потоков + очередь на `mpsc::sync_channel(256)` с немедленным `503 Service Unavailable` при переполнении очереди вместо OOM/исчерпания потоков ОС).
   - В `RunningServer::stop` / `Drop` закрывать канал и делать `join` всех воркеров, гарантируя завершение активных записей на диск.
2. **Устранение всех 31× `RwLock::unwrap()`** ([router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):
   - Ввести хелперы `read_state(state)` / `write_state(state)` (при poisoned lock возвращают `503 Service Unavailable`, а `/api/v1/health` честно возвращает `503 {"status":"degraded","reason":"state_lock_poisoned"}`).
3. **Устранение TOCTOU и несогласованности `If-Match` / `ETag`** ([router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):
   - В `handle_macro_eval` (при `allow_mutations && report.mutated`): под write-lock **всегда** проверять `ws.revision == before_rev` (иначе возвращать `409 Conflict REVISION_CONFLICT`), полностью исключая тихую потерю конкурентных правок.
   - Добавить `check_if_match` в `DELETE /api/v1/kb/{id}` и `ETag` в `GET /diff` и `POST /query`.
   - Во всех 10 мутирующих обработчиках выполнять `check_if_match` **до** `ws.network.clone()`.
4. **Надёжность `DiskStore`, ротация журнала и устранение двойного `export_ddl()`** ([state.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/state.rs), [persistence.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/persistence.rs)):
   - Передавать уже сериализованный `ddl` в `persist_workspace_and_journal` (1× `export_ddl` вместо 2× на каждую мутацию) и сначала записывать на диск, а затем фиксировать новую ревизию в RAM (при сбое I/O память и диск не расходятся).
   - Добавить ограничение/ротацию `journal.jsonl` (например, хранение последних `MAX_JOURNAL_ENTRIES = 500` записей с атомарной перезаписью при превышении порога `1000`).
   - В `atomic_write`: использовать уникальное имя `.tmp.<pid>.<counter>` с удалением `.tmp` при ошибке.
   - В `WorkspaceManager::with_persistence`: изолировать сбой загрузки отдельной повреждённой БЗ (логировать предупреждение / откат на предыдущую ревизию вместо падения всего сервера) и не игнорировать ошибки `delete_workspace` через `let _ =`.
   - В `handle_nav_object`: убрать двойной расчёт `VIRT`-ассоциаций.
5. **Безопасность HTTP-парсера и статики** ([http.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/http.rs), [router.rs](file:///C:/Users/stefan/.gemini/antigravity/worktrees/ab/spectral_dust_launches_22h15/backend/crates/abrial-server/src/router.rs)):
   - В `serve_static`: блокировать `..` как по `/`, так и по `\` (Windows path traversal) и проверять канонизацию пути внутри `static_dir`.
   - В `http.rs`: добавить лимит длины стартовой/заголовочной строки (16 KiB) и числа заголовков (100) для защиты от pre-body OOM; разделить `percent_decode_path` (НЕ превращает `+` в пробел!) и `percent_decode_query` (`+` → пробел), и убрать двойное декодирование в `handle_put_macro` / `handle_delete_macro`.

---

## План верификации

1. **Новые регрессионные тесты (3 файла):**
   - `backend/crates/abrial-core/tests/stage9a_core_hardening.rs`: проверяет `K1`–`K12` (`tx_active` после ошибки, удаление `GENLK`-пары и `set_class_genlk` переназначение, `replace_fact` триггерит `~Rel`, RHS `~Rel(X, _)` не создаёт `"_"` и уважает `TxGuards`, откат `|` при `KeyViolation` в `set_object_value`, отсутствие утечки temp `Value`, `strict_v16` с пользовательской связью `MOD`, `vr.rs` `Int(5)`↔`Num(5.0)` и `BoundObj` и смешанный `Obj`/`Temp`, перенумерация `#id` в VR/RULE, экранирование `\n` в `.AB`, очистка пустых корзин индексов).
   - `backend/crates/abrial-macro/tests/stage9a_macro_hardening.rs`: проверяет `_DELA` (успешное удаление аспекта!), функциональный `<#IF>` внутри `<#FOREACH>`, `-5` / `3.14` после бинарной операции, `CAT` с запятыми, `BREAK` в `FOR`/`WHILE`, `PORTION` с `IF`/`WHILE`, циклический `<#USE A>` (`DepthLimitExceeded` без stack overflow), ReDoS-паттерн в `CONV MATCH` за <5ms, `AT NEAR=NEXT` внутри `FOREACH`, скалярные `VIRT` и атомарность `eval_template` с `allow_mutations: true`.
   - `backend/crates/abrial-server/tests/stage9a_server_hardening.rs`: проверяет `ThreadPool` под параллельной нагрузкой, TOCTOU `409 Conflict`, `If-Match` на `DELETE /kb/{id}`, имена макросов с `+` (`C++_Card`), защиту от `..\` в `serve_static` и лимит заголовков.
2. **Полный прогон проверок:**
   - `cargo fmt --all -- --check`
   - `cargo test --workspace` в Docker с `RUSTFLAGS="-D warnings"` (все 60 старых + новые тесты Stage 9A)
   - Пересборка Docker-контейнера `backend` и живой smoke-test на `http://localhost:3000`.
