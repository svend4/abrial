# СТРАТЕГИЧЕСКИЙ ROADMAP АБРИАЛЬ 2026–2029

## ОБЗОР

**Цель:** Превратить Абриаль из концептуальной системы (TRL 5–6) в production-ready платформу с 35+ инновационными направлениями.

**Временной период:** 36 месяцев (2026–2029)

**Инвестиционный профиль:** Series A/B round, $5–15M

**Команда:** 15–25 engineers + 2–3 non-technical

---

## ФАЗА 1: FOUNDATION & MARKET FIT (Q1 2026 – Q4 2026, 12 месяцев)

### Цель фазы
Доказать, что Абриаль можно использовать для реальных случаев использования в production. Получить первых платящих клиентов.

### Критические направления (5 из 25)

**НАПРАВЛЕНИЕ 1: Провенанс + объяснимость** ← ФУНДАМЕНТ
- Задача: Реализовать полный граф причин с 3-уровневой абстракцией
- Метрики: Граф для 1000-строчного правила загружается < 2сек, экспорт PDF работает
- Deadline: Март 2026
- Ресурсы: 3 engineers (база данных, debug tools, UI)
- Deliverable: Prototype playground с примерами

**НАПРАВЛЕНИЕ 2: Local-first + P2P** ← ФУНДАМЕНТ
- Задача: CRDT-based синхронизация между 10+ узлами
- Метрики: Conflict resolution < 100ms, data consistency > 99.99%
- Deadline: Май 2026
- Ресурсы: 3 engineers (distributed systems, реplication)
- Deliverable: Mobile SDK + cloud sync demo

**НАПРАВЛЕНИЕ 3: Нейро-символика** ← РЫНОК ТРЕБУЕТ
- Задача: Embeddings встроены в DB, soft logic работает
- Метрики: Query similarity < 50ms, accuracy > 90% на тестовых наборах
- Deadline: Июнь 2026
- Ресурсы: 2 engineers (ML pipeline, embedding storage)
- Deliverable: REST API для similarity queries

**НАПРАВЛЕНИЕ 5: Git для БД** ← DEVELOPER EXPERIENCE
- Задача: Полная история фактов, merge с rule-aware conflict resolution
- Метрики: Revert < 500ms, diff < 100ms для 10K фактов
- Deadline: Апрель 2026
- Ресурсы: 2 engineers (version control, merge algorithms)
- Deliverable: Git-like CLI + GitHub integration

**НАПРАВЛЕНИЕ 15: Design by Contract** ← ENTERPRISE READY
- Задача: Pre/post conditions встроены в правила
- Метрики: Contract violations caught at development time, 0 production failures
- Deadline: Июль 2026
- Ресурсы: 2 engineers (verification, theorem proving)
- Deliverable: VSCode plugin с live validation

### Дополнительные направления (низкий приоритет)

**НАПРАВЛЕНИЕ 10: Multi-tenancy** (завершить на 70%)
**НАПРАВЛЕНИЕ 7: Temporal rules** (MVP версия)
**НАПРАВЛЕНИЕ 8: Dependency graph** (基础 version)

### Go-to-market в Фазе 1

**Целевые customers:**
- Early adopters: финтех, insurtech компании с высокой regulatory burden
- Вторичные: корпоративные системы в крупных банках

**Proof of concepts:**
1. Финтех: Правила расчета комиссий с полной пробойностью (провенанс)
2. Страховка: Калькулятор премий с версионированием (Git для БД)
3. Аналитика: Similarity search для customer segmentation (нейро-символика)

**Стратегия цены:**
- Developer licenses: $200/month (sandbox + 1 prod instance)
- Startup licenses: $1000/month (3 prod instances, priority support)
- Enterprise: custom

**Метрики успеха Фазы 1:**
- 10–15 paid customers
- $100K MRR
- 50+ GitHub stars
- 500 developers in community
- 2–3 case studies published

---

