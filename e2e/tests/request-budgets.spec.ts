// UI request budgets: the API requests every page's client makes, against
// the committed budget of e2e/budgets/requests.json. The pictures the
// browser fetches from their versioned addresses are not the client's and
// are left out (asset-cache.spec.ts reports them).
//
// Drift it prevents: a page that starts fetching per card, a waterfall that
// gains a level, the same request sent twice, a payload that balloons — the
// regressions the per-page request study removed (docs/development.md §2.8).
//
// Each scenario loads a page cold (a fresh browser context: empty HTTP and
// client caches), navigates to it from a neighbour inside the application
// (warm), or switches a page's tabs, on a tree seeded with portraits, crops,
// a document, a note and a citation. Every API request is recorded through
// the DevTools protocol with 50 ms of latency added, as a slow network
// would. The structural metrics — requests, critical-path depth, duplicates,
// response bytes — are deterministic and blocking: requests, depth and
// duplicates may not exceed their budget, bytes not by more than a margin.
// The depth does not read the clock: the client's requests are held back
// and let go level by level (Recorder.drive), a level being what the page
// issues once it has the answers of the one before, so a client slowed by a
// loaded machine measures what an idle one does. The time to the page's
// content is reported in test-results/request-report.json, never compared:
// a runner's timing is noise, and it includes the levels' pauses.
//
// After an intended change, rewrite the budget and commit it, saying why in
// the commit: `E2E_BUDGET_UPDATE=1 just e2e tests/request-budgets.spec.ts`.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import type { Browser, Page } from "@playwright/test";

import { expect, test } from "./fixtures";
import { type Metrics, type PicturedTree, type Recorded, Recorder, blockOutside, metrics, picturedTree, template } from "./requests";

// The budgets are measured through the DevTools protocol, which only
// Chromium speaks, and the committed figures are Chromium's.
test.skip(({ browserName }) => browserName !== "chromium", "measured through the DevTools protocol, Chromium only");

const BUDGET_FILE = join(import.meta.dirname, "..", "budgets", "requests.json");
const REPORT_FILE = join(import.meta.dirname, "..", "test-results", "request-report.json");
const UPDATE = !!process.env.E2E_BUDGET_UPDATE;
const CPU_THROTTLE = Number(process.env.E2E_CPU_THROTTLE ?? 1);
/// Only the scenarios whose name matches, to look at a few pages:
/// `E2E_SCENARIO='^(person|couple)$' just e2e tests/request-budgets.spec.ts`.
const ONLY = process.env.E2E_SCENARIO ? new RegExp(process.env.E2E_SCENARIO) : null;
/// Response bytes vary with what the fixture's pictures compress to.
const BYTES_MARGIN = 0.25;
/// Scenarios of the home page, which draws every tree of the database, and
/// the other specs of the suite create trees of their own beside this one
/// while it runs: their bytes are not compared, and their requests and depth
/// are those of one page of the list (the budget file's figures) for each
/// page of a hundred trees the list reads (`overBudget`).
const ALL_TREES = new Set(["home", "home<-pedigree", "home<-appSettings"]);
const LATENCY_MS = 50;

interface Target {
    url: (tree: PicturedTree) => string;
    /// What appears once the page has drawn its content.
    content: string;
    /// The pedigree's chart, stored where the page reads it.
    view?: string;
}

const pedigree = (view: string): Target => ({
    url: (t) => `/trees/${t.treeId}`,
    content: ["tree", "lineage", "descendant-lineage", "hourglass", "bowtie"].includes(view) ? "g.ped-card" : ".fan-seg",
    view,
});
const PAGES = {
    home: { url: () => "/", content: ".tree-card-name" },
    pedigree: pedigree("tree"),
    search: { url: (t) => `/trees/${t.treeId}/search?last=Ashdown&first=&origin=`, content: ".search-person-result" },
    person: { url: (t) => `/trees/${t.treeId}/persons/${t.anchorId}`, content: ".pd-header-top" },
    history: { url: (t) => `/trees/${t.treeId}/persons/${t.anchorId}/history`, content: ".ph-version" },
    couple: { url: (t) => `/trees/${t.treeId}/couples/${t.familyId}`, content: ".cp-grid .cp-cell" },
    kinship: { url: (t) => `/trees/${t.treeId}/kinship?from=${t.anchorId}&to=${t.kinId}`, content: ".kin-path" },
    dictionary: { url: (t) => `/trees/${t.treeId}/dictionary`, content: ".dict-row" },
    statistics: { url: (t) => `/trees/${t.treeId}/statistics`, content: ".stats-tile, .stats-card, .stats-section" },
    tools: { url: (t) => `/trees/${t.treeId}/tools`, content: ".tools-rule, .tools-category, .stats-table" },
    settings: { url: (t) => `/trees/${t.treeId}/settings`, content: ".settings-section" },
    media: { url: (t) => `/trees/${t.treeId}/media/${t.registerId}`, content: ".media-viewer .media-relations" },
    photo: { url: (t) => `/trees/${t.treeId}/media/${t.groupId}`, content: ".media-viewer .media-identification" },
    appSettings: { url: () => "/settings", content: ".settings-section" },
} satisfies Record<string, Target>;

