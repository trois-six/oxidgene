// The browser's storage, which may be blocked, full or missing: every access
// is guarded, and a refusal reads as nothing stored or a write that did not
// last. `area` is "local" (the device's) or "session" (the tab's).
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneStorage ??= (() => {
    const area = name => (name === "session" ? window.sessionStorage : window.localStorage);

    return {
        get(name, key) {
            try {
                return area(name).getItem(key);
            } catch {
                return null;
            }
        },

        set(name, key, value) {
            try {
                area(name).setItem(key, value);
            } catch {}
        },

        remove(name, key) {
            try {
                area(name).removeItem(key);
            } catch {}
            return null;
        },

        // The languages the reader prefers, best first: the explicit choice
        // (if any), then what the platform reports. Each accessor is guarded
        // (`navigator.languages` is missing on some embedded webviews), so a
        // failure leaves the list shorter rather than aborting detection.
        languages() {
            const preferred = [];
            const stored = this.get("local", "oxidgene-lang");
            if (stored) preferred.push(stored);
            try {
                if (navigator.languages && navigator.languages.length) {
                    preferred.push(...navigator.languages);
                } else if (navigator.language || navigator.userLanguage) {
                    preferred.push(navigator.language || navigator.userLanguage);
                }
            } catch {}
            return preferred;
        },
    };
})();
