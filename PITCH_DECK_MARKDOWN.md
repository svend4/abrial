# Abrial investor presentation

Discussion draft · 2 December 2026

## 1. Product

Abrial is a self-hosted workspace for recording facts, sources and changes. The implementation uses Rust/Actix, PostgreSQL and React. [Project and local demonstration](README.md)

## 2. Problem to test

When two versions of a reference record disagree, an operator needs to find the current value and inspect what source the previous editor recorded. Interviews should establish how often this happens, what a missed change costs and who owns the budget for improvement.

## 3. Product demonstration

1. Create a knowledge base for a fictional equipment register.
2. Enter an entity, property, value, confidence and source.
3. Change the value and source, then open the change history.
4. Search the base using a text fragment and inspect the fact in the graph.

The original and revised sources provide a concrete test that a participant can repeat. [Implementation guide](IMPLEMENTATION_START_GUIDE.md)

## 4. Initial market

Evaluate teams maintaining shared reference data in finance, research or operations. Establish segment size using a dated count of eligible organisations, then measure qualified interest and willingness to pay. These are discovery questions.

## 5. Go-to-market

Recruit maintainers for interviews, invite a subset to a limited pilot and agree on the task and evaluation method before the demonstration. Track invitations, attended interviews, completed pilots and signed contracts separately. [Sales playbook](SALES_PLAYBOOK.md)

## 6. Commercial model

Test demand for paid support and subscriptions around the self-hosted product. Document the pricing unit, billing period, scope and renewal terms in each offer. Proposed services and marketplace revenue have distinct economic assumptions. [Pricing strategy](PRICING_STRATEGY.md)

## 7. Engineering and differentiation

The pilot can compare how readily users find a current fact and inspect its previous sources. Use the same tasks and data for each workflow. For research beyond this implementation, the project contains proposals for ontology integration, inference and distributed synchronization. [Implementation roadmap](MASTER_IMPLEMENTATION_PLAN.md)

## 8. Evidence to date

The repository provides source code, migrations, tests and a reproducible demo procedure. Customer adoption, interview counts, revenue and externally measured savings require separate dated records. First-pilot reporting should include the baseline, observation period, method and outcome. [Audit of the original project snapshot](AUDIT_2026-12-02.md)

## 9. Team and delivery

The pilot needs an engineering owner, an operator, a customer contact and a person responsible for evidence and follow-up. Supply verified biographies and current staffing in diligence. Hiring proposals belong in the plan. [Hiring plan](HIRING_PLAN.md)

## 10. Forecast

The baseline scenario projects **$4.476 million in annual recurring revenue for year one**. It combines assumed subscriptions and recurring marketplace commission. One-time implementation fees are reported separately. Use the model for inputs and sensitivity to customer count and pricing. [Financial model](FINANCIAL_MODELS_DETAILED.md)

## 11. Proposed funding discussion

The planning proposal considers a $2 million seed round. Tie any request to an agreed hiring schedule, infrastructure costs, pilot milestones and financing terms. [Hiring plan](HIRING_PLAN.md) · [Financial model](FINANCIAL_MODELS_DETAILED.md)

## 12. Next decision

Invite the reviewer to run the example and agree the evidence required for a pilot. Follow up with the completed evaluation before updating adoption, revenue or performance slides. [Investor brief](FINAL_PITCH_INVESTOR_READY.md)