## ФАЗА 2: SCALE & FEATURES (Q1 2027 – Q3 2027, 12 месяцев)

### Цель фазы
Масштабировать платформу для 100+ customers. Добавить features, которые разблокируют новые use cases.

### Критические направления (8 из 25)

**НАПРАВЛЕНИЕ 11: Reactive/FRP** ← PERFORMANCE REQUIREMENT
- Задача: Push-based evaluation, continuous data flow
- Метрики: Latency < 50ms, throughput > 10K events/sec
- Deadline: Февраль 2027
- Ресурсы: 3 engineers
- Deliverable: Fully reactive query engine

**НАПРАВЛЕНИЕ 12: Reinforcement learning встроено** ← DIFFERENTIATION
- Задача: Система сама оптимизирует выбор правил на основе примеров
- Метрики: Performance improvement > 20%, convergence < 1000 iterations
- Deadline: Март 2027
- Ресурсы: 2 engineers (ML, reinforcement learning)
- Deliverable: Auto-tuning rules dashboard

**НАПРАВЛЕНИЕ 13: Live documentation** ← DEVELOPER EXPERIENCE
- Задача: Код = документация, automatic API docs
- Метрики: Docs up-to-date 100% of time, 0 doc/code mismatches
- Deadline: Январь 2027
- Ресурсы: 1 engineer + documentation team
- Deliverable: Automatic API doc generator

**НАПРАВЛЕНИЕ 14: Meta-rules** ← POWER USERS
- Задача: Правила, управляющие другими правилами
- Метрики: Meta-rule composition < 100ms, recursion depth unlimited
- Deadline: Май 2027
- Ресурсы: 2 engineers
- Deliverable: Meta-rule debugger

**НАПРАВЛЕНИЕ 16: Causality graphs** ← ANALYTICS
- Задача: Автоматический RCA из provenance + dependency graphs
- Метрики: Root cause identified in top-3 with 90% accuracy
- Deadline: Апрель 2027
- Ресурсы: 2 engineers
- Deliverable: RCA dashboard

**НАПРАВЛЕНИЕ 17: Микросервисы & федерация** ← ENTERPRISE SCALE
- Задача: Несколько инстансов Абриаля работают как один
- Метрики: Cross-instance query < 200ms, consistency > 99.99%
- Deadline: Июнь 2027
- Ресурсы: 3 engineers (async replication, consensus)
- Deliverable: Federated deployment guide

**НАПРАВЛЕНИЕ 19: Встроенная NLP** ← NEW MARKET
- Задача: Писать правила на русском/английском
- Метрики: Парсинг точность > 95%, пользователь может писать правила без coding
- Deadline: Май 2027
- Ресурсы: 2 engineers + NLP linguist
- Deliverable: Natural language rule editor

**НАПРАВЛЕНИЕ 20: Temporal logic встроена** ← TEMPORAL QUERIES
- Задача: LTL/CTL операторы (ALWAYS, FUTURE, NEVER, UNTIL)
- Метрики: Query execution < 1 second для 10-year temporal range
- Deadline: Июль 2027
- Ресурсы: 2 engineers
- Deliverable: Temporal query playground

### Дополнительные направления

**НАПРАВЛЕНИЕ 24: Коллаб-редактирование** (MVP версия)
**НАПРАВЛЕНИЕ 26–30**: Начать дизайн (не реализация)

### Go-to-market в Фазе 2

**Расширение customer base:**
- Вертикали: финтех, страховка, логистика, мануфактура
- Geographic: US, EU
- Size: Startups → Mid-market

**Pricing changes:**
- Developer: $300/month → $500/month
- Startup: $2K/month → $5K/month
- Mid-market: $20K+/month

**Community programs:**
- Developer relations hire (1 person)
- Open source strategy (направления 1–10 в Apache?)
- Hackathon sponsorships

**Метрики успеха Фазы 2:**
- 50–100 paid customers
- $500K MRR
- 10K GitHub stars
- 5K active developers
- 10+ case studies + whitepapers
- Series B ready

