import type { Page } from "@playwright/test";
import { apiUrl, expect, test } from "./fixtures";
import { png } from "./requests";

// The touch gestures of the pedigree chart (docs/ui-genealogy-tree.md,
// Canvas Interactions), of the statistics map (docs/ui-statistics.md) and of
// the media viewer's picture (docs/ui-common.md §4.5), which share one
// gesture (docs/ui-common.md §6.5). Run by the `touch` project only: Playwright has no
// pinch, so the fingers are real touches dispatched through the DevTools
// protocol (`Input.dispatchTouchEvent`), which the browser decides the
// meaning of exactly as it does for a finger on a screen — a browser that
// claims the gesture for scrolling or zooming the page cancels the pointers.

interface Finger {
    id: number;
    x: number;
    y: number;
}

async function touchscreen(page: Page) {
    const cdp = await page.context().newCDPSession(page);
    const send = (type: "touchStart" | "touchMove" | "touchEnd" | "touchCancel", fingers: Finger[]) =>
        cdp.send("Input.dispatchTouchEvent", { type, touchPoints: fingers.map(({ id, x, y }) => ({ id, x, y })) });
    // Frames between two touch events, so that the chart renders each one.
    const frame = () => page.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => setTimeout(done, 16))));
    return {
        /// Moves `fingers` to `to` in `steps` even moves.
        async move(fingers: Finger[], to: Finger[], steps = 6) {
            for (let step = 1; step <= steps; step++) {
                const at = fingers.map((from, i) => ({
                    id: from.id,
                    x: from.x + ((to[i].x - from.x) * step) / steps,
                    y: from.y + ((to[i].y - from.y) * step) / steps,
                }));
                await send("touchMove", at);
                await frame();
            }
        },
        start: (fingers: Finger[]) => send("touchStart", fingers),
        /// Lifts the fingers named, where they are.
        end: (lifted: Finger[]) => send("touchEnd", lifted),
        cancel: () => send("touchCancel", []),
        frame,
    };
}

/// The chart's pan and scale, as drawn.
const transformOf = (page: Page) =>
    page.locator(".pedigree-viewport .pedigree-inner").evaluate((element) => {
        const matrix = new DOMMatrix(getComputedStyle(element).transform);
        return { x: matrix.e, y: matrix.f, scale: matrix.a };
    });

/// A point of the chart's background, between the cards, `index` rows down
/// the scan from the top left (or from the bottom right when `reverse`).
const background = (page: Page, reverse: boolean) =>
    page.evaluate((reverse) => {
        const svg = document.querySelector(".pedigree-viewport svg");
        const rect = svg?.getBoundingClientRect();
        if (!svg || !rect) return null;
        const rows: number[] = [];
        for (let y = rect.top + 12; y < rect.bottom - 12; y += 9) rows.push(y);
        const columns: number[] = [];
        for (let x = rect.left + 12; x < rect.right - 12; x += 9) columns.push(x);
        if (reverse) {
            rows.reverse();
            columns.reverse();
        }
        for (const y of rows) {
            for (const x of columns) {
                if (document.elementFromPoint(x, y) === svg) return { x, y };
            }
        }
        return null;
    }, reverse);

