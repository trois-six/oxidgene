import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/components/clamp.js", import.meta.url), "utf8");
const run = new Function("window", "document", "ResizeObserver", "MutationObserver", "requestAnimationFrame", source);

function box(extra = {}) {
    return { dataset: {}, scrollTop: 0, scrollHeight: 100, clientHeight: 40, ...extra };
}

function fixture() {
    const frames = [];
    const resizes = [];
    const mutations = [];
    const listeners = {};
    const document = {
        selectors: {},
        querySelector: selector => document.selectors[selector] ?? null,
        addEventListener(type, listener) { (listeners[type] ??= []).push(listener); },
    };
    class ResizeObserver {
        constructor(callback) { this.callback = callback; }
        observe(node) { resizes.push({ node, callback: this.callback }); }
    }
    class MutationObserver {
        constructor(callback) { this.callback = callback; }
        observe(node, options) { mutations.push({ node, options, callback: this.callback }); }
    }
    const window = {};
    run(window, document, ResizeObserver, MutationObserver, callback => frames.push(callback));
    return { clamp: window.oxidgeneClamp, document, frames, resizes, mutations, listeners };
}

test("a textarea is watched once, from the first time it takes the focus", () => {
    const { clamp, resizes, listeners } = fixture();
    clamp.textareas();
    clamp.textareas();
    assert.equal(listeners.focusin.length, 1);
    const area = box({ tagName: "TEXTAREA", scrollTop: 90 });
    listeners.focusin[0]({ target: area });
    listeners.focusin[0]({ target: area });
    assert.equal(resizes.length, 1);
    assert.equal(area.dataset.oxClamp, "1");
    // The area shrank: the offset is brought back inside what is left.
    resizes[0].callback();
    assert.equal(area.scrollTop, 60);
});

test("anything but a textarea is left alone", () => {
    const { clamp, resizes, listeners } = fixture();
    clamp.textareas();
    listeners.focusin[0]({ target: box({ tagName: "INPUT" }) });
    listeners.focusin[0]({ target: null });
    assert.equal(resizes.length, 0);
});

test("a textarea without a resize observer still takes the focus", () => {
    const frames = [];
    const listeners = {};
    const window = {};
    run(
        window,
        { addEventListener: (type, listener) => { listeners[type] = listener; } },
        undefined, undefined, callback => frames.push(callback),
    );
    window.oxidgeneClamp.textareas();
    listeners.focusin({ target: box({ tagName: "TEXTAREA" }) });
});

test("an offset already inside the content is not moved", () => {
    const { clamp, resizes, listeners } = fixture();
    clamp.textareas();
    const area = box({ tagName: "TEXTAREA", scrollTop: 10 });
    listeners.focusin[0]({ target: area });
    resizes[0].callback();
    assert.equal(area.scrollTop, 10);
    area.scrollHeight = 20;
    area.scrollTop = 5;
    resizes[0].callback();
    assert.equal(area.scrollTop, 0);
});

test("a box is clamped once a frame however many patches arrive", () => {
    const { clamp, document, frames, mutations } = fixture();
    const body = box({ scrollTop: 500 });
    document.selectors[".body"] = body;
    clamp.content(".body");
    clamp.content(".body");
    assert.equal(mutations.length, 1);
    assert.deepEqual(mutations[0].options, { childList: true, subtree: true, characterData: true });
    mutations[0].callback();
    mutations[0].callback();
    mutations[0].callback();
    assert.equal(frames.length, 1);
    assert.equal(body.scrollTop, 500);
    frames.shift()();
    assert.equal(body.scrollTop, 60);
    // The next patch queues a new frame.
    mutations[0].callback();
    assert.equal(frames.length, 1);
});

test("a missing box is not watched", () => {
    const { clamp, mutations } = fixture();
    clamp.content(".absent");
    assert.equal(mutations.length, 0);
});

test("the top is reached at once and again next frame, wherever the box is by then", () => {
    const { clamp, document, frames } = fixture();
    const body = box({ scrollTop: 30 });
    document.selectors[".body"] = body;
    clamp.top(".body");
    assert.equal(body.scrollTop, 0);
    body.scrollTop = 12;
    const replaced = box({ scrollTop: 8 });
    document.selectors[".body"] = replaced;
    frames.shift()();
    assert.equal(replaced.scrollTop, 0);
    delete document.selectors[".body"];
    clamp.top(".body");
    frames.shift()();
});
