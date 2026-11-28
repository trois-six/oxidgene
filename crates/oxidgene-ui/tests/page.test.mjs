import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/browser/page.js", import.meta.url), "utf8");
const run = new Function(
    "window", "document", "requestAnimationFrame", "setTimeout", "MouseEvent",
    "getComputedStyle", "navigator", "fetch", source,
);

class MouseEvent {
    constructor(type, init) { Object.assign(this, { type }, init); }
}

function element(name, extra = {}) {
    return {
        name,
        tagName: "DIV",
        type: "",
        value: "",
        parentElement: null,
        focused: 0,
        scrolled: [],
        events: [],
        focus() { this.focused += 1; document.activeElement = this; },
        scrollIntoView(options) { this.scrolled.push(options); },
        dispatchEvent(event) { this.events.push(event); },
        contains(other) { return other === this || (this.children ?? []).includes(other); },
        ...extra,
    };
}

let document;

function fixture({ navigator = {}, fetch } = {}) {
    const frames = [];
    const timers = [];
    document = {
        body: { name: "body" },
        activeElement: null,
        hidden: false,
        elements: {},
        selectors: {},
        documentElement: { clientWidth: 0, clientHeight: 0 },
        listeners: {},
        getElementById: id => document.elements[id] ?? null,
        querySelector: selector => document.selectors[selector] ?? null,
        querySelectorAll: selector => document.lists?.[selector] ?? [],
        addEventListener(type, listener) { (document.listeners[type] ??= []).push(listener); },
        removeEventListener(type, listener) {
            document.listeners[type] = (document.listeners[type] ?? []).filter(l => l !== listener);
        },
    };
    document.activeElement = document.body;
    const window = { innerWidth: 0, innerHeight: 0 };
    const styles = new Map();
    run(
        window, document, callback => frames.push(callback),
        (callback, delay) => timers.push({ callback, delay }),
        MouseEvent, node => styles.get(node) ?? { overflowY: "visible" }, navigator, fetch,
    );
    const tick = () => {
        const due = timers.splice(0);
        due.forEach(timer => timer.callback());
        return due.map(timer => timer.delay);
    };
    return { page: window.oxidgenePage, window, frames, timers, tick, styles };
}

test("the object is built once per page", () => {
    const { window } = fixture();
    const first = window.oxidgenePage;
    assert.ok(first);
    assert.equal(first, window.oxidgenePage);
});

test("a click is dispatched as a bubbling event, which an SVG element accepts", () => {
    const { page } = fixture();
    const trigger = element("trigger");
    document.selectors[".menu-trigger"] = trigger;
    page.click(".menu-trigger");
    assert.deepEqual(trigger.events.map(event => [event.type, event.bubbles]), [["click", true]]);
    page.click(".missing");
});

test("focus moves to a matching element and a missing one is ignored", () => {
    const { page } = fixture();
    const target = element("target");
    document.selectors["#menu .item"] = target;
    document.elements.row = target;
    page.focus("#menu .item");
    page.focusId("row");
    assert.equal(target.focused, 2);
    page.focus(".missing");
    page.focusId("missing");
});

function form() {
    const modal = element("modal");
    const fields = ["a", "b", "c"].map(name => element(name, { tagName: "INPUT", type: "text" }));
    modal.querySelectorAll = () => fields;
    fields.forEach(field => { field.closest = selector => (selector === ".person-form" ? modal : null); });
    return { modal, fields };
}

test("Enter advances to the next field of the modal", () => {
    const { page } = fixture();
    const { fields } = form();
    document.activeElement = fields[0];
    page.focusNextField("person-form");
    assert.equal(document.activeElement, fields[1]);
    page.focusNextField("person-form");
    assert.equal(document.activeElement, fields[2]);
    // The last field has no next one.
    page.focusNextField("person-form");
    assert.equal(document.activeElement, fields[2]);
});

test("Enter leaves buttons, other elements and a field of another modal alone", () => {
    const { page } = fixture();
    const { fields } = form();
    for (const type of ["button", "submit"]) {
        fields[0].type = type;
        document.activeElement = fields[0];
        page.focusNextField("person-form");
        assert.equal(document.activeElement, fields[0]);
    }
    fields[0].type = "text";
    page.focusNextField("union-form");
    assert.equal(document.activeElement, fields[0]);
    document.activeElement = element("div");
    page.focusNextField("person-form");
    assert.equal(fields[1].focused, 0);
    document.activeElement = null;
    page.focusNextField("person-form");
});

