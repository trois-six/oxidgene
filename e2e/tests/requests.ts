// What the request-budget and trace-continuity specs share: seeding a tree
// with pictures, and recording the API requests a page makes.

import { createHash } from "node:crypto";
import { crc32, deflateSync } from "node:zlib";

import type { APIRequestContext, CDPSession, Page } from "@playwright/test";

import { apiUrl, expect, isApiCall, seedTree, type SeededTree } from "./fixtures";

/// A PNG of `width` × `height` with a gradient seeded by `seed`: fictitious
/// pictures, generated, so no binary fixture is committed.
export function png(width: number, height: number, seed: number): Buffer {
    const raw = Buffer.alloc((width * 3 + 1) * height);
    for (let y = 0; y < height; y++) {
        const row = y * (width * 3 + 1);
        for (let x = 0; x < width; x++) {
            raw[row + 1 + x * 3] = (x * 7 + seed * 31) % 256;
            raw[row + 2 + x * 3] = (y * 5 + seed * 17) % 256;
            raw[row + 3 + x * 3] = (x + y + seed * 13) % 256;
        }
    }
    const chunk = (type: string, data: Buffer) => {
        const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
        const length = Buffer.alloc(4);
        length.writeUInt32BE(data.length);
        const crc = Buffer.alloc(4);
        crc.writeUInt32BE(crc32(body) >>> 0);
        return Buffer.concat([length, body, crc]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 2, 0, 0, 0], 8);
    return Buffer.concat([
        Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
        chunk("IHDR", header),
        chunk("IDAT", deflateSync(raw)),
        chunk("IEND", Buffer.alloc(0)),
    ]);
}

export interface PicturedTree extends SeededTree {
    /// The anchor's family as a spouse, the couple page's family.
    familyId: string;
    /// A grandparent of the anchor, for the kinship page.
    kinId: string;
    /// The group photograph, one page with three persons identified on it.
    groupId: string;
    /// The three-page register, attached to the anchor and its birth.
    registerId: string;
}

async function ok(response: Awaited<ReturnType<APIRequestContext["get"]>>): Promise<any> {
    expect(response.ok(), await response.text()).toBeTruthy();
    const text = await response.text();
    return text ? JSON.parse(text) : null;
}

/// The fixture tree with what a real one shows: portraits on block 0's
/// three generations, a group photograph whose crops are portraits, a
/// three-page document on the anchor and its birth, a note and a citation.
export async function picturedTree(request: APIRequestContext, name: string): Promise<PicturedTree> {
    const tree = await seedTree(request, name);
    const api = (path: string) => `${apiUrl}/api/v1/trees/${tree.treeId}${path}`;
    const post = async (path: string, data: unknown) => ok(await request.post(api(path), { data }));
    const document = async (title: string) => (await post("/media/document", { title })).id as string;
    const page = async (documentId: string, bytes: Buffer, file: string) =>
        ok(
            await request.post(api("/media/upload"), {
                multipart: {
                    file: { name: file, mimeType: "image/png", buffer: bytes },
                    document_id: documentId,
                },
            }),
        );

    const profiles = (await ok(await request.get(api("/profiles?first=100")))).edges.map(
        (edge: { node: any }) => edge.node,
    );
    const anchor = profiles.find((p: any) => p.person_id === tree.anchorId);
    const familyId = anchor.families_as_spouse[0].family_id as string;
    const ancestors = await ok(await request.get(api(`/persons/${tree.anchorId}/ancestors`)));
    const kinId = ancestors.find((a: any) => a.depth === 2).person_id as string;
    const portrayed = [tree.anchorId, ...ancestors.map((a: any) => a.person_id)];

    for (const [index, personId] of portrayed.entries()) {
        const id = await document(`Portrait ${index}`);
        await page(id, png(96, 128, index), `portrait-${index}.png`);
        await post("/media-links", { media_id: id, person_id: personId });
        await request.put(api(`/persons/${personId}/portrait`), { data: { media_id: id } });
    }
    const others = profiles.map((p: any) => p.person_id).filter((id: string) => !portrayed.includes(id));
    const group = await document("Family group");
    const scan = await page(group, png(400, 240, 99), "group.png");
    for (const [index, personId] of others.slice(0, 3).entries()) {
        const crop = await post(`/media/${scan.id}/vignettes`, {
            x: 20 + index * 120,
            y: 40,
            width: 100,
            height: 140,
            person_id: personId,
        });
        await post("/media-links", { media_id: group, person_id: personId });
        await request.put(api(`/persons/${personId}/portrait`), { data: { vignette_id: crop.id } });
    }
    const register = await document("Fictitious register");
    for (let index = 0; index < 3; index++) await page(register, png(300, 420, 50 + index), `register-${index}.png`);
    await post("/media-links", { media_id: register, person_id: tree.anchorId });
    await post("/media-links", { media_id: register, event_id: anchor.birth.event_id });
    await post("/notes", { text: "A fictitious note", person_id: tree.anchorId });
    const source = await post("/sources", { title: "Fictitious parish register" });
    await post("/citations", { source_id: source.id, person_id: tree.anchorId, page: "f. 12" });
    return { ...tree, familyId, kinId, groupId: group, registerId: register };
}

