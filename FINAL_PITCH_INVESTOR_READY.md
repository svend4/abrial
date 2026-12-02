# Abrial investor brief

Discussion draft · 2 December 2026

## Executive summary

Abrial is a self-hosted knowledge-base application for teams that maintain structured facts and want to inspect how their values and sources change. A prospective operator can evaluate one complete workflow in a local instance. The next commercial milestone is a documented pilot that measures how reliably the operator can find a record and its source. [Project guide](README.md)

## Product and evidence

The Rust/Actix API stores knowledge bases and facts in PostgreSQL. The React interface supports creation, selection, editing and deletion. An operator can search entity names, properties, values and recorded sources by substring within a selected base. The graph derives each connection from a stored fact. The history shows recorded operations, actors, timestamps, confidence and sources.

A demonstration can begin with a new private base and a fictional equipment location. Change the location, record a different inventory sheet as its source and open the retained history. Then check access from another account. The implementation roadmap separately discusses morphology, reasoning and distributed synchronization as research directions. [Setup and access model](README.md) · [Research roadmap](MASTER_IMPLEMENTATION_PLAN.md)

## Market and pilot design

Target teams that reconcile reference records across people or systems. An interview should establish how often staff investigate a changed value, the current time and error rate, who reviews the result and which conditions would justify a paid evaluation.

Agree on a representative dataset, task list, baseline measurement, review date and privacy scope. At the end of the pilot report the denominator, completion rate, median time and failure modes. Attribute any customer statement only after the participant approves the wording and figures. [Pilot procedure](SALES_PLAYBOOK.md) · [Evaluation scorecard](CUSTOMER_SUCCESS_PLAYBOOK.md)

## Business model and financial scenario

Paid subscriptions and associated services are commercial proposals. Under the baseline assumptions, the model projects **$4.476 million year-one ARR** from subscriptions and recurring marketplace commission. One-time implementation fees are separate. Pricing, volumes, conversion and customer retention are assumptions to test. Pilot contracts, invoices and renewal data are needed to report realised figures. [Financial model and assumptions](FINANCIAL_MODELS_DETAILED.md) · [Pricing units and terms](PRICING_STRATEGY.md)

## Competitive evaluation

Compare the existing workflow and Abrial on the same records. Count how often participants locate the correct value and prior source, and record setup and training time. Separate quality of the input source from the application's ability to preserve it. Review procurement, deployment and data-protection requirements for the actual environment. [Security questions for evaluation](SECURITY_COMPLIANCE_CHECKLIST.md)

## Team and proposed use of funds

A $2 million seed round is a proposed financing scenario. Candidate uses include product engineering, reliability testing and measured customer discovery. Confirm hiring costs, ownership, runway and financing terms before distributing a dated investment offer. [Hiring plan](HIRING_PLAN.md) · [Financial assumptions](FINANCIAL_MODELS_DETAILED.md)

## Diligence and next steps

The repository supplies evidence about implementation through its source, tests and migration files. Obtain signed agreements for customer counts, accounting data for revenue, permission for names and case studies, and separately scoped reports for independent assurance claims. The shorter presentation follows the same product and financial assumptions. [Slide outline](PITCH_DECK_MARKDOWN.md)

A prospective reviewer can reproduce the local workflow, suggest an evaluation team and record the thresholds for a pilot decision.
