import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(
    new URL("../src/components/pedigree_chart/viewport.js", import.meta.url),
    "utf8",
);
const run = new Function(
    "window", "document", "Element", "setTimeout", "clearTimeout", "requestAnimationFrame", source,
);

const CANVAS = ".pedigree-viewport, .pedigree-empty";

class Element {}

function fixture() {
    const timers = [];
    const frames = [];
    const listeners = { document: {}, window: {} };
    const document = {
        selectors: {},
        querySelector: selector => document.selectors[selector] ?? null,
        addEventListener(type, listener, capture) { (listeners.document[type] ??= []).push({ listener, capture }); },
    };
    const window = {
        innerWidth: 1200,
        innerHeight: 800,
        addEventListener(type, listener) { (listeners.window[type] ??= []).push(listener); },
    };
    run(
        window, document, Element,
        (callback, delay) => { timers.push({ callback, delay, live: true }); return timers.length - 1; },
        id => { if (timers[id]) timers[id].live = false; },
        callback => { frames.push(callback); queueMicrotask(() => { document.onframe?.(frames.length); callback(); }); },
    );
    const fire = () => {
        const due = timers.filter(timer => timer.live);
        due.forEach(timer => { timer.live = false; timer.callback(); });
        return due.length;
    };
    return { chart: window.oxidgeneChartViewport, window, document, listeners, timers, frames, fire };
}

const rect = (left, top, width, height) => ({ left, top, width, height, right: left + width, bottom: top + height });

test("without a canvas the measure is the default size", async () => {
    const { chart } = fixture();
    assert.deepEqual(await chart.measure(false), [800, 600, 0, 0, 0]);
});

test("the canvas is measured whole when no panel overlaps it", async () => {
    const { chart, document } = fixture();
    document.selectors[CANVAS] = { getBoundingClientRect: () => rect(46, 60, 900, 500) };
    assert.deepEqual(await chart.measure(false), [900, 500, 0, 46, 60]);
});

test("an open panel is carved out of the canvas on a wide window", async () => {
    const { chart, document, window } = fixture();
    document.selectors[CANVAS] = { getBoundingClientRect: () => rect(46, 60, 900, 500) };
    document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = {
        getBoundingClientRect: () => rect(700, 60, 300, 500),
    };
    assert.deepEqual(await chart.measure(false), [654, 500, 0, 46, 60]);
    // A drawer over a narrow window carves out nothing.
    window.innerWidth = 900;
    assert.deepEqual(await chart.measure(false), [900, 500, 0, 46, 60]);
});

test("a panel beside the canvas, not over it, carves out nothing", async () => {
    const { chart, document } = fixture();
    document.selectors[CANVAS] = { getBoundingClientRect: () => rect(46, 0, 600, 500) };
    document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = {
        getBoundingClientRect: () => rect(646, 0, 300, 500),
    };
    assert.equal((await chart.measure(false))[0], 600);
    // A panel reaching the canvas's left edge leaves a width of at least one pixel.
    document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = {
        getBoundingClientRect: () => rect(46, 0, 300, 500),
    };
    assert.equal((await chart.measure(false))[0], 1);
});

test("a page still drawing the canvas and its panel is waited for", async () => {
    const { chart, document, frames } = fixture();
    document.onframe = count => {
        if (count === 2) {
            document.selectors[CANVAS] = { getBoundingClientRect: () => rect(46, 60, 900, 500) };
        }
        if (count === 3) document.selectors[".ev-panel-collapsed"] = {};
    };
    assert.deepEqual(await chart.measure(true), [900, 500, 0, 46, 60]);
    assert.equal(frames.length, 3);
});

test("a canvas already drawn is measured at once", async () => {
    const { chart, document, frames } = fixture();
    document.selectors[CANVAS] = { getBoundingClientRect: () => rect(46, 60, 900, 500) };
    await chart.measure(false);
    assert.equal(frames.length, 0);
});

function press(type, fields) {
    return { type, buttons: 1, isPrimary: true, ...fields };
}