test("the opener is given the focus back once, if it can take it", () => {
    const { page } = fixture();
    const opener = element("opener");
    document.activeElement = opener;
    page.rememberOpener();
    document.activeElement = element("picker-input");
    page.restoreOpener();
    assert.equal(opener.focused, 1);
    page.restoreOpener();
    assert.equal(opener.focused, 1);
    document.activeElement = { name: "no-focus-method" };
    page.rememberOpener();
    page.restoreOpener();
});

test("reveal scrolls the row to the centre, focuses it and settles", () => {
    const { page, tick } = fixture();
    const row = element("row");
    document.elements.row = row;
    page.reveal("row");
    assert.deepEqual(row.scrolled, [{ block: "center" }]);
    assert.equal(row.focused, 1);
    // Three more passes follow; the focus is still there, so nothing moves.
    assert.deepEqual(tick(), [250]);
    assert.equal(row.focused, 1);
    for (let pass = 0; pass < 3; pass += 1) tick();
    assert.equal(row.focused, 1);
    assert.deepEqual(tick(), []);
});

test("reveal focuses a re-rendered row again only while the focus is lost", () => {
    const { page, tick } = fixture();
    const row = element("row");
    document.elements.row = row;
    page.reveal("row");
    document.activeElement = document.body;
    tick();
    assert.equal(row.focused, 2);
    // A reader who moved the focus keeps it where it is.
    const other = element("other");
    document.activeElement = other;
    tick();
    assert.equal(row.focused, 2);
    assert.equal(document.activeElement, other);
    document.activeElement = null;
    tick();
    assert.equal(row.focused, 3);
});

test("reveal waits for a row that renders late, and gives up after a hundred tries", () => {
    const { page, tick, timers } = fixture();
    page.reveal("late");
    assert.deepEqual(timers.map(timer => timer.delay), [50]);
    tick();
    const row = element("row");
    document.elements.late = row;
    tick();
    assert.equal(row.focused, 1);

    const never = fixture();
    never.page.reveal("never");
    let tries = 0;
    while (never.timers.length) {
        never.tick();
        tries += 1;
    }
    assert.equal(tries, 100);
});

test("a rewrite lands only on a field that still reads what it did", () => {
    const { page } = fixture();
    const field = element("field", { value: "name_a" });
    document.elements.field = field;
    page.rewrite("field", "name_a", "NAME_A");
    assert.equal(field.value, "NAME_A");
    page.rewrite("field", "name_a", "other");
    assert.equal(field.value, "NAME_A");
    page.rewrite("missing", "a", "b");
});

test("scrolling reaches the option, the content and the settings page", () => {
    const { page, frames } = fixture();
    const option = element("option");
    document.elements.option = option;
    page.scrollIntoView("option");
    assert.deepEqual(option.scrolled, [{ block: "nearest" }]);
    page.scrollIntoView("missing");

    const content = element("content", { scrollTop: 90, scrollTo(options) { this.to = options; } });
    document.selectors[".sub-page-content"] = content;
    page.scrollContentToTop();
    assert.deepEqual(content.to, { top: 0, behavior: "instant" });

    document.selectors[".settings-layout"] = { closest: selector => (selector === ".sub-page-content" ? content : null) };
    page.scrollSettingsToTop();
    assert.equal(content.scrollTop, 90);
    frames.shift()();
    assert.equal(content.scrollTop, 0);
});

test("the window width falls back from the window to the document to a default", () => {
    const { page, window } = fixture();
    assert.equal(page.windowWidth(), 1024);
    document.documentElement.clientWidth = 800;
    assert.equal(page.windowWidth(), 800);
    window.innerWidth = 1280;
    window.innerHeight = 720;
    assert.equal(page.windowWidth(), 1280);
    assert.deepEqual(page.windowSize(), [1280, 720]);
});

test("the focused corner and the picture size answer null for what is absent", () => {
    const { page } = fixture();
    document.activeElement = null;
    assert.equal(page.focusedCorner(), null);
    document.activeElement = element("field", { getBoundingClientRect: () => ({ right: 40, bottom: 12 }) });
    assert.deepEqual(page.focusedCorner(), [40, 12]);

    assert.equal(page.naturalSize("missing"), null);
    document.elements.photo = { naturalWidth: 600, naturalHeight: 400 };
    assert.deepEqual(page.naturalSize("photo"), [600, 400]);
});

