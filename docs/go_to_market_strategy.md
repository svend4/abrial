# GO-TO-MARKET СТРАТЕГИЯ АБРИАЛЬ

## EXECUTIVE SUMMARY

**Целевой рынок:** Semantic databases ($2B TAM растущий на 25% CAGR)

**Стратегия:** Vertical-first + horizontal expansion
- **Year 1:** Финтех + страховка (compliance-driven)
- **Year 2:** Enterprise (data teams)
- **Year 3:** Horizontal (all verticals)

**Pricing:** Freemium → Developer → Startup → Enterprise ($1K–$100K+ MRR)

**Метрика успеха:** $2M MRR к Q2 2029

---

## ЧАСТЬ 1: MARKET SIZING & SEGMENTATION

### TAM (Total Addressable Market)

**Близлежащие рынки:**
- Database market: $20B
- Data analytics: $50B
- Enterprise software: $500B

**Semantic database нишка:**
- Текущий размер: ~$500M (2026)
- Прогноз 2030: ~$2B (25% CAGR)
- Абриаль target: 5–10% market share = $100–200M ARR

### SAM (Serviceable Addressable Market)

**Первые 3 года:**
1. **Финтех + страховка:** $200M (compliance + explainability требуется)
2. **Enterprise data teams:** $300M (BI, analytics, governance)
3. **Knowledge work:** $100M (AI ops, compliance, education)

**Total SAM:** ~$600M для Абриаль 2026–2029

### SOM (Serviceable Obtainable Market)

**Год 1 (2026):** $5M (0.8% SAM)
- 15 платящих customers
- $100K MRR

**Год 2 (2027):** $50M (8% SAM)
- 100+ платящих customers
- $500K MRR

**Год 3 (2029):** $150M (25% SAM)
- 500+ платящих customers
- $2M MRR

---

## ЧАСТЬ 2: VERTICAL-FIRST STRATEGY

### VERTICAL 1: ФИНТЕХ (Priority 1)

**Почему финтех?**
- **Compliance burden:** PCI-DSS, AML/KYC, Dodd-Frank требуют trail of decisions
- **Pain point:** "Почему мы отказали этому клиенту кредит?" → lawsuit →需要证明 (провенанс!)
- **Budget:** $500K–$5M для инструментов compliance
- **Adoption speed:** Fast (если решает regulatory problem)

**Use cases в финтехе:**

#### Use case 1a: Credit scoring explainability
```
Problem:
  "Мы используем ML для scoring, но не можем объяснить почему 
   клиенту отказали → lawsuit от FDIC требует объяснение"

Solution (Абриаль):
  - Комбинировать ML score + rules
  - Провенанс показывает: "Score 650, потому что:
      - Income = $50K (OK)
      - Debt ratio = 60% (BAD)
      - Recent missed payment (BAD)
    = Risk score 650 = DECLINE"
  
  - Отправить клиенту: "Вы можете улучшить score если:
      1. Погасить долги
      2. Улучшить payment history 6+ месяцев"

Метрика ROI:
  - Сейчас: 10% customers sue = -$500K/year
  - С Абриаль: 2% customers sue = -$100K/year
  - ROI: 4x за год
```

#### Use case 1b: Fraud detection с confidence levels
```
Problem:
  "Система блокирует 50% валидных транзакций (false positives)
   = потеря $5M/year в revenue"

Solution (Абриаль):
  - Probabilistic rules: "95% confidence = auto-block"
  - "60% confidence = send OTP"
  - "20% confidence = allow"
  
Metric ROI:
  - False positive rate: 50% → 5%
  - Revenue restored: $4.75M/year
  - Customer churn reduced: 20% → 2%
```

**Go-to-market в финтехе:**

| Phase | Action | Timeline | Owner |
|-------|--------|----------|-------|
| Discovery | Identify 5–10 fintech targets | Jan 2026 | Sales |
| POC | 3–month pilot (credit scoring) | Feb–Apr 2026 | Sales + CS |
| Validation | 3–5 paid pilots | May–Aug 2026 | Sales |
| Scale | Win 5 enterprise deals | Sept–Dec 2026 | Sales |

**Целевые компании в финтехе:**
- **Tier 1:** Stripe, Square, Klarna, Revolut (too big, start here for tech credibility)
- **Tier 2:** Smaller fintechs: Dave, Brex, SoFi (more receptive)
- **Tier 3:** Regional banks adopting fintech (most receptive, fastest deals)

**Pricing в финтехе:**
- **Starter:** $5K/month (1 fintech vertical, up to 10K decisions/day)
- **Growth:** $20K/month (3 verticals, up to 100K decisions/day)
- **Enterprise:** $100K+/month (unlimited, SLA 99.99%)

---