/// Refuse the debug bundle's only outside requests, its development
/// toast's web font, through the DevTools protocol rather than with
/// `page.route`, which turns the browser's HTTP cache off: a page visited
/// again must draw its versioned pictures from that cache, as a browser
/// does (docs/architecture.md §4.3).
export async function blockOutside(cdp: CDPSession): Promise<void> {
    await cdp.send("Network.setBlockedURLs", {
        urls: ["*://fonts.googleapis.com/*", "*://fonts.gstatic.com/*"],
    });
}

/// One API request as the browser saw it, times in milliseconds from the
/// first request of the scenario.
export interface Recorded {
    method: string;
    url: string;
    body: string | null;
    start: number;
    end: number | null;
    status: number | string | null;
    bytes: number;
    traceparent: string | null;
}

/// Records the API requests of `page` through the DevTools protocol, with
/// `latency` milliseconds added to each, as a slow network would.
export class Recorder {
    private requests = new Map<string, Recorded>();
    private origin: number | null = null;
    /// The requests the client has issued and `hold` keeps from the
    /// network, by the id the Network domain records them under.
    private held: { fetchId: string; networkId: string }[] = [];
    /// The levels `drive` let go: the waterfall's depth.
    private rounds = 0;
    private constructor(readonly cdp: CDPSession) {}

    static async attach(page: Page, latency: number): Promise<Recorder> {
        const cdp = await page.context().newCDPSession(page);
        const recorder = new Recorder(cdp);
        await cdp.send("Network.enable", { maxPostDataSize: 65536 });
        if (latency > 0) {
            await cdp.send("Network.emulateNetworkConditions", {
                offline: false,
                latency,
                downloadThroughput: -1,
                uploadThroughput: -1,
            });
        }
        cdp.on("Network.requestWillBeSent", (event) => {
            const url = event.request.url;
            // A picture is the engine's request, not the client's: one per
            // picture drawn, from its versioned address, kept immutable
            // (docs/architecture.md §4.3). Its cost is reported by
            // asset-cache.spec.ts.
            if (!isApiCall(url) || event.type === "Image") return;
            const headers = event.request.headers as Record<string, string>;
            recorder.origin ??= event.timestamp * 1000;
            recorder.requests.set(event.requestId, {
                method: event.request.method,
                url: url.slice(apiUrl.length),
                body: event.request.postData
                    ? createHash("sha1").update(event.request.postData).digest("hex").slice(0, 12)
                    : null,
                start: event.timestamp * 1000 - recorder.origin,
                end: null,
                status: null,
                bytes: 0,
                traceparent: headers.traceparent ?? headers.Traceparent ?? null,
            });
        });
        cdp.on("Fetch.requestPaused", (event) => {
            // Pictures are the engine's and a preflight is the browser's:
            // neither is a request of the client, let them through.
            if (event.resourceType === "Image" || event.request.method === "OPTIONS") {
                void cdp.send("Fetch.continueRequest", { requestId: event.requestId }).catch(() => {});
            } else {
                recorder.held.push({ fetchId: event.requestId, networkId: event.networkId ?? event.requestId });
            }
        });
        cdp.on("Network.requestWillBeSentExtraInfo", (event) => {
            const recorded = recorder.requests.get(event.requestId);
            const headers = event.headers as Record<string, string>;
            if (recorded && !recorded.traceparent) recorded.traceparent = headers.traceparent ?? null;
        });
        cdp.on("Network.responseReceived", (event) => {
            const recorded = recorder.requests.get(event.requestId);
            if (recorded) recorded.status = event.response.status;
        });
        cdp.on("Network.dataReceived", (event) => {
            const recorded = recorder.requests.get(event.requestId);
            if (recorded) recorded.bytes += event.dataLength;
        });
        cdp.on("Network.loadingFinished", (event) => {
            const recorded = recorder.requests.get(event.requestId);
            if (recorded) recorded.end = event.timestamp * 1000 - (recorder.origin ?? 0);
        });
        cdp.on("Network.loadingFailed", (event) => {
            const recorded = recorder.requests.get(event.requestId);
            if (recorded) {
                recorded.end = event.timestamp * 1000 - (recorder.origin ?? 0);
                recorded.status = `failed: ${event.errorText}`;
            }
        });
        return recorder;
    }

    /// Forget what was recorded so far.
    reset(): void {
        this.requests.clear();
        this.origin = null;
        this.held = [];
        this.rounds = 0;
    }

    /// Keep every API request the client issues from the network until
    /// `drive` lets it go.
    async hold(): Promise<void> {
        await this.cdp.send("Fetch.enable", {
            patterns: [
                { urlPattern: `${apiUrl}/api/*`, requestStage: "Request" },
                { urlPattern: `${apiUrl}/graphql*`, requestStage: "Request" },
            ],
        });
    }

