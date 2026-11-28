// The width of the events panel beside the pedigree: restored as the reader
// left it, dragged or stepped with the keyboard, and kept as a ratio of the
// room beside the sidebar so it follows later window resizes
// (components/pedigree_chart/event_panel.rs).
//
// Every call is given `config`, the panel's limits and storage keys, which
// Rust owns: `min` and `max` (pixels), `ratio` (the share of the room the
// panel may take), `collapseWidth` (the window width at or under which the
// panel is a drawer, not resized), `ratioKey` and `manualKey`.
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneEventPanel ??= (() => {
    // The sidebar's width when it is not drawn yet.
    const SIDEBAR_FALLBACK = 46;
    // How long to wait for the panel's own width transition to end.
    const TRANSITION_TIMEOUT_MS = 250;
    const GUARD_ID = "oxidgene-panel-restore-guard";
    const frame = () => new Promise(requestAnimationFrame);

    const read = key => {
        try {
            return window.localStorage.getItem(key);
        } catch {
            return null;
        }
    };
    const write = (key, value) => {
        try {
            window.localStorage.setItem(key, value);
        } catch {}
    };

    // The width as a ratio of the room beside the sidebar: it follows the
    // window, not the pixels it was set at.
    const setWidth = (ratio, sidebarWidth) => {
        document.documentElement.style.setProperty(
            "--evw",
            `calc(${ratio * 100}% - ${ratio * sidebarWidth}px)`,
        );
    };

    // What the panel's resizing works from, or null when there is nothing to
    // resize: no open panel, or a window where it is a drawer.
    const measure = config => {
        const outer = document.querySelector(".pedigree-outer");
        const panel = document.querySelector(".ev-panel:not(.ev-panel-collapsed)");
        if (!outer || !panel || window.innerWidth <= config.collapseWidth) return null;
        const sidebarWidth = outer.querySelector(":scope > .isb")?.getBoundingClientRect().width
            || SIDEBAR_FALLBACK;
        const availableWidth = Math.max(1, outer.getBoundingClientRect().width - sidebarWidth);
        const maxWidth = Math.max(config.min, Math.min(config.max, availableWidth * config.ratio));
        return { outer, panel, sidebarWidth, availableWidth, maxWidth };
    };

    // Keeps `width` as the panel's: applied as a ratio, stored, announced to
    // assistive technology, and the chart asked to fit the room left.
    const commit = (config, sizes, width) => {
        const ratio = width / sizes.availableWidth;
        setWidth(ratio, sizes.sidebarWidth);
        write(config.ratioKey, String(ratio));
        document.querySelector(".evp-resize-handle")?.setAttribute("aria-valuenow", String(Math.round(width)));
        document.querySelector(".pedigree-resize-fit-trigger")?.click();
    };

    return {
        // Reapplies the stored width without the width transition, which is
        // switched off until `settle`. Answers `[collapsed by hand, window
        // width]`.
        restore(config) {
            try {
                window.localStorage.removeItem("oxidgene-ev-panel");
            } catch {}
            const guard = document.createElement("style");
            guard.id = GUARD_ID;
            guard.textContent = ".ev-panel { transition: none !important; }";
            document.head.appendChild(guard);
            const stored = Number.parseFloat(read(config.ratioKey));
            if (Number.isFinite(stored) && stored > 0) {
                // Only a panel the reader has dragged is proportional; the
                // untouched default stays at the fixed width from the CSS.
                const sidebarWidth = document.querySelector(".pedigree-outer > .isb")
                    ?.getBoundingClientRect().width || SIDEBAR_FALLBACK;
                setWidth(Math.min(config.ratio, stored), sidebarWidth);
            }
            const width = window.innerWidth || document.documentElement.clientWidth || 1024;
            return [read(config.manualKey) === "collapsed", width];
        },

        // Gives the transition back, once the restored width is drawn.
        async settle() {
            await frame();
            await frame();
            document.getElementById(GUARD_ID)?.remove();
            return true;
        },

        // Follows a drag of the resize handle that started at `startX`.
        drag(config, startX) {
            const sizes = measure(config);
            if (!sizes) return;
            const startWidth = sizes.panel.getBoundingClientRect().width;
            let width = startWidth;
            const move = event => {
                const requested = startWidth + startX - event.clientX;
                width = Math.min(sizes.maxWidth, Math.max(config.min, requested));
                document.documentElement.style.setProperty("--evw", `${width}px`);
            };
            const finish = () => {
                window.removeEventListener("pointermove", move);
                window.removeEventListener("pointerup", finish);
                window.removeEventListener("pointercancel", finish);
                sizes.outer.classList.remove("pedigree-is-resizing");
                document.body.style.removeProperty("cursor");
                document.body.style.removeProperty("user-select");
                commit(config, sizes, width);
            };
            sizes.outer.classList.add("pedigree-is-resizing");
            document.body.style.cursor = "col-resize";
            document.body.style.userSelect = "none";
            window.addEventListener("pointermove", move);
            window.addEventListener("pointerup", finish);
            window.addEventListener("pointercancel", finish);
        },

        // Widens the panel by `delta` pixels, narrows it when negative,
        // within its bounds.
        step(config, delta) {
            const sizes = measure(config);
            if (!sizes) return;
            const requested = sizes.panel.getBoundingClientRect().width + delta;
            commit(config, sizes, Math.min(sizes.maxWidth, Math.max(config.min, requested)));
        },

        // Resolves once the panel has finished its width transition, then a
        // frame later; a panel with none to end is waited for at most
        // `TRANSITION_TIMEOUT_MS`.
        async transition() {
            const panel = document.querySelector(".ev-panel");
            if (!panel) return true;
            await new Promise(resolve => {
                let settled = false;
                const finish = () => {
                    if (settled) return;
                    settled = true;
                    panel.removeEventListener("transitionend", ended);
                    resolve();
                };
                const ended = event => {
                    if (event.target === panel
                        && (event.propertyName === "width" || event.propertyName === "min-width")) {
                        finish();
                    }
                };
                panel.addEventListener("transitionend", ended);
                setTimeout(finish, TRANSITION_TIMEOUT_MS);
            });
            await frame();
            return true;
        },
    };
})();
