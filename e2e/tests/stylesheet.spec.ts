// The web build's stylesheet (docs/ui-common.md §3.5, docs/architecture.md
// §4.3): one hashed file, linked from the page's head before the application
// starts so that its first paint is styled, answered immutable, organised in
// the declared cascade layers, and not repeated as inline styles.

import { expect, test } from "./fixtures";

const STYLESHEET = /\/assets\/oxidgene-dxh[0-9a-f]+\.css$/;

test("the page links the stylesheet in its head, and the server keeps it a year", async ({ request, baseURL }) => {
    const page = await request.get(`${baseURL}/`);
    const html = await page.text();
    const head = html.slice(0, html.indexOf("</head>"));
    const links = [...head.matchAll(/<link[^>]*rel="stylesheet"[^>]*href="([^"]+)"|<link[^>]*href="([^"]+)"[^>]*rel="stylesheet"/g)].map(
        (match) => match[1] ?? match[2],
    );
    const sheets = links.filter((href) => STYLESHEET.test(href));
    expect(sheets, `the head's stylesheets: ${links.join(", ")}`).toHaveLength(1);

    const file = await request.get(new URL(sheets[0], baseURL).toString());
    expect(file.ok()).toBe(true);
    expect(file.headers()["content-type"]).toContain("text/css");
    expect(file.headers()["cache-control"]).toBe("public, max-age=31536000, immutable");
});

test("the stylesheet declares the layers first, and no style repeats it inline", async ({ page }) => {
    await page.goto("/");
    await expect(page.locator(".app-main")).toBeVisible();
    const report = await page.evaluate(() => {
        const sheet = [...document.styleSheets].find((candidate) => candidate.href?.includes("/assets/oxidgene-dxh"));
        const first = sheet?.cssRules[0] as CSSLayerStatementRule | undefined;
        const inline = [...document.querySelectorAll("style")].map((element) => element.textContent ?? "");
        return {
            found: Boolean(sheet),
            layers: first && "nameList" in first ? [...first.nameList] : [],
            // What the inline styles may hold: palettes (custom properties) and font faces.
            repeated: inline.filter((text) => text.includes(".app-main") || text.includes(".btn")).length,
            // `body { font-family: var(--font-sans) }` reads the theme's typeface.
            font: getComputedStyle(document.body).fontFamily,
            theme: getComputedStyle(document.documentElement).getPropertyValue("--font-sans").trim(),
        };
    });
    expect(report.found).toBe(true);
    expect(report.layers).toEqual(["tokens", "base", "components", "pages", "print"]);
    expect(report.repeated).toBe(0);
    expect(report.theme).not.toBe("");
    const plain = (text: string) => text.replace(/["'\s]/g, "");
    expect(plain(report.font)).toBe(plain(report.theme));
});
