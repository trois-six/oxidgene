import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/components/media_stage.js", import.meta.url), "utf8");
const run = new Function("window", "document", "requestAnimationFrame", "getComputedStyle", source);

const box = (left, top, width, height) => ({ left, top, width, height });

function classes() {
    const set = new Set();
    return {
        set,
        add: (...names) => names.forEach(name => set.add(name)),
        remove: (...names) => names.forEach(name => set.delete(name)),
        toggle: (name, force) => (force ? set.add(name) : set.delete(name)),
    };
}

function fixture() {
    const frames = [];
    const document = { elements: {} };
    document.getElementById = id => document.elements[id] ?? null;
    const window = {};
    run(window, document, callback => frames.push(callback), () => ({
        paddingLeft: "10px", paddingRight: "10px", paddingTop: "5px", paddingBottom: "5px",
    }));
    const image = {
        complete: true, naturalWidth: 400, naturalHeight: 200, style: {},
        rect: box(110, 55, 400, 200),
        getBoundingClientRect() { return this.rect; },
    };
    const stage = {
        clientWidth: 820, clientHeight: 410, scrollWidth: 1200, scrollHeight: 900,
        scrollLeft: 0, scrollTop: 0, classList: classes(),
        rect: box(100, 50, 820, 410),
        getBoundingClientRect() { return this.rect; },
        querySelector: selector => (selector === ".media-viewer-image" ? image : null),
    };
    document.elements.stage = stage;
    document.elements.photo = image;
    return { stage: window.oxidgeneStage, image, el: stage, document, frames };
}

test("the natural size and the room are measured once the picture decoded", async () => {
    const { stage, el } = fixture();
    el.classList.add("is-zoomed");
    assert.deepEqual(await stage.measure("stage", "photo"), [400, 200, 800, 400]);
});

test("a picture still decoding is waited for, frame by frame, and given up after eight", async () => {
    const f = fixture();
    f.image.complete = false;
    f.image.naturalWidth = 0;
    const waiting = f.stage.measure("stage", "photo");
    for (let frame = 0; frame < 3; frame += 1) {
        await Promise.resolve();
        f.frames.shift()();
    }
    f.image.complete = true;
    f.image.naturalWidth = 400;
    await Promise.resolve();
    f.frames.shift()?.();
    assert.deepEqual(await waiting, [400, 200, 800, 400]);

    const never = fixture();
    never.image.complete = false;
    never.image.naturalWidth = 0;
    const gaveUp = never.stage.measure("stage", "photo");
    let waited = 0;
    for (;;) {
        await Promise.resolve();
        if (!never.frames.length) break;
        never.frames.shift()();
        waited += 1;
    }
    assert.equal(waited, 8);
    assert.equal(await gaveUp, null);
});

test("a missing stage or picture, or one with no size, measures as nothing", async () => {
    const f = fixture();
    assert.equal(await f.stage.measure("gone", "photo"), null);
    assert.equal(await f.stage.measure("stage", "gone"), null);
    f.image.naturalHeight = 0;
    assert.equal(await f.stage.measure("stage", "photo"), null);
});

test("a fit sizes the picture to the room, clears the zoom and scrolls back", () => {
    const f = fixture();
    f.el.classList.add("is-zoomed", "is-overflow-x", "is-overflow-y", "other");
    f.el.scrollLeft = 40;
    f.el.scrollTop = 30;
    // 800 by 400 of room for a 400 by 200 picture: twice its size.
    assert.deepEqual(f.stage.fit("stage"), [800, 400]);
    assert.deepEqual(f.image.style, { width: "800px", height: "400px", maxWidth: "none", maxHeight: "none" });
    assert.deepEqual([...f.el.classList.set], ["other"]);
    assert.deepEqual([f.el.scrollLeft, f.el.scrollTop], [0, 0]);
});

test("the tighter side decides the fit, and nothing fits without a picture", () => {
    const f = fixture();
    f.image.naturalWidth = 100;
    f.image.naturalHeight = 400;
    assert.deepEqual(f.stage.fit("stage"), [100, 400]);
    f.image.naturalWidth = 0;
    assert.equal(f.stage.fit("stage"), null);
    assert.equal(f.stage.fit("gone"), null);
});

test("a zoom about the pointer keeps the point under it where it was", () => {
    const f = fixture();
    // The pointer is on the picture's centre; the picture then doubles.
    f.image.getBoundingClientRect = function () {
        return this.style.width === "800px" ? box(30, 20, 800, 400) : box(110, 55, 400, 200);
    };
    const overflow = f.stage.zoom("stage", {
        pointerX: 310, pointerY: 155, width: 800, height: 400, zoomed: true, center: false,
    });
    assert.deepEqual(overflow, [false, false]);
    assert.equal(f.image.style.width, "800px");
    assert.ok(f.el.classList.set.has("is-zoomed"));
    // The share (0.5, 0.5) of the new picture, at the pointer's place in the stage.
    assert.equal(f.el.scrollLeft, (30 - 100 + 0) + 0.5 * 800 - (310 - 100));
    assert.equal(f.el.scrollTop, (20 - 50 + 0) + 0.5 * 400 - (155 - 50));
});

test("a zoom about the centre uses the picture's own centre, and the share stays in 0..1", () => {
    const f = fixture();
    f.image.getBoundingClientRect = function () {
        return this.style.width ? box(50, 50, 1600, 800) : box(110, 55, 400, 200);
    };
    f.stage.zoom("stage", { pointerX: null, pointerY: null, width: 1600, height: 800, zoomed: true, center: false });
    // The centre of the old picture, (310, 155), is the pointer.
    assert.equal(f.el.scrollLeft, (50 - 100) + 0.5 * 1600 - (310 - 100));
    // A pointer off the picture sticks to its edge (the stage is already scrolled).
    const scrolled = f.el.scrollLeft;
    f.stage.zoom("stage", { pointerX: 0, pointerY: 0, width: 1600, height: 800, zoomed: true, center: false });
    assert.equal(f.el.scrollLeft, (50 - 100 + scrolled) + 0 - (0 - 100));
});

test("a zoomed picture overflows the room on the axes it exceeds, and centres on request", () => {
    const f = fixture();
    f.image.getBoundingClientRect = () => box(0, 0, 1600, 300);
    const overflow = f.stage.zoom("stage", {
        pointerX: null, pointerY: null, width: 1600, height: 300, zoomed: true, center: true,
    });
    assert.deepEqual(overflow, [true, false]);
    assert.ok(f.el.classList.set.has("is-overflow-x"));
    assert.ok(!f.el.classList.set.has("is-overflow-y"));
    assert.equal(f.el.scrollLeft, (1200 - 820) / 2);
    assert.equal(f.el.scrollTop, (900 - 410) / 2);
    // Back to the fit: the zoom classes go.
    f.stage.zoom("stage", { pointerX: null, pointerY: null, width: 800, height: 400, zoomed: false, center: true });
    assert.deepEqual([...f.el.classList.set], []);
});

test("a zoom with no stage or picture does nothing", () => {
    const f = fixture();
    assert.equal(f.stage.zoom("gone", { width: 1, height: 1 }), null);
    f.el.querySelector = () => null;
    assert.equal(f.stage.zoom("stage", { width: 1, height: 1 }), null);
});

test("a drag scrolls the stage back by what the pointer moved", () => {
    const f = fixture();
    f.el.scrollLeft = 100;
    f.el.scrollTop = 100;
    f.stage.drag("stage", 30, -20);
    assert.deepEqual([f.el.scrollLeft, f.el.scrollTop], [70, 120]);
    f.stage.drag("gone", 1, 1);
});
