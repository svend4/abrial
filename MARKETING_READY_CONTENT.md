# Marketing copy and demonstration scripts

Drafts for public use · 2 December 2026

## Short posts

**Product walkthrough**

> When a reference value changes, where did the new value come from? In Abrial you can add a fact with its source, update it, and inspect its history. Start with a small knowledge base and try the same change twice.

**Developer post**

> Abrial combines a Rust/Actix API, PostgreSQL and a React interface. The search form looks for a text fragment within the selected knowledge base. The graph shows the entity, property and value stored in each fact. The getting-started guide includes the local setup.

**Question for practitioners**

> Think about the last time you needed the source of a changed record. Which took longer, finding the record or establishing who changed it and why? We would like to hear how teams handle that task today.

## LinkedIn or newsletter copy

> A changed value is easier to discuss when you can see which source accompanied the change. In Abrial a team member records the entity, property, value, confidence and source in a knowledge base. The next editor can inspect the previous operation and its recorded source.
>
> Try a synthetic example. Add a building and its inspection date, change the date when a new report arrives, then search for the building and open its history. The getting-started guide explains how to run it locally.

Attach the link to the guide for the revision being demonstrated. [Getting started](README.md)

## Two-minute video

| Time | Picture | Narration |
| --- | --- | --- |
| 0–20 s | A new, empty knowledge base | “This example uses a fictional equipment register.” |
| 20–50 s | Add a fact with the entity “Pump A,” property “location,” value “Room 4” and source “Inventory sheet 1.” | “The editor records the source next to the value.” |
| 50–75 s | Change the value to “Room 5” and source to “Inventory sheet 2.” | “A second record documents the move.” |
| 75–100 s | Search for “Room 5” and open the fact history. | “The search matches the stored text. The history shows the sources recorded at each step.” |
| 100–120 s | Open the graph and select the connection. | “Each connection links an entity to its stored value through its property.” |

## Outreach email

**Subject — How do you find the source of a changed record?**

> Hello,
>
> We are developing a small workspace for facts and their sources. I would like to learn how your team finds the previous source when a value changes. If that is a recurring task, would a brief demonstration using a fictional record be useful?
>
> Best,
> [Sender]

**Follow-up**

> Hello,
>
> Here is the local walkthrough I mentioned. It covers creating a base, changing a fact and reviewing the source history. Which step, if any, resembles your team's workflow?
>
> Best,
> [Sender]

## Stories and launch notes

For a case study collect the participant’s approved description, the dataset, observation period, original measurements, resulting measurements and publication consent. A hypothetical example should say so in its first sentence. A launch post can point to the exact release and tutorial. Use the pricing document for commercial questions. [Pricing strategy](PRICING_STRATEGY.md)
