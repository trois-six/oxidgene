---
type: "Architecture Specification"
title: "Technical Architecture"
description: "Technical architecture, crate boundaries, stack choices, and deployment model for OxidGene."
tags: [oxidgene, specification, architecture, rust]
generated: { by: human:maintainer, at: 2026-12-29T10:49:27Z }
---


# Technical Architecture

> Part of the [OxidGene Specifications](index.md).
> See also: [Data Model](data-model.md) · [API Contract](api.md) · [Roadmap](roadmap.md)

---

## 1. Technology Stack

| Layer | Technology | Version | Notes |
|---|---|---|---|
| Language | Rust | stable | Single language across the entire stack |
| Frontend | Dioxus | 0.7+ | Web (WASM) + Desktop from single codebase |
| Desktop shell | Wry (WebView) | via Dioxus | System WebView, small binary size |
| Backend framework | Axum | 0.8+ | Tokio-based, tower middleware |
| GraphQL | async-graphql | 7.2+ | With async-graphql-axum integration |
| ORM | SeaORM | 2.0+ | Async, supports PostgreSQL + SQLite |
| Web database | PostgreSQL | 16+ | Production web deployment |
| Desktop database | SQLite | 3.35+ | Embedded in desktop binary |
| GEDCOM | [oxidged](https://github.com/trois-six/oxidged) | 0.3 | Lenient lossless reading of any file (any encoding, extensions, misplaced structures kept), conformant writing of GEDCOM 5.5.1, 7.0 and 7.1, date grammars and calendars, GEDZIP |
| GeneWeb `.gw` | [geneweb](https://github.com/trois-six/rust-geneweb) | 0.6, ported to `oxidged` | Read only, incl. `gwplus`; converts to the same `oxidged` model, so one domain mapping serves both formats |
| PDF reading | [hayro-syntax](https://github.com/LaurenzV/hayro) | 0.8 | Parser only, pure Rust (Apache-2.0 OR MIT): a PDF's page count and the scan its first page paints, with its CCITT, JBIG2 and JPEG 2000 decoders. Not the `hayro` renderer; see **Media ingest** (§4) |
| PDF viewing | [pdf.js](https://github.com/mozilla/pdf.js) (`pdfjs-dist`) | 6.4, legacy build | Vendored files, not a Cargo dependency (Apache-2.0; its JPEG 2000 and JBIG2 wasm decoders BSD); see **PDF viewer** (§4) |
| Read projections | Same database | — | `person_denorm`, `person_search` with its words (`person_search_token`) and `sosa_ancestor`. See [Data Model §4](data-model.md); what a process keeps in memory between requests is the bounded tree cache ([§4.1](#41-tree-cache)) |
| Web object storage | S3-compatible | — | Durable media bytes; RustFS in development Compose |
| Session storage | Redis | 8+ | Infrastructure provisioned for EPIC G: the web build's sessions, rate-limit counters and long-poll wake-ups once authentication ships ([Authentication §4.5](authentication.md#45-session-store)); not used before |
| Identity | Any OpenID Connect provider; [Rauthy](https://github.com/sebadob/rauthy) bundled | 0.37 | EPIC G, web build only: Rauthy in development Compose and deployed by the Helm chart's `rauthy` mode, any other provider in its `external` mode ([Authentication §8](authentication.md#8-deployment)) |
| Build orchestration | just | latest | Unified justfile for all tasks |

---

## 2. Data Model Approach

- **Family-centric** model (classic GEDCOM style): Persons exist independently; Families link spouses and children.
- Not person-centric (GEDCOM-X style) — deferred to post-MVP consideration.
- Recursive CTE over the family links (`AncestryRepo`) for ancestor/descendant traversal — no closure table.

For full entity definitions, see [Data Model](data-model.md).

---

## 3. Key Design Decisions

| Decision | Choice | Rationale |
|---|---|---|
| Primary keys | UUID v7 | Time-ordered, no collision across web/desktop, no sequential ID leakage |
| Pagination | Cursor-based (Relay-style) | Handles concurrent modifications, natural fit for GraphQL connections |
| Deletion | A record inside a tree is deleted for real, with every row that is its alone, in one transaction; a tree is flagged (`deleted_at`) and purged in the background | The change history keeps a deleted record's last state, from which a restore re-creates it: no read filters deleted rows, and none can name a row that is gone ([Data Model, Deletion](data-model.md#deletion)) |
| Desktop architecture | Single binary | Embeds Axum on localhost + SQLite + Dioxus WebView |
| Authentication | Deferred to EPIC G | No auth in MVP; backend access remains local/private and is never directly public. Planned for the web build only: OpenID Connect with a Backend-for-Frontend, authorization owned by OxidGene ([Authentication](authentication.md), [Authorization](authorization.md)) |

---

## 4. Backend Architecture

- Rust core crate (`oxidgene-core`) with domain types, shared across all binaries.
- SeaORM entities crate (`oxidgene-db`) with migrations.
- Application crate (`oxidgene-service`) with the business layer: the
  services (`service`), the read models (`profile`), authorization and
  redaction (`authz`), the tree cache, media storage and ingestion, the
  reference data, accounts, sessions and mail, and the process's start. It
  knows nothing of HTTP, Axum, tower, async-graphql or rmcp: a guard keeps
  their crates out of its manifest and of its resolved graph, the HTTP
  clients it speaks to other servers through (`reqwest`, `object_store`,
  the OTLP exporter) aside
  ([Development §2.8](development.md#28-guards)).
- Transport crate (`oxidgene-api`) with Axum handlers (REST), async-graphql
  resolvers and the MCP tools over `oxidgene-service`. Every operation lives
  once in its `service` module, which REST handlers, GraphQL resolvers and
  MCP tools call as thin adapters: they parse their transport's input into
  the service's own types, call it, and map its result and its
  `OxidGeneError` (one shared error contract, see
  [Cross-cutting Rules §4](cross-cutting.md)). A write's service opens the
  transaction and does everything inside it — the tree-membership and
  ownership checks, validation, the repository write, the projection refresh
  and the audit record — so the surfaces cannot drift. The split also bounds
  rebuilds: editing a handler or a resolver recompiles `oxidgene-api` and
  what links it, never the services, and the transport features (`graphql`,
  `mcp`) do not change how `oxidgene-service` compiles. Where a module named
  a transport type, it was cut along that line: the error codes
  (`error_contract`) and a database file's refusal (`backup::Unservable`)
  are the application's, their HTTP status the transport's; a session's
  resolution is the application's, its cookies, CSRF check and refused
  answer the transport's.
- Every operation fits well inside a tokio worker's 2 MiB stack, in a debug
  build too, where each awaited future takes a slot of its own in the frame
  that polls it, so an operation's stack is the sum of its futures along the
  call. A GraphQL root resolver runs its body boxed
  (`boxed(async move { … })`), which keeps async-graphql's generated
  dispatch over every root field small; a future of 16 KiB or more is boxed
  where it is created (Clippy's `large_futures`, enabled workspace-wide); and
  the stack guard runs every REST route, GraphQL root field and background
  job on half a worker's stack
  ([Development §2.8](development.md#28-guards)).
- GEDCOM crate (`oxidgene-gedcom`) wrapping `oxidged` with domain conversion logic, and `geneweb` for reading GeneWeb `.gw` files — the `.gw` reader emits an `oxidged` model, so both formats share one conversion into the domain.
- Denormalized read projections materialized in the database and maintained by
    `oxidgene-service::profile`. See [Data Model §4](data-model.md).
- Application crates provide the web server, its background-job worker, the
    browser frontend, and the desktop application. There is no CLI.

**Authentication and authorization (web build only).** EPIC G adds
sign-in against an OpenID Connect provider, users, tree roles, sharing,
exclusions, privacy for viewers, notifications, mail, end-to-end encrypted
messaging and API clients ([Authentication](authentication.md),
[Authorization](authorization.md), [Privacy](privacy.md),
[Messaging and Notifications](messaging.md)). It is compiled and active only
in the web build, the way GraphQL is: an optional `auth` feature of
`oxidgene-service` that `oxidgene-server` and `oxidgene-worker` enable — and
of `oxidgene-api`, for its HTTP side, which the server enables — and UI
capabilities that only `oxidgene-web` injects into `oxidgene-ui`: the
account UI's `account::Accounts` since phase 1, and a `messaging` feature for
the MLS client to come. The desktop enables neither and keeps its single
local user with full access and its launch-token, host and
header guards, unchanged
([Authentication §7](authentication.md#7-web-build-only-the-desktop-is-unchanged)).
In the web build an authentication layer in front of the merged REST and
GraphQL routers and the media reads resolves each request's identity from a
validated access token, and every service takes the resulting `ViewerContext`
([Authorization §4](authorization.md#4-viewercontext)); the Axum server is the
browser's OAuth client (Backend-for-Frontend) and keeps the tokens. The
feature's code lives in `oxidgene-service::auth` (configuration, provider,
token validation, session store, sessions and rate limits) and
`oxidgene-api::auth` (the layer, the cookies, the CSRF check and the
`/auth/*` routes), the account workflows in `service::account` and
`service::avatar`, and their REST and GraphQL handlers beside the others. The layer resolves each
request's `Principal`; REST, GraphQL and MCP build the request's
`ViewerContext` (`oxidgene-core::access`) from it.

API endpoints are documented in [API Contract](api.md).

**Media ingest.** An upload is identified by its magic bytes, stored under its content hash, then derived on a blocking thread (`oxidgene-service::media::ingest`): its page count, its pixel size and a thumbnail. A raster image is decoded and scaled by `image`. A PDF is parsed once by `hayro-syntax` for its page count and for the largest image its first page paints, which becomes the thumbnail: a JPEG as stored, a CCITT fax, JBIG2 or JPEG 2000 image decoded, each refused before decoding when its declared size exceeds the decode ceiling. OxidGene ships no PDF renderer — `hayro`, `pdfium` and MuPDF were weighed against their binary size and native dependencies — so a text or vector PDF gets no thumbnail from the server, and drawing and viewing a PDF is the frontend's work (**PDF viewer** below). A thumbnail that cannot be made costs an icon, never the upload. Crops are cut from raster originals only ([API Contract](api.md), Media).

**PDF viewer.** The PDF viewer draws with Mozilla pdf.js (`pdfjs-dist`, Apache-2.0; JPEG 2000 and JBIG2 decoders under BSD licences), vendored as files rather than a Cargo dependency: the legacy build's library, worker, viewer components, stylesheet and two wasm decoders in `assets/public/pdfjs/{release}/` (about 2.9 MB, 0.67 MB brotli), beside the `VERSION` that names the release. The web bundle serves them as static files (`public_dir`), and the desktop brotli-compresses them into its binary at build time and serves them from an asset handler at the same `/pdfjs/{release}/` path; the directory's name versions them ([§4.3](#43-versioned-assets)). They are loaded on first use only, never from the network. `oxidgene-ui` drives them through `document::eval` (`components/pdf_viewer.js`) and keeps no JS or web-sys dependency, so it still compiles to WASM. `scripts/pdfjs.sh` (`just pdfjs`) updates them against the npm integrity, and a guard keeps them one release of the legacy build. The same library draws, client-side, the gallery preview of a PDF the server could not thumbnail.

**Write transactions.** A transaction that writes begins one way,
`oxidgene_db::repo::begin_tree_write(db, tree_id)` — or `begin_write(db)` for
the few writes that belong to no tree, or to one being created — so that
what it reads before writing is the committed state it writes over: its
checks, and the state its history stores as replaced
([Data Model §5.2](data-model.md#52-versions-record_version)). A plain
`BEGIN` gives that on neither backend:

- **SQLite** defers the write lock to the first write. A transaction that
  read, then finds that another connection has written since, cannot wait:
  its snapshot is stale, and SQLite refuses the write at once. The
  primitive begins with `BEGIN IMMEDIATE`, which takes the write lock
  first, waiting for another connection's up to the busy timeout
  (`SQLITE_BUSY_TIMEOUT`, five seconds, set explicitly on every
  connection). Two connections write one file when an assistant's session
  runs beside the desktop application ([Assistant Access §4.5](mcp.md)).
- **PostgreSQL** runs under `READ COMMITTED`: a transaction that read a
  record, then waited for another writer of the tree at its first write,
  has read the state before that writer's commit. The primitive takes the
  tree's lock first — its `projection_state` row, the first of the three
  every writer of a tree takes in one order
  ([Data Model §4.1](data-model.md#41-person-projection-person_denorm)) —
  so two writers of one tree run one after the other from their first
  statement, and writers of different trees do not wait for each other.

A writer that cannot start in time — the busy timeout, PostgreSQL's
`lock_timeout`, a serialization failure or deadlock, or no connection free
in the pool within its acquire timeout (thirty seconds) — fails with a
database error of kind `busy`, `serialization_failure` or
`connection_acquire`, which both API surfaces answer `503 busy` with
`Retry-After` ([Cross-cutting Rules §4.2](cross-cutting.md#42-rest-envelope)):
the request changed nothing and may be sent again. The layering guard keeps
REST handlers and GraphQL mutations from opening a transaction themselves.

**Database connections.** A SQLite database opens in write-ahead-log mode and
has a single writer: one pooled connection, SeaORM's default, through which
every write goes with the projection refresh in its transaction, as do the
purge worker and the job worker. A larger writing pool would not help: SQLite
has one writer at a time, and a second connection would only wait for the
first. A file-backed
database adds a pool of four read-only connections (`connect_read_pool`,
opened once the schema is migrated; `Connections` carries both), and what only
reads goes there: REST's `GET` handlers and the read-only `POST`s (gallery and
image bundles, portrait images, relation labels, pedigrees), the tree guard,
GraphQL queries and the fields of the objects they return, and the projection
service's pedigrees, searches and projection reads. Under write-ahead logging
a reader waits neither for the writer nor for another reader, so the
application stays readable while an import holds the writer for its whole
transaction; a reader sees the last committed state, and a request reading
after its own write committed sees it. A projection a read finds missing or
outdated is built on the writer, which no read holds. The read connections open the
file read-only, so a write routed to them fails instead of competing. An
in-memory database, which a second connection could not share, and PostgreSQL,
whose pool already reads concurrently, use one pool for both. A job's status
is still answered from the worker's in-memory progress while this process
runs the job, on REST and GraphQL alike, and the tree guard skips its lookup
for that one request, so the poll waits for nothing even on a single
connection. A cancellation request is answered the same way
([§6.3](#63-job-cancellation)).

**Query planner statistics.** SQLite plans a statement from statistics
`ANALYZE` gathers, and without them reads `tree_id = ? AND person_id IN (…)`
from the tree's whole index instead of one lookup per identifier. A whole-tree
rebuild — an import's, a duplication's — gathers them in its transaction, as
its last bulk write (`refresh_statistics`). `ANALYZE` loads them into its own
connection only, and a connection keeps those it loaded with the schema: a
connection of the read pool opened before an import would plan with the
empty tables' for as long as it lives. So the rebuild moves the schema
version with them — the schema itself unchanged —, and at its commit every
connection to the file, of this process or another, reloads the schema and
the statistics before its next statement, and replans what it keeps
prepared. A process starting re-analyzes the tables whose size drifted since
(`PRAGMA optimize`), before its read pool opens. PostgreSQL keeps its
statistics itself.

A request takes little from the pool. It runs at most four statements at
once — what the read pool of a SQLite file holds, and what leaves a
PostgreSQL pool room for the requests beside it: a read that needs more
rows than that at a time runs them in groups of four at most, one after
the other (a guard of the statement counts fails on five,
[Development §2.8](development.md#28-guards)). And no connection of the
pool is kept for anything else than a request: under PostgreSQL, a process
listens to the notifications of the others on one connection of its own,
opened beside the pool, for every channel
([§6.5](#65-waking-the-worker)).

**PostgreSQL pool and session limits.** Each process connects with a pool
and three session timeouts of its own (`DatabaseSettings`), which the
`OXIDGENE_DB_*` variables replace
([Quickstart](quickstart.md#server-configuration)): at most ten
connections, a request waiting thirty seconds for one; the connection that
listens to the other processes' notifications is opened beside the pool
and is not counted in it, so a deployment's PostgreSQL must accept one more
connection per process than its pool size. A process answering
requests cancels a statement after 120 seconds (`statement_timeout`), waits
30 seconds for a lock — the tree another writer holds — before answering
`503 busy` (`lock_timeout`), and ends a session left idle in a transaction
for 300 seconds, releasing its locks
(`idle_in_transaction_session_timeout`). A process running jobs sets no
statement nor idle limit — an import holds one transaction for as long as
it lasts and computes between its statements — and waits 300 seconds for a
tree. A server that runs the jobs itself, on SQLite or with a filesystem
media store, takes the worker's limits. The limits are session parameters
given at connection, so they hold for every connection of the pool; SQLite
has none of them, its one writer waiting as the busy timeout says.

**Migrations at start.** The server and the worker each bring the schema
up to date when they start, and a deployment starts several replicas of
both at once. Under PostgreSQL the pending migrations run in one
transaction that first takes an advisory lock keyed by the schema
(`pg_advisory_xact_lock`), with the session's timeouts lifted for its
duration: the second process waits for the first to commit, then finds
nothing left to apply. A SQLite file has one writer, and one process to
migrate it.

### 4.1 Tree cache

The durable read models are database tables. What an API process keeps in
memory between two requests is one cache, the tree cache
(`oxidgene_service::tree_cache`, held by the projection service): work a
tree-wide read would otherwise redo on every request, and nothing the
database does not hold, so dropping any of it at any time changes no
answer, only the time of the next one.

**What it holds, per tree.**

- The place dictionary's reading of each place label the tree uses — the
  place it names, the homonyms it may name, or none, with their countries,
  regions and subdivisions as the dictionary writes them
  ([Place Dictionary §2.1](place-dictionary.md)). The statistics, the
  anomalies and the places not located otherwise read them on every
  request: 120 to 355 ms on a tree of 10,000 persons and 1,400 places, in a
  release build. A reading costs about 300 bytes, 0.4 MiB for such a tree.
- The tree's person projections, decoded
  ([Data Model §4.1](data-model.md#41-person-projection-person_denorm)),
  with the projection generation they were read at. The statistics, the
  anomalies, the duplicates and the ancestry completeness otherwise read
  and decode all of `person_denorm` on every request (75 to 125 ms for
  10,000 persons), and a pedigree reads its window's persons from them
  instead of the table when they are kept. They are shared read-only by
  the requests using them, never copied (copying 10,000 projections costs
  11 to 26 ms), and take 2.5 to 3.5 KB a person, 25 to 36 MiB for such a
  tree, estimated as twice their stored payload (a generated tree's 13 MiB
  of payload took 25 to 27 MiB once kept). Each projection is held once:
  the set a write gives way to (below) shares every projection the write
  left alone with the set that replaces it.
- The redactions of its restricted viewers (web build only,
  [Privacy §7](privacy.md#7-enforcement-points)), one per *viewer class*,
  with the redaction generation they were read at. A class is everything
  a redaction depends on besides the tree's rows: the redacting
  permissions of the viewer's access (`read_private`, `read_confidential`,
  `read_tags`, and whether the owner's exclusions apply), the access scope
  the viewer is limited to, none for the whole tree, and the calendar year
  the contemporary rule is applied in. A redaction holds what the rules
  decide for that class: the persons hidden and how each appears, the
  families whose content is withheld, the media and vignettes no portrait
  is drawn from, what each shown person's counts leave out, and the tree's
  hidden records of every kind — events, citations, notes, media, sources,
  repositories, places, media links and vignettes. Otherwise every request
  of such a viewer reads the tree's excluded persons, the stored inputs of
  the contemporary rule of every person, every family with its spouses, a
  scope's persons with the tree's family links, and the statements
  selecting every hidden record, one per kind, which the redaction itself needs for the
  media and counts it withholds — so the hidden records are kept with it
  rather than read again. On a generated tree of 10,000 persons, release
  build, the pedigree page's three requests cost an Editor kept from 2,000
  excluded persons, a Visitor kept from 3,300 private ones and a Guest
  scoped to a few persons 116, 156 and 222 ms with the redaction built
  and 18 to 23 ms with it kept under SQLite (the owner's: 8 ms), and 153,
  273 and 690 ms built against 64 to 91 ms kept under PostgreSQL (the
  owner's: 106 ms). Those redactions take 0.15, 0.6 and 1.2 MiB, estimated
  from the sizes of their sets (16 bytes an identifier, the hash tables'
  buckets and control bytes included); the bytes the allocator holds more
  once one is kept matched the estimate within 0.01 MiB.
  Nothing else of a request is kept: the access it resolves,
  the pseudonyms its placeholders carry — drawn afresh for each request,
  so that no two responses link a placeholder
  ([Privacy §7](privacy.md#7-enforcement-points)) — and the records it reads
  stay with the request.

**Why the projections are never stale.** Database triggers move the tree's
projection generation (`projection_state`) in the transaction of every
write to its `person_denorm` rows, whichever process makes it — a
mutation's refresh, an import, a rebuild after a schema version change, a
purge — so it moves exactly when, and as soon as, the table's content does,
for every API process and worker sharing the database. A request reads the
generation first, one primary-key read, and uses the kept projections only
if it equals theirs. Otherwise the next request reading the whole tree
reads the generation and the rows in one read transaction, whose
statements all see the database as its first one does — SQLite's deferred
transaction under write-ahead logging, PostgreSQL's `REPEATABLE READ` — so
the set it keeps is the table's content at exactly the generation it is
stamped with. A request therefore sees every write committed before it
started, as it would reading the table. A pedigree that finds the kept
projections current also skips the tree's materialization check, which
they were read after.

**A write patches the kept projections.** The request that finds them
outdated does not read the tree again. The triggers stamp every row
written with the generation its write moves the tree to
([Data Model §4.1](data-model.md#41-person-projection-person_denorm)), so
the rows written since the kept generation are an index range read: the
request counts them and, when they are at most a quarter of the kept
projections, reads and decodes those alone and builds the next set from
the kept one — the rows written in place of theirs, every other projection
shared with the set being replaced, which the requests still reading it
keep whole. A deleted row leaves no stamp: the tree's row count tells that
some are gone, when it is not that of the kept persons and those newly
written, and the tree's person ids, read from the same index, tell which.
Past a quarter — an import, a whole-tree rebuild — or when a row of
another schema version is among those written, the kept set is dropped
first, its memory given back, and the table read whole: the two sets are
never held at once. On a generated tree of 100,000 persons (release build,
SQLite), the statistics requested after an edit took 6.3 s of processor
time when the edit cost the kept set, against 3.7 s with it kept; patched,
they take what they take with it kept, 2.4 s either way, the patch itself
4 ms for the few rows the edit rewrote where reading and decoding the
100,000 takes 1.4 to 3.1 s.

**Why the readings are never stale.** A reading depends on the label and the embedded
dictionary alone, so no write can make one wrong, in this process or
another. What depends on the tree is read from the database on each request
and applied then: which places are used and how often, and a place's own
coordinates, which win over its label's. The weighing of homonyms against
the tree's other places is applied then too, because it depends on which
places a request weighs and how: the statistics weigh each place by its
usages, the anomalies each place once. A place created or renamed is read
when a request first needs its label; the next request reading all the
tree's places (the statistics, the places not located) drops the readings
of labels no place of the tree bears any more — a place renamed, merged or
deleted.

**Why a redaction is never stale, nor another viewer's.** Its key is the
tree and the viewer class, and the class is made of the access the request
resolves from the database at every request
([Authorization §4.1](authorization.md#41-resolution)) and of the server's
clock: nothing a client sends, no session, no user. Two viewers share a
redaction exactly when their classes are equal, and then it is the same:
the build reads the class and the tree's rows, nothing else about the
viewer — a role, a user, a share link reach it only through the class,
which is the one value the build receives. The tree's rows are covered by
the *redaction generation* (`projection_state.redaction_generation`,
[Data Model §4.1](data-model.md#41-person-projection-person_denorm)), which
database triggers move in the transaction of every write to a table a
redaction reads — the tree's settings, persons, families and their links,
events, citations, notes, media, media links, vignettes, sources and their
repositories, places, the stored inputs of the contemporary rule, the
exclusions and their union, the access scopes and their persons — and of
every change to a membership's role, scope or expiry, a share link's
revocation, scope or expiry, and their deletion, whichever process makes
it. A request about a tree with a redaction kept reads the generation
first, one primary-key read, and uses the redaction of its class only if
it was read at that generation and for the current year; otherwise it
drops the tree's redactions read at another generation or for another
year, gives their memory back, and builds its own, stamped with the
generation read *before* the build. A write committed meanwhile leaves the
redaction newer than its stamp, never older, and the next request builds
it again. The rows a redaction's build rebuilds when stale — the union of
the exclusions, a scope's persons, the stored inputs of the contemporary
rule ([Authorization §6.5](authorization.md#65-access-scopes)) — move the
generation when they are written, so a redaction is used only while those
rows are what its build found current; the lists that read them in SQL
read them current too. When the generation cannot be read — a failure of
the database, a tree without its row — the redaction is built without the
cache and not kept: a request never falls back on a redaction it could not
check. A new year is a new class: the first request of the year finds no
redaction of its year, and the year's change of who is contemporary
applies at once.

A stale redaction is built again from the tree's rows, never patched with
the writes since. What a write changes in a redaction is not local to the
rows it wrote — a date entered can change whom the contemporary rule
covers, an exclusion reaches a branch, a
scope follows family links — and a patch that fell short of one such
reach would show a viewer what the rules withhold. The build it would
save is the 0.1 to 0.7 s above, once per write and viewer class.

**Bounds.** Two scopes, chosen by the binary:

- *One tree* (desktop): one person works on one tree at a time, so the
  first request about another tree drops everything kept for the previous
  one. The tree is kept within 512 MiB of estimated bytes, the projections
  of about 150,000 persons, so that a very large tree does not stay
  resident on a personal computer.
- *Shared* (server): trees are kept within a budget of estimated bytes,
  `OXIDGENE_CACHE_MIB` (256 MiB by default, a quarter of the backend's
  memory limit in the Helm chart); a tree that does not fit makes room by
  dropping the least recently used others. A budget of `0` keeps nothing.

A tree whose projections alone exceed the budget is not kept, in either
scope, and the tree-wide computations read it a page at a time (below).
A set read whole that turns out not to fit — the readings and redactions
kept beside it left it no room — is held only by the requests reading it,
which share it through a reference that keeps nothing alive once the last
of them ends. The ancestry completeness needs one person's ancestors:
when the tree's projections are not kept it reads those alone, a
generation at a time.

**Tree-wide reads.** The statistics, the anomalies and the potential
duplicates read a tree through one path
(`oxidgene_service::service::tree_read`), whatever its size: they fold over
pages of the projections of the persons their viewer sees, in person
order. The set the cache keeps is one page, shared, never copied. When
nothing is kept, the sum of the tree's stored payload lengths — read from
the values' headers by one statement (`octet_length`), without reading
the payloads — estimates its decoded projections at twice that: a tree
that would fit the budget is read whole and kept, as above (an export
reads such a tree whole too, §6.2); any other is
read 1,000 rows at a time by keyset (`person_id` after the last one read,
an index range of `(tree_id, person_id)`), all pages in one read
transaction as a whole read is, so that the pages are the tree as of one
instant. Each page is decoded on the blocking pool, redacted for a
restricted viewer exactly as the whole set would be
([Privacy §7](privacy.md#7-enforcement-points)), handed to the computation
and dropped; nothing of it is kept for the next request. Such a read holds
a connection of the read pool until it ends, so the computation reads
anything else before or after it.

What a computation keeps of a page is what it needs to give the answers
it gives over the whole set, identical to the figure, the item and the
order:

- The statistics and the anomalies join persons across the tree — a
  parent's birth, a spouse's death, a line of descent, siblings, every
  spelling of a name or a place — so they keep each person's projection
  less what they never read: the other names, the portrait, the tags other
  than the one a page is limited to, the names the links repeat of
  relatives, the events' tags, and the ages of events (statistics) or
  their descriptions (anomalies, and statistics but for occupations).
- The potential duplicates keep, in one pass, each person's folded name
  and, for a person with a surname and a given name, the record the
  comparison and the score read — folded names, the years and days of
  birth and death, the birth place, the ids of spouses, parents and
  family — in the block, surname and first given name by sound, it is
  compared within: 429 bytes a person measured on that tree, the maps'
  slots included, 41 MiB for 100,000 persons
  (`DuplicateIndex::estimated_bytes`). That is their bound; nothing is
  read or decoded a second time but the persons of the 500 pairs kept, for
  their rows.

On the generated tree of 100,000 persons with a budget of nothing
([Development §2.1](development.md#21-build-and-quality), release build,
SQLite), the statistics, the anomalies and the duplicates read whole
peaked at 888, 1,278 and 1,285 MiB of resident memory in 3.4, 3.4 and
2.1 s; read by pages, at 629, 592 and 544 MiB — no more than the process
already held from the steps before — in 5.1, 4.5 and 3.2 s. The time is
the price of a hundred pages instead of one statement.

Every tree no request has used for an idle delay is dropped:
`OXIDGENE_CACHE_IDLE_SECS`, five minutes by default, on the server and the
desktop alike. Moving between a tree's statistics, tools and pedigrees takes
seconds or minutes, and each return within the delay is answered from
memory; past it, reading the tree again costs a fraction of a second, less
than holding its data for good. A task sleeps until the next tree is due and
ends once nothing is kept, so an idle process does no work for the cache.

A tree keeps at most eight viewer classes' redactions, the least recently
used dropped first, so that classes nobody uses any more — a scope
replaced, a year past — age out rather than pile up; each counts toward
the budget with the rest of its tree. A tree's redactions are dropped at
once, in the process that makes the change, when the tree is deleted or
purged, when its settings or visibility change, when a membership's role,
scope or expiry changes or the membership ends, and when a share link
changes or is revoked; other processes drop them at their next request
about the tree, the generation having moved, or when the tree goes idle.
An expiry passing is no write: the viewer's next request resolves another
access, and the redaction of the class it no longer holds ages out. The
desktop and the web build's `none` mode serve the local owner alone,
whose redaction is unrestricted and built without a read: they never keep
one.
The place dictionary's index, which place searches build and every tree
shares, is not part of the cache but follows the same delay: released once
no lookup has used it for that long, built again by the next search
([Place dictionary §2.1](place-dictionary.md)).

Whatever is dropped — by a change of tree, the budget, idleness, or a
redaction found stale or revoked — is freed
on the blocking pool and the allocator's free pages are then handed back to
the system (`malloc_trim`, [§6](#6-asynchronous-processing)); what a
request still in flight holds is freed when it ends, and the release after a
burst of requests (`oxidgene_api::memory::release_when_idle`, over
`oxidgene_service::memory`) hands it back.

**Concurrency.** Requests arriving together for the same tree's missing
readings, its projections, or its redactions, wait on one another and read
them once.

### 4.2 Stored crops

The picture cut out of a page for a vignette
([Data Model](data-model.md#vignette)) is stored in the media store the
first time it is cut, and read back from there afterwards. It is derived
data, like a thumbnail, and never a source of truth: a function of the
page's bytes, the rectangle and the size it is sent at alone, reproducible
from them at any time, named by no row, absent from every export, and
deleted as soon as no read can reach it.

**Why.** Cutting decodes the whole page: 10 to 72 ms of CPU per picture,
0.4 to 0.57 s per pedigree view on a tree of 248 vignettes, the same on the
desktop and the web, for every view of every card. A stored crop is a read
of a few kilobytes.

**What is stored.** The crop at each of the two sizes the routes send it at,
each when first requested: `card`, covering the 132-pixel square of a
portrait on a pedigree card, a result row or the events panel, and
`thumbnail`, fitted in the 400-pixel box of a profile, a gallery or the
media viewer — the bytes the cut produced, JPEG. The key is

```text
{tree_id}/crops/{vignette_id}/{fingerprint}-{card|thumbnail}.jpg
```

under the tree's prefix, beside the originals. The fingerprint is the
SHA-256 of the version of the cut, the page's id, the page's content digest
(`media.sha256`), the rectangle and the size. A vignette has no rotation of
its own; the page's EXIF orientation, applied by the cut, is part of its
bytes and so of its digest. Nothing records a crop in the database: the
listing of the store is the only inventory, and the rows say which keys are
current.

**Never stale.** A read computes the key from the vignette and its page as
they are now, so a moved rectangle, a replaced file or a new way of cutting
(the version is bumped with any change to the cut, its sizes or its
encoding) names another key: the old object can no longer be read, and is
deleted (below).

**Creation.** Lazily, by the first request for a key that finds no object:
the page is read and cut on the blocking pool, at most as many cuts at once
as the process has cores, four at most, and the result stored. Requests for
the same key in one process take turns: the first cuts and stores, the
others read what it stored, so concurrent first views cut and write once.
Several processes sharing a store (web replicas) may each cut once and
write the same bytes. Once its pictures are read, a request that stored
crops reads their trees, vignettes and pages again — three statements
however many it stored — and deletes each object whose key is no longer
their current one: a deletion committed between its read and its write has
already run. A crop that cannot be stored is logged (its kind, never which
crop) and answered all the same. Nothing is cut when a vignette is created
or moved: an import creates hundreds that may never be viewed, and the
write would wait on the decode.

**Authorization.** Unchanged: a stored crop is read only by the two routes
that cut one, `GET /vignettes/{id}/image` and `/card` (which the desktop
shell proxies), after the checks they make: the vignette and its live page
in the tree, the page raster and held, and the viewer's access to the
vignette ([Privacy §3.2](privacy.md#32-records)). No address names an
object: the store is not served, an S3 bucket is private and nothing is
presigned, the server reads it. A hidden vignette's stored crop is never
read, for any viewer or surface.

**Caching.** The two routes are versioned by the vignette's version
([§4.3](#43-versioned-assets)), which the fingerprint's inputs make: a
moved rectangle or a replaced file is a new address, and its old one
redirects there.

**Deletion.** Each write deletes the crops it makes unreachable right after
its transaction commits; a failure is logged and left to the sweep.

| Event | Crops deleted |
|---|---|
| A vignette is deleted | Its own |
| A vignette's rectangle moves | Its own; re-attributing it keeps them |
| A page is deleted, or a document with its pages | Those of the page's vignettes, deleted with them |
| A page's file is attached or replaced | Those of the page's vignettes, cut from the bytes it held before |
| A tree is deleted | With everything under its prefix, by the purge |
| A person or an event is deleted, or a person merged | None: the vignettes showing them only lose that attribution, or follow the person kept, and a crop lives exactly as long as its vignette, its rectangle and its page's file |

The background worker's maintenance ([§6](#6-asynchronous-processing), every six minutes and at its start,
on the server's worker and on the desktop alike) sweeps the store for what a
crash, a failed deletion or a race left: the crops of a soft-deleted tree;
those of a tree the database does not hold, once the tree's id is a day old
(a store shared with another database, or a database recreated beside its
store, as a reimport after a schema change does); and in a live tree, those
of a vignette that is gone and those whose key is not its vignette's
current one. It lists the store before reading the rows, so a crop cut
meanwhile is not considered; deleting a current crop is harmless, as it is
cut again on its next view.

**Bounds.** At most two objects per vignette: on generated 3 MB camera
photographs (`just crop-bench`), 3 KB for the card and 32 KB for the
thumbnail, 8.5 MB for 240 portraits, against 66 ms of CPU saved per card
on every view after the first. No memory is kept between requests. The application reports no storage usage
figure, so none has to count them.

### 4.3 Versioned assets

Every asset the application draws or loads is named by an address that
changes when its content changes, and is answered as immutable: a client
keeps it for a year and never asks again, and an asset that changes is a new
address, drawn at once. No asset is served under a stable name with a
lifetime, and none is revalidated: there is no `ETag` and no conditional
request on these routes.

| Asset | Address | Version | `Cache-Control` |
|---|---|---|---|
| A medium's file, thumbnail and card rendition | `/api/v1/trees/{tree_id}/media/{media_id}/file`, `/thumbnail`, `/card` `?v=` | The medium's version | `private, max-age=31536000, immutable` |
| A vignette's crop, at thumbnail and card size | `/api/v1/trees/{tree_id}/vignettes/{vignette_id}/image`, `/card` `?v=` | The vignette's version | `private, max-age=31536000, immutable` |
| A user's avatar | `/api/v1/users/{user_id}/avatar?size=&v=` | The avatar's version | `private, max-age=31536000, immutable` |
| The statistics base map | `/api/v1/reference/basemap?v=` | The first 16 hex digits of the SHA-256 of the embedded file | `public, max-age=31536000, immutable` |
| The web bundle's WebAssembly and script | `/assets/{name}-dxh{hash}.{wasm,js}` | `dx`'s content hash | `public, max-age=31536000, immutable` (nginx) |
| The web build's locale files, fonts and stylesheet | `/assets/{name}-dxh{hash}.{json,woff2,css}` | `dx`'s content hash | `public, max-age=31536000, immutable` (nginx) |
| pdf.js | `/pdfjs/{release}/…` | The vendored `pdfjs-dist` release | `public, max-age=31536000, immutable` (nginx, the desktop's handler) |
| The desktop's silhouettes | `/oxidgene-media/silhouette/{sex}?v=` | The FNV-1a hash of the picture compiled in | `private, max-age=31536000, immutable` |

**Versions.** A version is 16 hexadecimal digits derived from what the row
already holds, so a payload naming a picture carries its version at no
extra query: an image source ([API Contract](api.md#image-sources)) has
it, and a client holding a medium's row reads it there.

- A medium's version is the first 16 digits of its content digest
  (`media.sha256`). It covers the file and its renditions: the thumbnail
  and the card are written with the file, in the same write, at
  content-addressed keys, and never regenerated in place; replacing the
  file replaces the digest.
- A vignette's version is the first 16 digits of the SHA-256 of what its
  crop depends on: the version of the cut, the page's id, the page's digest
  and the rectangle ([§4.2](#42-stored-crops)). The stored crop's
  fingerprint adds the size to the same inputs. A moved rectangle, a
  replaced page or a new way of cutting is a new version.
- An avatar's version is the first 16 digits of the digest of the uploaded
  image (`app_user.avatar_sha256`), which `avatar.version` carries.

A version reveals nothing a viewer of the picture lacks: a prefix of a
digest, never a rectangle, a key or a person.

**Answers.** Each route makes every check it makes for the content —
the record in the tree, the viewer's access to it ([Privacy §7](privacy.md#7-enforcement-points)) —
before it looks at the version, so a hidden picture is `404` whatever the
version asked, and a version is never a capability. Then:

- the current version is answered with the content, immutable;
- a missing or other version is answered `307 Temporary Redirect` to the
  current version's address, `Cache-Control: no-store`, with no content. A
  stale address therefore never holds the new content, in any cache: the
  content is only ever stored under its own version. A client that knows
  no version — an API client, a payload read before a change — reaches the
  content in one more request.

Media and crops also answer `Vary: Cookie, Authorization` in the web build
([Authentication §9.1](authentication.md#91-origin-headers-and-caching)), so a
browser shared by two accounts never shows one the other's copy.

**Clients.** The web client draws a held picture from its versioned API
address — `<img src>`, an SVG `<image>` — and the browser fetches,
decodes, caches and lazily loads it like any image; the desktop shell
serves the same paths from its own origin
([Cross-cutting Rules §7.1](cross-cutting.md#71-backend-exposure-before-authentication)),
relaying the backend's status and `Cache-Control` unchanged. The WebView
does not always honour that rule on the shell's own scheme: WebKit (Linux,
macOS), where the shell answers on `dioxus://`, keeps a subresource of a
scheme other than HTTP in memory for the window's life whatever its headers
say, and never on disk (`CachedResource::freshnessLifetime`); WebView2
(Windows), where it answers on `http://dioxus.index.html/`, applies the
rule like any HTTP answer. Only the version in the address makes a changed
picture show at once on all three; a stable address with a lifetime kept
the old picture on WebKit until the window closed.
Pictures used to travel to the web client inlined, as `data:` URLs of one
`image-data` request per screen, kept ten minutes in the client's memory
and lost on a reload. Measured on the end-to-end suite's generated tree of
portraits, crops and a register (`E2E_ASSET_REPORT=1`, release bundle,
50 ms of added latency, medians of five), a second visit after a reload
fetches no picture: a person page went from 5 API requests and 60 kB to 4
and 6.5 kB, its pictures drawn after 293 ms instead of 358 ms; a pedigree
view from 3 requests and 15.9 kB to 2 and 3.1 kB, 311 ms instead of 345 ms.
A first visit makes one request per picture rather than one per screen,
fetched in parallel; it transfers what the pictures weigh, where base64
inside compressed JSON weighs the same for a photograph and less only for
the fixture's synthetic gradients.

**Static assets.** The web bundle's WebAssembly and script carry `dx`'s
content hash in their name, and so do the files it fetches: the locale
files ([§7.1](#71-embedded-data)) and the font files, which the `asset!`
macro bundles under `/assets/`. Themes, the logo, the silhouettes and the
archive catalogue are compiled into the WebAssembly and change with its
hash. pdf.js lives under a directory named after its
release, `assets/public/pdfjs/{release}/`, which the desktop serves at the
same path. Two files keep a stable name, because they name the others: the
page (`index.html` and every client route), `no-cache`, and the deployment's
`runtime-config.js`, written at deployment and `no-store`.

**Losing access.** A picture already in a browser's cache stays readable
there after its viewer loses access: the server is not asked again. Signing
out, ending one's own session or deleting the account answers
`Clear-Site-Data: "cache"`, and so does any request whose session the server
finds ended — expired, ended elsewhere by *sign out everywhere*, revoked —
so the browser's copies go the next time that browser reaches the server
([Authentication §9.1](authentication.md#91-origin-headers-and-caching)).

### 4.4 JPEG XL

A JPEG XL file (`image/jxl`) is accepted wherever a JPEG, a PNG or a WebP
is — an upload on either surface, a GEDZIP entry, a picture any import brings — for
what it is good at: an archive scan stored at a fraction of its JPEG's
size. It is held as it arrived, and everything else is derived from it.

**Identification.** By content, never by name: a bare codestream starts
`FF 0A`, a file in the ISO BMFF container with the 12-byte `JXL ` signature
box (`00 00 00 0C 4A 58 4C 20 0D 0A 87 0A`). Its size, orientation
applied, is read from the header alone, and stored as `width` and
`height` like any picture's. Export writes it as itself: the GEDZIP entry
`media/{id}.jxl`, `FORM image/jxl`.

**Decoding.** `jxl-oxide`, a JPEG XL decoder in pure Rust (no C library,
no assembly, no encoder), on one thread, its `rayon` feature off as
`image`'s is. It is the only decoder of the format here: `image` has
none. A picture is rendered a band of rows at a time — about 8 Mi pixels a
band — into the result, each band scaled down as it arrives when the
result is to be smaller, so the decoder's working memory is that of a
band, not of the picture:

| One 6000 × 4000 colour scan, release build | Time | Peak memory |
|---|---|---|
| JPEG XL, lossy (`-d 1`, 1.7 MB), decoded whole in one render | 2.2 s | 625 MB |
| The same, thumbnail and card (in bands, each scaled as it arrives) | 2.0 s | 249 MB |
| The same, re-encoded for display (in bands, full size, then JPEG at quality 90: 4.0 MB) | 3.6 s, 2.0 s of it decoding | 285 MB |
| The same, a 600 × 400 crop | 0.21 s | 24 MB |
| JPEG XL, lossless (17 MB), thumbnail and card | 5.0 s | 179 MB |
| JPEG (quality 90, 4.4 MB), decoded by `image`, for comparison | 0.21 to 0.27 s | 73 MB |

Measured on fictitious generated scans, the fastest of several runs on a
loaded machine. Bands cost no time: their borders are a few rows of the
filters. The decoder's crates are built at `opt-level = 3`, like `image`'s:
at the size-optimised level of the rest, the same decodes took more than
twice as long.

**Bounds.** Every decode states the most bytes its result may hold, the
same ceilings every format has: 1 GiB for the renditions made at upload,
128 MiB for what one request decodes. The result's size comes from the
header, before anything is decoded; a result too large is decoded at the
largest whole fraction of its size that fits. The decoder's own
allocations are tracked and capped at 512 MiB, which a band stays well
under and which stops a header claiming a frame of billions of pixels.
Decoding runs on the blocking pool; on the server, whose profile unwinds,
a panic of the decoder ends that request or that upload's thumbnail, not
the process. The desktop's release profile aborts on a panic, for every
decoder alike.

**Derived pictures.** The thumbnail and the card are decoded at the
smallest fraction of the picture that still covers both (the longer edge
past 400 pixels, the shorter past 132), so a scan's own pixels are never
held to draw them; they are JPEG, or PNG when the picture has transparent
pixels, as for every format. A crop decodes its rectangle alone, at full
size within the 128 MiB ceiling and at a fraction of it past that: a JPEG
XL is never too large to crop.

**Display.** The original is sent to the engines that decode it, and a
re-encoding to the others, at the same versioned address
(`/media/{id}/file?v=`): JPEG at quality 90, or PNG when the picture has
transparent pixels, at full size within the 128 MiB ceiling (the viewer
zooms to the pixel, so the viewer's size is the picture's), at the
largest fraction that fits past it. The server decides from the request's
`Accept` header alone, never from the `User-Agent`: an explicit
`image/jxl` with a non-zero quality is an engine that decodes it, since
every engine that does names it, and `image/*` or `*/*` is not, since
every engine sends those for formats it cannot decode. Both answers carry
`Vary: Accept`; the client keeps whichever it was sent at the address, as
any versioned asset ([§4.3](#43-versioned-assets)). The re-encoding is made
on each request that misses the client's cache, as a crop is cut, and at
most as many at once as crops ([§4.2](#42-stored-crops)), which it counts
among; nothing of it is stored. Its file name in `Content-Disposition` is
the original's with the extension of what is sent. The download route
(`/media/{id}/download`) and every export always send the original.

The desktop shell relays the WebView's own `Accept` header to the
backend with each picture it proxies, so the WebView is answered as a
browser is. The region cropper and the identification boxes measure the
picture in its stored `width` and `height`, never in the pixels the engine
received, so they work on either answer.

Which engines decode JPEG XL (checked 2026-11; the sources are the
engines' release notes and source code):

| Engine | Decodes JPEG XL | Sends `image/jxl` |
|---|---|---|
| Chrome, Chromium, Android WebView | Since 155 (2026-10), by default; 145–154 behind a flag | Yes |
| Firefox | Since 158 (2026-10), by default | Yes |
| Safari, WKWebView (the desktop on macOS) | Since Safari 17 / macOS 14 and iOS 17, still images only | Yes |
| Edge, WebView2 (the desktop on Windows) | No | No |
| WebKitGTK (the desktop on Linux) | When built with libjxl (`USE_JPEGXL`, the default since 2.42): Debian 13 and Fedora 43 do, Ubuntu 24.04 does not | When it decodes it |

So Windows desktops, Linux desktops on a WebKitGTK built without libjxl,
and the older browsers the web build still runs in are sent the
re-encoding.

---

## 5. Frontend Architecture

- Dioxus components crate (`oxidgene-ui`).
- Shared between web and desktop targets.
- Communicates with the backend through REST, with its typed `ApiClient`;
    GraphQL serves other clients of the web deployment.
- In the browser, `oxidgene-web` compiles the shared UI to WebAssembly and
    injects the separately deployed Axum API URL.
- On desktop: points to `http://127.0.0.1:<port>` served by the embedded Axum server,
    which answers only requests carrying the token generated at launch
    ([Cross-cutting Rules §7.1](cross-cutting.md#71-backend-exposure-before-authentication)).
- The embedded and standalone servers bind to loopback by default. Before
    authentication and authorization ship, no deployment exposes Axum directly
    to an untrusted network; a container that listens on its private network is
    reachable only through a trusted same-origin gateway.
- The UI draws a held picture from its versioned address
    ([§4.3](#43-versioned-assets)): the API's on the web, the shell's own
    origin on the desktop. Other API URLs never become links, image sources,
    redirects, or new-window destinations; files the UI saves or a script
    reads come through `ApiClient`.
- Geneanet import separates control and data planes: REST/GraphQL carry import
    metadata and local paths, while the login WebView and embedded backend
    exchange media bytes through their shared filesystem. Before returning a
    job id, the backend copies those local inputs into durable `MediaStore`
    objects; no Geneanet media byte payload is uploaded through either API
    surface and no worker depends on WebView-owned temporary files. A runtime
    local-file capability guards both API surfaces, defaults to disabled, and
    is enabled only by the embedded desktop backend; the standalone server
    cannot consume or materialize client-supplied filesystem paths.

The UI specifications — [Common UI](ui-common.md), then one per page, modal
and flow — are listed in the [specification index](index.md).

### 5.1 Client response cache

The UI's `ApiClient` (`oxidgene_ui::api`, its cache in `api/cache.rs`)
keeps the answers of the reads it sends, so that the second component of a
page asking what the first asked, or the next page asking it again, does not
wait for the network. Like the tree cache ([§4.1](#41-tree-cache)) it holds
nothing the server does not: dropping any of it changes no answer, only the
time of the next one.

**What it holds.** The body of each successful `GET` the client sends
through its cached reads — a tree's records, projections, dictionaries and
settings, the tree list, the recent persons of several trees, the reference
data, the export destinations — keyed by the request: its path, then `?` and
its serialised query when it has one. An error is never stored. Around it go
the reads of what changes without the client's writes or must be current
when shown — the session, the account and its sessions, notifications,
invitations, a tree's members, share links, share candidates, exclusions,
an export — every `POST` that only reads, and every write.

**Bounds and lifetime.** An answer is served for 30 seconds after it was
stored and no longer (`CACHE_TTL_SECS`), and the cache holds 256 answers at
most (`CACHE_MAX_ENTRIES`): storing one first drops the expired ones, then,
at the limit, the oldest. It has no byte budget beyond those 256 answers. It
lives as long as the client — the browser tab, the desktop window — in its
memory only.

**One request per key.** While a read of a key is in flight, the others
asking it wait for it, then take the answer it stored: a page whose
components mount together sends each read once. The key's gate goes with
the last request holding it, when it ends or when its future is abandoned
— a resource re-run or unmounted midway — so the gates never outnumber the
reads in flight. A read the network failed is asked again under the same
gate ([Cross-cutting Rules §6.4](cross-cutting.md#64-connectivity)).

**Invalidation.** Each key is about one tree (a path under
`/api/v1/trees/{tree_id}`), about several trees or none in particular (the
tree list and the recent persons of several trees), or fixed (everything
else). Every write the client sends — a `POST`, `PUT`, `PATCH` or `DELETE`
the server accepted — is recorded in one place, where its path lands:

| Write | Answers dropped |
|---|---|
| To a tree (`/api/v1/trees/{tree_id}/…`) | That tree's, and those about several trees |
| Elsewhere (a tree created, the account, the instance's users, an invitation answered) | Those about several trees |
| Any | Never the fixed ones, which only their lifetime ends |

An answer fetched across a write to what it reads is not stored: it may
predate the write. The client is told of a change it did not send by
`invalidate_tree` — an import that ran in the tree, the reader's Refresh —
and by `invalidate_tree_list` — an importing card's job that ended — which
count as a write there.

**Write generations.** Every recorded write counts in the global
generation, and a write to a tree in that tree's too. The views read them
as signals (`oxidgene_ui::writes`, provided by the application shell): a
resource reading the generation of the tree it draws runs again after each
write to it, whichever component sent the write, and one drawing what lies
outside any tree — the home page's list, the account's sessions, the
instance's users, the invitations — reads the global one. No component
hands another a callback to say it wrote. The views are told from a task,
never while a component renders, and only once no write is in flight: a
form saving its fields one request after the other refreshes them once, at
its end. A view keeps what it shows while it reads again
([Cross-cutting Rules §6.2](cross-cutting.md#62-loading)); a form seeds its
fields once, so what the user typed survives a reload of its lists. The
tree metadata the pages share (`components/tree_cache.rs`) is kept with the
generation of its tree when it was read, and read again once that moved.

**Another client's writes.** A write the client did not send — another
tab, another user, a worker, the desktop's assistant — reaches it only once
the answers it changed expire: they are stale for 30 seconds at most, or
until the reader's Refresh on the web drops the tree's answers. Revalidation
by the server would enter at two places: the one read that fetches and
stores an answer (`fetch_and_cache`), which would keep an expired answer
with its validator — an `ETag`, the tree's projection generation — and ask
for it conditionally, a `304` renewing its lifetime; and a server's notice
that a tree changed, which would be recorded as `invalidate_tree` records
it.

---

## 6. Asynchronous Processing

- Imports and exports are durable background jobs. The database is the source
    of truth for job state, progress, results and worker leases; Redis
    remains reserved for authenticated sessions and is not a job queue. A job
    ends `completed`, `failed` or `cancelled` ([Job cancellation](#63-job-cancellation)).
- The Axum API receives import files into durable staging storage, creates jobs,
    reports their status, and serves or redirects completed export artifacts. It
    never performs parsing, media ingestion, projection rebuilding or archive
    creation on an HTTP request task.
- A long-lived Rust worker claims jobs with expiring leases. PostgreSQL and S3
    permit independent scalable worker pods; SQLite and filesystem storage use
    the same worker code embedded in the single desktop or local backend.
    An idle worker does not poll: it sleeps until a job is queued
    ([§6.5](#65-waking-the-worker)).
- Import sources and export artifacts use job-scoped object keys. A
    worker's local files live in its working directory
    ([§8.3](#83-local-files)) and are scratch space only: removed when their
    job ends, swept once stale, and safe to discard whenever the worker is
    stopped.
- Staged Geneanet jobs record an explicit `media_fidelity`; workers reject
    incomplete payloads rather than infer a mode from a previous job format.
- ZIP creation and parsing run as bounded blocking work. Media are copied one at
    a time, as they inflate or as the store gives them, so memory usage is
    bounded by an individual file rather than the complete archive.
- A job's memory goes back to the system when it ends. Every binary pins
    glibc's mapping threshold at 1 MiB first thing in `main`, so a buffer
    that large — a photograph's file, its decoded pixels — is unmapped when
    freed instead of staying in a thread's arena. After each job the worker
    frees the statements SQLite's writer keeps prepared, whose inserts of
    hundreds of rows weigh tens of megabytes
    (`oxidgene_db::repo::release_prepared_statements`), then returns the
    arenas' free pages (`malloc_trim`, `oxidgene_service::memory`). Other platforms' allocators already return
    large blocks. Images are decoded at most eight at a time whatever the
    machine (`oxidgene_core::resources::decode_worker_limit`), each held only
    while it is processed.
- At most one import or export job is active for a tree. A worker asked to
    stop gives its job back to the queue; an expired lease makes the work of
    a worker that disappeared claimable again
    ([Stopping a worker](#66-stopping-a-worker)); terminal jobs release the
    tree and retain their result for a bounded period.
- What a job leaves behind is bounded. Its payload (a Geneanet import's
    collection, fetched URLs and archive names) is cleared when it ends,
    whether completed or failed. An export artifact can be downloaded for an
    hour after completion, however many times, then no more. Every worker, at
    start and then every six minutes, deletes the expired artifacts, the rows
    and objects of jobs ended more than a day ago and the objects under
    `jobs/` that no job needs any more (no row, or ended without an artifact)
    once they are a day old, sweeps the stored crops no read reaches any
    more ([§4.2](#42-stored-crops)), and rebuilds the projections of the
    trees an upgrade outdated, one tree and one transaction at a time
    ([Data Model §4.4](data-model.md#44-refresh-and-consistency)). Purging a
    tree deletes its jobs' objects before the rows cascade away.
- A crafted file cannot stop the queue. Readers parse on the blocking pool
    behind a task boundary, so a reader that panics fails its job as
    unreadable input (`invalid_job_input`) instead of reaching the worker. The
    worker loop runs on a task of its own and is restarted if it panics: so
    it is in the web worker, built to unwind on a panic (the `server` Cargo
    profile, [Cross-cutting Rules §5.4](cross-cutting.md#54-operational-behavior)).
    The desktop's release aborts on panic, and any process can be killed, so
    a job is also failed unrun (`job_attempts_exhausted`) once its worker has
    disappeared under it twice in the same phase, or once it has been
    started more than three times: a job that brings the process down is
    retried once, not forever ([Stopping a worker](#66-stopping-a-worker)).
    Other failures report
    `job_failed`.
- An import is all or nothing. Its rows, the media it stores beside them,
    their projections, its history entry and the job's completion are
    written in one database transaction, which a cancellation or a failure
    rolls back, and the media files it stored are deleted unless that
    transaction commits ([§6.3](#63-job-cancellation)). An import that
    stopped with its process committed nothing: it is simply run again.
- The UI hides transport orchestration: one action starts a job, progress is
    followed by a long poll that the server answers when the job changes
    ([§6.4](#64-waiting-for-a-job)), and a completed export starts a normal
    browser download with `Content-Disposition: attachment`.

### 6.1 Import Job Flow

```mermaid
flowchart LR
    UI -->|upload| API
    API -->|source| Store[S3 / filesystem]
    API -->|create| Jobs[(background_job)]
    Worker -->|claim with lease| Jobs
    Worker --> Store
    Worker --> Executor[Shared ImportExecutor]
    Executor --> DB[(PostgreSQL / SQLite)]
    Executor --> Media[S3 / filesystem]
    Worker -->|progress and result| Jobs
    UI -->|poll| API
    API --> Jobs
```

The API streams an uploaded source to durable storage before creating the job.
For Geneanet, it similarly copies the `.gw`, every selected data archive, and
every gathered medium from the desktop filesystem into job-owned objects before
returning `202` or a GraphQL job id. The worker copies inputs to disposable
scratch space, selects the GEDCOM, GEDZIP, GeneWeb, or Geneanet importer, then
writes the rows, rebuilds projections, records the import in the tree's
history and completes the job with a serializable summary, all in one
transaction. A terminal job removes all of its staged input objects.

A GEDCOM, GEDZIP or GeneWeb file import is streamed: what it holds does
not grow with the tree. A blocking thread reads the file one record at a
time (`oxidged`'s `GedcomStreamParser`; a GEDZIP's `gedcom.ged` as it
inflates; a GeneWeb `.gw` converted first to the GEDCOM it stands for, in
scratch space) and converts it in batches of 500 records
(`oxidgene_gedcom::import::engine`), each crossing a channel two batches
deep to the job's transaction, which inserts it and lets it go. The
records are read four times. A first reading gives every record its
identifier by its xref, so that a pointer resolves whatever the order of
the file, and keeps the text of the shared notes. Then the records the
others point at are converted — repositories, sources, media and the
families' own rows — then the persons, then the families' members and
events; a row naming a record a later batch writes (a source's repository,
a witness not read yet) waits for it, and the links only a person states
(an individual's `FAMC` and `FAMS`, an `ASSO` to a family) wait for their
family. A place a later record gives coordinates or tags is written again
at the end. Once every row is written, a last reading computes the kept
GEDCOM a batch at a time: each batch of records converted again, beside the
rows of what it points at, exported and compared with the file. A GEDZIP's
media are copied from the archive to the media store, through a scratch
file, as the batch naming them is written, so the transaction holds the
writer while they are stored, and the tree's media quota fails the job
(`quota_exceeded`) as soon as a medium passes it. What stays in memory is
the identifier of every record, the shared notes' text, the places, the
tag vocabulary and the documentation records' rows, which kept GEDCOM
reads; the projections are built and written 500 persons at a time
([Data Model §4.4](data-model.md#44-refresh-and-consistency)). The
figures of `just scale-large` are in [Development §2.1](development.md).
Under SQLite, in write-ahead-log
mode, the pages an uncommitted transaction writes go to the `-wal` file
rather than to memory once the page cache is full, so a long import costs
disk until it commits, not RAM; PostgreSQL keeps them in its own buffers and
files.

### 6.2 Export Job Flow

```mermaid
flowchart LR
    UI -->|create export| API
    API -->|create| Jobs[(background_job)]
    Worker -->|claim with lease| Jobs
    Worker --> Executor[Shared ExportExecutor]
    Executor --> DB[(PostgreSQL / SQLite)]
    Executor --> Media[S3 / filesystem]
    Executor -->|artifact| Store[S3 / filesystem]
    Worker -->|progress and artifact key| Jobs
    UI -->|poll| API
    API --> Jobs
    UI -->|download when ready| API
    API -->|stream or redirect artifact| Store
```

An export job writes a `.ged` for its destination program or a GEDZIP. The
export executor reads the tree's records, writes the file to disposable
scratch space — the GEDCOM text straight into the file, or into the
archive's `gedcom.ged` entry, as the writer produces it, then each medium
streamed from the media store into its entry, one at a time — and uploads
the completed artifact. The status
response exposes a same-origin download URL, with its expiry, only while the
completed artifact can be downloaded; the UI then starts the browser download
automatically, and offers to download it again until it expires. The artifact
is a full copy of the tree and its media, so it is kept one hour after
completion whatever the downloads — long enough to retry a save that went
wrong — and then refused and deleted. An export's history entry and its
completion commit together.

How the tree is read follows the decision the tree-wide computations make
(§4.1, *Tree-wide reads*; `ProfileService::reads_whole`, one function for
both): a tree whose projections the cache keeps, or whose stored payloads
estimate decoded projections within the cache's budget, is read whole —
every table at once — and written whole, as exports always were; any
larger tree is read by pages, so that the export's memory does not follow
the tree's size (`oxidgene-service::service::gedcom::export_read`,
`export_pages`, `export_write`):

1. **One read.** Every table of the tree is read once, 2,000 rows at a time
   in id order, the next page asked for while the last one is spooled (keyset on the `(tree_id, id)` indexes; the tables without
   one by the ids of a page of their parents, as the whole read does). A
   page of the export is the persons, families, sources, repositories or
   pages of documents of a run of 2,000 ids; each row read is written to
   the spool of every page that holds it, files of the job's scratch space
   removed with the export: a person's names, family links, events (and
   the family events the person witnesses), witnesses, citations, notes,
   media links and crops; a family's links, spouses, events, witnesses,
   citations, notes, media links and crops; a source's notes and
   repository links; a repository's notes; a page's notes, its
   document's and its crops. The places and the media are held, a few
   hundred bytes each; the rows are routed by sorted lists of the persons',
   families', sources' and media's ids (16 bytes each) and an index of the
   events' pages (20 bytes an event). A scope or a person-level privacy
   option ([Privacy §8](privacy.md#8-exports)) takes its skeleton from the
   same rows: each reduced to its ids and the fields the rules read, 40 to
   140 bytes. The cut runs over it, and what survives is kept as filters of
   ids by table, the survivors or those left out, whichever are fewer; the
   records written are numbered from the ids (the export's context,
   `oxidgene_gedcom::export::ExportContext`, 20 bytes a record, the shared
   note records' texts once, the documents' page counts) — what makes a
   pointer from one page to a record of another resolve. The kept GEDCOM
   rows are scanned once: the records kept whole are held, the rest is put
   back with the page of its record.
2. **Pages.** Each page is read back from its spool once, on a thread of
   its own two pages ahead of the writer, cut, put in the order of the
   whole read, and its records built as a dataset of their own by the same
   code that builds the whole tree's.
3. **Writing.** `oxidged`'s streaming writer writes exactly what its
   in-memory writer writes of the whole dataset once its survey knows
   every record's tag and identifier: these are declared from the
   export's numbers, before any record is built (`StreamSurvey::declare`,
   about 100 bytes an identifier), and each page is then built once and
   written as it comes; a GEDZIP's `gedcom.ged`, whose header declares in
   `HEAD.SCHMA` the extension tags the records used, gets its header last,
   `oxidged` holding the body in a temporary file. The records
   are built as GEDCOM 5.5.1. A `.ged` streams when its destination writes
   5.5.1 and its folds read nothing but the record they fold (any 5.5.1
   importer, FamilySearch, Geni, Généatique, WikiTree); a GEDZIP, converted
   to 7.0 record by record, streams unless some media are kept as extension
   records, which only a rewrite of the whole dataset expresses. Otherwise
   (Geneanet, Ancestry, a GEDCOM 7.0 destination…) the pages are collected
   into one dataset, written whole.

Either way, the file is the same bytes: whole or by pages, two records a
page or 2,000, the records in the order of their ids.
On a generated tree of 100,000 persons (`just export-memory`), read whole
the export peaks at 1.1 GiB in 7.4 s, 6.1 s of it the read; read by pages
it peaks at 135 to 140 MiB, 244 MiB when private persons are left out
(the skeleton of the cut), in 9.3 to 9.7 s (11.2 s leaving private
persons out): the read with its spooling takes 7.2 to 7.6 s, the pages'
building and writing under 2 s.

The archive's `gedcom.ged` is GEDCOM 7.0, as GEDZIP requires, written by
`oxidged` from the records a `.ged` export builds (see
[API Contract §4](api.md#gedzip)). GEDZIP compresses that textual entry with
Deflate. Media formats
that already carry compression (JPEG, PNG, GIF, WebP, and PDF) are stored
without recompression; raw or potentially uncompressed formats such as BMP and
TIFF remain Deflated. This keeps common exports bounded by I/O without inflating
raw scans.

### 6.3 Job cancellation

REST `POST /trees/{tree_id}/import-jobs/{job_id}/cancel` and
`…/export-jobs/{job_id}/cancel`, GraphQL `cancelImportJob` and
`cancelExportJob`, ask a job to stop ([API Contract](api.md#import--export)).
A queued job ends `cancelled` at once, unrun. A running job stops
cooperatively at its next unit of work — a batch of rows, a medium, a staged
input, an exported medium — and its status reads `cancelling` until it has
undone its work and ended `cancelled`. A job that has ended is left as it
is.

**What is undone.** An import's rows are rolled back with its transaction,
history entry included. The media files it stored are outside that
transaction, and content addressing can make one of them a file the tree
already held. Before storing a file, the import records its key under its
own prefix, `jobs/{job_id}/created-N`; once the transaction has ended, the
recorded files no media row names are deleted, then the records. After a
rollback that is every file the import added and none the tree already had;
after a commit, only a file whose row was never written. The pass runs while
the job still holds its tree, before the job is marked ended, and is
idempotent: an import that stopped with its process takes back the previous
attempt's files before it starts again, and the maintenance sweep runs the
same pass before deleting the objects of a job no longer running. A cancelled
export deletes the artifact it may have stored. Scratch files go with the
job's working directory either way.

**Where the request goes.** A worker registers the job it runs in an
in-process registry — its progress, its cancellation token, and its
liveness, the entry existing — which status reads, the tree guard, the tree
list and cancellation requests consult before the database.

- *SQLite* (desktop, local server): the worker runs in the same process
  as the API, and the running import holds the only writer for its whole
  transaction, so the job writes nothing else while it runs: its progress
  lives in the registry only, its lease (a day long) is not renewed, and its
  cancellation is the token, set by the request in memory. A request for a
  job this process does not run yet — queued, or claimed and not yet
  registered — is a mark in the registry: the worker turns it into the
  job's token when it registers the job, or writes the cancellation of a
  queued job, and deletes its inputs, as soon as it is between two jobs and
  the writer is free. Statuses and the tree list report the mark meanwhile,
  so the request answers at once and waits for nothing. A mark lives in
  memory: a process stopped before the worker wrote it loses the request, and
  the queued job runs at the next start.
- *PostgreSQL* (web): workers run in their own pods, several at once, and a
  write waits for no other. The request writes the database: a queued job
  ends `cancelled` there at once and its inputs are deleted; a running one
  gets `cancel_requested`, which its worker reads with each progress report
  — at least once a second, as it renews its lease — and turns into its
  token. A job claimed with the flag set stops before it starts.

The worker then rolls back, takes back the stored files, records the job
`cancelled` (a failure records `failed`), and deletes what the job kept under
`jobs/`.

### 6.4 Waiting for a job

Clients follow a job by a long poll, the same on REST and GraphQL
([API Contract](api.md#waiting-for-a-job)) — no WebSocket or event stream,
which only one of the two surfaces could carry. A status read with `since`,
the `version` it last read, waits up to 25 seconds for the job to change
(`oxidgene_service::service::job_watch`). The waiting reads nothing: the read
subscribes to a `tokio::sync::watch` channel of its job, reads the job's
state once, and reads it again only when the channel signals a change.

- *Same process.* The worker of this process signals the channel when it
  registers a job, reports its progress, records a cancellation and ends
  it — the embedded worker of the desktop and of a SQLite server, whose
  progress lives in the registry ([§6.3](#63-job-cancellation)).
- *Other processes (PostgreSQL).* Every write to a job row — progress, a
  cancellation request, its end — sends `pg_notify('oxidgene_job', job_id)`,
  on the job's transaction when it has one, so the notification leaves when
  the write commits. Each API process listens on that channel
  ([§6.5](#65-waking-the-worker), *One listener per process*) and signals
  the channel of the job named; after a lost connection it listens again
  and wakes every waiter, since what it missed is unknown.

At most 256 reads wait at once in a process; past them a read answers at
once, and the client pauses before it asks again. A home page waits on the
active jobs only and reads the tree list again once one ends.

### 6.5 Waking the worker

An idle worker reads nothing while there is nothing to do: it sleeps until
there may be work (`oxidgene_service::service::job_queue`), then claims as
before, and keeps claiming until the queue is empty.

- *Same process.* Queuing a job — an uploaded file's import, a Geneanet
  import, an export — inserts its row in a transaction and, once that has
  committed, wakes the worker of the process through a `tokio::sync::Notify`.
  A cancellation the worker has to write under SQLite
  ([§6.3](#63-job-cancellation)) wakes it the same way. A worker busy at that
  moment finds the signal when it next goes idle and looks once more before
  it sleeps, so no signal falls between its last look and its sleep. The
  desktop and a SQLite server need nothing else.
- *Other processes (PostgreSQL).* The insert sends
  `pg_notify('oxidgene_job_queue', '')` in its transaction, so the
  notification leaves when the row is visible. Each worker's process
  listens on that channel and looks for work at each notification, and
  whenever it starts listening, at start and after a lost connection, since
  what it missed is unknown. A cancellation needs no
  signal there: the request writes the database itself, and a running job
  reads it with its next progress report.
- *Expired leases.* A job whose worker stopped is claimable again once its
  lease has run out. An idle worker reads when the earliest lease of the
  running jobs expires and wakes a second after it, so a stopped worker's job
  is taken over without anybody polling for it.
- *Maintenance and the safety net.* An idle worker also wakes for its
  maintenance pass (§6), and in any case a minute after it went to sleep.
  Nothing is expected to need that minute; it bounds how long a job waits on
  a path that misses its signal all the same — a connection pooler in
  transaction mode does not carry `LISTEN` — at two statements a minute
  while idle (the claim and the earliest lease) instead of one a second.

A running job reports its progress every second, whatever the idle worker's
pace: the report renews its lease and reads its cancellation under
PostgreSQL, and moves what its status reads show.

The web build's mail sender and notifications' long poll wake the same way
([Messaging and Notifications §3.3, §6](messaging.md#6-delivery-without-polling)):
a mail queued, or a notification written, wakes its process's sender or its
user's waiting requests in memory once the transaction commits, and other
processes through `pg_notify` on `oxidgene_mail` and `oxidgene_updates`;
the idle sender reads when its earliest pending mail falls due and a minute
after it went to sleep at the latest, and a waiting long poll reads nothing
until it is woken.

**One listener per process.** The four channels — `oxidgene_job`,
`oxidgene_job_queue`, `oxidgene_updates`, `oxidgene_mail` — are listened
to by one task per process on one connection
(`oxidgene_service::service::pg_notifications`, a `PgListener`), opened beside
the pool with the pool's own connection settings and kept for the life of
the process: a server and a worker each hold one connection more than
their pool, and none of the pool's. It listens to all four whatever the
process runs — a notification for a part that is not running there wakes
nobody — and each time it starts listening, at start and after a lost
connection, it wakes every part, since what was notified meanwhile is
unknown.

### 6.6 Stopping a worker

A worker stops in one of two ways, and the job it was running is treated
accordingly.

**Asked to stop.** On SIGTERM or SIGINT — a rollout, a node drained, the
desktop window closed — a worker claims no more job
(`BackgroundJobWorker::run_until`). A job it is running has a grace period
to end by itself: `OXIDGENE_WORKER_SHUTDOWN_GRACE_SECS`, 20 seconds by
default, 30 in the Helm chart (`worker.shutdownGraceSeconds`), none on the
desktop, where closing the window must not wait for an import. Past it the
job is interrupted: it stops at its next unit of work exactly as a
cancelled job does ([§6.3](#63-job-cancellation)) — its transaction rolled
back, the media it stored taken back — and is given back to the queue
instead of ended: `queued` again, its lease cleared, its inputs kept, and
the attempt it used handed back. Another worker — the next start, on the
desktop — runs it from the start. An interrupted job has ten seconds to do
so; whatever stops the process must leave it the grace period and those
ten seconds. The chart sets `terminationGracePeriodSeconds` to the grace
period plus fifteen; Docker's default of ten seconds does not, and kills
the worker during its grace (set `stop_grace_period`).

**Disappeared.** A worker killed, crashed or cut off leaves its job
`running` under a lease nobody renews; the job is claimable once the lease
has run out, and a SQLite process, the only worker of its database, ends
the leases of the jobs it finds running when it starts. Taking such a job
over is what counts against it:

- each start is an attempt, and a job started more than three times is
  failed unrun;
- the phase the job was in when its worker disappeared is kept on the job
  (`interrupted_phase`). A job whose worker disappears in the phase where
  one disappeared before is failed unrun at once: it died twice the same
  way — a file that crashes its reader, an import the machine has not the
  memory for — and a third run would end the same. A worker lost in
  another phase is the host's doing as far as anyone can tell, and the job
  is run again. Under SQLite a running import writes no progress to the
  database ([§6.3](#63-job-cancellation)), so its phase there is the one it
  was claimed in, and the second disappearance fails it.

Both end `job_attempts_exhausted`. A deployment therefore costs a long
import its progress, never its attempts: three rollouts during one import
used to end it failed.

---

## 7. Build & Testing

- Unified `justfile` for build, test, lint, format, migration, and deployment tasks.
- `just dev-web` runs the Axum backend and Dioxus browser frontend together;
    the frontend hot-reloads. All repository Dioxus commands use the credential-
    filtering `scripts/dx.sh` launcher because the CLI persists its rustc
    environment in local replay artifacts. `just dev-web-watch` also restarts
    the backend via `cargo-watch`. PostgreSQL can be started separately with
    `just dev-db-up`.
- Unit and functional (integration) tests across the workspace, opt-in
    performance tests, and a Playwright end-to-end suite driving the web
    application in Chromium; the categories, commands and CI jobs are in
    [Development §2.7](development.md#27-test-categories).
- CI/CD pipelines (GitHub Actions).

### 7.1 Embedded data

Data built into the backend is Brotli-compressed, at quality 11 with a
16 MiB window, and decompressed in memory when needed — what stays there
being kept small: the reference sheets keep an index of their terms, and a
lookup decompresses the file of the sheets it returns for its own use
([API Contract](api.md), Reference); the place dictionary is indexed on
its first search only, and the index released once idle
([Place dictionary §2.1](place-dictionary.md)):

- the reference sheets (`assets/reference/*.json`), compressed by
    `oxidgene-service`'s build script, and the OpenAPI document, by
    `oxidgene-api`'s, so the JSON sources stay plain in git;
- the [place dictionary](place-dictionary.md), committed already compressed
    as `assets/places/places.csv.br` because it is generated from online
    sources by `just places`, never by a build, and likewise the country
    outlines of the [statistics](ui-statistics.md) heat map,
    `assets/basemap/countries.json.br`.

Brotli was chosen over xz and zstd after measuring on the place dictionary:
at its best quality it compresses the 18 MB CSV to 1.58 MB (xz -6: 1.68 MB,
zstd -19: 1.73 MB) and decodes it in about 45 ms in pure Rust, with no C
library; its decoder is the only part linked into the binaries.

Desktop enables the UI's `compressed-locales` feature. The UI build script
discovers locale JSON documents and Brotli-compresses them at quality 11 with
a 16 MiB window in `OUT_DIR`, leaving source JSON readable in git. Unchanged
files reuse their compressed output. The desktop embeds only the compressed
bytes and uses the existing pure-Rust decoder once when initializing the shared
runtime catalogue; neither the compressor nor the original JSON strings are
linked into the application.

The web build embeds English only, and no Brotli decoder joins the WASM: HTTP
compression of the files below is the bundle's own, nginx serving the
Brotli precompressed beside each. `oxidgene-ui`'s build script splits every
document of `assets/i18n/` into files under `crates/oxidgene-ui/assets/web/`
(generated, ignored by Git, the one place the `asset!` macro reads from),
which `dx` bundles under hashed names, so a reader downloads what they use:

- `locale-{code}.json`, the document without its year words and reading
    words, fetched before the first paint for the language the reader
    chose (English, the default, the fallback of a key a language lacks and
    what the interface says when a fetch fails, is embedded whole instead);
    switching language fetches the new one before the interface changes;
- `dates-{code}.json`, a language's `dates` whole — its 4,000 year words, its
    days, month names and date templates — and `lexicon.json`, the reading
    words and month names of every language, fetched together when the Tools
    page opens its written-date tool, which writes a date in every language
    and reads one in any.

The stylesheet follows the same road
([UI Common §3.5](ui-common.md#35-the-stylesheet)): the build script
concatenates the files of `crates/oxidgene-ui/styles/` in cascade order into
`assets/web/oxidgene.css`, which `dx` bundles as
`/assets/oxidgene-dxh{hash}.css` and links from the page's head at build time
(`with_static_head`), so no style is parsed from the WebAssembly and the
first paint is styled. The native builds embed the same text (`include_str!`
from `OUT_DIR`) and draw it as one `<style>` once.

The native builds embed every document and keep all of it at hand; a
language's year words are part of its document there. Themes, portraits,
the logo, the archive catalogue (`assets/archives/<country>/*.json`,
discovered by the build script of `oxidgene-archives`; see
[Archive Portals §3.1](archives.md#31-catalogue)) and the citation
vocabularies (`assets/citations/<language>.json`,
[Archive Portals §5.1](archives.md#51-citation-recognition)) also stay
uncompressed. Personal locale files remain ordinary
JSON, read by an injected desktop source rather than by `oxidgene-ui`.

---

## 8. Deployment

### 8.1 Web Deployment

- The host development workflow runs the backend on port 8080 and the Dioxus
    frontend on port 8081, with PostgreSQL optionally provided by Docker Compose.
- The standalone server selects durable media storage with
    `OXIDGENE_MEDIA_BACKEND`: `filesystem` is the local default and `s3` is used
    by the development Compose stack and stateless web deployments. PostgreSQL
    stores application data and S3 stores media bytes, so the web pod requires no
    persistent volume.
- Large GEDCOM, GEDZIP, and GeneWeb uploads are staged in the selected durable
    object store before their job is queued. Workers copy sources to their
    working directory (`OXIDGENE_WORK_DIR`, [§8.3](#83-local-files)) while
    processing — never to the system temporary directory, often a RAM-backed
    `tmpfs`; those local files are deleted when the attempt ends and swept
    once stale. Media extracted from GEDZIP and completed export artifacts
    are persisted through the selected `MediaStore`.
- Development Compose provisions the static frontend, Axum, PostgreSQL,
    RustFS, Redis, and an OpenTelemetry Collector and publishes their ports on
    host loopback only. Redis is
    the store of EPIC G's user sessions and is not a read-projection cache.
    The stack also runs Rauthy, bootstrapped with OxidGene's clients and
    fictitious users, and a Mailpit relay, and the web container proxies the
    API and sign-in paths so the browser sees one origin, `http://localhost:8081`
    ([Authentication §8.5](authentication.md#85-development-stack)).
    Direct public backend deployment is blocked until EPIC G authentication and
    per-tree authorization are enforced across every transport and media read.
- The Helm chart keeps the OxidGene frontend and backend PVC-free. For the
    database, it either consumes an existing PostgreSQL URL, creates a
    CloudNativePG `Cluster`, or uses ephemeral SQLite in the backend pod; the
    official CloudNativePG operator subchart is optional so an administrator can
    retain a separate cluster-wide operator lifecycle. Redis can remain disabled,
    use an external service, or be provisioned as a persistent Redis 8 instance
    through an optional OpsTree Redis Operator subchart; its URL is reserved for
    EPIC G sessions. For media, the chart either uses an ephemeral backend-local
    filesystem, consumes an existing S3-compatible bucket, or creates a RustFS
    `Tenant`, bucket, policy, and application user through RustFS Operator 0.0.6+.
    The local SQLite and filesystem modes force a single backend replica and lose
    their data when its pod is recreated. The RustFS operator is installed
    separately because its CRDs and cluster-wide RBAC have an independent
    lifecycle. Only operator-managed infrastructure owns persistent volumes.
    EPIC G adds `auth.idp.mode` — `external` for any OpenID Connect provider,
    `rauthy` for a Rauthy StatefulSet the chart deploys itself, on its
    embedded Hiqlite or a CloudNativePG `Cluster` of its own, `none` for a
    single trusted user — an SMTP relay for OxidGene's own mail,
    and the Ingress paths `/auth`, `/mcp` and
    `/.well-known/oauth-protected-resource` ([Authentication §8](authentication.md#8-deployment),
    [Messaging and Notifications §3](messaging.md#3-email)).
- Native runtimes export OTLP logs, traces, and metrics when
    `OTEL_EXPORTER_OTLP_ENDPOINT` is configured. The Helm chart connects the
    backend and worker to a cluster-managed collector; it does not prescribe or
    operate a telemetry storage backend.
- The frontend image's nginx sends the security headers of
    `docker/security-headers.conf` with every page and asset. Its
    Content-Security-Policy lets the page connect to its own origin and to
    `$csp_connect_src`, and draw pictures from both
    ([Cross-cutting §7.2](cross-cutting.md#72-remote-media)), which
    `/etc/nginx/csp-connect-src.conf` sets: the image
    writes it from its `OXIDGENE_API_URL` and `OTEL_EXPORTER_OTLP_ENDPOINT`
    build arguments, and the Helm chart replaces it with the origin of
    `frontend.otlpEndpoint` and `frontend.extraConnectSrc`. The e2e static
    server sends the same file's headers, so the suite runs under the deployed
    policy. nginx answers the versioned bundle files (`/assets/`) and pdf.js
    (`/pdfjs/`) `public, max-age=31536000, immutable`, a missing one `404`,
    the page and its client routes `no-cache`, and `runtime-config.js`
    `no-store` ([§4.3](#43-versioned-assets)).
- Browser builds can export client spans over OTLP/HTTP and inject W3C Trace
    Context into REST and GraphQL requests. The API continues the context into
    SeaORM operations and stores it with durable jobs; workers restore it before
    execution. Browser export is a build-time choice because frontend pods serve
    static WASM assets.
- Request tracing is attached to each final Axum router, after REST and GraphQL
    routers are merged. GraphQL execution and non-introspection resolvers add
    nested spans, while service workflows and SeaORM operations provide the
    internal call boundaries. Durable jobs restore the originating context in a
    consumer span before their service and database work begins.

#### Kubernetes architecture

```mermaid
flowchart TB
    user[Browser]

    subgraph app[OxidGene application workloads]
        ingress[Ingress]
        frontendService[Frontend Service]
        frontendPods[Frontend pods<br/>Dioxus static application]
        backendService[Backend Service]
        backendPods[Backend pods<br/>Axum REST and GraphQL<br/>job control plane]
        workerPods[Worker pods<br/>imports and exports]
        scratch[Worker scratch files<br/>emptyDir]
        sqlite[SQLite<br/>emptyDir, disabled mode]
        localMedia[Media filesystem<br/>emptyDir, disabled mode]

        ingress -->|/| frontendService --> frontendPods
        ingress -->|/api, /graphql, /auth, /mcp, /.well-known, /healthz| backendService --> backendPods
        workerPods --> scratch
        backendPods -->|embedded worker<br/>database.mode disabled| sqlite
        backendPods -->|embedded worker<br/>s3.mode disabled| localMedia
    end

    subgraph durable[Durable data services]
        externalPostgres[Existing PostgreSQL]
        cnpgCluster[CloudNativePG Cluster]
        externalS3[Existing S3-compatible bucket]
        rustfsTenant[RustFS Tenant]
        externalRedis[Existing Redis]
        managedRedis[Operator-managed Redis]
        databasePvc[(PostgreSQL PVCs)]
        rustfsPvc[(RustFS PVCs)]
        redisPvc[(Redis PVC)]
        rauthyPods[Rauthy StatefulSet<br/>auth.idp.mode rauthy]
        rauthyPvc[(Hiqlite PVCs)]
        rauthyPods --> rauthyPvc

        cnpgCluster --> databasePvc
        rustfsTenant --> rustfsPvc
        managedRedis --> redisPvc
    end

    subgraph control[Optional cluster operators]
        cnpgOperator[CloudNativePG Operator<br/>optional chart dependency]
        redisOperator[OpsTree Redis Operator<br/>optional chart dependency]
        rustfsOperator[RustFS Operator<br/>installed separately]
    end

    user --> ingress
    backendPods -->|requests, jobs and status<br/>database.mode existing| externalPostgres
    backendPods -->|requests, jobs and status<br/>database.mode cloudnativepg| cnpgCluster
    workerPods -->|claim, lease and progress| externalPostgres
    workerPods -->|claim, lease and progress| cnpgCluster
    backendPods -->|import sources and export downloads<br/>s3.mode existing| externalS3
    backendPods -->|import sources and export downloads<br/>s3.mode rustfs| rustfsTenant
    workerPods -->|sources, media and artifacts| externalS3
    workerPods -->|sources, media and artifacts| rustfsTenant
    backendPods -.->|sessions<br/>redis.mode existing| externalRedis
    backendPods -.->|sessions<br/>redis.mode operator| managedRedis
    backendPods -.->|tokens and keys<br/>auth.idp.mode rauthy| rauthyPods
    user -.->|sign-in| rauthyPods
    cnpgOperator -. reconciles .-> cnpgCluster
    redisOperator -. reconciles .-> managedRedis
    rustfsOperator -. reconciles .-> rustfsTenant

    classDef ephemeral fill:#fff4cc,stroke:#9a6700,color:#3d2d00;
    classDef durable fill:#eaf5ed,stroke:#287a3d,color:#173d21;
    classDef operator fill:#eaf1fb,stroke:#3465a4,color:#17365d;
    class sqlite,localMedia,scratch ephemeral;
    class externalPostgres,cnpgCluster,externalS3,rustfsTenant,externalRedis,managedRedis,databasePvc,rustfsPvc,redisPvc,rauthyPods,rauthyPvc durable;
    class cnpgOperator,redisOperator,rustfsOperator operator;
```

The independent worker deployment is enabled only when PostgreSQL and S3 are
both durable and shared. The SQLite and local-media paths are mutually
selectable alternatives, not additional replicas of those services. Selecting
either local path embeds one worker in the backend, forces one backend replica,
disables autoscaling, and loses that path's data whenever the pod is recreated.
Redis links are dashed because the chart can provision their infrastructure,
but authenticated session storage is not implemented yet.

- The release images, development Compose stack, and Kubernetes deliverables
    are tracked in [Roadmap §8](roadmap.md).

### 8.2 Desktop Distribution

- Single binary per platform (Windows, Linux, macOS); on macOS, universal
    and wrapped in an `OxidGene.app` bundle.
- Built via `cargo build --release` with appropriate target.
- No external runtime dependencies (SQLite embedded, WebView from system).
- The same binary serves MCP clients over stdio through its `mcp`
    subcommand, headless and without a network listener. See
    [Assistant Access](mcp.md).
- The [place dictionary](place-dictionary.md) is built into the binary
    ([§7.1](#71-embedded-data)); place suggestions need no download.
- Release artifacts and their platform verification are tracked in
    [Roadmap §8](roadmap.md).

### 8.3 Local Files

Every file a process writes on the machine it runs on goes to one of four
directories, by kind, which one module resolves (`oxidgene_service::app_dirs`)
following the XDG Base Directory convention: the `XDG_DATA_HOME`,
`XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME` variables when set,
their defaults otherwise. macOS and Windows get their platform's equivalents;
lacking a state directory, they keep state in the local application-data
directory.

| Kind | Linux path | Contents | Safe to delete? |
|---|---|---|---|
| Data | `~/.local/share/oxidgene/` | `oxidgene.db` (with its `-wal` and `-shm`), `media/`, `geneanet-backups/`: what each replacement of a Geneanet tree kept ([Geneanet Synchronisation §9.2](geneanet-sync.md)) | No: the user's genealogy, irreplaceable |
| Config | `~/.config/oxidgene/` | `themes/` and `languages/`, personal JSON theme and locale documents ([App Settings](ui-app-settings.md)) | No: written by the user |
| State | `~/.local/state/oxidgene/` | `webview/`: the desktop window's cookies, local storage (the UI preferences: language, theme, pedigree defaults), media keys, storage; `archives-webview/`: the archive windows' own profile, the portals' cookies ([Archive Portals §6.1](archives.md#61-desktop)); `geneanet-webview/`: the Geneanet window's own profile, its sign-in ([Geneanet Synchronisation §11.2](geneanet-sync.md)); `snapshots/`: the last copies of the database ([§8.4](#84-desktop-database-safety)) | While the application is closed; the UI preferences reset, a portal asks again for its reuse licence or challenge, Geneanet for its sign-in, and the copies to go back to are gone |
| Cache | `~/.cache/oxidgene/` | `jobs/` (each running job's scratch: staged source, a Geneanet import's archives and pages, an export's media and archive), `staging/` (uploads, a decoded Geneanet session's media, the pages the Geneanet window fetched, a media archive being streamed), and WebKitGTK's `WebKitCache/` and `CacheStorage/` | Yes, while the application is closed |

The desktop creates the four directories for its user alone at each start
— mode `0700` on Linux and macOS — and closes those that exist to every
other account, whatever the umask or an earlier version left: everything
beneath them, the database, the media, the web profiles and the working
files, is then out of reach of the machine's other accounts whatever its
own mode. Windows needs nothing, a profile's application-data directories
being the user's by the access list they inherit. The process ends when
the data directory cannot be prepared and warns for another. The server
and the worker leave their directories as the operator made them: a
container's volumes and their modes are the deployment's.

One file does not follow: WebKitGTK writes its HSTS store,
`hsts-storage.sqlite`, at the root of the data directory, and neither Dioxus
nor wry lets the application move it. It is a disposable cache of the HTTPS
policies servers announced.

The working directory (`jobs/`, `staging/`) is the desktop's cache directory.
The server and the worker take it from `OXIDGENE_WORK_DIR`, by default the
user's cache directory; only a process with no user directory at all falls
back to the system temporary directory. The container images set
`/var/cache/oxidgene`, which the Helm chart backs with an `emptyDir`. A job
removes its scratch when it ends, completed or failed; staged inputs go once
their job has copied them. What a crashed process left is swept when it is
more than a day old — the longest job lease, that of the desktop's SQLite
worker — at each worker maintenance pass, the first at start, and when the
server starts.

The application migrates none of these files between versions. A desktop
installation that predates this layout keeps its database and media where
they were; its custom themes must be moved from
`~/.local/share/oxidgene/themes/` to `~/.config/oxidgene/themes/`, and its
web profile starts empty under the state directory, so the UI preferences
(language, theme) are chosen again; the old
`~/.local/share/oxidgene/webview/` can be deleted.

### 8.4 Desktop Database Safety

`oxidgene.db` is the only copy of its user's genealogy, on a machine nobody
administers. Three things keep it safe to open and possible to recover
(`oxidgene_db::repo::safety`, `oxidgene_service::backup`,
`startup::open_local_database`). None of them runs on a web deployment:
its database is PostgreSQL's, which its operator backs up and restores
with PostgreSQL's own tools (dumps, base backups and write-ahead log
archiving), and whose schema the migrator alone manages.

**Schema identity.** A migration is never edited once committed
([§9](#9-project-structure)): the digest of the SQLite schema each one leaves —
the SHA-256 of every object of `sqlite_master` but SQLite's own, in name
order — is kept beside it (`oxidgene_db::migration::SCHEMA_DIGESTS`), and a
test migrates an empty database step by step and compares. A SQLite
database records in `schema_meta` the digest of the last migration it was
given, and an existing file is opened only when every migration applied to
it is one this build knows and the digest it recorded is one of theirs. A
file of an earlier version is then upgraded in place, after its copy
(below). Any other — a later version's, or one made by an edit that never
shipped — is left untouched. A server or a worker on such a SQLite file ends with
`database_migration` (`error.kind = schema_mismatch`); the desktop starts on an empty in-memory database that no request reaches
and answers every request `503 database_incompatible`, which the UI
translates: install the latest version, or else recreate the database and
import the genealogy again. The assistant's session (`oxidgene-desktop
mcp`, [MCP](mcp.md)) refuses such a file too, and one with a pending
migration, telling its user to open the application: the session migrates
nothing, takes no snapshot and runs no integrity check, which are the
application's.

**Snapshots.** A snapshot is a consistent copy of the database written with
`VACUUM INTO` to `snapshots/oxidgene-<UTC time>.db` in the state directory
([§8.3](#83-local-files)), under a temporary name first so that a copy cut
short is never taken for one. The desktop takes one:

- once a day, when it starts and the most recent is more than twenty-four
  hours old, once the integrity check found the file's pages sound — in the
  background, on a
  connection of its own: under write-ahead logging the copy blocks neither
  the writer nor the readers, and the window opens without waiting for it;
- before a pending migration changes an existing file, whatever the age
  of the last, and before anything else: the one case where the start
  waits for the copy. A copy the disk has no room for, or that fails, is
  logged and the migration goes on: the application still opens.

The three most recent are kept. A snapshot is skipped when the file
system lacks the room for the database and its write-ahead log plus a
tenth — a copy that filled the disk would fail the application's next
write — and every outcome is logged (`snapshot_no_room`,
`snapshot_failed`, `database_damaged`, `database_dangling_reference`), never
with a path, which names the user. The media files are not copied: they are written once and never
changed, and the user's own backup of the data directory covers them.
Restoring is done by hand, the application closed: the snapshot replaces
`oxidgene.db`, and the `-wal` and `-shm` files beside it are deleted; the
user guide's installation page gives the steps.

**Integrity check.** At every start, in the background on the snapshot's
own connection, and before the snapshot of a pending migration, the file
is checked with `PRAGMA quick_check` — every page and index, without the
comparison of each index with its table that makes `integrity_check`
several times slower — and `PRAGMA foreign_key_check`. Each start thus
reads the whole file once, off the request path. The two findings are
weighed apart:

- **A damaged page or index** (`quick_check`): the file is not copied,
  since its copies would push the sound ones out, and the desktop stops
  changing it. The check logs the count of problems only: its messages
  name values. A file damaged enough that `quick_check` itself fails —
  SQLite's `SQLITE_CORRUPT` or `SQLITE_NOTADB` — counts as damaged too.
  Its foreign keys are not checked then: reading them could only stumble
  on the damaged pages.
- **A dangling reference** (`foreign_key_check`), a row naming a row that
  does not exist: the application never writes one — every reference
  between records is a declared foreign key, enforced on every
  connection — so one is the trace of a write from outside it. It does not
  block: the file reads and writes as before, the row aside, and its copy
  is a faithful one, so the day's snapshot is still taken and writes go
  on. The log names each row by its table, its `rowid` and the table of
  the row it names (the first twenty, with their count): names of the
  schema and a number, nothing of the genealogy. The window tells its
  reader once the check has run — a toast, once per start, and a notice at
  the top of App Settings for as long as the application runs on that
  file ([App Settings §2](ui-app-settings.md#2-layout)) — through
  `DatabaseHealth`, which the desktop binary hands the UI as a capability
  of its own (`oxidgene_ui::database_check`), the check being the
  desktop's alone: no route serves it.

While the file is damaged — until the
application is restarted on a sound file — the route guard answers `503
database_damaged`, translated, to every operation but those that only
read: the `GET` routes, the reads sent as `POST`, the exports, which still
record their audit entry. The trees can still be looked at and exported
while a snapshot is restored. A file whose pages fail the check before a
migration it needs is not migrated nor opened, and every request is
answered `503 database_damaged`. The desktop builds no GraphQL, so the
guard of the REST routes is the whole surface; the assistant's session, a
process of its own, does not know of a damage the application found.

**What a snapshot interface would need.** None exists: the snapshots are
files the user restores by hand. A page listing and restoring them needs
an operation listing the snapshots with their time and size
(`backup::snapshots` already reads them), one reporting the file's health
(`DatabaseHealth`, today visible through the refusals and, for its dangling
references, the window's notice), one taking a
snapshot on request, and a restore — which must close every connection of
the embedded server, replace the file and reopen it, or restart the
application; and, since REST and GraphQL stay symmetric, a decision on
whether a web deployment exposes any of it.

---

## 9. Project Structure

### 9.1 Cargo Workspace Layout

```
oxidgene/
├── Cargo.toml              # Workspace root
├── justfile                # Build orchestration
├── README.md               # Global README
├── assets/                 # Every asset the crates and apps embed or ship
│   ├── brand/              # Logo (PNG, SVG, embedded base64), social preview
│   ├── screenshots/        # README screenshots
│   ├── desktop/            # Desktop icon and Windows resource script
│   ├── themes/             # Shipped UI themes (JSON)
│   ├── portraits/          # Default portrait silhouettes
│   ├── reference/          # Occupation and given-name reference sheets
│   ├── archives/           # Archive catalogue, one directory per country (JSON)
│   ├── citations/          # Citation vocabularies, one per language (JSON)
│   ├── places/             # Place dictionary (generated, Brotli)
│   └── basemap/            # Statistics map country outlines (generated, Brotli)
├── docs/                   # Specifications (this directory)
├── crates/
│   ├── oxidgene-core/      # Domain types, enums, error types
│   ├── oxidgene-contract/  # Wire shapes of the operations, declared once
│   ├── oxidgene-db/        # SeaORM entities + migrations
│   ├── oxidgene-service/   # Application layer: services, profiles, authz, media
│   ├── oxidgene-api/       # Transport: Axum handlers, GraphQL resolvers, MCP tools
│   ├── oxidgene-config/    # Configuration and shutdown shared by the server and the worker
│   ├── oxidgene-gedcom/    # GEDCOM import/export + GeneWeb .gw import
│   ├── oxidgene-geneanet/  # Geneanet: person↔photo recovery (join, key, archives); the sync's protocol, canonical form and merge
│   ├── oxidgene-archives/  # Archive catalogue, citation recognition, portal adapters
│   ├── oxidgene-observability/  # Shared OpenTelemetry initialization
│   ├── oxidgene-ui/        # Dioxus components (shared web/desktop)
│   └── oxidgene-guards/    # Repository guards: tests reading the sources
├── apps/
│   ├── oxidgene-server/    # Web backend binary
│   ├── oxidgene-worker/    # Web background-job worker
│   ├── oxidgene-web/       # Browser frontend (Dioxus/WASM)
│   ├── oxidgene-desktop/   # Desktop binary (Axum + SQLite + Dioxus WebView)
│   └── oxidgene-place-dictionary/  # Place dictionary generator (development tool)
└── docker/                 # Docker files
```

### 9.2 Crate Dependency Graph

The internal dependencies, as the Cargo manifests declare them (`?` marks
one a feature enables):

```
oxidgene-core             (no internal deps)
oxidgene-observability    (no internal deps)
oxidgene-contract         oxidgene-core
oxidgene-db               oxidgene-core, oxidgene-contract,
                          oxidgene-observability?
oxidgene-gedcom           oxidgene-core, oxidgene-contract
oxidgene-geneanet         oxidgene-core
oxidgene-archives         oxidgene-core
oxidgene-service          oxidgene-core, oxidgene-contract, oxidgene-db,
                          oxidgene-gedcom, oxidgene-geneanet,
                          oxidgene-archives, oxidgene-observability?
oxidgene-api              oxidgene-service, oxidgene-core, oxidgene-contract,
                          oxidgene-db, oxidgene-geneanet, oxidgene-archives
oxidgene-config           oxidgene-service, oxidgene-observability
oxidgene-ui               oxidgene-core, oxidgene-contract, oxidgene-archives

oxidgene-server           oxidgene-api, oxidgene-config, oxidgene-service,
                          oxidgene-observability
oxidgene-worker           oxidgene-config, oxidgene-service, oxidgene-observability
oxidgene-web              oxidgene-ui
oxidgene-desktop          oxidgene-api, oxidgene-service, oxidgene-db, oxidgene-ui,
                          oxidgene-geneanet, oxidgene-archives,
                          oxidgene-observability?
oxidgene-place-dictionary oxidgene-core
oxidgene-guards           (no deps: tests that read the repository's files)
```

`oxidgene-observability` is reached through the `telemetry-context` feature
of `oxidgene-service` and `oxidgene-db`, which the server and the worker
enable, and through the desktop's default `telemetry` feature. Its `http`
feature — the spans and the request-duration metric of an HTTP server,
over Axum — is enabled by the binaries that serve HTTP only, so that the
trace context `oxidgene-service` carries through its jobs brings no web
framework into it. The server and the worker share
`oxidgene-config`, the settings both read (database, media store,
authentication, mail, intake limits, tree cache, working directory, logs,
worker grace) and the shutdown signal; the settings only the server reads
(bind address, CORS origin, allowed hosts, trusted proxies) stay in the
server, which types them with `oxidgene-api`. The worker thus calls
`oxidgene-service` alone and links no web framework, so that a change to a
handler recompiles nothing of it; a guard checks the resolved graphs of the
worker and `oxidgene-config` as it does `oxidgene-service`'s
([Development §2.8](development.md#28-guards)).

**Application and transport.** `oxidgene-service` is the application
layer: every service, read model, authorization rule, the tree cache,
media, the reference data, accounts, sessions, mail and the process's
start. `oxidgene-api` is the transport: the REST handlers, the GraphQL
schema, the MCP tools, the router and its middleware (the desktop's access
token, authentication's cookies and session layer, the time limits, the
memory release, the request context), the Backend-for-Frontend's routes and
the OpenAPI document. A module belongs to the transport when it names an
HTTP, Axum, tower, async-graphql or rmcp type, and to the application
otherwise; a guard keeps those crates out of `oxidgene-service`'s manifest
and resolved graph ([Development §2.8](development.md#28-guards)). The
transport features (`graphql`, `mcp`) are `oxidgene-api`'s alone; `auth`,
`postgres`, `s3` and `telemetry-context` are `oxidgene-service`'s, which
`oxidgene-api`'s features of the same names forward to.

**One declaration per wire type.** A shape the API exchanges is declared
once, and every surface that speaks it — REST, GraphQL, the MCP tools and
the UI's `ApiClient` — uses that declaration rather than a copy of its own
([API Contract §1](api.md#contract-types)). Two crates hold them, split by
what a type is rather than by surface:

- `oxidgene-core` holds the records and the vocabulary of the domain: the
  entities (`Person`, `Event`, `Source`…), which REST serves as they are,
  and the enums they and the operations use (`Sex`, `EventType`,
  `AuditAction`…). They are stored, computed with and served; nothing
  about a transport shapes them.
- `oxidgene-contract` holds the shapes of the operations: what a write
  takes (`NewPerson`, `EventPatch`, `PlaceMerge`…), the parameters and
  enums of a read (`PersonSearchSort`, `SuggestionField`…), what a read
  returns that is no stored record (`TagView`, `DictionaryEntry`,
  `TreeStatistics`, `GalleryBundle`, `ImportJobStatus`, `NotificationView`,
  `MemberView`…), and the update
  convention they share (`patch::Patch`). It depends on
  `oxidgene-core` alone and on nothing of the server's, so it compiles to
  WASM for the UI.

Both carry each surface's derives behind a feature, so that a build pays
only for the surfaces it compiles: serde always; `schemars::JsonSchema`
behind `schema`, which the `mcp` feature of `oxidgene-api` enables for the
tool input schemas; `async_graphql::Enum`, the input derives and the output
object derive behind `graphql`, which the `graphql` feature of
`oxidgene-api` enables. The UI and
the desktop build neither `graphql` derive, which the web-only guard checks
on the resolved graph. `oxidgene-db` takes the parameters it executes, such
as a person search's sort order or a repository's patch, from the contract
too, and returns its dictionary and tag rows as the contract's types;
`oxidgene-gedcom` reports an export's losses in the contract's
`DestinationReport`. `oxidgene-archives` keeps its own model of the parts a
reader supplies (`SuppliedParts`), with a `graphql` feature of its own that
the API's enables. A guard keeps one declaration per name
([Development §2.8](development.md#28-guards)).

**`oxidgene-ui` stays platform-free.** It is compiled for wasm as well as for
the desktop, so it depends on neither `dioxus-desktop` nor `oxidgene-geneanet`.
Where it needs something only the desktop can do — the
[Geneanet login window](ui-import.md) — it declares a trait
(`oxidgene_ui::geneanet::GeneanetCollector`) that `oxidgene-desktop` implements
and injects as context. The web build simply finds none and renders the
explanation instead of the control. The archive window is injected the same
way: the desktop implements `oxidgene_ui::archive_viewer::ArchiveViewerOpener`,
which resolves a cited source in a WebView window of its own, and the web
build, finding none, asks the backend for the target and opens it in a new
tab ([Archive Portals §6](archives.md#6-display)). `oxidgene-ui` uses
`oxidgene-archives` for its catalogue and citation recognizer only, without
the crate's `native` transport, which links `reqwest`'s native client;
`oxidgene-service` enables that transport for the archive-target endpoint
([Archive Portals §3.3](archives.md#33-dependencies)), and the desktop
resolves through its archive window instead.

The workspace keeps libraries under `crates/` and application entry points
under `apps/`. `oxidgene-place-dictionary` is a development tool rather than a
shipped application: it generates the [place dictionary](place-dictionary.md)
from open data and is never linked into a product binary. There is no
separate command-line application.

**Migrations.** A schema change is a new migration, a file
`mYYYYMMDD_NNNNNN_<what>.rs` of `oxidgene-db/src/migration/`, numbered after
the last one and appended to `Migrator` and to `SCHEMA_DIGESTS`
([§8.4](#84-desktop-database-safety)). The first,
`m20250101_000001_initial.rs`, creates the complete schema of the day it was
frozen (2026-12-22): tables, columns, indexes, the backend-specific search
storage, the history, and durable background jobs. `run_migrations` applies
the pending ones at every start, and `seaql_migrations` records what ran.

- A migration committed is never edited, nor what it reads from the code: a
  `CHECK` built from an enum's values would change with the enum. Adding a
  value to such an enum is a migration that rewrites the constraint, and the
  earlier migration then spells out the values it was written with.
- It upgrades existing databases in place, on SQLite and PostgreSQL, and
  keeps their data: a new column has a default or is filled, a change of
  what a column means converts its rows.
- It ships with a test that stops the migrator just before it, writes
  fictitious rows of the kinds it changes, applies it, and checks that they
  survived, converted.
- On the web it runs while older replicas still serve
  ([§4](#4-backend-architecture)): it adds before it removes.
- It implements `down`, which the tests run.

Migrations do not
replace runtime `PROJECTION_SCHEMA_VERSION` checks and lazy rebuilding of
stale person projections (see [Data Model §4](data-model.md)).