type Scenario =
    | { name: string; kind: "cold"; target: Target }
    | { name: string; kind: "warm"; from: Target; target: Target }
    | { name: string; kind: "tabs"; target: Target; tab: string; label: string; content: string };

const scenarios: Scenario[] = [
    { name: "home", kind: "cold", target: PAGES.home },
    ...["tree", "wheel", "fan", "descendant-wheel", "descendant-fan", "lineage", "descendant-lineage", "hourglass", "bowtie"].map(
        (view): Scenario => ({ name: `pedigree:${view}`, kind: "cold", target: pedigree(view) }),
    ),
    ...(["search", "person", "history", "couple", "kinship", "dictionary", "statistics", "tools", "settings", "appSettings", "media", "photo"] as const).map(
        (page): Scenario => ({ name: page, kind: "cold", target: PAGES[page] }),
    ),
    ...(
        [
            ["home", "pedigree"],
            ["pedigree", "home"],
            ["pedigree", "person"],
            ["person", "pedigree"],
            ["pedigree", "search"],
            ["search", "person"],
            ["person", "history"],
            ["person", "couple"],
            ["person", "kinship"],
            ["pedigree", "dictionary"],
            ["pedigree", "statistics"],
            ["pedigree", "tools"],
            ["pedigree", "settings"],
            ["home", "appSettings"],
        ] as const
    ).map(([to, from]): Scenario => ({ name: `${to}<-${from}`, kind: "warm", from: PAGES[from], target: PAGES[to] })),
    ...tabs("dictionary", '[role="tab"]', ["Sources", "Places", "Occupations", "Family Names"], ".dict-row"),
    ...tabs("statistics", '[role="tab"]', ["Population", "Families", "Places", "Growth", "Overview"], ".stats-content *"),
    ...tabs("tools", '[role="tab"]', ["Places not located", "Ancestry completeness", "Potential duplicates", "Anomalies"], ".tools-content *"),
    ...tabs("media", ".media-pager .pager-num", ["2"], ".media-viewer .media-relations"),
];

function tabs(page: keyof typeof PAGES, tab: string, labels: string[], content: string): Scenario[] {
    return labels.map((label) => ({ name: `${page}:${label}`, kind: "tabs", target: PAGES[page], tab, label, content }));
}

interface Measured extends Metrics {
    /// The pages of the tree list the page read: a hundred trees each.
    treePages: number;
    /// Milliseconds to the content, with the added latency: reported only.
    contentMs: number;
    endpoints: string[];
}

async function openPage(browser: Browser, view?: string): Promise<{ page: Page; recorder: Recorder; close: () => Promise<void> }> {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "en-US", timezoneId: "UTC" });
    if (view) {
        await context.addInitScript((v) => {
            try {
                localStorage.setItem("oxidgene-pedigree-view", JSON.stringify(v));
            } catch {}
        }, view);
    }
    const page = await context.newPage();
    await page.routeWebSocket(/\/_dioxus/, () => {});
    const recorder = await Recorder.attach(page, LATENCY_MS);
    await recorder.hold();
    await blockOutside(recorder.cdp);
    // Slows the client's main thread down, as a loaded machine does, to
    // prove the measures do not depend on its speed:
    // `E2E_CPU_THROTTLE=6 just e2e tests/request-budgets.spec.ts`.
    if (CPU_THROTTLE > 1) await recorder.cdp.send("Emulation.setCPUThrottlingRate", { rate: CPU_THROTTLE });
    return { page, recorder, close: () => context.close() };
}

/// Plays the page's requests level by level until `content` is drawn and
/// the requests have stopped (`Recorder.drive`), and returns the
/// milliseconds that took.
async function drawn(page: Page, recorder: Recorder, content: string): Promise<number> {
    const locator = page.locator(content).first();
    const ms = await recorder.drive(page, () => locator.isVisible());
    // Reached only when the page never drew it: fail as a test does.
    if (ms === null) await expect(locator).toBeVisible({ timeout: 1_000 });
    return ms ?? 0;
}

