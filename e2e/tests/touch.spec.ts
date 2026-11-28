import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// The touch gestures of the pedigree chart (docs/ui-genealogy-tree.md,
// Canvas Interactions). Run by the `touch` project only: Playwright has no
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
