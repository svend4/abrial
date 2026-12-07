# Предметные картриджи Abrial (Этап 19): Право, Социальная защита и Клиническая медицина

Этот каталог содержит теорию, архитектуру и практические руководства по адаптации формальной верификации (**Lean 4 / Axiom Footprint / Dual-Axis Audit**, Этап 17), защищённого агентного UI (**Google A2UI 1.0**, Этап 18) и криптографически подписанных модулей (**`abrial-cartridge-v1` Ed25519**, Этап 14C) к трём прикладным областям повышенной ответственности.

> [!IMPORTANT]
> **Граница применимости:** все три модуля являются инструментами формального аудита и поддержки принятия решений (*Decision Support / ENTWURF*). Они **не заменяют** лицензированного адвоката (§§ 6–8 RDG), профильного специалиста социальной защиты или лечащего врача. Все встроенные примеры используют строго синтетические идентификаторы (0 реальных персональных или медицинских данных).

---

## Сравнительная матрица трёх прикладных картриджей

| Параметр | Адвокатская работа (`legal-advocacy-audit`) | Социальная защита (`social-work-audit`) | Клиническая медицина (`clinical-medicine-audit`) |
|---|---|---|---|
| **Префикс символов (без коллизий)** | `Law*` | `Soc*` | `Med*` |
| **Ключевой `VIRT`-граф** | `LawLegalChain(A, B)` + `LawConflictPair(A, B)` | `SocDecisionChain(A, B)` | `MedEvidenceLink(I, F)` |
| **Активный инвариант безопасности (`RULE`)** | `RuleLawIndepCounsel` (`NE(Auth, Aud)`) | `RuleSocIndepCaseReview` (`NE(Auth, Aud)`) | `RuleMedNoContraindicatedRx` (откат опасного назначения) + `RuleMedIndepClinician` |
| **Что отслеживает Ось 1 (`lake exe axioms`)** | `human_verified` законы vs `@[megatheorem]` прецеденты vs `stale` отменённые решения | `human_verified` критерии vs `@[megatheorem]` региональные допущения vs `mentioned` черновики | `measured_pass` анализы vs `@[megatheorem]` правила дозирования vs `mentioned` триаж |
| **Что фиксирует Ось 2 (`Source Faithfulness`)** | `LawFaithfulness` (`dropped_condition` и др. расхождения перевода договора) | `SocFaithfulness` (`specialized_case` региональных правил) | `MedFaithfulness` (`oversimplified` при упрощении клинических шкал) |
| **Встроенные тесты `:TEST(...)`** | 2 (цепочка + коллизия + откат самопроверки) | 2 (цепочка решений + откат самопроверки) | 3 (откат противопоказания + трассировка + откат самопроверки) |
| **4-стадийный макро-конвейер (`abrial-pipeline-v1`)** | `legal-advocacy-4stage-audit` | `social-work-4stage-audit` | `clinical-medicine-4stage-audit` |
| **Подробное руководство** | [legal-advocacy-guide.ru.md](./legal-advocacy-guide.ru.md) | [social-work-guide.ru.md](./social-work-guide.ru.md) | [clinical-medicine-guide.ru.md](./clinical-medicine-guide.ru.md) |

---

## Единая архитектура доверия (4 уровня защиты)

```mermaid
flowchart LR
  SRC["Документы / Нормы / Протоколы\n(SourceAnchor + SHA-256)"] --> L2["L2 Machine Drafts\n(status=mentioned / extracted)"]
  L2 --> GUARD{"Конституционная граница\nA2UI 1.0 (rendererOnly)\n+ Rule*Indep* (Auth != Aud)"}
  GUARD -->|"LLM без человека"| BLK["HTTP 403\nINVALID_FUNCTION_CALL"]
  GUARD -->|"Независимый специалист\n+ жест + Ed25519"| L3["L3 Canon + Active RULEs\n(напр. откат противопоказаний)"]
  L3 --> AUDIT["Stage 17 Dual-Axis Audit\nKernel Valid x Source Faithfulness"]
  AUDIT --> LEAN["Zero-Sorry Lean 4 (.lean)\n+ formalization.yaml\n+ Ed25519 Signature"]
```

---

## Быстрый старт (единый для всех трёх модулей)

### 1. Через Web UI (`http://localhost:3000/cartridges`)
1. Откройте вкладку **«Предметные картриджи (8)»** → нажмите **«Dry-Run»** или **«Установить»** для нужного картриджа (`legal-advocacy-audit`, `social-work-audit` или `clinical-medicine-audit`). Все 3 модуля имеют изолированные префиксы (`Law*`, `Soc*`, `Med*`) и могут сосуществовать в одной базе знаний без коллизий.
2. Перейдите во вкладку **«Formal Audit & Lean 4»** → запустите **Formal Audit**, чтобы увидеть обе оси (`Kernel Valid` × `Source Faithfulness`), список `@[megatheorem]` / `stale` / `mentioned` аксиом и сгенерировать подписанный `.lean` + `formalization.yaml`.
3. Перейдите во вкладку **«Pipeline Macro (4 Stages)»** → запустите в 1 клик соответствующий конвейер (`legal-advocacy-4stage-audit`, `social-work-4stage-audit` или `clinical-medicine-4stage-audit`).
4. Перейдите во вкладку **«A2UI 1.0 (Agent UI)»** → откройте поверхность `Formal Papers & Lean 4` или `Overview + Live Dry-Run`, чтобы проверить живой откат правил (`abrial.dryRunFact`) и блокировку атак агента (`INVALID_FUNCTION_CALL`).

### 2. Через CLI (`abrial`)
```bash
# Запустить готовый 4-стадийный конвейер с генерацией Markdown, HTML5 и .AB базы
abrial pipeline run clinical-medicine-4stage-audit --out-md=med_report.md --out-html=med_report.html --out-ab=med_kb.ab

# Провести формальный аудит аксиом и экспортировать в Lean 4 без sorry с Ed25519-подписью
abrial formal audit med_kb.ab --expr="MedEvidenceLink(I, F)" --json
abrial formal export-lean4 med_kb.ab --out-lean=Clinical.lean --out-yaml=formalization.yaml --signer=dr_attending --passphrase=secret

# Скомпилировать и провалидировать поверхность Google A2UI 1.0
abrial a2ui render med_kb.ab --surface=formal_audit --out=clinical.a2ui.json
abrial a2ui validate clinical.a2ui.json --caller=renderer --json
```