function dragFixture() {
    const f = fixture();
    f.chart.dragIsNotAClick();
    const [down] = f.listeners.document.pointerdown;
    const [move] = f.listeners.document.pointermove;
    const [click] = f.listeners.document.click;
    const onChart = new Element();
    onChart.closest = selector => (selector === ".pedigree-viewport" ? onChart : null);
    const elsewhere = new Element();
    elsewhere.closest = () => null;
    const clicked = target => {
        const event = { target, stopped: false, prevented: false, stopPropagation() { this.stopped = true; }, preventDefault() { this.prevented = true; } };
        click.listener(event);
        return event;
    };
    return { ...f, down, move, click, onChart, elsewhere, clicked };
}

test("the listeners of a drag are installed once, in the capture phase", () => {
    const f = dragFixture();
    f.chart.dragIsNotAClick();
    assert.equal(f.listeners.document.click.length, 1);
    assert.ok([f.down, f.move, f.click].every(entry => entry.capture === true));
});

test("a press dragged past the slop is not a click on the chart", () => {
    const f = dragFixture();
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    f.move.listener(press("pointermove", { clientX: 30, clientY: 10 }));
    const event = f.clicked(f.onChart);
    assert.equal(event.stopped, true);
    assert.equal(event.prevented, true);
    // The next click is a click again.
    assert.equal(f.clicked(f.onChart).stopped, false);
});

test("a trembling hand still clicks, and a drag ending outside the chart is not stopped", () => {
    const f = dragFixture();
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    f.move.listener(press("pointermove", { clientX: 13, clientY: 14 }));
    assert.equal(f.clicked(f.onChart).stopped, false);
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    f.move.listener(press("pointermove", { clientX: 90, clientY: 10 }));
    assert.equal(f.clicked(f.elsewhere).stopped, false);
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    f.move.listener(press("pointermove", { clientX: 90, clientY: 10 }));
    assert.equal(f.clicked({}).stopped, false);
});

test("a move with no button held, or with no press, is not a drag", () => {
    const f = dragFixture();
    f.move.listener(press("pointermove", { clientX: 500, clientY: 500 }));
    assert.equal(f.clicked(f.onChart).stopped, false);
    f.down.listener(press("pointerdown", { clientX: 0, clientY: 0 }));
    f.move.listener(press("pointermove", { clientX: 500, clientY: 500, buttons: 0 }));
    assert.equal(f.clicked(f.onChart).stopped, false);
});

test("a resize asks for a fit only once it stopped and the size really changed", () => {
    const f = fixture();
    const trigger = { clicks: 0, click() { this.clicks += 1; } };
    f.document.selectors[".pedigree-resize-fit-trigger"] = trigger;
    f.chart.resizeFit();
    f.chart.resizeFit();
    assert.equal(f.listeners.window.resize.length, 1);
    const [onResize] = f.listeners.window.resize;
    // A burst of events is one look at the size.
    onResize();
    onResize();
    onResize();
    assert.equal(f.fire(), 1);
    assert.equal(f.timers[0].delay, 120);
    // A resize event with the same size (a remapping) keeps the reader's view.
    assert.equal(trigger.clicks, 0);
    f.window.innerWidth = 1000;
    onResize();
    f.fire();
    assert.equal(trigger.clicks, 1);
    onResize();
    f.fire();
    assert.equal(trigger.clicks, 1, "the size was already taken into account");
});

test("a resize without a trigger on the page changes nothing", () => {
    const f = fixture();
    f.chart.resizeFit();
    f.window.innerHeight = 500;
    f.listeners.window.resize[0]();
    f.fire();
});

test("a pinch, a second finger down on the chart, is never a click", () => {
    const f = dragFixture();
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    f.down.listener(press("pointerdown", { clientX: 80, clientY: 10, isPrimary: false }));
    assert.equal(f.clicked(f.onChart).stopped, true);
    // The next press, with one finger, clicks again.
    f.down.listener(press("pointerdown", { clientX: 10, clientY: 10 }));
    assert.equal(f.clicked(f.onChart).stopped, false);
});
