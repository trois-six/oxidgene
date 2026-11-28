import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/pages/home_fold.js", import.meta.url), "utf8");
const run = new Function("window", "document", "ResizeObserver", source);

function fixture() {
    const observers = [];
    class ResizeObserver {
        constructor(callback) {
            this.callback = callback;
            this.observed = [];
            this.disconnected = 0;
            observers.push(this);
        }
        observe(node) { this.observed.push(node); }
        disconnect() { this.disconnected += 1; }
    }
    const document = { selectors: {} };
    document.querySelector = selector => document.selectors[selector] ?? null;
    const window = {};
    run(window, document, ResizeObserver);
    return { fold: window.oxidgeneHomeFold, document, observers };
}

function page({ clientHeight = 600, card = null } = {}) {
    const main = {};
    const element = {
        isConnected: true,
        clientHeight,
        attributes: new Set(),
        querySelector: selector => ({ ".home-main": main, "[data-create-tree]": card }[selector] ?? null),
        toggleAttribute(name, force) { force ? this.attributes.add(name) : this.attributes.delete(name); },
    };
    return { element, main };
}

// A card `top` pixels down the page, `height` tall, inside one wrapper.
function cardAt(root, top, height, wrapperTop = 0) {
    const wrapper = { offsetTop: wrapperTop, offsetParent: root };
    return { offsetHeight: height, offsetTop: top, offsetParent: wrapper };
}

test("the page and its content are observed", () => {
    const { fold, document, observers } = fixture();
    const { element, main } = page();
    document.selectors[".home-page"] = element;
    fold.watch();
    assert.equal(observers.length, 1);
    assert.deepEqual(observers[0].observed, [element, main]);
});

test("a page without its content, or none at all, observes nothing", () => {
    const { fold, document, observers } = fixture();
    fold.watch();
    document.selectors[".home-page"] = { querySelector: () => null };
    fold.watch();
    assert.equal(observers.length, 0);
});

test("the attribute is set while the card's bottom is within the page", () => {
    const { fold, document, observers } = fixture();
    const { element } = page({ clientHeight: 600 });
    // The card's offsets add up with its wrapper's, up to the page: 200 + 100 + 50.
    const card = cardAt(element, 100, 200, 50);
    element.querySelector = selector => (selector === ".home-main" ? {} : card);
    document.selectors[".home-page"] = element;
    fold.watch();
    observers[0].callback();
    assert.ok(element.attributes.has("data-create-in-view"));
    element.clientHeight = 300;
    observers[0].callback();
    assert.ok(!element.attributes.has("data-create-in-view"));
    // Exactly at the edge still counts as in view.
    element.clientHeight = 350;
    observers[0].callback();
    assert.ok(element.attributes.has("data-create-in-view"));
});

test("a page with no card is never in view", () => {
    const { fold, document, observers } = fixture();
    const { element } = page({ card: null });
    element.attributes.add("data-create-in-view");
    document.selectors[".home-page"] = element;
    fold.watch();
    observers[0].callback();
    assert.ok(!element.attributes.has("data-create-in-view"));
});

test("an observer lets go once its page left the document, and when the next page starts its own", () => {
    const { fold, document, observers } = fixture();
    const first = page();
    document.selectors[".home-page"] = first.element;
    fold.watch();
    first.element.isConnected = false;
    observers[0].callback();
    assert.equal(observers[0].disconnected, 1);

    const second = page();
    document.selectors[".home-page"] = second.element;
    fold.watch();
    const third = page();
    document.selectors[".home-page"] = third.element;
    fold.watch();
    assert.equal(observers[1].disconnected, 1);
    assert.equal(observers[2].disconnected, 0);
});
