import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../src/browser/storage.js", import.meta.url), "utf8");
const run = new Function("window", "navigator", source);

function store(refusing = false) {
    const items = new Map();
    const refuse = () => { if (refusing) throw new Error("blocked"); };
    return {
        items,
        getItem: key => { refuse(); return items.has(key) ? items.get(key) : null; },
        setItem: (key, value) => { refuse(); items.set(key, String(value)); },
        removeItem: key => { refuse(); items.delete(key); },
    };
}

function fixture({ navigator = {}, refusing = false } = {}) {
    const window = { localStorage: store(refusing), sessionStorage: store(refusing) };
    run(window, navigator);
    return { storage: window.oxidgeneStorage, window };
}

test("a value is kept in the area asked for, and only there", () => {
    const { storage, window } = fixture();
    assert.equal(storage.get("local", "k"), null);
    storage.set("local", "k", "device");
    storage.set("session", "k", "tab");
    assert.equal(storage.get("local", "k"), "device");
    assert.equal(storage.get("session", "k"), "tab");
    assert.equal(window.localStorage.items.get("k"), "device");
});

test("a removal forgets the entry and answers null", () => {
    const { storage } = fixture();
    storage.set("session", "k", "tab");
    assert.equal(storage.remove("session", "k"), null);
    assert.equal(storage.get("session", "k"), null);
});

test("blocked storage reads as nothing stored and refuses silently", () => {
    const { storage } = fixture({ refusing: true });
    assert.equal(storage.get("local", "k"), null);
    storage.set("local", "k", "v");
    assert.equal(storage.remove("session", "k"), null);
});

test("the stored language comes before the platform's list", () => {
    const { storage } = fixture({ navigator: { languages: ["fr-FR", "en"] } });
    storage.set("local", "oxidgene-lang", "de");
    assert.deepEqual(storage.languages(), ["de", "fr-FR", "en"]);
});

test("a single language stands in for a missing list, the older property last", () => {
    assert.deepEqual(fixture({ navigator: { languages: [], language: "it" } }).storage.languages(), ["it"]);
    assert.deepEqual(fixture({ navigator: { userLanguage: "pl" } }).storage.languages(), ["pl"]);
    assert.deepEqual(fixture({ navigator: {} }).storage.languages(), []);
});

test("an unreadable navigator or storage leaves the list shorter, not broken", () => {
    const navigator = { get languages() { throw new Error("no"); } };
    assert.deepEqual(fixture({ navigator }).storage.languages(), []);
    const { storage } = fixture({ navigator: { languages: ["nl"] }, refusing: true });
    assert.deepEqual(storage.languages(), ["nl"]);
});