test.describe("pedigree chart, with fingers", () => {
    test.beforeEach(async ({ page, tree }) => {
        await page.goto(`/trees/${tree.treeId}`);
        await expect(page.locator("g.ped-card").first()).toBeVisible();
        // The fit that follows the first measure has landed.
        await expect(page.locator(".pedigree-viewport .pedigree-inner")).toBeVisible();
        await page.waitForTimeout(500);
    });

    test("one finger pans the chart, and the page stays put", async ({ page }) => {
        const touch = await touchscreen(page);
        const from = await background(page, false);
        expect(from).not.toBeNull();
        const before = await transformOf(page);
        const finger = { id: 0, ...from! };

        await touch.start([finger]);
        await touch.move([finger], [{ id: 0, x: finger.x + 36, y: finger.y + 24 }]);
        await touch.end([{ id: 0, x: finger.x + 36, y: finger.y + 24 }]);
        await touch.frame();

        const after = await transformOf(page);
        expect(after.x - before.x).toBeCloseTo(36, 0);
        expect(after.y - before.y).toBeCloseTo(24, 0);
        expect(after.scale).toBeCloseTo(before.scale, 5);
        expect(await page.evaluate(() => [window.scrollX, window.scrollY, visualViewport?.scale])).toEqual([0, 0, 1]);
    });

    test("two fingers pinch the chart about their midpoint", async ({ page }) => {
        const touch = await touchscreen(page);
        const a = await background(page, false);
        const b = await background(page, true);
        expect(a).not.toBeNull();
        expect(b).not.toBeNull();
        const first = { id: 0, ...a! };
        const second = { id: 1, ...b! };
        const middle = { x: (first.x + second.x) / 2, y: (first.y + second.y) / 2 };
        const before = await transformOf(page);
        const viewport = (await page.locator(".pedigree-viewport").boundingBox())!;
        // The content under the midpoint, in the chart's own coordinates.
        const under = {
            x: (middle.x - viewport.x - before.x) / before.scale,
            y: (middle.y - viewport.y - before.y) / before.scale,
        };

        // Spreading the fingers to 1.5 times their distance, about the same midpoint.
        const spread = (finger: Finger): Finger => ({
            id: finger.id,
            x: middle.x + (finger.x - middle.x) * 1.5,
            y: middle.y + (finger.y - middle.y) * 1.5,
        });
        await touch.start([first]);
        await touch.start([first, second]);
        await touch.move([first, second], [spread(first), spread(second)], 8);
        await touch.end([spread(first), spread(second)]);
        await touch.frame();

        const after = await transformOf(page);
        expect(after.scale / before.scale).toBeCloseTo(1.5, 1);
        // Within a pixel or two of the canvas: the viewport's position is the
        // one measured at the last fit.
        expect(Math.abs((middle.x - viewport.x - after.x) / after.scale - under.x)).toBeLessThan(1.5);
        expect(Math.abs((middle.y - viewport.y - after.y) / after.scale - under.y)).toBeLessThan(1.5);
        // The browser did not zoom the page itself.
        expect(await page.evaluate(() => visualViewport?.scale)).toBe(1);
    });

    test("lifting one finger of a pinch goes on panning with the other, without a jump", async ({ page }) => {
        const touch = await touchscreen(page);
        const a = await background(page, false);
        const b = await background(page, true);
        expect(a).not.toBeNull();
        expect(b).not.toBeNull();
        const first = { id: 0, ...a! };
        const second = { id: 1, ...b! };

        await touch.start([first]);
        await touch.start([first, second]);
        const closer = { ...first, x: first.x + 20, y: first.y + 20 };
        await touch.move([first, second], [closer, second], 4);
        await touch.frame();
        const lifted = await transformOf(page);

        // The second finger leaves; the first moves 30 px and the chart follows it 1:1.
        await touch.end([second]);
        await touch.frame();
        expect(await transformOf(page)).toEqual(lifted);
        await touch.move([closer], [{ id: 0, x: closer.x + 30, y: closer.y }]);
        await touch.end([{ id: 0, x: closer.x + 30, y: closer.y }]);
        await touch.frame();
        const after = await transformOf(page);
        expect(after.x - lifted.x).toBeCloseTo(30, 0);
        expect(after.y - lifted.y).toBeCloseTo(0, 0);
        expect(after.scale).toBeCloseTo(lifted.scale, 5);
    });

    test("a cancelled touch ends the pan, and the pointer afterwards moves nothing", async ({ page }) => {
        const touch = await touchscreen(page);
        const from = await background(page, false);
        expect(from).not.toBeNull();
        const finger = { id: 0, ...from! };

        await touch.start([finger]);
        await touch.move([finger], [{ id: 0, x: finger.x + 10, y: finger.y + 10 }], 3);
        await touch.cancel();
        await touch.frame();
        const cancelled = await transformOf(page);

        // A pan left standing would follow the next pointer over the chart.
        await page.mouse.move(finger.x + 20, finger.y + 20);
        await page.mouse.move(finger.x + 90, finger.y + 70);
        await touch.frame();
        expect(await transformOf(page)).toEqual(cancelled);
    });

    test("a tap on a card selects it", async ({ page }) => {
        const card = page.locator("g.ped-card").filter({ hasText: /Bernard\s*ASHDOWN/ }).first();
        const box = (await card.boundingBox())!;
        await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
        await expect(page).toHaveURL(/person=/);
    });

    test("a long press on a card opens its menu, and a move before it ends cancels it", async ({ page }) => {
        const touch = await touchscreen(page);
        const card = page.locator("g.ped-card").filter({ hasText: /Bernard\s*ASHDOWN/ }).first();
        const box = (await card.boundingBox())!;
        const finger = { id: 0, x: box.x + box.width / 2, y: box.y + box.height / 2 };
        const menu = page.locator(".context-menu");

        await touch.start([finger]);
        await expect(menu).toBeVisible();
        await touch.end([finger]);
        await page.keyboard.press("Escape");
        await expect(menu).toBeHidden();

        // Dragging the card pans the chart and opens nothing, however long the finger stays down.
        const before = await transformOf(page);
        await touch.start([finger]);
        await touch.move([finger], [{ id: 0, x: finger.x + 30, y: finger.y }], 3);
        await page.waitForTimeout(900);
        await touch.end([{ id: 0, x: finger.x + 30, y: finger.y }]);
        await touch.frame();
        await expect(menu).toBeHidden();
        expect((await transformOf(page)).x - before.x).toBeCloseTo(30, 0);
        await expect(page).not.toHaveURL(/person=/);
    });
});

