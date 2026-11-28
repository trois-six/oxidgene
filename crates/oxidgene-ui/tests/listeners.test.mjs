import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const wheel = new AsyncFunction(
    "document", "dioxus", "id", "prevent",
    await readFile(new URL("../src/listeners.js", import.meta.url), "utf8"),
);
const connectivity = new AsyncFunction(
    "window", "dioxus",
    await readFile(new URL("../src/components/connectivity.js", import.meta.url), "utf8"),
);

function target() {
    const listeners = [];
    return {
        listeners,
        addEventListener(type, listener, options) { listeners.push({ type, listener, options }); },
    };
}

function turn(extra = {}) {
    return {
        deltaMode: 0, deltaY: 120, clientX: 5, clientY: 7,
        defaultPrevented: false,
        preventDefault() { this.defaultPrevented = true; },
        ...extra,
    };
}

test("a wheel turn is sent with its mode, delta and position", () => {
    const element = target();
    const sent = [];
    wheel({ getElementById: id => (id === "stage" ? element : null) }, { send: m => sent.push(m) }, "stage", false);
    assert.equal(element.listeners.length, 1);
    const [{ type, listener, options }] = element.listeners;
    assert.equal(type, "wheel");
    const event = turn({ deltaMode: 1 });
    listener(event);
    assert.deepEqual(sent, [[1, 120, 5, 7]]);
    // Not asked to prevent the scroll: the listener is passive, and leaves the turn alone.
    assert.deepEqual(options, { passive: true });
    assert.equal(event.defaultPrevented, false);
});

test("a turn that must not scroll the page is prevented, by an active listener", () => {
    const element = target();
    const sent = [];
    wheel({ getElementById: () => element }, { send: m => sent.push(m) }, "stage", true);
    const [{ listener, options }] = element.listeners;
    const event = turn();
    listener(event);
    assert.equal(event.defaultPrevented, true);
    assert.deepEqual(options, { passive: false });
    assert.equal(sent.length, 1);
});

test("a missing element listens to nothing, and the script never ends", async () => {
    let ended = false;
    wheel({ getElementById: () => null }, { send() {} }, "gone", false).then(() => { ended = true; });
    await new Promise(resolve => setTimeout(resolve, 5));
    assert.equal(ended, false);
});

test("the network coming and going is reported as true and false", () => {
    const window = target();
    const sent = [];
    connectivity(window, { send: m => sent.push(m) });
    const byType = Object.fromEntries(window.listeners.map(entry => [entry.type, entry.listener]));
    byType.offline();
    byType.online();
    assert.deepEqual(sent, [false, true]);
    assert.deepEqual(Object.keys(byType).sort(), ["offline", "online"]);
});