---

## ФАЗА 3: INNOVATION & MARKET LEADERSHIP (Q4 2027 – Q2 2029, 18 месяцев)

### Цель фазы
Реализовать оставшиеся инновационные направления. Стать лидером рынка semantic databases.

### Критические направления (остальные 15 из 25)

**НАПРАВЛЕНИЕ 18: Blockchain-style immutability** ← COMPLIANCE
- Задача: Cryptographic chaining всех версий фактов
- Метрики: Hash verification < 10ms, immutability guarantee forever
- Deadline: Сентябрь 2028
- Ресурсы: 2 engineers
- Deliverable: Compliance audit trail

**НАПРАВЛЕНИЕ 21: Visual dataflow programming** ← NEW MARKET
- Задача: Figma для логики - drag-and-drop rules
- Метрики: Time to create rule < 5 minutes (vs 30 minutes code)
- Deadline: Декабрь 2027
- Ресурсы: 3 engineers (UI/UX, rendering)
- Deliverable: Alpha of visual rule builder

**НАПРАВЛЕНИЕ 22: Embedded testing** ← QUALITY
- Задача: Test cases встроены в каждое правило
- Метрики: Code coverage automatically > 95%
- Deadline: Октябрь 2027
- Ресурсы: 1 engineer
- Deliverable: Continuous test generation

**НАПРАВЛЕНИЕ 23: Коллаб-редактирование полное** ← TEAM FEATURES
- Задача: Figma-like real-time collab с CRDT
- Метрики: Conflict resolution < 50ms, latency < 100ms
- Deadline: Май 2028
- Ресурсы: 3 engineers
- Deliverable: Production-ready collaboration

**НАПРАВЛЕНИЕ 25: Graph transformation** ← ANALYTICS
- Задача: Трансформация одного графа в другой (perspective changes)
- Метрики: Transformation < 500ms для 100K nodes
- Deadline: Август 2028
- Ресурсы: 2 engineers
- Deliverable: Graph transformation playground

**НАПРАВЛЕНИЯ 26–35: Инновационные расширения**
- Социальный контракт (направление 26)
- Temporal fairness (направление 27)
- Вероятностные гарантии (направление 28)
- Graceful degradation (направление 29)
- Образовательные правила (направление 30)
- ... и остальные 5

**Timeline для 26–35:**
- Дизайн: Q4 2027 – Q1 2028
- Первые 5: реализация Q2 2028 – Q4 2028
- Остальные 5: Q1 2029 – Q2 2029

### Вторичные направления (завершить)

Доделать все неполные направления из Фаз 1–2.

### Go-to-market в Фазе 3

**Market position:** #1 semantic database platform

**Verticals:** Все вертикали + новые (AI ops, climate tech, space)

**Enterprise strategy:**
- Enterprise sales team (2–3 people)
- System integrator partnerships (Accenture, Deloitte)
- Industry-specific SaaS on top of Абриаль

**Pricing:**
- Freemium tier (публичные данные)
- Developer: $500 → $1000/month
- Startup: $5K → $20K/month
- Enterprise: $100K+/year

**Метрики успеха Фазы 3:**
- 200–500 paid customers
- $2M+ MRR
- 50K GitHub stars
- 50K+ active developers
- Profitable or close to it
- IPO ready или acquisition target

---

## RESOURCE ALLOCATION

### Пиковая команда (Фаза 3)

**Engineering:** 20 people
- Backend (5): Database, rules engine, APIs
- Frontend (3): UI, visual builder, playground
- DevOps (2): Infrastructure, deployment, monitoring
- ML/AI (2): NLP, embeddings, reinforcement learning
- QA/Test (2): Testing, performance benchmarking
- Developer experience (1): SDKs, documentation
- Security/Compliance (1): Encryption, audit logs
- Tech lead (1): Architecture, coordination