/// The statistics map's view, `[x, y, width, height]` in projected units.
const viewBoxOf = (page: Page) =>
    page.locator(".stats-map-svg").evaluate((svg) => svg.getAttribute("viewBox")!.split(" ").map(Number));

test.describe("statistics map, with fingers", () => {
    test.beforeEach(async ({ page, request, tree }) => {
        // The map is drawn once a place has coordinates: the fixture's are
        // not located, so one is, at a fictitious spot.
        const base = `${apiUrl}/api/v1/trees/${tree.treeId}`;
        const places = (await (await request.get(`${base}/places?first=100`)).json()) as {
            edges: Array<{ node: { id: string; name: string } }>;
        };
        const northfield = places.edges.map((edge) => edge.node).find((place) => place.name.includes("Northfield"));
        expect(northfield).toBeDefined();
        const located = await request.put(`${base}/places/${northfield!.id}`, { data: { latitude: 47.2, longitude: -1.5 } });
        expect(located.ok(), await located.text()).toBeTruthy();

        await page.goto(`/trees/${tree.treeId}/statistics`);
        await page.getByRole("tab", { name: "Places" }).click();
        await expect(page.locator(".stats-map-svg")).toBeVisible();
        await page.waitForTimeout(300);
    });

    /// The map on the screen, how many map units a pixel is, and its centre.
    const frame = async (page: Page) => {
        const box = (await page.locator(".stats-map-svg").boundingBox())!;
        const [, , width] = await viewBoxOf(page);
        return { box, unit: width / box.width, centre: { x: box.x + box.width / 2, y: box.y + box.height / 2 } };
    };

    test("one finger pans the map, and the page stays put", async ({ page }) => {
        const touch = await touchscreen(page);
        const { centre, unit } = await frame(page);
        const before = await viewBoxOf(page);
        const finger = { id: 0, ...centre };
        const to = { id: 0, x: finger.x + 40, y: finger.y + 20 };

        await touch.start([finger]);
        await touch.move([finger], [to]);
        await touch.end([to]);
        await touch.frame();

        const after = await viewBoxOf(page);
        // The map follows the finger: the view moves the other way.
        expect(after[0] - before[0]).toBeCloseTo(-40 * unit, 1);
        expect(after[1] - before[1]).toBeCloseTo(-20 * unit, 1);
        expect(after[2]).toBeCloseTo(before[2], 5);
        expect(await page.evaluate(() => [window.scrollX, visualViewport?.scale])).toEqual([0, 1]);
    });

    test("two fingers pinch the map about their midpoint", async ({ page }) => {
        const touch = await touchscreen(page);
        const { box, unit, centre } = await frame(page);
        const before = await viewBoxOf(page);
        const first = { id: 0, x: centre.x - 60, y: centre.y };
        const second = { id: 1, x: centre.x + 60, y: centre.y };
        const spread = (finger: Finger): Finger => ({
            id: finger.id,
            x: centre.x + (finger.x - centre.x) * 1.5,
            y: centre.y,
        });
        // The map point under the midpoint.
        const under = { x: before[0] + (centre.x - box.x) * unit, y: before[1] + (centre.y - box.y) * unit };

        await touch.start([first]);
        await touch.start([first, second]);
        await touch.move([first, second], [spread(first), spread(second)], 8);
        await touch.end([spread(first), spread(second)]);
        await touch.frame();

        const after = await viewBoxOf(page);
        expect(before[2] / after[2]).toBeCloseTo(1.5, 1);
        const unitAfter = after[2] / box.width;
        expect(after[0] + (centre.x - box.x) * unitAfter).toBeCloseTo(under.x, 1);
        expect(after[1] + (centre.y - box.y) * unitAfter).toBeCloseTo(under.y, 1);
        expect(await page.evaluate(() => visualViewport?.scale)).toBe(1);
    });

    test("lifting one finger of a pinch goes on panning with the other, without a jump", async ({ page }) => {
        const touch = await touchscreen(page);
        const { centre } = await frame(page);
        const first = { id: 0, x: centre.x - 60, y: centre.y };
        const second = { id: 1, x: centre.x + 60, y: centre.y };

        await touch.start([first]);
        await touch.start([first, second]);
        const closer = { ...first, x: first.x - 30 };
        await touch.move([first, second], [closer, second], 4);
        await touch.frame();
        const lifted = await viewBoxOf(page);

        await touch.end([second]);
        await touch.frame();
        expect(await viewBoxOf(page)).toEqual(lifted);
        const unit = lifted[2] / (await page.locator(".stats-map-svg").boundingBox())!.width;
        const to = { id: 0, x: closer.x + 30, y: closer.y };
        await touch.move([closer], [to]);
        await touch.end([to]);
        await touch.frame();
        const after = await viewBoxOf(page);
        expect(after[0] - lifted[0]).toBeCloseTo(-30 * unit, 1);
        expect(after[2]).toBeCloseTo(lifted[2], 5);
    });

    test("a cancelled touch ends the pan, and the pointer afterwards moves nothing", async ({ page }) => {
        const touch = await touchscreen(page);
        const { centre } = await frame(page);
        const finger = { id: 0, ...centre };

        await touch.start([finger]);
        await touch.move([finger], [{ id: 0, x: finger.x + 10, y: finger.y + 10 }], 3);
        await touch.cancel();
        await touch.frame();
        const cancelled = await viewBoxOf(page);

        // A pan left standing would follow the next pointer over the map.
        await page.mouse.move(finger.x + 20, finger.y + 20);
        await page.mouse.move(finger.x + 90, finger.y + 70);
        await touch.frame();
        expect(await viewBoxOf(page)).toEqual(cancelled);
    });
});

