import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/components/print.js", import.meta.url), "utf8");
const run = new Function("window", "document", source);

const rect = (left, top, width, height) => ({
    left, top, width, height, right: left + width, bottom: top + height,
});

class Style {
    constructor() { this.properties = new Map(); }
    setProperty(name, value) { this.properties.set(name, value); }
    getPropertyValue(name) { return this.properties.get(name) ?? ""; }
    [Symbol.iterator]() { return this.properties.keys(); }
}

class Node {
    constructor(tag) {
        this.tag = tag;
        this.id = "";
        this.className = "";
        this.textContent = "";
        this.children = [];
        this.parentElement = null;
        this.attrs = new Map();
        this.style = new Style();
    }
    get attributes() { return [...this.attrs].map(([name, value]) => ({ name, value })); }
    get childNodes() { return this.children; }
    setAttribute(name, value) { this.attrs.set(name, String(value)); }
    getAttribute(name) { return this.attrs.get(name) ?? null; }
    removeAttribute(name) { this.attrs.delete(name); }
    appendChild(child) {
        child.parentElement?.children.splice(child.parentElement.children.indexOf(child), 1);
        child.parentElement = this;
        this.children.push(child);
        return child;
    }
    remove() { this.parentElement?.children.splice(this.parentElement.children.indexOf(this), 1); }
    descendants() { return this.children.flatMap(child => [child, ...child.descendants()]); }
    querySelectorAll(selector) {
        const all = this.descendants();
        if (selector === "[id]") return all.filter(node => node.id);
        if (selector === "*") return all;
        if (selector === "svg") return all.filter(node => node.tag === "svg");
        if (selector === ".print-chart") return all.filter(node => node.className.split(" ").includes("print-chart"));
        throw new Error(`unexpected selector ${selector}`);
    }
    cloneNode() {
        const copy = new Node(this.tag);
        copy.id = this.id;
        copy.className = this.className;
        this.attrs.forEach((value, name) => copy.attrs.set(name, value));
        this.children.forEach(child => copy.appendChild(child.cloneNode()));
        return copy;
    }
}

function fixture() {
    const listeners = { window: {}, document: {} };
    const document = {
        body: new Node("body"),
        selectors: {},
        createElement: tag => new Node(tag),
        createElementNS: (namespace, tag) => new Node(tag),
        querySelector: selector => document.selectors[selector] ?? null,
        addEventListener(type, listener) { (listeners.document[type] ??= []).push(listener); },
    };
    document.querySelectorAll = selector => document.body.querySelectorAll(selector);
    const window = {
        printed: 0,
        print() { this.printed += 1; },
        addEventListener(type, listener) { (listeners.window[type] ??= []).push(listener); },
    };
    run(window, document, { document });
    return { print: window.oxidgenePrint, window, document, listeners };
}

// A chart: a viewport holding an svg drawn at `box`, with a viewBox of the
// same size, and a drawn extent `bbox`.
function chart(f, { box = rect(100, 100, 400, 300), viewBox = { x: 0, y: 0, width: 400, height: 300 }, bbox = { x: 20, y: 30, width: 300, height: 200 } } = {}) {
    const viewport = new Node("div");
    viewport.getBoundingClientRect = () => rect(100, 100, 400, 300);
    f.document.selectors[".pedigree-viewport"] = viewport;
    const ancestor = new Node("div");
    ancestor.style.setProperty("--card", "red");
    ancestor.style.setProperty("width", "10px");
    ancestor.appendChild(viewport);
    ancestor.parentElement = f.document.body;
    const svg = new Node("svg");
    svg.setAttribute("class", "chart");
    svg.setAttribute("width", "400");
    svg.setAttribute("style", "display: block");
    svg.getBoundingClientRect = () => box;
    svg.viewBox = { baseVal: viewBox };
    svg.getBBox = () => bbox;
    svg.width = { baseVal: { value: viewBox.width } };
    svg.height = { baseVal: { value: viewBox.height } };
    viewport.appendChild(svg);
    const gradient = new Node("linearGradient");
    gradient.id = "fade";
    const card = new Node("rect");
    card.setAttribute("fill", "url(#fade)");
    card.setAttribute("href", "#fade");
    card.setAttribute("stroke", "url(#missing)");
    svg.appendChild(gradient);
    svg.appendChild(card);
    return { viewport, svg, card, ancestor };
}

