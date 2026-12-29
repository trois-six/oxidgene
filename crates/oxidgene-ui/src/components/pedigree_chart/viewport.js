// The pedigree canvas as the page lays it out: the room it has, the press that
// pans it and is not a click, the window's own resizes. Rust asks, and keeps
// the answers (components/pedigree_chart/viewport.rs).
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneChartViewport ??= (() => {
    // A press that moved less than this many pixels is still a click, so a
    // trembling hand can select a card.
    const DRAG_CLICK_SLOP = 5;
    // The window width under which the events panel is a drawer over the
    // canvas rather than a column beside it.
    const NARROW_WIDTH = 900;
    // How long after the last resize event the window's size is looked at.
    const RESIZE_QUIET_MS = 120;
    // How many frames a measure waits for the canvas to be drawn.
    const DRAWN_FRAMES = 30;
    // The chart's canvas, or the empty frame holding its place while it loads.
    const CANVAS = ".pedigree-viewport, .pedigree-empty";
    const DEFAULT_SIZE = [800, 600, 0, 0, 0];

    return {
        // The canvas area actually free of the events panel, as `[width,
        // height, left, pageLeft, pageTop]` in viewport pixels: `left` is
        // relative to the viewport's own free area (the panel's overlap
        // already carved out), `pageLeft` and `pageTop` the viewport's own
        // position, cached by callers so the wheel zoom needs no round trip
        // on every tick. A page still drawing the canvas, or the panel open or
        // collapsed as asked, is waited for frame by frame: a call may run
        // before the page has applied what Rust drew just before it.
        // The panel overlaps the canvas rather than shrinking
        // it where it is a drawer, so there the whole rectangle is free.
        async measure(panelCollapsed) {
            const drawn = () => document.querySelector(CANVAS)
                && Boolean(document.querySelector(".ev-panel-collapsed")) === panelCollapsed;
            for (let index = 0; index < DRAWN_FRAMES && !drawn(); index += 1) {
                await new Promise(requestAnimationFrame);
            }
            const viewport = document.querySelector(CANVAS);
            if (!viewport) return DEFAULT_SIZE;
            const rect = viewport.getBoundingClientRect();
            const panel = document.querySelector(".ev-panel:not(.ev-panel-collapsed)");
            let availableRight = rect.width;
            if (panel && window.innerWidth > NARROW_WIDTH) {
                const panelRect = panel.getBoundingClientRect();
                if (panelRect.left < rect.right && panelRect.right > rect.left) {
                    availableRight = Math.min(availableRight, panelRect.left - rect.left);
                }
            }
            return [Math.max(1, availableRight), rect.height, 0, rect.left, rect.top];
        },

        // A press dragged across the chart pans it; it is not a click.
        // Installed once per window, in the capture phase on the document:
        // Dioxus listens for clicks on its root while they bubble, so a click
        // stopped here never reaches any card, segment or root disc of any
        // chart view, one rule for every view instead of a check in each
        // handler.
        dragIsNotAClick() {
            if (window.oxidgeneChartViewport.dragInstalled) return;
            window.oxidgeneChartViewport.dragInstalled = true;
            let start = null;
            let moved = false;
            document.addEventListener("pointerdown", event => {
                // A second finger makes a pinch, which is never a click.
                if (!event.isPrimary) {
                    moved = true;
                    return;
                }
                start = [event.clientX, event.clientY];
                moved = false;
            }, true);
            document.addEventListener("pointermove", event => {
                if (start && event.buttons
                    && Math.hypot(event.clientX - start[0], event.clientY - start[1]) > DRAG_CLICK_SLOP) {
                    moved = true;
                }
            }, true);
            document.addEventListener("click", event => {
                const onChart = event.target instanceof Element
                    && event.target.closest(".pedigree-viewport");
                if (moved && onChart) {
                    event.stopPropagation();
                    event.preventDefault();
                }
                start = null;
                moved = false;
            }, true);
        },

        // Re-fits the chart when the window is actually resized: WebKitGTK
        // also fires `resize` on remapping, so the dimensions are checked to
        // keep the reader's pan and zoom when only the window focus changes.
        // The fit is asked of the (hidden) trigger Rust draws.
        resizeFit() {
            if (window.oxidgeneChartViewport.resizeInstalled) return;
            const state = { timer: null, width: window.innerWidth, height: window.innerHeight };
            window.oxidgeneChartViewport.resizeInstalled = true;
            window.addEventListener("resize", () => {
                clearTimeout(state.timer);
                state.timer = setTimeout(() => {
                    if (window.innerWidth === state.width && window.innerHeight === state.height) return;
                    state.width = window.innerWidth;
                    state.height = window.innerHeight;
                    document.querySelector(".pedigree-resize-fit-trigger")?.click();
                }, RESIZE_QUIET_MS);
            });
        },
    };
})();
