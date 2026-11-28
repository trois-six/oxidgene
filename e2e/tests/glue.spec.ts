import { expect, test } from "./fixtures";

// The page-side scripts of `crates/oxidgene-ui` (docs/development.md §2.7):
// their logic is tested on Node.js against fakes, and what only a real DOM
// settles is checked here, through the objects the application builds.

test("the print snapshot is the chart on screen, with identifiers of its own", async ({ page, tree }) => {
    await page.goto(`/trees/${tree.treeId}`);
    await expect(page.locator("g.ped-card").first()).toBeVisible();

    const snapshot = await page.evaluate(() => {
        const print = (window as any).oxidgenePrint;
        print.prepare();
        const copy = document.querySelector(".print-chart > svg");
        const result = {
            viewBox: copy?.getAttribute("viewBox") ?? null,
            width: copy?.getAttribute("width") ?? null,
            ids: [...(copy?.querySelectorAll("[id]") ?? [])].map(node => node.id),
            originalIds: [...document.querySelectorAll(".pedigree-viewport [id]")].map(node => node.id),
            measure: print.measure(),
        };
        print.drop();
        return { ...result, left: document.querySelectorAll(".print-chart").length };
    });
    expect(snapshot.viewBox).toMatch(/^(-?[\d.]+ ){3}-?[\d.]+$/);
    expect(snapshot.width).toBeNull();
    // Every identifier of the copy is prefixed, so none resolves into the original.
    expect(snapshot.ids.every((id: string) => id.startsWith("print-"))).toBe(true);
    expect(snapshot.ids.some((id: string) => snapshot.originalIds.includes(id))).toBe(false);
    expect(snapshot.measure).toHaveLength(6);
    expect(snapshot.measure[2]).toBeGreaterThan(0);
    expect(typeof snapshot.measure[5]).toBe("boolean");
    expect(snapshot.left).toBe(0);
});

test("a sheet is drawn per tile of a plan, each with its caption", async ({ page, tree }) => {
    await page.goto(`/trees/${tree.treeId}`);
    await expect(page.locator("g.ped-card").first()).toBeVisible();

    const plan = {
        width_mm: 190,
        height_mm: 270,
        tiles: [
            { caption: "1/2", view_box: [0, 0, 400, 300], guide_x: 380, guide_y: null },
            { caption: "2/2", view_box: [380, 0, 400, 300], guide_x: null, guide_y: null },
        ],
    };
    const sheets = await page.evaluate(plan => {
        const print = (window as any).oxidgenePrint;
        const count = print.tiles(plan);
        const result = {
            count,
            captions: [...document.querySelectorAll(".print-tile-caption")].map(node => node.textContent),
            guides: document.querySelectorAll(".print-tile-guide").length,
            source: document.querySelectorAll("#print-tiles-chart").length,
        };
        print.drop();
        return result;
    }, plan);
    expect(sheets.count).toBe(2);
    expect(sheets.captions.map((caption: string) => caption.split("—").pop()!.trim())).toEqual(["1/2", "2/2"]);
    expect(sheets.guides).toBe(1);
    expect(sheets.source).toBe(1);
});

test("the storage object keeps a value for the device and for the tab", async ({ page, tree }) => {
    await page.goto(`/trees/${tree.treeId}`);
    await expect(page.locator("g.ped-card").first()).toBeVisible();

    const stored = await page.evaluate(() => {
        const storage = (window as any).oxidgeneStorage;
        storage.set("local", "oxidgene-glue", "device");
        storage.set("session", "oxidgene-glue", "tab");
        const result = {
            device: storage.get("local", "oxidgene-glue"),
            tab: storage.get("session", "oxidgene-glue"),
            real: window.localStorage.getItem("oxidgene-glue"),
            missing: storage.get("local", "oxidgene-absent"),
        };
        storage.remove("local", "oxidgene-glue");
        storage.remove("session", "oxidgene-glue");
        return { ...result, gone: storage.get("local", "oxidgene-glue") };
    });
    expect(stored).toEqual({ device: "device", tab: "tab", real: "device", missing: null, gone: null });
});