test("the object is built once per page", () => {
    const f = fixture();
    assert.ok(f.print.geometry);
});

test("a viewBox comes from the svg, or from its size when it has none", () => {
    const { geometry } = fixture().print;
    const withBox = { viewBox: { baseVal: { x: 1, y: 2, width: 30, height: 40 } } };
    assert.deepEqual(geometry.viewBoxOf(withBox), { x: 1, y: 2, width: 30, height: 40 });
    const empty = { viewBox: { baseVal: { x: 0, y: 0, width: 0, height: 0 } }, width: { baseVal: { value: 7 } }, height: { baseVal: { value: 9 } } };
    assert.deepEqual(geometry.viewBoxOf(empty), { x: 0, y: 0, width: 7, height: 9 });
    const none = { width: { baseVal: { value: 5 } }, height: { baseVal: { value: 6 } } };
    assert.deepEqual(geometry.viewBoxOf(none), { x: 0, y: 0, width: 5, height: 6 });
});

test("the scale is the tighter side, and an area-less box has none", () => {
    const { geometry } = fixture().print;
    const viewBox = { x: 0, y: 0, width: 200, height: 100 };
    assert.equal(geometry.scaleOf(rect(0, 0, 400, 400), viewBox), 2);
    assert.equal(geometry.scaleOf(rect(0, 0, 1000, 100), viewBox), 1);
    assert.equal(geometry.scaleOf(rect(0, 0, 0, 400), viewBox), null);
    assert.equal(geometry.scaleOf(rect(0, 0, 400, 400), { x: 0, y: 0, width: 0, height: 5 }), null);
    // The chart is centred in its box.
    assert.deepEqual(geometry.originOf(rect(10, 20, 1000, 100), viewBox, 1), [410, 20]);
});

test("what the canvas shows is cut to what is drawn, or nothing", () => {
    const { geometry } = fixture().print;
    const toChart = (x, y) => ({ x, y });
    const drawn = { x: 20, y: 30, width: 300, height: 200 };
    assert.deepEqual(geometry.visibleOf(rect(0, 0, 400, 300), 400, toChart, drawn), [20, 30, 320, 230]);
    assert.deepEqual(geometry.visibleOf(rect(100, 50, 100, 100), 150, toChart, drawn), [100, 50, 150, 150]);
    // An axis flipped by the mapping is put right.
    assert.deepEqual(geometry.visibleOf(rect(100, 50, 100, 100), 150, (x, y) => ({ x: -x, y: -y }), { x: -500, y: -500, width: 1000, height: 1000 }), [-150, -150, -100, -50]);
    assert.equal(geometry.visibleOf(rect(500, 0, 100, 100), 600, toChart, drawn), null);
});

test("the chart is on screen when it fits the canvas to within a pixel", () => {
    const { geometry } = fixture().print;
    const canvas = rect(0, 0, 500, 400);
    const drawn = { width: 100, height: 100 };
    assert.equal(geometry.onScreen(canvas, 500, [10, 10], 2, drawn), true);
    assert.equal(geometry.onScreen(canvas, 500, [-1, 10], 2, drawn), true);
    assert.equal(geometry.onScreen(canvas, 500, [-2, 10], 2, drawn), false);
    assert.equal(geometry.onScreen(canvas, 500, [10, 10], 5, drawn), false);
    // The panel's edge is where the canvas ends.
    assert.equal(geometry.onScreen(canvas, 150, [10, 10], 2, drawn), false);
});

test("only Ctrl or Cmd with P alone asks for a print", () => {
    const { geometry } = fixture().print;
    const key = fields => geometry.isPrintKey({ ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, key: "p", ...fields });
    assert.equal(key({ ctrlKey: true }), true);
    assert.equal(key({ metaKey: true, key: "P" }), true);
    assert.equal(key({}), false);
    assert.equal(key({ ctrlKey: true, altKey: true }), false);
    assert.equal(key({ ctrlKey: true, shiftKey: true }), false);
    assert.equal(key({ ctrlKey: true, key: "s" }), false);
    assert.equal(key({ ctrlKey: true, key: undefined }), false);
});