async function measure(browser: Browser, tree: PicturedTree, scenario: Scenario): Promise<Measured> {
    const { page, recorder, close } = await openPage(browser, scenario.target.view);
    try {
        let contentMs: number;
        if (scenario.kind === "cold") {
            await page.goto(scenario.target.url(tree), { waitUntil: "commit" });
            contentMs = await drawn(page, recorder, scenario.target.content);
        } else {
            const first = scenario.kind === "warm" ? scenario.from : scenario.target;
            await page.goto(first.url(tree), { waitUntil: "commit" });
            await drawn(page, recorder, first.content);
            recorder.reset();
            if (scenario.kind === "warm") {
                await page.evaluate((url) => {
                    history.pushState({}, "", url);
                    window.dispatchEvent(new PopStateEvent("popstate", { state: {} }));
                }, scenario.target.url(tree));
                contentMs = await drawn(page, recorder, scenario.target.content);
            } else {
                await page.locator(scenario.tab, { hasText: scenario.label }).first().click();
                contentMs = await drawn(page, recorder, scenario.content);
            }
        }
        const recorded = recorder.all();
        return { ...metrics(recorded, recorder.depth), treePages: treePages(recorded), contentMs, endpoints: recorded.map(template) };
    } finally {
        await close();
    }
}

/// The pages of the tree list `recorded` read. Pages are told apart by their
/// address, so a request sent twice is a duplicate, never a page.
function treePages(recorded: Recorded[]): number {
    const lists = recorded.filter((r) => r.method === "GET" && r.url.split("?")[0] === "/api/v1/trees");
    return Math.max(1, new Set(lists.map((r) => r.url)).size);
}

/// What `budget` allows `measured`. The home page reads the list a page of a
/// hundred trees at a time, each page after the answer to the one before, and
/// asks for the recent persons of every page's trees together once the list
/// is in: each page past the first costs two requests and one level.
function overBudget(name: string, measured: Measured, budget: Metrics | undefined): string[] {
    if (!budget) return ["no budget: run with E2E_BUDGET_UPDATE=1 and commit e2e/budgets/requests.json"];
    const problems: string[] = [];
    const morePages = ALL_TREES.has(name) ? measured.treePages - 1 : 0;
    const allowed = { ...budget, requests: budget.requests + 2 * morePages, depth: budget.depth + morePages };
    for (const key of ["requests", "depth", "duplicates"] as const) {
        if (measured[key] > allowed[key]) problems.push(`${key} ${measured[key]} > ${allowed[key]}`);
    }
    if (!ALL_TREES.has(name) && measured.bytes > budget.bytes * (1 + BYTES_MARGIN)) {
        problems.push(`bytes ${measured.bytes} > ${budget.bytes} + ${BYTES_MARGIN * 100}%`);
    }
    return problems;
}

// One test walks every scenario, so one tree and one report serve them all
// and a failing page does not hide the others: each is a soft assertion.
test("every page keeps within its request budget", async ({ browser, playwright }, testInfo) => {
    test.setTimeout(30 * 60_000);
    if (UPDATE && ONLY) throw new Error("E2E_BUDGET_UPDATE rewrites the whole budget file: run it without E2E_SCENARIO");
    const budgets: Record<string, Metrics> = UPDATE ? {} : JSON.parse(readFileSync(BUDGET_FILE, "utf8"));
    const request = await playwright.request.newContext();
    const tree = await picturedTree(request, `E2E request budgets ${Date.now()}`);
    await request.dispose();

    const report: Record<string, Measured> = {};
    for (const scenario of scenarios) {
        if (ONLY && !ONLY.test(scenario.name)) continue;
        let measured = await measure(browser, tree, scenario);
        let problems = UPDATE ? [] : overBudget(scenario.name, measured, budgets[scenario.name]);
        if (problems.length > 0) {
            // A request still in flight at the settle deadline, or a racing
            // refresh: measure once more and keep the smaller.
            const again = await measure(browser, tree, scenario);
            if (again.requests <= measured.requests) measured = again;
            problems = overBudget(scenario.name, measured, budgets[scenario.name]);
        }
        report[scenario.name] = measured;
        expect.soft(problems, `${scenario.name}: ${measured.endpoints.join(", ")}`).toEqual([]);
    }
    for (const name of ONLY ? [] : Object.keys(budgets)) {
        expect.soft(report[name], `${name} is in the budget file but no scenario measures it`).toBeDefined();
    }

    mkdirSync(join(REPORT_FILE, ".."), { recursive: true });
    writeFileSync(REPORT_FILE, JSON.stringify(report, null, 2) + "\n");
    await testInfo.attach("request-report", { path: REPORT_FILE, contentType: "application/json" });
    if (UPDATE) {
        const updated = Object.fromEntries(
            Object.entries(report).map(([name, { requests, depth, duplicates, bytes, treePages }]) => {
                // The figures of one page of the tree list, whatever the database holds.
                const morePages = ALL_TREES.has(name) ? treePages - 1 : 0;
                return [name, { requests: requests - 2 * morePages, depth: depth - morePages, duplicates, bytes }];
            }),
        );
        mkdirSync(join(BUDGET_FILE, ".."), { recursive: true });
        writeFileSync(BUDGET_FILE, JSON.stringify(updated, null, 2) + "\n");
    }
});
