// Scroll offsets the webview leaves past the end of what shrank. A box that
// got shorter keeps its old offset, with no scroll range left and so no
// scrollbar to drag back with: the top of its content sits above its top
// edge and the box reads as empty.
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneClamp ??= (() => {
    const clamp = box => {
        const max = Math.max(0, box.scrollHeight - box.clientHeight);
        if (box.scrollTop > max) box.scrollTop = max;
    };

    return {
        // Every textarea the reader resizes, once it takes the focus. The
        // listener is installed once per page.
        textareas() {
            if (window.oxidgeneClamp.textareasInstalled) return;
            window.oxidgeneClamp.textareasInstalled = true;
            document.addEventListener("focusin", event => {
                const area = event.target;
                if (!area || area.tagName !== "TEXTAREA" || area.dataset.oxClamp) return;
                area.dataset.oxClamp = "1";
                try {
                    new ResizeObserver(() => clamp(area)).observe(area);
                } catch {}
            });
        },

        // The box matching `selector`, on every patch of its content, at most
        // once a frame: an import in flight rewrites its progress line
        // continuously, and measuring per mutation would force a layout on
        // each one. A box is watched once.
        content(selector) {
            const box = document.querySelector(selector);
            if (!box || box.dataset.oxClamp) return;
            box.dataset.oxClamp = "1";
            let queued = false;
            new MutationObserver(() => {
                if (queued) return;
                queued = true;
                requestAnimationFrame(() => {
                    queued = false;
                    clamp(box);
                });
            }).observe(box, { childList: true, subtree: true, characterData: true });
        },

        // Back to the top of the box matching `selector`: at once, and again
        // next frame, since the first call lands as Dioxus patches the DOM and
        // the second after the webview has laid the new screen out.
        top(selector) {
            const reset = () => {
                const box = document.querySelector(selector);
                if (box) box.scrollTop = 0;
            };
            reset();
            requestAnimationFrame(reset);
        },
    };
})();
