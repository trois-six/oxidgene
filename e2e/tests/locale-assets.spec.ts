// The web build's locale files and fonts (docs/architecture.md §4.3 and
// §7.1): the language the reader chose is fetched, as one hashed file, before
// anything translated is drawn; a language switch fetches one more; the year
// words and reading words come with the Tools page's written-date tool; and a
// font or a locale file is answered immutable, so a reload asks for none.

import type { Page, Request } from "@playwright/test";

import { expect, test } from "./fixtures";
import { blockOutside } from "./requests";

// A guard of the browser's own network layer, read through the DevTools
// protocol, which only Chromium speaks.
test.skip(({ browserName }) => browserName !== "chromium", "reads the network through the DevTools protocol, Chromium only");

const LOCALE = /\/assets\/locale-([a-z-]+)-dxh[0-9a-f]+\.json$/;
const DATES = /\/assets\/dates-([a-z-]+)-dxh[0-9a-f]+\.json$/;
const LEXICON = /\/assets\/lexicon-dxh[0-9a-f]+\.json$/;
const FONT = /\/assets\/[a-z0-9-]+-dxh[0-9a-f]+\.woff2$/;

/// The addresses a page requests, in the order they start.
function requested(page: Page, pattern: RegExp): string[] {
    const found: string[] = [];
    page.on("request", (request: Request) => {
        if (pattern.test(request.url())) found.push(request.url());
    });
    return found;
}

const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

test("a reader whose language is French never sees the interface in English first", async ({ page }) => {
    await page.addInitScript(() => localStorage.setItem("oxidgene-lang", "fr"));
    const locales = requested(page, LOCALE);
    // The language file is held back: nothing translated may be drawn
    // meanwhile, in English least of all.
    let release: () => void = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    await page.route(LOCALE, async (route) => {
        await held;
        await route.continue();
    });

    await page.goto("/settings");
    await sleep(700);
    expect(await page.locator("#main").innerText()).toBe("");
    release();

    await expect(page.locator(".td-bc-current")).toHaveText("Paramètres");
    // English is embedded; the one file fetched is the reader's language.
    expect(locales.map((url) => LOCALE.exec(url)?.[1])).toEqual(["fr"]);
});

test("switching language fetches that language once, and the interface changes after", async ({ page }) => {
    const locales = requested(page, LOCALE);
    await page.goto("/settings/language");
    await expect(page.locator(".td-bc-current")).toHaveText("Settings");
    expect(locales).toEqual([]);

    await page.locator(".lang-option", { hasText: "Français" }).click();
    await expect(page.locator(".td-bc-current")).toHaveText("Paramètres");
    await page.locator(".lang-option", { hasText: "Deutsch" }).click();
    await expect(page.locator(".td-bc-current")).toHaveText("Einstellungen");
    // A language already fetched is not fetched again.
    await page.locator(".lang-option", { hasText: "Français" }).click();
    await expect(page.locator(".td-bc-current")).toHaveText("Paramètres");

    expect(locales.map((url) => LOCALE.exec(url)?.[1])).toEqual(["fr", "de"]);
});

test("a language that cannot be fetched leaves the interface as it is and says so", async ({ page }) => {
    test.info().annotations.push({ type: "expected console error", description: "Failed to load resource" });
    await page.goto("/settings/language");
    await expect(page.locator(".td-bc-current")).toHaveText("Settings");
    await page.route(LOCALE, (route) => route.abort());

    await page.locator(".lang-option", { hasText: "Italiano" }).click();
    await expect(page.getByText("The language could not be loaded.")).toBeVisible();
    await expect(page.locator(".td-bc-current")).toHaveText("Settings");
    await expect(page.locator(".lang-option", { hasText: "English" })).toHaveAttribute("aria-pressed", "true");
});

test("the written-date tool fetches its words when it opens, and works with them", async ({ page, tree }) => {
    const years = requested(page, DATES);
    const lexicons = requested(page, LEXICON);
    await page.goto(`/trees/${tree.treeId}/tools`);
    await expect(page.getByRole("tab", { name: "Anomalies" })).toHaveAttribute("aria-selected", "true");
    expect(years).toEqual([]);
    expect(lexicons).toEqual([]);

    await page.getByRole("tab", { name: "Date in words" }).click();
    await expect(page.getByText("Enter a date above.")).toBeVisible();
    // Every language's year words, and the reading words once.
    expect(years.map((url) => DATES.exec(url)?.[1]).sort()).toEqual(["de", "en", "es", "fr", "it", "nl", "pl", "pt"]);
    expect(lexicons).toHaveLength(1);

    // A date read back from words, and written in every language.
    await page.getByRole("textbox", { name: "Read a written date" }).fill("die secunda mensis Februarii anno Domini MDCL");
    await page.getByRole("button", { name: "Read", exact: true }).click();
    await expect(page.getByText(/1650/).first()).toBeVisible();
    await expect(page.locator(".pf-date-yyyy")).toHaveValue("1650");
    await expect(page.locator(".tools-words")).toContainText("Español");
});

test("fonts and locale files are kept a year and asked for once", async ({ browser }) => {
    // A context of its own, without `page.route`, which turns the browser's
    // HTTP cache off: a page visited again must draw them from that cache.
    const context = await browser.newContext({ locale: "en-US", timezoneId: "UTC" });
    await context.addInitScript(() => localStorage.setItem("oxidgene-lang", "fr"));
    const page = await context.newPage();
    await blockOutside(await context.newCDPSession(page));
    const kept = new Map<string, string>();
    page.on("response", (response) => {
        if (LOCALE.test(response.url()) || FONT.test(response.url())) {
            kept.set(response.url(), response.headers()["cache-control"] ?? "");
        }
    });
    await page.goto("/settings");
    await expect(page.locator(".td-bc-current")).toHaveText("Paramètres");
    expect([...kept.keys()].some((url) => LOCALE.test(url))).toBe(true);
    // A font is asked for once the text that needs it is laid out.
    await expect.poll(() => [...kept.keys()].some((url) => FONT.test(url))).toBe(true);
    for (const [url, lifetime] of kept) {
        expect(lifetime, url).toBe("public, max-age=31536000, immutable");
    }

    // Visited again, the cache answers: nothing is transferred for them.
    await page.goto("/settings/language");
    await expect(page.locator(".td-bc-current")).toHaveText("Paramètres");
    const transferred = await page.evaluate(
        ([locale, font]) =>
            performance
                .getEntriesByType("resource")
                .map((entry) => entry as PerformanceResourceTiming)
                .filter((entry) => new RegExp(locale).test(entry.name) || new RegExp(font).test(entry.name))
                .map((entry) => ({ name: entry.name, transferSize: entry.transferSize, size: entry.decodedBodySize })),
        [LOCALE.source, FONT.source],
    );
    expect(transferred.some((entry) => LOCALE.test(entry.name))).toBe(true);
    for (const entry of transferred) {
        expect(entry.size, `${entry.name} was read`).toBeGreaterThan(0);
        expect(entry.transferSize, `${entry.name} comes from the cache`).toBe(0);
    }
    await context.close();
});