### VERTICAL 2: СТРАХОВКА (Priority 2)

**Почему страховка?**
- **Regulatory:** NAIC требует объяснение для underwriting decisions
- **Claims:** "Почему мы отклонили claim?" → litigation
- **Complexity:** 1000+ правил для rating, pricing, claims
- **Budget:** $1M–$10M для risk management tools

**Use cases в страховке:**

#### Use case 2a: Underwriting explainability
```
Problem:
  "Underwriter вручную проверяет 1000 факторов
   = ошибки, лоуая скорость, inconsistency"

Solution (Абриаль):
  - Кодировать все underwriting rules
  - Автоматический decision + provenance
  - Underwriter видит: "Quote $500/month потому что:
      - Age 35 (good)
      - Driving history clean (good)
      - Car 2020 (good)
      = Base rate $400 × 1.25 (risk factor) = $500"

Metric ROI:
  - Underwriting time: 2 hours → 10 minutes
  - Consistency: 70% → 99%
  - Claims cost reduction: 15% (от более хороших decisions)
```

#### Use case 2b: Claims denial automation
```
Problem:
  "50% claims require manual review = slow, inconsistent"

Solution (Абриаль):
  - Rules for coverage determination
  - Provenance: "Claim DENIED because:
      - Claim category: auto collision
      - Policy type: liability only (doesn't cover collision)
      - You can appeal if you believe coverage applies"

Metric ROI:
  - Processing time: 5 days → 1 day
  - Consistency: 60% → 95%
  - Appeal rate: 20% → 5% (от лучшего explanation)
```

**Go-to-market в страховке:**
- **Tier 1:** Big 5 insurers (AXA, Allianz, etc.) = long sales cycle
- **Tier 2:** Regional insurers (100–500K employees) = medium sales cycle
- **Tier 3:** InsurTechs (Lemonade, Root) = fast adoption

---

### VERTICAL 3: ЛОГИСТИКА (Priority 3)

**Use cases:**
- Pricing optimization (что взять за доставку?)
- Route optimization (какой маршрут выбрать?)
- Risk assessment (какой customer trustworthy?)

**Go-to-market:**
- Uber Freight, Flexport, 1Truck1Driver

---

## ЧАСТЬ 3: HORIZONTAL EXPANSION (Year 2+)

### Enterprise Data Teams

**Целевой customer:**
- Companies with 1000+ employees
- Data team 10–50 people
- Budget for tools: $500K–$5M

**Use cases:**
- Data governance (что можно query?)
- Compliance (кто access какие данные?)
- Analytics (почему эта metric упала?)

**Go-to-market:**
- LinkedIn Sales Navigator (data teams)
- DataGuy community (Slack)
- Stitch Fix, Netflix, Airbnb (tech credibility)

---

## ЧАСТЬ 4: SALES STRATEGY

### Sales Model по фазам

**Phase 1 (Q1 2026 – Q4 2026): Founder-led sales**
- Founders (2 people) делают sales directly
- Target: 15 customers
- Cycle time: 2–3 months
- Close rate: 50% (early adopters)

**Phase 2 (Q1 2027 – Q4 2027): Sales hire**
- Hire VP Sales (Q1 2027)
- Hire 2–3 AE (Q2 2027)
- Target: 50–100 customers
- Cycle time: 3–4 months
- Close rate: 30% (mainstream early)

**Phase 3 (Q1 2028 – Q2 2029): Enterprise sales**
- Hire Sales Director (Q4 2027)
- Hire 5+ AE (Q1 2028)
- Target: 200–500 customers
- Cycle time: 4–6 months
- Close rate: 20% (mainstream)

### Sales Compensation

| Year | Base AE salary | Commission | On-target earnings | Quota |
|------|----------------|-----------|------------------|-------|
| 2026 | N/A | N/A | Founder-led | N/A |
| 2027 | $80K | 10% × ARR | $150K | $1.5M |
| 2028 | $100K | 10% × ARR | $200K | $2M |
| 2029 | $120K | 8% × ARR | $240K | $3M |

### Sales Enablement Materials

**Нужно создать:**
1. 1-pager (финтех, страховка, enterprise)
2. Demo environment (sandbox с примерами)
3. ROI calculator (онлайн)
4. Customer testimonials (video)
5. Case studies (3–5 для каждого vertical)
6. Sales playbook (что говорить и когда)

---

## ЧАСТЬ 5: PRICING STRATEGY

### Pricing Model: Freemium → Tiered

```
                Developer        Startup          Enterprise
Cost            $500/month       $5K/month        Custom
Users           1 (dev)          5–10             Unlimited
Decisions/day   10K              100K             Unlimited
Data retention  3 months         12 months        Unlimited
Support         Community        Email             24/7 phone
SLA             Best effort      99.5%            99.99%
```

