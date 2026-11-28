// Printing the chart (components/print.rs). The page prints what the print
// stylesheet lays out, and a pedigree view cannot simply be reflowed onto
// paper: it only draws what its viewport reaches, and pans and zooms it with a
// transform sized for the screen. So a print copies the largest SVG of the
// viewport into a `.print-chart` host appended to `body`, which the print
// stylesheet scales to the sheet:
//
// - `prepare` copies what the reader sees, with the `viewBox` narrowed to the
//   area of the canvas the events panel leaves free, trimmed to what is
//   drawn, for one sheet;
// - `tiles` copies the whole chart once and a sheet per tile of the plan
//   Rust computed, each showing its part, the dashed lines where the next
//   sheets overlap, and its caption;
// - `measure` tells what the chart draws, at what zoom, and whether all of it
//   is on screen, for that plan.
//
// The geometry reads the viewport's rectangle and the SVG's own coordinate
// system, mapped from the box the SVG is drawn in, not `getScreenCTM()`,
// which WebKit (the Linux and macOS desktop) computes without the CSS zoom of
// an HTML ancestor, framing a zoomed-out chart as if it were at 100 %.
// Identifiers are prefixed so the copy's references do not resolve into the
// hidden original, and custom properties set inline on the chart's ancestors
// are carried over. When `beforeprint` arrives with the page already laid out
// for paper, the canvas has no area to measure, and the snapshot the action
// took on screen a moment earlier is kept.
//
// Evaluated before each call; the object is built once per page.
window.oxidgenePrint ??= (() => {
    const SVG_NS = "http://www.w3.org/2000/svg";
    // A tolerance, in pixels, when asking whether the chart is on screen.
    const SLACK = 1;

    // The pure geometry, on plain numbers.
    const geometry = {
        // The viewBox of an SVG, or its width and height when it has none.
        viewBoxOf(svg) {
            const base = svg.viewBox && svg.viewBox.baseVal;
            return base && base.width > 0 && base.height > 0
                ? base
                : { x: 0, y: 0, width: svg.width.baseVal.value, height: svg.height.baseVal.value };
        },

        // Screen pixels per chart unit, from the box the SVG is drawn in and
        // its viewBox (`preserveAspectRatio` left at its default: meet,
        // centred); null when either has no area.
        scaleOf(box, viewBox) {
            if (!(box.width > 0 && box.height > 0 && viewBox.width > 0 && viewBox.height > 0)) return null;
            return Math.min(box.width / viewBox.width, box.height / viewBox.height);
        },

        // Where the chart's origin lies on screen, `[left, top]`.
        originOf(box, viewBox, scale) {
            return [
                box.left + (box.width - viewBox.width * scale) / 2,
                box.top + (box.height - viewBox.height * scale) / 2,
            ];
        },

        // The part of the drawn chart the canvas `rect` shows, up to `right`
        // (where the events panel begins), as `[x0, y0, x1, y1]` in chart
        // units; null when none of it is.
        visibleOf(rect, right, toChart, drawn) {
            const a = toChart(rect.left, rect.top);
            const b = toChart(right, rect.bottom);
            const x0 = Math.max(Math.min(a.x, b.x), drawn.x);
            const y0 = Math.max(Math.min(a.y, b.y), drawn.y);
            const x1 = Math.min(Math.max(a.x, b.x), drawn.x + drawn.width);
            const y1 = Math.min(Math.max(a.y, b.y), drawn.y + drawn.height);
            return x1 > x0 && y1 > y0 ? [x0, y0, x1, y1] : null;
        },

        // Whether the drawn chart, at `[left, top]` and `scale`, lies inside
        // the canvas `rect`, up to `right`.
        onScreen(rect, right, [left, top], scale, drawn) {
            return left >= rect.left - SLACK && top >= rect.top - SLACK
                && left + drawn.width * scale <= right + SLACK
                && top + drawn.height * scale <= rect.bottom + SLACK;
        },

        // Whether a key press asks for the print: Ctrl or Cmd with P alone.
        isPrintKey(event) {
            if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return false;
            return (event.key || "").toLowerCase() === "p";
        },
    };

    let tiled = false;

    const drop = () => {
        document.querySelectorAll(".print-chart").forEach(node => node.remove());
        tiled = false;
    };

    // The chart on screen: the largest SVG of the canvas.
    const chartSvg = () => {
        const viewport = document.querySelector(".pedigree-viewport");
        if (!viewport) return null;
        let svg = null;
        let largest = 0;
        viewport.querySelectorAll("svg").forEach(candidate => {
            const r = candidate.getBoundingClientRect();
            if (r.width * r.height > largest) {
                largest = r.width * r.height;
                svg = candidate;
            }
        });
        return svg;
    };

    // Screen point to the SVG's own coordinates.
    const screenToChart = svg => {
        const box = svg.getBoundingClientRect();
        const viewBox = geometry.viewBoxOf(svg);
        const scale = geometry.scaleOf(box, viewBox);
        if (!scale) return null;
        const [left, top] = geometry.originOf(box, viewBox, scale);
        return (x, y) => ({ x: viewBox.x + (x - left) / scale, y: viewBox.y + (y - top) / scale });
    };

    // A copy whose identifiers do not resolve into the hidden original.
    const renameIds = copy => {
        const renamed = new Map();
        copy.querySelectorAll("[id]").forEach(node => {
            renamed.set(node.id, "print-" + node.id);
            node.id = "print-" + node.id;
        });
        if (!renamed.size) return;
        const rewrite = value => value
            .replace(/url\(#([^)]+)\)/g, (match, id) => (renamed.has(id) ? `url(#${renamed.get(id)})` : match))
            .replace(/^#(.+)$/, (match, id) => (renamed.has(id) ? `#${renamed.get(id)}` : match));
        copy.querySelectorAll("*").forEach(node => {
            for (const attribute of Array.from(node.attributes)) {
                const next = rewrite(attribute.value);
                if (next !== attribute.value) node.setAttribute(attribute.name, next);
            }
        });
    };

    // The host of a printed copy, carrying the custom properties set inline
    // on the chart's ancestors.
    const hostFor = (svg, className) => {
        const host = document.createElement("div");
        host.className = className;
        host.setAttribute("aria-hidden", "true");
        for (let node = svg.parentElement; node && node !== document.body; node = node.parentElement) {
            for (const name of Array.from(node.style)) {
                if (name.startsWith("--") && !host.style.getPropertyValue(name)) {
                    host.style.setProperty(name, node.style.getPropertyValue(name));
                }
            }
        }
        return host;
    };

    // The right edge of the canvas the events panel leaves free.
    const freeRight = rect => {
        let right = rect.right;
        const panel = document.querySelector(".ev-panel:not(.ev-panel-collapsed)");
        if (panel) {
            const p = panel.getBoundingClientRect();
            if (p.left > rect.left && p.left < right && p.right > rect.left) right = p.left;
        }
        return right;
    };

    const element = (tag, className) => {
        const created = document.createElementNS(SVG_NS, tag);
        if (className) created.setAttribute("class", className);
        return created;
    };

    // One sheet of the plan: its caption, its part of the chart and the
    // dashed lines where the next sheets overlap.
    const sheetFor = (tile, plan, svg, heading) => {
        const sheet = document.createElement("div");
        sheet.className = "print-tile";
        const caption = document.createElement("div");
        caption.className = "print-tile-caption";
        caption.textContent = heading ? `${heading} — ${tile.caption}` : tile.caption;
        sheet.appendChild(caption);
        const part = element("svg", svg.getAttribute("class") || "");
        part.setAttribute("viewBox", tile.view_box.join(" "));
        part.setAttribute("preserveAspectRatio", "xMinYMin meet");
        part.style.width = `${plan.width_mm}mm`;
        part.style.height = `${plan.height_mm}mm`;
        const use = element("use");
        use.setAttribute("href", "#print-tiles-chart");
        part.appendChild(use);
        const [x, y, w, h] = tile.view_box;
        const guide = (x1, y1, x2, y2) => {
            const line = element("line", "print-tile-guide");
            [["x1", x1], ["y1", y1], ["x2", x2], ["y2", y2]].forEach(([name, value]) => line.setAttribute(name, value));
            part.appendChild(line);
        };
        if (tile.guide_x !== null) guide(tile.guide_x, y, tile.guide_x, y + h);
        if (tile.guide_y !== null) guide(x, tile.guide_y, x + w, tile.guide_y);
        sheet.appendChild(part);
        return sheet;
    };

    const api = {
        geometry,

        // Installs the page's print hooks, once: the snapshot before a print
        // and its removal after, and Ctrl or Cmd with P pressing the page's
        // print button when it has one (and leaving the key alone on a page
        // that does not print).
        install() {
            if (api.installed) return;
            api.installed = true;
            window.addEventListener("beforeprint", () => api.prepare());
            window.addEventListener("afterprint", drop);
            document.addEventListener("keydown", event => {
                if (!geometry.isPrintKey(event)) return;
                const button = document.querySelector(".td-print-btn");
                if (!button) return;
                event.preventDefault();
                button.click();
            });
        },

        drop,

        // Copies what the canvas shows, for one sheet. A multi-sheet print
        // the action prepared is what prints; a page already laid out for
        // paper keeps the snapshot taken on screen before.
        prepare() {
            if (tiled) return;
            const viewport = document.querySelector(".pedigree-viewport");
            if (!viewport) {
                drop();
                return;
            }
            const rect = viewport.getBoundingClientRect();
            if (rect.width < 1 || rect.height < 1) return;
            drop();
            const svg = chartSvg();
            const toChart = svg && screenToChart(svg);
            if (!toChart) return;
            const visible = geometry.visibleOf(rect, freeRight(rect), toChart, svg.getBBox());
            if (!visible) return;
            const [x0, y0, x1, y1] = visible;
            const copy = svg.cloneNode(true);
            copy.setAttribute("viewBox", `${x0} ${y0} ${x1 - x0} ${y1 - y0}`);
            copy.setAttribute("preserveAspectRatio", "xMidYMin meet");
            ["width", "height", "style"].forEach(name => copy.removeAttribute(name));
            renameIds(copy);
            const host = hostFor(svg, "print-chart");
            host.appendChild(copy);
            document.body.appendChild(host);
        },

        // What the chart draws, the screen's zoom, and whether all of it is
        // on screen, `[x, y, width, height, scale, on screen]`, for the sheet
        // plan. Read once the chart is drawn whole; null when there is none.
        measure() {
            const svg = chartSvg();
            const box = svg?.getBoundingClientRect();
            const viewBox = svg && geometry.viewBoxOf(svg);
            const scale = svg && geometry.scaleOf(box, viewBox);
            if (!scale) return null;
            const drawn = svg.getBBox();
            const [left, top] = geometry.originOf(box, viewBox, scale);
            const origin = [left + (drawn.x - viewBox.x) * scale, top + (drawn.y - viewBox.y) * scale];
            const rect = document.querySelector(".pedigree-viewport").getBoundingClientRect();
            const onScreen = geometry.onScreen(rect, freeRight(rect), origin, scale, drawn);
            return [drawn.x, drawn.y, drawn.width, drawn.height, scale, onScreen];
        },

        // The whole chart over several sheets: one hidden copy, and a sheet
        // per tile of `plan` (`tile_plan`). Answers the number of sheets.
        tiles(plan) {
            drop();
            const svg = chartSvg();
            if (!svg) return 0;
            const host = hostFor(svg, "print-chart print-tiles");
            const source = svg.cloneNode(true);
            renameIds(source);
            const holder = element("svg", (svg.getAttribute("class") || "") + " print-tiles-source");
            holder.setAttribute("width", "0");
            holder.setAttribute("height", "0");
            const defs = element("defs");
            const group = element("g");
            group.id = "print-tiles-chart";
            Array.from(source.childNodes).forEach(child => group.appendChild(child));
            defs.appendChild(group);
            holder.appendChild(defs);
            host.appendChild(holder);
            const title = document.querySelector(".print-header-title");
            const tree = document.querySelector(".print-header-tree");
            const heading = [title, tree]
                .filter(Boolean)
                .map(node => node.textContent.trim())
                .filter(Boolean)
                .join(" · ");
            plan.tiles.forEach(tile => host.appendChild(sheetFor(tile, plan, svg, heading)));
            document.body.appendChild(host);
            tiled = true;
            return plan.tiles.length;
        },

        // Opens the print dialog.
        print() {
            window.print();
            return true;
        },
    };
    return api;
})();