test("the hooks are installed once, and the key presses the page's print button", () => {
    const f = fixture();
    f.print.install();
    f.print.install();
    assert.equal(f.listeners.document.keydown.length, 1);
    assert.equal(f.listeners.window.beforeprint.length, 1);
    const [onKey] = f.listeners.document.keydown;
    const press = fields => ({ ctrlKey: true, key: "p", prevented: false, preventDefault() { this.prevented = true; }, ...fields });
    // A page with no print button leaves the key alone.
    const without = press();
    onKey(without);
    assert.equal(without.prevented, false);
    const button = { clicks: 0, click() { this.clicks += 1; } };
    f.document.selectors[".td-print-btn"] = button;
    const event = press();
    onKey(event);
    assert.equal(event.prevented, true);
    assert.equal(button.clicks, 1);
    onKey(press({ key: "x" }));
    assert.equal(button.clicks, 1);
});

test("printing from the browser's own menu snapshots the chart, and the end drops it", () => {
    const f = fixture();
    chart(f);
    f.print.install();
    f.listeners.window.beforeprint[0]();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 1);
    f.listeners.window.afterprint[0]();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 0);
});

test("the snapshot is the part of the chart on screen, with its own identifiers", () => {
    const f = fixture();
    const { svg, card, ancestor } = chart(f);
    f.print.prepare();
    const [host] = f.document.body.querySelectorAll(".print-chart");
    assert.equal(host.getAttribute("aria-hidden"), "true");
    assert.equal(host.style.getPropertyValue("--card"), "red");
    assert.equal(host.style.getPropertyValue("width"), "", "only custom properties are carried");
    const [copy] = host.children;
    // The canvas, 400 by 300 at 1:1, cut to what is drawn: (20, 30) to (320, 230).
    assert.equal(copy.getAttribute("viewBox"), "20 30 300 200");
    assert.equal(copy.getAttribute("preserveAspectRatio"), "xMidYMin meet");
    for (const name of ["width", "height", "style"]) assert.equal(copy.getAttribute(name), null);
    assert.equal(copy.getAttribute("class"), "chart");
    const [gradient, rectangle] = copy.children;
    assert.equal(gradient.id, "print-fade");
    assert.equal(rectangle.getAttribute("fill"), "url(#print-fade)");
    assert.equal(rectangle.getAttribute("href"), "#print-fade");
    assert.equal(rectangle.getAttribute("stroke"), "url(#missing)", "a reference to nothing is left alone");
    // The original is untouched.
    assert.equal(svg.children[0].id, "fade");
    assert.equal(card.getAttribute("fill"), "url(#fade)");
    assert.equal(ancestor.style.getPropertyValue("--card"), "red");
    // A second snapshot replaces the first.
    f.print.prepare();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 1);
});

test("the events panel's room is left out of the snapshot", () => {
    const f = fixture();
    chart(f);
    f.document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = { getBoundingClientRect: () => rect(300, 100, 200, 300) };
    f.print.prepare();
    const [copy] = f.document.body.querySelectorAll(".print-chart")[0].children;
    assert.equal(copy.getAttribute("viewBox"), "20 30 180 200");
});

test("a page laid out for paper keeps the snapshot taken before", () => {
    const f = fixture();
    const { viewport } = chart(f);
    f.print.prepare();
    const [kept] = f.document.body.querySelectorAll(".print-chart");
    viewport.getBoundingClientRect = () => rect(0, 0, 0, 0);
    f.print.prepare();
    assert.equal(f.document.body.querySelectorAll(".print-chart")[0], kept);
});

test("a page with no chart drops any snapshot, and a chart off the canvas makes none", () => {
    const f = fixture();
    f.document.body.appendChild(Object.assign(new Node("div"), { className: "print-chart" }));
    f.print.prepare();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 0);

    const g = fixture();
    chart(g, { bbox: { x: 1000, y: 1000, width: 10, height: 10 } });
    g.print.prepare();
    assert.equal(g.document.body.querySelectorAll(".print-chart").length, 0);

    const h = fixture();
    chart(h, { box: rect(0, 0, 0, 0) });
    h.print.prepare();
    assert.equal(h.document.body.querySelectorAll(".print-chart").length, 0);
});