**Freemium tier (zero cost):**
- Developer sandbox (personal projects)
- Public data only (no PII)
- 1K decisions/day
- Community support
- **Goal:** 10K developers, 1% conversion to paid = 100 customers

### Pricing Psychology

**Финтех/страховка хотят:**
- Per-decision pricing (pay for what you use)
- Unlimited scale guarantee
- SLA 99.99%

**Enterprise хотят:**
- Flat annual fee (budget planning)
- Dedicated support
- Training + onboarding

### Price Anchoring

| Competitor | Price point | Абриаль strategy |
|-----------|------------|-----------------|
| Datomic | $5K/month | Match at $5K |
| Neo4j Aura | $3K/month | Undercut at $2.5K |
| TypeDB Cloud | TBD | Be competitive |
| **Абриаль** | **$5K–$20K** | **Premium for features** |

**Обоснование:**
- Абриаль = провенанс + CRDT + RL = 3x ценнее чем конкуренты
- Платим за complexity (3 features других не имеют)
- Финтех платит $5K+ за ОДИН tool для compliance

---

## ЧАСТЬ 6: PARTNERSHIP STRATEGY

### Technology Partners

**Integrations нужны:**
1. **Data warehouse:** Snowflake, BigQuery, Redshift
2. **BI tools:** Tableau, Looker, Power BI
3. **Cloud:** AWS, GCP, Azure
4. **APIs:** Stripe, Plaid (для финтеха)

**Channel partners:**
- Accenture, Deloitte (системные интеграторы)
- 1С (для Russian market)
- Local consulting firms

### Community Partners

**Developer communities:**
- Hacker News (launch post)
- ProductHunt (day 1)
- GitHub (100 stars challenge)
- Kaggle (competitions)

**Academic partners:**
- UC Berkeley, MIT (research)
- Conferences (VLDB, SIGMOD)
- Papers (publish 2–3 в год)

---

## ЧАСТЬ 7: MARKETING STRATEGY

### Content Marketing (pull)

**Блог (1 пост в неделю):**
- "Провенанс как competitive advantage"
- "Почему CRDT важен для мобилей"
- "10 способов использовать правила"
- Case studies (финтех, страховка)

**YouTube канал:**
- 10-min demos (каждая фича)
- Interviews с customers
- Architecture deep-dives

**Whitepapers:**
- "Semantic databases in 2026"
- "Explainability for compliance"
- "Real-time collaboration for rules"

### Product Marketing (push)

**Launch план:**
1. **Stealth phase:** Invite-only beta (Q1 2026)
2. **Public beta:** ProductHunt + HackerNews (Q2 2026)
3. **General availability:** Pricing announced (Q4 2026)

### PR Strategy

**Press outreach:**
- TechCrunch, VentureBeat (Q1 2026)
- Financial Times, WSJ (финтех angle, Q2 2026)
- Nature (academic credibility, Q3 2026)

---

## ЧАСТЬ 8: SALES FUNNEL METRICS

### Target metrics по фазам

| Метрика | 2026 | 2027 | 2028 | 2029 |
|---------|------|------|------|------|
| Leads/month | 10 | 50 | 200 | 500 |
| Opportunities | 20 | 100 | 400 | 1000 |
| Conversion rate | 50% | 30% | 20% | 15% |
| Customers won | 10 | 30 | 80 | 150 |
| Cumulative customers | 15 | 50 | 150 | 500 |
| ASP (avg deal size) | $6K/mo | $6K/mo | $8K/mo | $10K/mo |
| MRR | $90K | $300K | $960K | $1.5M |
| CAC (customer acquisition cost) | $5K | $8K | $10K | $12K |
| CAC payback | 2 months | 3 months | 3 months | 4 months |

### Churn assumptions

```
Year 1: 5% monthly churn (normal for new product)
  - 15 customers, churn 1–2 per month

Year 2: 3% monthly churn (improving product)
  - 50 customers, churn 1–2 per month
  
Year 3+: 1–2% monthly churn (mature product)
  - 500 customers, churn 5–10 per month
  
Expansion revenue: 20% of base (upsells + add-ons)
```

---

## РЕЗЮМЕ GTM

| Элемент | Решение |
|---------|---------|
| Первый vertical | Финтех (compliance pain) |
| Первые customers | 5–10 через direct outreach |
| Pricing | Freemium + $5K–$20K tiers |
| Sales team | Founders (2026) → VP Sales (2027) → 5 AE (2028) |
| Partnerships | Integrations + resellers + community |
| Marketing | Content + product + PR |
| Year 1 target | 15 customers, $100K MRR |
| Year 2 target | 50 customers, $500K MRR |
| Year 3 target | 500 customers, $2M MRR |