test.describe("media viewer, with fingers", () => {
    /// Opens a fictitious one-page document and zooms its picture in until it
    /// overflows the stage on both axes, so that there is somewhere to pan.
    test.beforeEach(async ({ page, request, tree }) => {
        const base = `${apiUrl}/api/v1/trees/${tree.treeId}`;
        const created = await request.post(`${base}/media/document`, { data: { title: "Fictitious touch sheet" } });
        expect(created.ok(), await created.text()).toBeTruthy();
        const id = (await created.json()).id as string;
        const uploaded = await request.post(`${base}/media/upload`, {
            multipart: { file: { name: "page.png", mimeType: "image/png", buffer: png(300, 420, 70) }, document_id: id },
        });
        expect(uploaded.ok(), await uploaded.text()).toBeTruthy();
        const linked = await request.post(`${base}/media-links`, { data: { media_id: id, person_id: tree.anchorId } });
        expect(linked.ok(), await linked.text()).toBeTruthy();

        await page.goto(`/trees/${tree.treeId}/media/${id}`);
        const stage = page.locator(".media-viewer-stage.is-image");
        await expect(stage.locator("img")).toBeVisible();
        await expect.poll(() => stage.locator("img").evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(300);
        const zoomIn = page.locator(".media-viewer-controls").getByRole("button", { name: "Zoom in" });
        for (let step = 0; step < 6; step++) {
            await zoomIn.click();
            await page.waitForTimeout(80);
        }
        await expect(stage).toHaveClass(/is-overflow-x/);
        await expect(stage).toHaveClass(/is-overflow-y/);
        await page.waitForTimeout(300);
    });

    const picture = (page: Page) => page.locator(".media-viewer-stage.is-image img");
    const scrolled = (page: Page) =>
        page.locator(".media-viewer-stage.is-image").evaluate((stage) => [stage.scrollLeft, stage.scrollTop]);

    /// The middle of the stage, well inside the picture.
    const middle = async (page: Page) => {
        const box = (await page.locator(".media-viewer-stage.is-image").boundingBox())!;
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    };

    test("one finger drags the picture, and the page stays put", async ({ page }) => {
        const touch = await touchscreen(page);
        const centre = await middle(page);
        const before = await scrolled(page);
        const finger = { id: 0, ...centre };
        const to = { id: 0, x: finger.x - 40, y: finger.y - 30 };

        await touch.start([finger]);
        await touch.move([finger], [to]);
        await touch.end([to]);
        await touch.frame();

        const after = await scrolled(page);
        // The picture follows the finger: the stage scrolls the other way.
        expect(after[0] - before[0]).toBeCloseTo(40, 0);
        expect(after[1] - before[1]).toBeCloseTo(30, 0);
        expect(await page.evaluate(() => [window.scrollX, window.scrollY, visualViewport?.scale])).toEqual([0, 0, 1]);
    });

    test("two fingers pinch the picture about their midpoint", async ({ page }) => {
        const touch = await touchscreen(page);
        const centre = await middle(page);
        const first = { id: 0, x: centre.x - 40, y: centre.y };
        const second = { id: 1, x: centre.x + 40, y: centre.y };
        const spread = (finger: Finger): Finger => ({
            id: finger.id,
            x: centre.x + (finger.x - centre.x) * 1.5,
            y: centre.y,
        });
        const before = (await picture(page).boundingBox())!;
        // The share of the picture under the midpoint.
        const share = (centre.x - before.x) / before.width;

        await touch.start([first]);
        await touch.start([first, second]);
        await touch.move([first, second], [spread(first), spread(second)], 8);
        await touch.end([spread(first), spread(second)]);
        await touch.frame();
        await page.waitForTimeout(200);

        const after = (await picture(page).boundingBox())!;
        expect(after.width / before.width).toBeCloseTo(1.5, 1);
        expect((centre.x - after.x) / after.width).toBeCloseTo(share, 1);
        expect(await page.evaluate(() => visualViewport?.scale)).toBe(1);
    });

    test("a cancelled touch ends the drag, and the pointer afterwards moves nothing", async ({ page }) => {
        const touch = await touchscreen(page);
        const centre = await middle(page);
        const finger = { id: 0, ...centre };

        await touch.start([finger]);
        await touch.move([finger], [{ id: 0, x: finger.x + 10, y: finger.y + 10 }], 3);
        await touch.cancel();
        await touch.frame();
        const cancelled = await scrolled(page);

        await page.mouse.move(finger.x + 20, finger.y + 20);
        await page.mouse.move(finger.x + 90, finger.y + 70);
        await touch.frame();
        expect(await scrolled(page)).toEqual(cancelled);
    });
});
