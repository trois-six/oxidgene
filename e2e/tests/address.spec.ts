// What a page shows is in its address (docs/ui-common.md §2.4): a search's
// names, filters, order, view and page, and the tab of Tools, Statistics and
// the Dictionary. The history's Back and Forward, a reload and a pasted
// address restore them.

import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures";

/// A search every one of the fixture's thirty persons answers: two pages.
const EVERYONE = "born=1000..2100";

function searchRequests(page: Page): string[] {
    const asked: string[] = [];
    page.on("request", (request) => {
        if (request.method() === "GET" && new URL(request.url()).pathname.endsWith("/persons/search")) {
            asked.push(request.url());
        }
    });
    return asked;
}

test("a search's filters, order and page are its address: Back, Forward, reload and a pasted link restore them", async ({
    page,
    context,
    tree,
}) => {
    const searches = searchRequests(page);
    const results = page.locator(".search-person-results .search-person-item, .search-person-results a");
    const sort = page.locator(".sr-sort select");
    await page.goto("/");
    await page.goto(`/trees/${tree.treeId}/search?${EVERYONE}&sort=birth&page=2`);

    // Opening an address with several keys searches once, not once per key.
    await expect(page.getByText("30 results")).toBeVisible();
    await expect(sort).toHaveValue("BirthAsc");
    await expect(page.locator(".pager [aria-current='page']")).toHaveText("2");
    expect(searches).toHaveLength(1);

    // A result opens, and Back finds the search as it was left.
    await results.first().click();
    await expect(page).not.toHaveURL(/\/search/);
    await page.goBack();
    await expect(page).toHaveURL(new RegExp(`${EVERYONE.replace(/\./g, "\\.")}&sort=birth&page=2$`));
    await expect(sort).toHaveValue("BirthAsc");
    await expect(page.locator(".pager [aria-current='page']")).toHaveText("2");

    // The address follows the page: a filter, the order, the view.
    await page.getByRole("button", { name: /Filters/ }).click();
    await page.locator(".sr-filter-sex").getByRole("button", { name: "Male", exact: true }).click();
    await expect(page).toHaveURL(/sex=m/);
    await expect(page).not.toHaveURL(/page=/);
    await expect(page.getByText("15 results")).toBeVisible();
    await sort.selectOption({ label: "Name Z → A" });
    await expect(page).toHaveURL(/sort=name-desc/);
    await page.getByTitle("Pedigree grid view").click();
    await expect(page).toHaveURL(/view=cards/);
    await expect(page.locator(".sr-grid .sr-grid-card")).toHaveCount(15);

    // A reload, and the same address in another window, show the same results.
    const address = page.url();
    await page.reload();
    await expect(page.getByText("15 results")).toBeVisible();
    await expect(sort).toHaveValue("NameZA");
    await expect(page.locator(".sr-grid .sr-grid-card")).toHaveCount(15);
    const other = await context.newPage();
    await other.goto(address);
    await expect(other.getByText("15 results")).toBeVisible();
    await expect(other.locator(".sr-active-filters .sr-filter-chip")).toHaveCount(2);
    await expect(other.locator(".sr-sort select")).toHaveValue("NameZA");
    await other.close();

    // Filters, order and view replaced the entry rather than adding some:
    // one Back leaves the search for the page before it.
    await page.goBack();
    await expect(page).toHaveURL(/\/$/);
});

test("searching for other names is a new search: Back returns to the one before", async ({ page, tree }) => {
    await page.goto(`/trees/${tree.treeId}/search?last=Ashdown`);
    await expect(page.getByText("5 results")).toBeVisible();
    await page.locator(".td-topbar input").first().fill("Birchley");
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/last=Birchley/);
    await expect(page.locator(".sr-count")).toContainText("results");
    await page.goBack();
    await expect(page).toHaveURL(/last=Ashdown/);
    await expect(page.locator(".td-topbar input").first()).toHaveValue("Ashdown");
    await page.goForward();
    await expect(page).toHaveURL(/last=Birchley/);
});

test("the tab of the Tools page is in its address: reload, Back and Forward keep it", async ({ page, tree }) => {
    const tab = (name: string) => page.getByRole("tab", { name, exact: true });
    await page.goto(`/trees/${tree.treeId}/tools`);
    // A bare address opens the first tab and says so.
    await expect(tab("Anomalies")).toHaveAttribute("aria-selected", "true");
    await expect(page).toHaveURL(/\/tools\/anomalies$/);

    await tab("Potential duplicates").click();
    await expect(page).toHaveURL(/\/tools\/duplicates$/);
    await page.reload();
    await expect(tab("Potential duplicates")).toHaveAttribute("aria-selected", "true");

    await page.goBack();
    await expect(tab("Anomalies")).toHaveAttribute("aria-selected", "true");
    await page.goForward();
    await expect(tab("Potential duplicates")).toHaveAttribute("aria-selected", "true");

    // A bare address opens the tab the reader left the page on.
    await page.goto(`/trees/${tree.treeId}/tools`);
    await expect(tab("Potential duplicates")).toHaveAttribute("aria-selected", "true");
    await expect(page).toHaveURL(/\/tools\/duplicates$/);
});

test("the Dictionary's tabs are routes of one page: a tab is in the address and data stays loaded", async ({
    page,
    tree,
}) => {
    const familyNames: string[] = [];
    page.on("request", (request) => {
        if (new URL(request.url()).pathname.endsWith("/dictionary/family-names")) familyNames.push(request.url());
    });
    const tab = (name: string) => page.getByRole("tab", { name, exact: true });
    await page.goto(`/trees/${tree.treeId}/dictionary`);
    await expect(tab("Family Names")).toHaveAttribute("aria-selected", "true");

    await tab("Places").click();
    await expect(page).toHaveURL(/\/dictionary\/places$/);
    await expect(tab("Places")).toHaveAttribute("aria-selected", "true");
    await tab("Occupations").click();
    await expect(page).toHaveURL(/\/dictionary\/occupations$/);

    await page.goBack();
    await expect(tab("Places")).toHaveAttribute("aria-selected", "true");
    await page.goBack();
    await expect(tab("Family Names")).toHaveAttribute("aria-selected", "true");
    // The page stayed mounted: the family names were asked for once.
    expect(familyNames).toHaveLength(1);

    await page.goto(`/trees/${tree.treeId}/dictionary/occupations`);
    await expect(tab("Occupations")).toHaveAttribute("aria-selected", "true");
    await page.reload();
    await expect(tab("Occupations")).toHaveAttribute("aria-selected", "true");
});