test("a row anchors its menu beside it only while it holds the focus", () => {
    const { page } = fixture();
    const control = element("control");
    const row = element("row", {
        children: [control],
        getBoundingClientRect: () => ({ left: 10, bottom: 80 }),
    });
    document.elements.row = row;
    assert.equal(page.rowAnchor("row"), null);
    document.activeElement = control;
    assert.deepEqual(page.rowAnchor("row"), [34, 80]);
    assert.equal(page.rowAnchor("missing"), null);
});

test("a menu may use the client area of the window when nothing around it scrolls", () => {
    const { page } = fixture();
    document.documentElement.clientWidth = 1000;
    document.documentElement.clientHeight = 700;
    const menu = element("menu", { getAttribute: () => "m1", parentElement: document.body });
    document.lists = { "[data-menu-surface]": [menu] };
    assert.deepEqual(page.visibleArea("m1"), [0, 0, 1000, 700]);
    // A surface that is not on the page.
    assert.deepEqual(page.visibleArea("m2"), [0, 0, 1000, 700]);
});

test("a menu clears the scrollbar of the nearest box that scrolls vertically", () => {
    const { page, styles } = fixture();
    document.documentElement.clientWidth = 1000;
    document.documentElement.clientHeight = 700;
    const outer = element("outer", {
        parentElement: document.body,
        scrollHeight: 5000, clientHeight: 100,
        getBoundingClientRect: () => ({ left: 0, top: 0 }),
        clientLeft: 0, clientTop: 0, clientWidth: 10,
    });
    const scroller = element("scroller", {
        parentElement: outer,
        scrollHeight: 2000, clientHeight: 400, clientWidth: 380,
        clientLeft: 1, clientTop: 2,
        getBoundingClientRect: () => ({ left: 100, top: 50 }),
    });
    const flat = element("flat", { parentElement: scroller, scrollHeight: 10, clientHeight: 10 });
    const menu = element("menu", { getAttribute: () => "m1", parentElement: flat });
    document.lists = { "[data-menu-surface]": [menu] };
    styles.set(scroller, { overflowY: "auto" });
    styles.set(outer, { overflowY: "scroll" });
    styles.set(flat, { overflowY: "auto" });
    // The first scrolling box is the one used: `flat` does not overflow.
    assert.deepEqual(page.visibleArea("m1"), [101, 52, 380, 400]);
    // A box that scrolls but does not overflow is passed over.
    scroller.scrollHeight = 400;
    assert.deepEqual(page.visibleArea("m1"), [0, 0, 10, 100]);
});

test("frames resolves after the frames asked for", async () => {
    const { page, frames } = fixture();
    let done = false;
    const waiting = page.frames(2).then(value => { done = value; });
    frames.shift()();
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(done, false);
    frames.shift()();
    await waiting;
    assert.equal(done, true);
    assert.equal(await fixture().page.frames(0), true);
});

test("whenShown resolves at once for a shown page, and on the event for a hidden one", async () => {
    const { page } = fixture();
    assert.equal(await page.whenShown(), true);

    document.hidden = true;
    let resolved = false;
    const waiting = page.whenShown().then(() => { resolved = true; });
    await Promise.resolve();
    const [listener] = document.listeners.visibilitychange;
    listener();
    await Promise.resolve();
    assert.equal(resolved, false, "still hidden");
    document.hidden = false;
    listener();
    await waiting;
    assert.equal(resolved, true);
    assert.deepEqual(document.listeners.visibilitychange, []);
});

test("the document's language is set", () => {
    const { page } = fixture();
    page.setLanguage("fr");
    assert.equal(document.documentElement.lang, "fr");
});

test("fetchText answers the body, and an error status is thrown", async () => {
    const { page } = fixture({
        fetch: async address => (address === "/ok"
            ? { ok: true, text: async () => "body" }
            : { ok: false, status: 404 }),
    });
    assert.equal(await page.fetchText("/ok"), "body");
    await assert.rejects(page.fetchText("/gone"), /status 404/);
});

test("copy tells whether the clipboard took the text", async () => {
    const written = [];
    const accepting = fixture({
        navigator: { clipboard: { writeText: async text => { written.push(text); } } },
    });
    assert.equal(await accepting.page.copy("x"), true);
    assert.deepEqual(written, ["x"]);
    const refusing = fixture({
        navigator: { clipboard: { writeText: async () => { throw new Error("denied"); } } },
    });
    assert.equal(await refusing.page.copy("x"), false);
    assert.equal(await fixture({ navigator: {} }).page.copy("x"), false);
});
