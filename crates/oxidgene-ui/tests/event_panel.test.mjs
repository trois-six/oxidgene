import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(
    new URL("../src/components/pedigree_chart/event_panel.js", import.meta.url),
    "utf8",
);
const run = new Function("window", "document", "requestAnimationFrame", "setTimeout", source);

const config = {
    min: 220, max: 640, ratio: 0.45, collapseWidth: 600,
    ratioKey: "ratio-key", manualKey: "manual-key",
};

function styles() {
    const properties = new Map();
    return {
        properties,
        setProperty: (name, value) => properties.set(name, value),
        removeProperty: name => properties.delete(name),
        getPropertyValue: name => properties.get(name) ?? "",
        set cursor(value) { properties.set("cursor", value); },
        set userSelect(value) { properties.set("user-select", value); },
    };
}

function fixture({ refusing = false } = {}) {
    const stored = new Map();
    const refuse = () => { if (refusing) throw new Error("blocked"); };
    const frames = [];
    const timers = [];
    const listeners = {};
    const classes = new Set();
    const handle = { attributes: {}, setAttribute(name, value) { this.attributes[name] = value; } };
    const trigger = { clicks: 0, click() { this.clicks += 1; } };
    const guards = [];
    const document = {
        selectors: {},
        documentElement: { style: styles(), clientWidth: 0 },
        body: { style: styles() },
        head: { appendChild: node => guards.push(node) },
        createElement: () => ({ remove() { guards.splice(guards.indexOf(this), 1); } }),
        getElementById: id => guards.find(node => node.id === id) ?? null,
        querySelector: selector => ({
            ".evp-resize-handle": handle,
            ".pedigree-resize-fit-trigger": trigger,
        }[selector] ?? document.selectors[selector] ?? null),
    };
    const window = {
        innerWidth: 1400,
        localStorage: {
            getItem: key => { refuse(); return stored.has(key) ? stored.get(key) : null; },
            setItem: (key, value) => { refuse(); stored.set(key, String(value)); },
            removeItem: key => { refuse(); stored.delete(key); },
        },
        addEventListener(type, listener) { (listeners[type] ??= []).push(listener); },
        removeEventListener(type, listener) { listeners[type] = (listeners[type] ?? []).filter(l => l !== listener); },
    };
    run(window, document, callback => frames.push(callback), (callback, delay) => timers.push({ callback, delay }));
    const outer = {
        classList: { add: name => classes.add(name), remove: name => classes.delete(name) },
        getBoundingClientRect: () => ({ width: 1046 }),
        querySelector: () => ({ getBoundingClientRect: () => ({ width: 46 }) }),
    };
    const panel = { width: 300, getBoundingClientRect() { return { width: this.width }; } };
    const open = () => {
        document.selectors[".pedigree-outer"] = outer;
        document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = panel;
    };
    return {
        panel: window.oxidgeneEventPanel, window, document, stored, frames, timers,
        listeners, classes, handle, trigger, guards, outer, open, panelBox: panel,
    };
}

const evw = f => f.document.documentElement.style.properties.get("--evw");

test("a stored ratio is reapplied, clamped, with the transition off until settled", async () => {
    const f = fixture();
    f.stored.set("ratio-key", "0.3");
    f.stored.set("oxidgene-ev-panel", "old");
    f.document.selectors[".pedigree-outer > .isb"] = { getBoundingClientRect: () => ({ width: 50 }) };
    const answer = f.panel.restore(config);
    assert.deepEqual(answer, [false, 1400]);
    assert.equal(evw(f), `calc(${0.3 * 100}% - ${0.3 * 50}px)`);
    assert.equal(f.stored.has("oxidgene-ev-panel"), false, "the older key is dropped");
    assert.equal(f.guards.length, 1);
    assert.match(f.guards[0].textContent, /transition: none/);

    // A ratio past the limit is brought back to it.
    f.stored.set("ratio-key", "0.9");
    f.panel.restore(config);
    assert.equal(evw(f), `calc(${0.45 * 100}% - ${0.45 * 50}px)`);

    const settled = f.panel.settle();
    f.frames.shift()();
    await Promise.resolve();
    await Promise.resolve();
    f.frames.shift()();
    assert.equal(await settled, true);
    assert.equal(f.guards.length, 1, "the first restore's guard is still there; the second's was found first");
});

test("without a stored ratio the default width stays, and the manual choice is read", () => {
    const f = fixture();
    f.stored.set("manual-key", "collapsed");
    f.window.innerWidth = 0;
    f.document.documentElement.clientWidth = 0;
    assert.deepEqual(f.panel.restore(config), [true, 1024]);
    assert.equal(evw(f), undefined);
    f.stored.set("ratio-key", "nonsense");
    f.stored.set("manual-key", "open");
    f.document.documentElement.clientWidth = 700;
    assert.deepEqual(f.panel.restore(config), [false, 700]);
    assert.equal(evw(f), undefined);
    f.stored.set("ratio-key", "-1");
    f.panel.restore(config);
    assert.equal(evw(f), undefined);
});

test("blocked storage restores nothing and still answers", () => {
    const f = fixture({ refusing: true });
    assert.deepEqual(f.panel.restore(config), [false, 1400]);
    f.open();
    f.panel.step(config, 16);
});