    /// The levels of the waterfall `drive` let go, one after the other.
    get depth(): number {
        return this.rounds;
    }

    /// Lets the held requests go and waits until each has been answered.
    private async release(page: Page): Promise<void> {
        const batch = this.held.splice(0);
        this.rounds++;
        await Promise.all(batch.map((h) => this.cdp.send("Fetch.continueRequest", { requestId: h.fetchId }).catch(() => {})));
        const deadline = Date.now() + 20_000;
        // What the first answers set going is held again, for the next level.
        while (Date.now() < deadline && this.inflight() > 0) await page.waitForTimeout(20);
    }

    /// A round trip through the page's main thread: two frames and a task
    /// behind them, so that what an answer set going (the render it caused,
    /// the effects of that render, the requests they issue) has run once
    /// it returns, however slowly a loaded machine runs it.
    private async idle(page: Page): Promise<boolean> {
        try {
            await page.evaluate(
                () => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 0)))),
            );
            return true;
        } catch {
            // A navigation destroyed the context: not idle yet.
            return false;
        }
    }

    /// Plays the page's loading in causal levels, whatever the machine's
    /// speed. Every API request the client issues is held (`hold`); once
    /// the page has issued all it can without an answer, those requests go
    /// out together, as one level of the waterfall, and the next level is
    /// what the page issues because of their answers. A request is on a
    /// level below another only if it was not issued before that one's
    /// answer, never because a loaded client was slow to issue it.
    ///
    /// Returns the milliseconds until `shown` first held, or null if it
    /// never did, once the requests have also stopped for `quietMs`.
    async drive(page: Page, shown: () => Promise<boolean>, quietMs = 800, maxMs = 120_000): Promise<number | null> {
        const start = Date.now();
        // Idle round trips without a new request before a level goes out.
        const steady = 3;
        let calm = 0;
        let contentMs: number | null = null;
        let quietSince = Date.now();
        while (Date.now() < start + maxMs) {
            const before = this.requests.size;
            const idle = await this.idle(page);
            const moved = this.requests.size !== before;
            calm = idle && !moved ? calm + 1 : 0;
            if (moved) quietSince = Date.now();
            if (this.held.length > 0 && calm >= steady) {
                await this.release(page);
                calm = 0;
                quietSince = Date.now();
                continue;
            }
            if (contentMs === null && (await shown().catch(() => false))) contentMs = Date.now() - start;
            if (contentMs !== null && this.held.length === 0 && this.inflight() === 0 && Date.now() - quietSince >= quietMs) break;
        }
        if (contentMs === null) {
            // The page never drew: say what it had issued.
            console.error(
                `DRIVE ${page.url()} content=${contentMs} rounds=${this.rounds} held=${this.held.length} inflight=${this.inflight()} ` +
                    JSON.stringify(this.all().map((r) => [r.method, r.url.slice(0, 60), r.status, r.end === null ? "open" : "done"])),
            );
        }
        return contentMs;
    }

    all(): Recorded[] {
        return [...this.requests.values()].sort((a, b) => a.start - b.start);
    }

    /// The requests sent and not answered yet: those `hold` keeps back
    /// have not been sent.
    inflight(): number {
        const held = new Set(this.held.map((h) => h.networkId));
        return [...this.requests.entries()].filter(([id, r]) => r.end === null && !held.has(id)).length;
    }
}

/// The structural metrics of a page's requests: deterministic, so a budget
/// can hold them.
export interface Metrics {
    requests: number;
    depth: number;
    duplicates: number;
    bytes: number;
}

/// The metrics of `recorded`. The depth is the waterfall's levels: the
/// `levels` a recorder that held the requests back counted, one per round of
/// answers the page issued requests after, or else the longest chain of
/// requests each starting after the previous ended, which a slow client
/// lengthens.
export function metrics(recorded: Recorded[], levels?: number): Metrics {
    const requests = recorded.filter((r) => r.method !== "OPTIONS");
    const level = new Map<Recorded, number>();
    for (const request of requests) {
        let best = 0;
        for (const before of requests) {
            if (before !== request && before.end !== null && before.end <= request.start + 0.5) {
                best = Math.max(best, level.get(before) ?? 1);
            }
        }
        level.set(request, best + 1);
    }
    const seen = new Map<string, number>();
    for (const request of requests) {
        if (typeof request.status === "string") continue;
        const key = `${request.method} ${request.url} ${request.body}`;
        seen.set(key, (seen.get(key) ?? 0) + 1);
    }
    return {
        requests: requests.length,
        depth: levels ?? Math.max(0, ...level.values()),
        duplicates: [...seen.values()].reduce((sum, n) => sum + n - 1, 0),
        bytes: requests.reduce((sum, r) => sum + r.bytes, 0),
    };
}

/// A request's route with its ids erased, for messages.
export function template(request: Recorded): string {
    const [path] = request.url.split("?");
    return `${request.method} ${path.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, "{id}")}`;
}