**Non-engineering:** 5 people
- VP Product (1)
- Head of sales (1)
- Developer relations (1)
- Marketing (1)
- Operations/Finance (1)

**Total:** 25 people

### Budget estimation

**Q1 2026 (Phase 1 start):**
- Payroll: $200K
- Infrastructure: $20K
- Tools: $10K
- Marketing: $10K
- **Total: $240K**

**Q4 2026 (Phase 1 end, peak):**
- Payroll: $600K (10 people ramp)
- Infrastructure: $50K
- Tools: $20K
- Marketing: $50K
- **Total: $720K**

**Q4 2027 (Phase 2 peak):**
- Payroll: $1.2M (15 people)
- Infrastructure: $100K
- Tools: $30K
- Marketing: $150K
- **Total: $1.48M**

**Q4 2028 (Phase 3 peak):**
- Payroll: $1.8M (25 people)
- Infrastructure: $200K
- Tools: $50K
- Marketing: $300K
- **Total: $2.35M**

**Total investment 2026–2029:** ~$8M

**Break-even:** Q2 2029 (~$2M MRR)

---

## RISK ANALYSIS & MITIGATION

### Технические риски

| Риск | Вероятность | Влияние | Mitigation |
|------|-------------|---------|-----------|
| Масштабируемость CRDT на 1M+ фактов | Medium | High | PoC в Q2 2026, partition strategy |
| NLP парсинг неточен для сложных правил | Medium | Medium | Гибридный подход: NL + visual builder |
| Нейро-символика embeddings нестабильны | Low | High | Formal verification layer для hard constraints |
| Microservices overhead kills performance | Low | High | Benchmarking в Q3 2027, optimize if needed |

### Рыночные риски

| Риск | Вероятность | Влияние | Mitigation |
|------|-------------|---------|-----------|
| Конкуренция от Datomic/TypeDB | High | High | Focus on niche (explainability, education) |
| Недостаточный спрос на semantic DB | Medium | High | Early customer discovery, pivot if needed |
| Крупные компании (Google, Amazon) создадут конкурента | Medium | Medium | Move fast, build community lock-in |
| Talent shortage (ML engineers, distributed systems) | High | Medium | Offer competitive salary, remote-first |

### Организационные риски

| Риск | Вероятность | Влияние | Mitigation |
|------|-------------|---------|-----------|
| Founder burnout | Medium | High | Hire VP Product/Tech Lead рано (Q2 2026) |
| Team turnover | Medium | High | Equity vesting, culture building |
| Funding shortage | Low | High | Series A от хорошего VC к Q1 2026 |

---

## DECISION POINTS (GATES)

**Gate 1 (конец Q2 2026):**
- ✅ Провенанс работает на реальных правилах
- ✅ 3–5 успешных PoC с customers
- **Go/No-go:** Готовы ли к Series A?

**Gate 2 (конец Q4 2026):**
- ✅ 10–15 платящих customers
- ✅ $100K MRR
- ✅ NLP MVP работает
- **Go/No-go:** Готовы ли к масштабированию (Series A/B)?

**Gate 3 (конец Q2 2027):**
- ✅ 50+ customers
- ✅ $500K MRR
- ✅ Reactive engine работает stably
- **Go/No-go:** Готовы ли к enterprise sales?

**Gate 4 (конец Q2 2028):**
- ✅ 150+ customers
- ✅ $1M+ MRR
- ✅ Visual builder в production
- **Go/No-go:** Готовы ли к IPO/exit?

---

## РЕЗЮМЕ

| Метрика | Q1 2026 | Q4 2026 | Q4 2027 | Q2 2029 |
|---------|---------|---------|---------|---------|
| Команда | 2 | 10 | 15 | 25 |
| Customers | 0 | 15 | 100 | 500 |
| MRR | $0 | $100K | $500K | $2M |
| GitHub stars | 0 | 50 | 10K | 50K |
| Directions | 5 | 15 | 25 | 35 |
| Status | MVP | PMF | Scale | IPO-ready |