test("a step widens the panel within its bounds and stores the ratio", () => {
    const f = fixture();
    f.open();
    f.panel.step(config, 16);
    // 300 + 16 of 1000 available.
    assert.equal(f.stored.get("ratio-key"), String(316 / 1000));
    assert.equal(evw(f), `calc(${31.6}% - ${0.316 * 46}px)`);
    assert.equal(f.handle.attributes["aria-valuenow"], "316");
    assert.equal(f.trigger.clicks, 1);
    // The widest is 45 % of the room, under the absolute maximum.
    f.panelBox.width = 449;
    f.panel.step(config, 16);
    assert.equal(f.handle.attributes["aria-valuenow"], "450");
    // The narrowest is the minimum.
    f.panelBox.width = 225;
    f.panel.step(config, -16);
    assert.equal(f.handle.attributes["aria-valuenow"], "220");
});

test("the room caps the width at the absolute maximum on a big window, and never under the minimum", () => {
    const f = fixture();
    f.open();
    f.outer.getBoundingClientRect = () => ({ width: 5046 });
    f.panelBox.width = 639;
    f.panel.step(config, 16);
    assert.equal(f.handle.attributes["aria-valuenow"], "640");
    f.outer.getBoundingClientRect = () => ({ width: 100 });
    f.panelBox.width = 300;
    f.panel.step(config, 16);
    assert.equal(f.handle.attributes["aria-valuenow"], "220");
});

test("nothing is resized without an open panel or on a window where it is a drawer", () => {
    const f = fixture();
    f.panel.step(config, 16);
    f.panel.drag(config, 100);
    assert.equal(f.trigger.clicks, 0);
    f.open();
    f.window.innerWidth = 600;
    f.panel.step(config, 16);
    f.panel.drag(config, 100);
    assert.equal(f.trigger.clicks, 0);
    assert.equal(f.stored.size, 0);
});

test("a drag follows the pointer, then stores the width as a ratio and lets go", () => {
    const f = fixture();
    f.open();
    f.panel.drag(config, 500);
    assert.ok(f.classes.has("pedigree-is-resizing"));
    assert.equal(f.document.body.style.properties.get("cursor"), "col-resize");
    assert.equal(f.document.body.style.properties.get("user-select"), "none");
    const [move] = f.listeners.pointermove;
    // Dragging left widens it: 300 + 500 - 400.
    move({ clientX: 400 });
    assert.equal(evw(f), "400px");
    move({ clientX: 0 });
    assert.equal(evw(f), "450px");
    move({ clientX: 900 });
    assert.equal(evw(f), "220px");
    move({ clientX: 440 });
    const [finish] = f.listeners.pointerup;
    finish();
    assert.equal(f.classes.has("pedigree-is-resizing"), false);
    assert.equal(f.document.body.style.properties.has("cursor"), false);
    assert.equal(f.document.body.style.properties.has("user-select"), false);
    assert.deepEqual(
        [f.listeners.pointermove, f.listeners.pointerup, f.listeners.pointercancel].map(list => list.length),
        [0, 0, 0],
    );
    assert.equal(f.stored.get("ratio-key"), String(360 / 1000));
    assert.equal(f.handle.attributes["aria-valuenow"], "360");
    assert.equal(f.trigger.clicks, 1);
});

test("a cancelled drag ends like a released one", () => {
    const f = fixture();
    f.open();
    f.panel.drag(config, 0);
    f.listeners.pointercancel[0]();
    assert.equal(f.trigger.clicks, 1);
    assert.equal(f.stored.get("ratio-key"), String(300 / 1000));
});

test("the transition wait ends with the panel's width transition", async () => {
    const f = fixture();
    assert.equal(await f.panel.transition(), true, "no panel, nothing to wait for");
    const listeners = {};
    const panel = {
        addEventListener: (type, listener) => { listeners[type] = listener; },
        removeEventListener: type => { delete listeners[type]; },
    };
    f.document.selectors[".ev-panel"] = panel;
    let done = false;
    const waiting = f.panel.transition().then(() => { done = true; });
    await Promise.resolve();
    // Another element's transition, and another property, do not end it.
    listeners.transitionend({ target: {}, propertyName: "width" });
    listeners.transitionend({ target: panel, propertyName: "opacity" });
    assert.equal(f.frames.length, 0);
    listeners.transitionend({ target: panel, propertyName: "min-width" });
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(f.frames.length, 1, "a frame follows the end");
    assert.equal(done, false);
    f.frames.shift()();
    await waiting;
    assert.deepEqual(Object.keys(listeners), []);
    // The timeout then finds it settled already.
    f.timers[0].callback();
    assert.equal(f.timers[0].delay, 250);
});

test("a panel with no transition to end is waited for at most a quarter of a second", async () => {
    const f = fixture();
    const panel = { addEventListener() {}, removeEventListener() {} };
    f.document.selectors[".ev-panel"] = panel;
    const waiting = f.panel.transition();
    await Promise.resolve();
    f.timers[0].callback();
    await Promise.resolve();
    await Promise.resolve();
    f.frames.shift()();
    assert.equal(await waiting, true);
});
