// What the interface asks of the page it runs in: moving the focus, scrolling,
// measuring, waiting for a frame or for the tab to be shown. Each helper is
// one question Rust cannot answer by itself, with its values handed over as
// JSON (page.rs); the helpers never carry application state.
//
// Evaluated before each call; the object is built once per page.
window.oxidgenePage ??= (() => {
    const frame = () => new Promise(requestAnimationFrame);
    const byId = id => document.getElementById(id);

    // How long `reveal` waits for a row that has not rendered yet, and for
    // the render that may replace it.
    const REVEAL_RETRY_MS = 50;
    const REVEAL_RETRIES = 100;
    const REVEAL_PASS_MS = 250;
    const REVEAL_PASSES = 3;

    // Whether the document holds the focus itself: nothing in it has it.
    const focusLost = () => !document.activeElement || document.activeElement === document.body;

    // The element the picker or menu that is open took the focus from.
    let opener = null;

    return {
        // --- Focus ------------------------------------------------------
        focus(selector) {
            document.querySelector(selector)?.focus();
        },

        focusId(id) {
            byId(id)?.focus();
        },

        // A dispatched click rather than `click()`, which an SVG element
        // lacks: the chart's own menu trigger is one.
        click(selector) {
            document.querySelector(selector)?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
        },

        // Enter advances to the next field of the modal whose class is
        // `modalClass`, so a modal embedded in another walks its own list.
        focusNextField(modalClass) {
            const active = document.activeElement;
            if (!active || active.tagName !== "INPUT" || active.type === "button" || active.type === "submit") return;
            const modal = active.closest("." + modalClass);
            if (!modal) return;
            const fields = [...modal.querySelectorAll(
                "input:not([type=button]):not([type=submit]),select,textarea",
            )];
            const at = fields.indexOf(active);
            if (at >= 0 && at < fields.length - 1) fields[at + 1].focus();
        },

        rememberOpener() {
            opener = document.activeElement;
        },

        restoreOpener() {
            const taken = opener;
            opener = null;
            if (taken && typeof taken.focus === "function") taken.focus();
        },

        // Scrolls the row into view and focuses it. The row may render a
        // moment after the data it waits for, so this retries for a few
        // seconds before it gives up. The row may also be rendered again by
        // the change that revealed it, which takes the focus with the old
        // element: a few passes after the first one focus it again, but only
        // when the focus has been lost to the document, so a focus the reader
        // moved stays where it is.
        reveal(id) {
            const pass = (retries, passes) => {
                const row = byId(id);
                if (!row) {
                    if (retries > 0) setTimeout(() => pass(retries - 1, passes), REVEAL_RETRY_MS);
                    return;
                }
                if (passes === undefined || focusLost()) {
                    row.scrollIntoView({ block: "center" });
                    row.focus();
                }
                if (passes === undefined) {
                    setTimeout(() => pass(0, REVEAL_PASSES), REVEAL_PASS_MS);
                } else if (passes > 0) {
                    setTimeout(() => pass(0, passes - 1), REVEAL_PASS_MS);
                }
            };
            pass(REVEAL_RETRIES, undefined);
        },

        // Sets the field's text, when it still reads what it did.
        rewrite(id, was, text) {
            const field = byId(id);
            if (field && field.value === was) field.value = text;
        },

        // --- Scrolling --------------------------------------------------
        scrollIntoView(id) {
            byId(id)?.scrollIntoView({ block: "nearest" });
        },

        scrollContentToTop() {
            document.querySelector(".sub-page-content")?.scrollTo({ top: 0, behavior: "instant" });
        },

        // The settings page's content, once the new section is drawn.
        scrollSettingsToTop() {
            requestAnimationFrame(() => {
                const content = document.querySelector(".settings-layout")?.closest(".sub-page-content");
                if (content) content.scrollTop = 0;
            });
        },

        // --- Measuring --------------------------------------------------
        windowWidth() {
            return window.innerWidth || document.documentElement.clientWidth || 1024;
        },

        windowSize() {
            return [window.innerWidth, window.innerHeight];
        },

        // The bottom right corner of what holds the focus.
        focusedCorner() {
            const box = document.activeElement?.getBoundingClientRect();
            return box ? [box.right, box.bottom] : null;
        },

        // Where the menu of the row may open, `[x, y]`: beside the row. Null
        // when neither the row nor one of its controls holds the focus, so a
        // key pressed outside the row does not open its menu.
        rowAnchor(id) {
            const row = byId(id);
            if (!(row && row.contains(document.activeElement))) return null;
            const rect = row.getBoundingClientRect();
            return [rect.left + 24, rect.bottom];
        },

        // Where the menu `surface` may lie, `[left, top, width, height]` in
        // client coordinates: the client area (scrollbars left out) of the
        // nearest box around it that scrolls vertically, within the window's
        // client area.
        visibleArea(surface) {
            const menu = [...document.querySelectorAll("[data-menu-surface]")]
                .find(candidate => candidate.getAttribute("data-menu-surface") === surface);
            const doc = document.documentElement;
            let [l, t, r, b] = [0, 0, doc.clientWidth, doc.clientHeight];
            for (let box = menu && menu.parentElement; box && box !== document.body; box = box.parentElement) {
                const style = getComputedStyle(box);
                // A box with a scrollbar of its own: the menu must clear it.
                if (/(auto|scroll)/.test(style.overflowY) && box.scrollHeight > box.clientHeight) {
                    const rect = box.getBoundingClientRect();
                    const left = rect.left + box.clientLeft;
                    const top = rect.top + box.clientTop;
                    l = Math.max(l, left);
                    t = Math.max(t, top);
                    r = Math.min(r, left + box.clientWidth);
                    b = Math.min(b, top + box.clientHeight);
                    break;
                }
            }
            return [l, t, r - l, b - t];
        },

        // The size of the picture `id`, `[width, height]`, or null when
        // there is no such element.
        naturalSize(id) {
            const image = byId(id);
            return image ? [image.naturalWidth, image.naturalHeight] : null;
        },

        // --- Waiting ----------------------------------------------------
        // Resolves after `count` frames.
        async frames(count) {
            for (let index = 0; index < count; index += 1) await frame();
            return true;
        },

        // Resolves once the page is shown: a hidden tab keeps no request open.
        async whenShown() {
            if (document.hidden) {
                await new Promise(resolve => {
                    const shown = () => {
                        if (!document.hidden) {
                            document.removeEventListener("visibilitychange", shown);
                            resolve();
                        }
                    };
                    document.addEventListener("visibilitychange", shown);
                });
            }
            return true;
        },

        // --- The page and the system ------------------------------------
        setLanguage(code) {
            document.documentElement.lang = code;
        },

        async fetchText(address) {
            const response = await fetch(address);
            if (!response.ok) throw new Error("status " + response.status);
            return await response.text();
        },

        // Whether the system clipboard took the text: an insecure context or
        // a denied permission refuses the write.
        async copy(text) {
            try {
                await navigator.clipboard.writeText(text);
                return true;
            } catch {
                return false;
            }
        },
    };
})();