test("the chart is the largest svg of the canvas", () => {
    const f = fixture();
    const { viewport } = chart(f);
    const small = new Node("svg");
    small.getBoundingClientRect = () => rect(0, 0, 10, 10);
    viewport.appendChild(small);
    assert.equal(f.print.measure()[2], 300, "the large svg's extent");
});

test("the chart is measured with its extent, its zoom and whether it all shows", () => {
    const f = fixture();
    chart(f);
    assert.deepEqual(f.print.measure(), [20, 30, 300, 200, 1, true]);
    // The events panel covers its right part.
    f.document.selectors[".ev-panel:not(.ev-panel-collapsed)"] = { getBoundingClientRect: () => rect(300, 100, 200, 300) };
    assert.equal(f.print.measure()[5], false);
});

test("a page with no chart measures as nothing", () => {
    const f = fixture();
    assert.equal(f.print.measure(), null);
    chart(f, { box: rect(0, 0, 0, 0) });
    assert.equal(f.print.measure(), null);
});

const plan = {
    width_mm: 190,
    height_mm: 270,
    tiles: [
        { caption: "1/2", view_box: [0, 0, 100, 150], guide_x: 90, guide_y: null },
        { caption: "2/2", view_box: [90, 0, 100, 150], guide_x: null, guide_y: 140 },
    ],
};

test("a sheet is drawn per tile, with its guides and caption, from one hidden copy", () => {
    const f = fixture();
    chart(f);
    const title = Object.assign(new Node("div"), { textContent: " Tree A " });
    f.document.selectors[".print-header-title"] = title;
    f.document.selectors[".print-header-tree"] = Object.assign(new Node("div"), { textContent: "  " });
    assert.equal(f.print.tiles(plan), 2);
    const [host] = f.document.body.querySelectorAll(".print-chart");
    assert.equal(host.className, "print-chart print-tiles");
    const [holder, first, second] = host.children;
    assert.equal(holder.getAttribute("class"), "chart print-tiles-source");
    const group = holder.children[0].children[0];
    assert.equal(group.id, "print-tiles-chart");
    assert.equal(group.children[0].id, "print-fade", "the copy's identifiers are its own");
    assert.equal(first.className, "print-tile");
    assert.equal(first.children[0].textContent, "Tree A — 1/2");
    const [part] = first.children.slice(1);
    assert.equal(part.getAttribute("viewBox"), "0 0 100 150");
    assert.equal(part.getAttribute("preserveAspectRatio"), "xMinYMin meet");
    assert.equal(part.style.width, "190mm");
    assert.equal(part.style.height, "270mm");
    const [use, ...guides] = part.children;
    assert.equal(use.getAttribute("href"), "#print-tiles-chart");
    assert.deepEqual(guides.map(line => ["x1", "y1", "x2", "y2"].map(name => line.getAttribute(name))), [["90", "0", "90", "150"]]);
    assert.equal(guides[0].getAttribute("class"), "print-tile-guide");
    const secondGuides = second.children[1].children.slice(1);
    assert.deepEqual(secondGuides.map(line => ["x1", "y1", "x2", "y2"].map(name => line.getAttribute(name))), [["90", "140", "190", "140"]]);
});

test("a sheet's caption stands alone when the page has no heading", () => {
    const f = fixture();
    chart(f);
    f.print.tiles({ ...plan, tiles: [plan.tiles[0]] });
    const sheet = f.document.body.querySelectorAll(".print-chart")[0].children[1];
    assert.equal(sheet.children[0].textContent, "1/2");
});

test("a multi-sheet print is the one that prints until dropped; without a chart there are no sheets", () => {
    const f = fixture();
    assert.equal(f.print.tiles(plan), 0);
    chart(f);
    f.print.tiles(plan);
    const [tiled] = f.document.body.querySelectorAll(".print-chart");
    f.print.prepare();
    assert.equal(f.document.body.querySelectorAll(".print-chart")[0], tiled);
    f.print.drop();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 0);
    f.print.prepare();
    assert.equal(f.document.body.querySelectorAll(".print-chart").length, 1);
});

test("the print dialog is opened", () => {
    const f = fixture();
    assert.equal(f.print.print(), true);
    assert.equal(f.window.printed, 1);
});
