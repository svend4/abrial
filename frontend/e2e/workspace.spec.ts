import { expect, test } from "@playwright/test";
import { randomUUID } from "node:crypto";

test("create, search, inspect, update and delete a fact in a private knowledge base", async ({
  page,
}) => {
  const token = process.env.ABRIAL_API_KEY;
  if (!token)
    throw new Error(
      "Set ABRIAL_API_KEY to a configured writer token to run this test.",
    );
  const base = "Browser check " + randomUUID();
  await page.goto("/");
  await page.getByLabel("API key").fill(token);
  await page.getByRole("button", { name: "Use key" }).click();
  await page.getByRole("button", { name: "Create knowledge base" }).click();
  await page.getByLabel("Name", { exact: true }).fill(base);
  await page.getByRole("button", { name: "Save knowledge base" }).click();
  await expect(
    page.getByLabel("Selected knowledge base").locator("option:checked"),
  ).toHaveText(base);

  await page.getByRole("link", { name: "Graph" }).click();
  await expect(
    page.getByText("This knowledge base has no facts."),
  ).toBeVisible();
  await expect(page.getByRole("img")).toHaveCount(0);
  await page.getByRole("link", { name: "Facts" }).click();
  await page.getByRole("button", { name: "Add fact" }).click();
  await page.getByLabel("Entity", { exact: true }).fill("Eiffel Tower");
  await page.getByLabel("Property", { exact: true }).fill("city");
  await page.getByLabel("Value (JSON)").fill('"Paris"');
  await page.getByLabel("Source", { exact: true }).fill("City register");
  await page.getByRole("button", { name: "Save fact" }).click();
  await expect(
    page.getByRole("cell", { name: "Paris", exact: true }),
  ).toBeVisible();

  await page.getByRole("link", { name: "Search" }).click();
  const search = page.getByLabel("Text in entity, property, value or source");
  await search.fill("City register");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await expect(page.getByRole("cell", { name: "Eiffel Tower" })).toBeVisible();
  await page.getByRole("button", { name: "History" }).click();
  await expect(
    page.getByRole("region", { name: "Fact history" }),
  ).toContainText("City register");
  await expect(
    page.getByRole("region", { name: "Fact history" }).getByRole("listitem"),
  ).toHaveCount(1);
  await search.fill("unrelated-no-match");
  await page.getByRole("button", { name: "Search", exact: true }).click();
  await expect(page.getByText("No facts match this query.")).toBeVisible();

  await page.getByRole("link", { name: "Graph" }).click();
  await page
    .getByRole("button", { name: "Eiffel Tower → city → Paris" })
    .click();
  await expect(
    page.getByRole("region", { name: "Fact history" }),
  ).toContainText("City register");
  await page.getByRole("link", { name: "Facts" }).click();
  await page.getByRole("button", { name: "Edit", exact: true }).click();
  await page.getByLabel("Value (JSON)").fill('"Paris, France"');
  await page.getByLabel("Source", { exact: true }).fill("Revised register");
  await page.getByRole("button", { name: "Save fact" }).click();
  await expect(page.getByRole("cell", { name: "Paris, France" })).toBeVisible();
  await page.getByRole("button", { name: "History" }).click();
  const history = page.getByRole("region", { name: "Fact history" });
  await expect(history.getByRole("listitem")).toHaveCount(2);
  await expect(history).toContainText("City register");
  await expect(history).toContainText("Revised register");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("button", { name: "Confirm deletion" }).click();
  await expect(
    page.getByText("This knowledge base has no facts."),
  ).toBeVisible();
  await page.getByRole("link", { name: "Graph" }).click();
  await expect(
    page.getByText("This knowledge base has no facts."),
  ).toBeVisible();

  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page.getByRole("option", { name: base })).toHaveCount(0);
});
