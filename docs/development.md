---
type: "Development Specification"
title: "Development Environment and Workflows"
description: "Local development, secure coding practices, verification workflows, and just command reference for OxidGene."
tags: [oxidgene, specification, development, rust, security, just]
generated: { by: human:maintainer, at: 2026-12-07T21:44:12Z }
---

# Development Environment and Workflows

> Part of the [OxidGene Specifications](index.md).
> See also: [Architecture](architecture.md) · [Cross-cutting Rules](cross-cutting.md)

---

## 1. Prerequisites

- [Rust](https://rustup.rs/) through rustup, which installs the release
   `rust-toolchain.toml` pins on first use (§2.8).
- [just](https://github.com/casey/just) task runner, 1.59 or later: every
   check, locally and in CI, is one of its recipes (§2.9).
- [mise](https://mise.jdx.dev/) tool version manager.
- PostgreSQL 16+ or Docker Compose for the web backend. The Compose stack also
   provides RustFS for S3-compatible media storage, Redis for user sessions,
   and Rauthy with Mailpit as identity provider.
- The `wasm32-unknown-unknown` Rust target for the browser application.
- [Dioxus CLI](https://dioxuslabs.com/learn/0.7/getting_started/) 0.7.10.
- `cargo-nextest` for the workspace test recipes.
- `cargo-watch` for backend hot reload; optional unless using `just dev-web-watch`.
- `cargo-xwin` for cross-compiling the desktop application to Windows X64.
- `cargo-deny`, `cargo-machete` and `cargo-audit` for `just deps`;
   `cargo-udeps`, `cargo-fuzz`, `scc` and `actionlint` for the scheduled
   checks and reports and the workflow checks (§2.8).
- [uv](https://docs.astral.sh/uv/) for the cyclomatic complexity check.
- [Node.js](https://nodejs.org/) 24 for the browser JavaScript tests and the
   end-to-end suite, which installs Playwright and its Chromium on first run.

```bash
just setup
```

This installs the versions declared in `mise.toml` and adds the
`wasm32-unknown-unknown` target to the active Rust toolchain. Rust, rustup,
just, Docker, and Docker Compose remain host prerequisites. `just setup
hooks` also installs the pre-push hook that runs the CI gate before every
push (§2.9).

The complete installation and deployment paths are in the
[Quickstart](quickstart.md).

## 2. Command Reference

Run `just` without arguments to list available recipes. All commands run from
the repository root.

### 2.1 Build and Quality

| Command | Purpose |
|---------|---------|
| `just build` | Build all workspace crates in debug mode. |
| `just build-release` | Build all workspace crates in release mode. |
| `just build-backend-release` | Build the server and the worker as their images ship them: the `server` Cargo profile, the release profile with a panic that unwinds, into `target/server/` ([Cross-cutting Rules §5.4](cross-cutting.md#54-operational-behavior)). |
| `just test` | Run the unit and functional tests (§2.7). |
| `just test-unit` | Run the unit tests and the documentation examples (§2.7). |
| `just test-functional` | Run the functional tests (§2.7). |
| `just guards` | Run the repository guards alone, the tests of `oxidgene-guards` (§2.8): seconds, and all a documentation or workflow change needs. `just test` runs them too. |
| `just test-verbose` | Run the workspace tests while preserving test output. |
| `just ui-js` | Run the browser JavaScript unit tests on Node.js (§2.7). |
| `just e2e [args]` | Build the web bundle and server, then run the Playwright end-to-end suite (§2.7). |
| `just e2e-images [args]` | Run the end-to-end suite against the server and web images `OXIDGENE_SERVER_IMAGE` and `OXIDGENE_WEB_IMAGE` name, as a release does (§2.7, §6). |
| `just screenshots` | Build the web bundle and server, take the README, [Features](features.md) and documentation site screenshots of the fictitious screenshot tree in English and French, and encode them with the README carousel into `assets/screenshots/` (§2.7). |
| `just site` | Build the documentation site into `site/public/`: rustdoc, the specifications, the REST and GraphQL references and the user guide (§7). |
| `just site-serve` | Build the documentation site and preview it with live reload (§7). |
| `just fmt` | Format all Rust source files. |
| `just fmt-check` | Check Rust formatting without changing files. |
| `just clippy` | Run Clippy on every native build variant, warnings denied, each a recipe and a job of the CI Clippy matrix: `just clippy-workspace` (all workspace targets), `just clippy-archives` (`oxidgene-archives` with its `live` checks, a feature no workspace member enables), `just clippy-api` (`oxidgene-service` and `oxidgene-api` each alone, without the `graphql` and `auth` features the workspace run unifies into them, so code only those features use is not hidden from the dead-code lints) and `just clippy-desktop-minimal` (the desktop without its default features, the build without telemetry). |
| `just wasm` | Run Clippy on the browser application for the `wasm32-unknown-unknown` target and deny warnings, the check that the shared UI still compiles to WebAssembly; run it after changing `oxidgene-ui` or its dependencies. The browser binary declares its dependencies for `wasm32` only, so the native `just clippy` does not see its code. Part of `just check`. |
| `just deps` | Check the dependency graph: no unused dependency (`cargo machete`), nothing `deny.toml` refuses (`cargo deny check`: advisories, licences, bans, sources), no known vulnerability (`cargo audit`), and no more duplicated crates than `scripts/budgets.json` allows (§2.8). |
| `just sql-plans` | Read the query plan of every statement the API runs over a populated tree and fail on a full scan of a large table (§2.8). It is one more test of the build `just test-functional` leaves. |
| `just budgets [--update]` | Build what ships as its release builds it — the desktop alone (`just build-desktop-release`), the server and the worker with their unwinding profile (`just build-backend-release`), the web bundle — and compare each one's size and crate count with `scripts/budgets.json`; `--update` records an intended growth (§2.8). |
| `just udeps` | Look for dependencies declared and never used with `cargo-udeps`, on the nightly toolchain (§2.8). |
| `just next-toolchain TOOLCHAIN` | Run Clippy on `beta` or `nightly`, to see the next releases' lints coming (§2.8). |
| `just future-incompat [TOOLCHAIN]` | Report what the next Rust release (`beta` by default) will refuse in the dependencies. |
| `just report-updates` | List the updates waiting in the lockfile and the major releases the manifests hold back. |
| `just report-size [args]` | Count the code with `scc`; arguments go to it. |
| `just duplication [--report]` | Fail when the duplicated share of the Rust code grows past its budget; `--report` lists the duplicate blocks (§2.8). |
| `just cyclomatic` | Fail on any function above a cyclomatic complexity of 15 (§2.1). |
| `just doc-check` | Build the rustdoc the documentation site publishes with warnings denied, so a broken or private intra-doc link fails locally rather than in the Pages job. Part of `just check`. |
| `just check` | Run the CI gate: every check the `CI` status of a pull request or a push to `main` gathers — formatting, the cyclomatic complexity, the browser JavaScript tests, the duplication budget, the dependency graph, Clippy on the five build variants, the rustdoc, the unit and functional tests and the SQL plans (§2.9). |
| `just hooks [remove]` | Install, or remove, the opt-in pre-push hook that runs the gate before every push (§2.9). |
| `just scaling` | Time the tree-wide computations on two tree sizes in release mode (§2.1). |
| `just real-import [args]` | Import your own exports end to end through the desktop's backend, in release mode (§3, *Real-data import check*). |
| `just import-memory` | Import a generated, fictitious Geneanet tree in release mode and fail when its peak or retained memory exceeds its budget (§2.8). |
| `just export-memory [PERSONS]` | Import a generated, fictitious tree of PERSONS persons, 100,000 by default, then export it as a `.ged`, a GEDZIP and a `.ged` leaving out the private persons, read by pages, then as a `.ged` read whole, and a tree a tenth the size, in release mode, reporting each export's time and peak memory with its reading and writing phases, and fail when an export of 100,000 persons read by pages peaks over its budget ([Architecture §6.2](architecture.md#62-export-job-flow)). |
| `just crop-bench` | Time a pedigree view's portraits on a generated tree of camera-sized photographs, cut (cold) and read back from their stored crops (warm), in release mode, and report the crops' sizes ([Architecture §4.2](architecture.md#42-stored-crops)). |
| `just bench` | Run the opt-in benchmarks of the profile service, the person search, the person visibility, the access scopes and the kept redactions, in release mode. |
| `just test-postgres` | Migrate the disposable PostgreSQL database named by `OXIDGENE_TEST_DATABASE_URL` up and down, then run the repository and API functional tests on it (§2.7), and follow jobs on it across processes: a cancellation through the database, progress through notifications, a job queued by another process waking an idle worker, and a notification written by another process waking a long poll. |
| `just test-s3` | Start the Compose stack's RustFS service with its bucket, round-trip media and crops through it, then run the stored crops' lifecycle on it: stored and read back, deleted when a rectangle moves, swept (§3). |
| `just test-redis` | Keep, index, expire and end sessions in the Redis server `OXIDGENE_TEST_REDIS_URL` names, such as the Compose stack's ([Authentication §4.5](authentication.md#45-session-store)). |
| `just test-desktop-api` | Run the tests of `oxidgene-service` and `oxidgene-api` with the features the desktop gives them, `mcp` and the telemetry context: `just test` builds the workspace, which unifies the server's features into the API and its services, so only this recipe runs the API the desktop links (§2.7). The tests that call GraphQL are compiled only with the `graphql` feature (§2.8). |
| `just fuzz [SECONDS]` | Fuzz the Geneanet session decoder on synthetic inputs for SECONDS, 60 by default, on the nightly toolchain (§5.7). |
| `just scale-large [PERSONS]` | Import a generated, fictitious tree of PERSONS persons, 100,000 by default, in release mode, time every tree-wide operation on it with its peak memory, and fail over the budgets the size has (§2.1). |
| `just session-check` | Stream the private Geneanet session archive named by `OXIDGENE_GENEANET_SESSION` through REST (§5.7). |
| `just geneanet-harness [args]` | Run the Geneanet content-matching harnesses on your own archives, in release mode (§3, *Geneanet content matching*). |
| `just geneanet-proto-pin CLONE` | Check the Geneanet saisie messages `oxidgene-geneanet` declares against the `.proto` files of CLONE, a local clone of the plugin's `gnt` branch (§3, *Geneanet protocol pin*). |
| `just archives-live [archive…]` | Check every catalogued archive with an adapter, or those named (`fr-ad44`), against its real portal, archives sharing a portal address paused apart: the live end-to-end checks (§2.7, [Archive Portals §9.1](archives.md#91-live-checks)). |
| `just theme-preview` | Write an HTML preview of every theme's pedigree card to `OXIDGENE_PREVIEW_DIR`. |
| `just graphql-schema` | Rewrite `docs/schema.graphql`, the committed SDL of the GraphQL schema, after an intended schema change ([API Contract](api.md#schema)). |
| `just mcp-schema` | Rewrite `docs/mcp-tools.json`, the committed tool list of the MCP server — each tool's name, description, annotations and input schema —, after an intended change of a tool or of a type it takes ([Assistant Access (MCP) §5](mcp.md#5-tools)). |
| `just openapi` | Build `oxidgene-api`, whose build script regenerates from the REST router the OpenAPI document served at `/api/v1/openapi.json` ([API Contract](api.md)). |
| `just release-version TAG` | Check that TAG is `v` followed by the workspace's version and the chart's `appVersion`, and print that version: the release workflow's first step (§6). |
| `just clean` | Remove Cargo build artifacts. |
| `just doc` | Generate and open workspace API documentation. |

Run `just check` before committing code changes: it runs what CI will
(§2.9).

Every function stays within a cognitive complexity of 15, the conventional
range. The workspace `Cargo.toml` enables Clippy's `cognitive_complexity`
lint for every member (`[lints] workspace = true`) and `clippy.toml` sets the
threshold, so `just clippy` and the CI Clippy job, which deny warnings, fail
on a function above it. Bring such a function back under the threshold by
extracting named steps or sharing code with its look-alikes; an `allow` is not
a fix. A `tracing` macro counts for several points on its own, so a function
that logs on several branches is better served by one log call.

Every function also stays within a cyclomatic complexity of 15, counted by
[lizard](https://github.com/terryyin/lizard) through `scripts/cyclomatic.py`.
`just cyclomatic`, part of `just check`, and the CI Cyclomatic complexity job
fail on a function above it. Where cognitive complexity weighs nesting,
cyclomatic complexity counts paths: every `if`, `for`, `while`, `match`, `?`,
`&&` and `||` adds one. The wrapper pins lizard and corrects its Rust
reader, which counts the `||` opening a closure without parameters as a
logical operator — every `use_signal(|| false)` of a component would add a
path — and a `where` clause as a branch. It keeps `||` only between two
operands and drops `where`, then passes its arguments to lizard unchanged.
Closure bodies count towards the function that defines them, so a component
brings its handlers under the threshold by moving them into named functions
or methods of a small state struct.

Algorithmic complexity is tested at three levels.

- **SQL statements.** `crates/oxidgene-api/tests/query_scaling_test.rs`, in
  the normal suite, runs a survey of REST requests — the tree-wide reads,
  a person's pages, the lists, the dictionaries, and representative
  mutations — against a generated tree and one four times larger, both with
  a note, a citation, a media link and a portrait crop on every person,
  counting the statements SeaORM issues. A request that runs more on the
  larger one queries per person, family or event, an N+1 to batch. The same
  survey runs over GraphQL, the connections with their nested fields among
  it, which must cost the same for a page of 40 records and one of 100: the
  nested fields are read in batches, one query per relation for the whole
  page (`graphql/loaders.rs`). The batch reads (pedigrees at three depths,
  portrait images, gallery bundles, relation labels) are asked
  for 4 and for 64 ids and must cost the same.
  Add a new tree-wide or per-person route to the survey.
- **Counted work.** Where an in-memory computation risks quadratic work on
  a common case, a unit test counts that work deterministically: the
  potential duplicates compare each record only with the homonyms born
  within the gap of it, and a test counts the pairs.
- **Timing.** `just scaling` times the statistics, anomalies, duplicates and
  ancestry computations, the GEDCOM import and export, the projection
  rebuild and the dictionaries on a tree and one eight times larger, in
  release mode, and fails when one grows more than three times as fast as a
  reference linear pass over the same projections — the reference absorbs
  the cache effects a larger tree has on linear work too. The weekly
  Scaling and import memory job runs it (§2.8), as timing on a shared runner
  is too noisy to gate a merge; locally it is opt-in, as timing wants an optimised build and
  a quiet machine.
- **Large trees.** The growths above compare trees of a few thousand
  persons with trees eight times larger; what only costs at a hundred
  thousand persons — memory above all — they cannot see. `just scale-large`
  (`crates/oxidgene-api/tests/large_tree_test.rs`) imports one generated,
  fictitious population of 100,000 persons the way the application does —
  an upload streamed from a file, the worker's job, a SQLite file with its
  read pool and the desktop's one-tree cache, or the PostgreSQL database of
  `OXIDGENE_TEST_POSTGRES_URL` — then measures, each with its time, its
  processor time, its peak resident memory and its statements: a
  whole-tree rebuild, the statistics cold, warm, after one edit and after
  ten, the anomalies, the duplicates, the ancestry completeness, a search
  and the person searches of the search page (a surname typed, a given
  name with it, birth years, free text, the browse; each the median of
  seven runs, with the search tables' sizes),
  a kinship by blood and one through unions, the widest pedigrees, a place
  renamed under 60 and under 2,000 births, the statistics, the anomalies
  and the duplicates once more with a cache budget of nothing, so that the
  tree is read a page at a time
  ([Architecture §4.1](architecture.md#41-tree-cache)), and an export. The population
  is one connected family over seventeen generations whose children marry
  a third of their generation away, so that ancestries widen and meet and
  an early couple's descent spreads through the tree
  (`tests/common/population.rs`). The run prints every figure and fails
  over the budgets its `BUDGETS` table holds for the size (§2.8).
  `just scale-large 1000000` runs a million persons, or any other number,
  without a budget: it reports. An import is streamed: measured in a
  release build (full LTO, the `release` profile), it peaks at 125 MiB of
  resident memory for 100,000 persons and 257 MiB for 300,000, where it
  held its parsed file before, 1,018 and 3,008 MiB. An export still reads
  the tree's records whole, though it writes its file and its media
  without holding them: 1,461 MiB for 100,000 persons and 3,480 MiB for
  300,000 (1,501 and 3,443 before), in 19 and 32 s. The import took 123
  and 378 s (93 and 312 s before): its rows go in batches interleaving the
  tables, and its projections, built in the same transaction, took 81 s
  for 100,000 persons where they took 55. A tree-wide page of a tree too
  large to keep decodes its projections, about 0.8 GiB per 100,000
  ([Architecture §4.1, §6.1](architecture.md#41-tree-cache)), so a million
  persons want a machine with 16 GB to spare and a few hours.

### 2.2 Backend and Database

| Command | Purpose |
|---------|---------|
| `just server` | Run the Axum development server on `http://127.0.0.1:8080`. |
| `just dev-db-up` | Start the PostgreSQL development container and wait until it is ready. |
| `just dev-db-down` | Stop the PostgreSQL development container without deleting its data. |
| `just dev-idp-up` | Start the development identity provider — Rauthy with its mail relay — alone, and complete its web client, for `OXIDGENE_AUTH_MODE=oidc just dev-web` ([Authentication §8.5](authentication.md#85-development-stack)). |
| `just dev-idp-down` | Stop and remove it: the next start bootstraps it afresh. |
| `just chart-test` | Lint the Helm chart with each values file of `charts/oxidgene/ci/` and run its rendering tests (`scripts/chart-tests.py`, Helm and uv). |
| `just compose-check` | Check that the Compose stack's configuration is valid. |

### 2.3 Browser Application

| Command | Purpose |
|---------|---------|
| `just web-check` | Check the browser application for the `wasm32-unknown-unknown` target. |
| `just web` | Run the browser application on `http://127.0.0.1:8081` against the local API by default. |
| `just web-build` | Build the production browser bundle. |
| `just dev-web` | Run the API and browser application together; the browser application hot reloads. |
| `just dev-web-watch` | Run the API and browser application with hot reload for both processes. |

`just web` uses `OXIDGENE_API_URL` when set; otherwise it connects to
`http://127.0.0.1:8080`. Set but empty, as the web image builds it by
default, it makes the bundle call the API on the page's own origin, the one
the Helm chart's ingress serves both from. Repository commands invoke Dioxus through
`scripts/dx.sh`. The Dioxus rustc wrapper serializes its build environment under
`target/dx/.captured-args`, so the launcher removes credential-shaped environment
variables before starting `dx`. Direct `dx serve` and `dx build` invocations are
not supported because they can persist shell credentials in those local build
artifacts.

`OXIDGENE_LOG_LEVEL` sets the browser log threshold at compile time. Supported
values are `trace`, `debug`, `info`, `warn`, and `error`; the default is
`info`. Because the deployed WASM bundle is static, changing a frontend pod's
environment does not change an already-built bundle.

`OTEL_EXPORTER_OTLP_ENDPOINT` configures browser tracing at compile time for
local and Compose builds. The published web image also reads
`globalThis.OXIDGENE_OTLP_ENDPOINT` from `/runtime-config.js` before starting
WASM; Helm writes this value from `frontend.otlpEndpoint`, so the same image can
target a different collector per installation. A non-empty value enables
OTLP/HTTP protobuf export to `/v1/traces` and W3C Trace Context injection on API
requests. The URL must be public to the browser, and the collector must allow
the frontend origin on its OTLP/HTTP receiver. An absent or empty value keeps
client spans and trace headers disabled.

### 2.4 Desktop Application

| Command | Purpose |
|---------|---------|
| `just desktop` | Run the desktop application in development mode. |
| `just desktop-telemetry [log_level]` | Start the local collector and run the desktop with OTLP enabled; the optional filter defaults to `info`. |
| `just desktop-openobserve [log_level]` | Run the desktop with direct OTLP/gRPC export to a local OpenObserve instance. |
| `just build-desktop-release` | Build an optimized desktop release retaining runtime-optional OTLP telemetry support. |
| `just build-desktop-win64-release` | Cross-compile an optimized Windows X64 desktop release with the WebView2 loader linked into the executable. |
| `just build-desktop-macos-app [DMG]` | On macOS, build the universal `OxidGene.app` and its disk image as the release does (§6), at DMG (default `target/oxidgene-desktop-macos-universal.dmg`). |
| `just desktop-smoke DOWNLOAD…` | Smoke-test packaged desktop downloads without opening a window (§6). |

Set `OTEL_EXPORTER_OTLP_ENDPOINT` when running the desktop binary to export native
desktop logs, spans, and metrics over OTLP/gRPC. The export covers the embedded
API and worker as well as native UI `tracing` events; it is disabled when the
variable is absent. In that mode, log events still reach the console but span
callsites are disabled rather than creating spans that are later discarded.

`OXIDGENE_LOG_LEVEL` configures desktop logs. `--log-level FILTER` overrides
the environment for one invocation, and `--debug` selects
`info,oxidgene_ui=debug,oxidgene_api=debug,oxidgene_service=debug,oxidgene_db=debug`
only when neither
explicit setting is present. `OXIDGENE_LOG_FORMAT` (`text` by default, or
`json`) selects the console format, and `--log-format FORMAT` overrides it for
one invocation.

For the common local collection workflow, use `just desktop-telemetry`. It
starts the Compose collector, waits for it, and points the desktop process to
`http://127.0.0.1:4317`. Pass an optional filter when needed, for example
`just desktop-telemetry debug` or
`just desktop-telemetry 'info,oxidgene_service=debug,sea_orm=warn'`.

For direct local OpenObserve export, set `OPENOBSERVE_BASIC_TOKEN` to the
Base64-encoded credentials and run `just desktop-openobserve`. The recipe uses
`http://127.0.0.1:5081`, organization `default`, and stream `oxidgene` unless
`OPENOBSERVE_OTLP_ENDPOINT`, `OPENOBSERVE_ORGANIZATION`, or
`OPENOBSERVE_STREAM` overrides them. Credentials must remain outside tracked
files. An OpenObserve error stating that a stream is being deleted means the
selected stream still has a deletion tombstone; choose another
`OPENOBSERVE_STREAM` or wait for that deletion to complete.

Production desktop releases built with `just build-desktop-release` retain the
OpenTelemetry dependency, HTTP trace layer, and tracing callsites. Export
remains disabled at runtime until a non-empty `OTEL_EXPORTER_OTLP_ENDPOINT` is
set, at which point logs, spans, and metrics are sent to that collector.

`just build-desktop-win64-release` uses the MSVC target through `cargo-xwin`.
This target statically links Microsoft's WebView2 loader, so
`WebView2Loader.dll` does not need to be distributed beside the executable.
The WebView2 Evergreen Runtime itself remains a system prerequisite; it is
normally already installed on supported Windows 10 and Windows 11 systems.
The release executable uses the Windows GUI subsystem, so opening it from
Explorer does not create a console window. When started from an existing
terminal, it attaches to that parent console and writes its normal logs there.
Debug builds retain the console subsystem.

### 2.5 Observability configuration by process

Each native process reads only its own environment. It can therefore choose a
different filter and collector, or disable OTLP independently:

| Process | Log configuration | OTLP configuration |
|---|---|---|
| Server | `OXIDGENE_LOG_LEVEL`, `OXIDGENE_LOG_FORMAT` | `OTEL_EXPORTER_OTLP_ENDPOINT` |
| Worker | `OXIDGENE_LOG_LEVEL`, `OXIDGENE_LOG_FORMAT` | `OTEL_EXPORTER_OTLP_ENDPOINT` |
| Desktop | `OXIDGENE_LOG_LEVEL` or `--log-level`, `OXIDGENE_LOG_FORMAT` or `--log-format` | `OTEL_EXPORTER_OTLP_ENDPOINT` |
| Browser WASM | Build-time `OXIDGENE_LOG_LEVEL`, one level (`warn`; no directive list) | Runtime `frontend.otlpEndpoint`, falling back to build-time `OTEL_EXPORTER_OTLP_ENDPOINT`, over OTLP/HTTP |

Native log filters use `tracing_subscriber::EnvFilter` syntax. A simple level
such as `warn` applies globally; a directive list such as
`info,oxidgene_service=debug,sea_orm=warn` sets per-target levels. Invalid filters
fail process initialization. `RUST_LOG` is not read, so there is no hidden
second source of filter configuration.

Native console logs are human-readable `text` by default, coloured only when
written to a terminal. `OXIDGENE_LOG_FORMAT=json` writes one flat JSON object
per event (`timestamp`, `level`, `target`, `message`, and the event's own
fields) for log collectors; the server and worker images set it. An invalid
format stops the process at startup without echoing the value. With OTLP export
enabled every event is also exported as an OTLP log record, so a pipeline that
collects both the JSON console lines and the OTLP logs ships each event twice:
collect one or the other.

Compose exposes the same separation through host-side substitution variables:
`OXIDGENE_SERVER_LOG_LEVEL`, `OXIDGENE_WORKER_LOG_LEVEL`,
`OXIDGENE_WEB_LOG_LEVEL`, `OXIDGENE_SERVER_OTLP_ENDPOINT`, and
`OXIDGENE_WORKER_OTLP_ENDPOINT`, and `OXIDGENE_WEB_OTLP_ENDPOINT`. Web settings
are build arguments because the resulting WASM bundle is static. Leaving a
Compose endpoint variable unset uses the bundled collector; setting it to an
empty string disables OTLP for that process or bundle.

An absent or empty `OTEL_EXPORTER_OTLP_ENDPOINT` disables OpenTelemetry export
and span callsites for that native process while retaining console log events.
For example, the server and worker may target separate collectors:

```bash
OXIDGENE_LOG_LEVEL=info \
OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4317 \
   cargo run --package oxidgene-server

OXIDGENE_LOG_LEVEL=warn \
OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:5317 \
   cargo run --package oxidgene-worker
```

### 2.6 Reference Data

| Command | Purpose |
|---------|---------|
| `just places` | Regenerate the place dictionary, `assets/places/places.csv.br`, from the latest edition of each open-data source. Commit the result. |
| `just places --cached` | Regenerate it from the downloads of the previous run. |

The sources, the file format and the output location are specified in
[Place Dictionary](place-dictionary.md). The generator needs network access to
INSEE, data.gouv.fr, geo.api.gouv.fr, the ONS Open Geography Portal, Destatis,
ISTAT, INE, the BFS register, GUS TERYT, the Census Bureau, the DGT CAOP, CBS
and the Wikidata query service.

**pdf.js.** The PDF viewer draws with Mozilla's pdf.js (`pdfjs-dist`,
Apache-2.0), vendored in `assets/public/pdfjs/{release}/` and committed: the
directory is the web bundle's static files (`public_dir` of
`apps/oxidgene-web/Dioxus.toml`, served by nginx under `/pdfjs/{release}/`)
and is compressed with Brotli into the desktop binary by its build script,
which serves it at the same path. The release in the path versions the
files, which both serve immutable ([Architecture §4.3](architecture.md#43-versioned-assets)). It holds
the legacy build's library, worker and viewer components — the modern build
requires what only the latest Chrome and Firefox implement, and the desktop
draws in WebKitGTK, WKWebView and WebView2 — the viewer's stylesheet and its
loading picture, the JPEG 2000 and JBIG2 decoders scans need, and the
licences. Neither the standard fonts nor the CMaps are vendored: a PDF whose
fonts are not embedded is drawn with the system's, and CJK text without
embedded CMaps may not draw. `assets/public/pdfjs/VERSION` records the
release and its archive's integrity; the viewer reads the release from it at
build time.

| Command | Purpose |
|---------|---------|
| `just pdfjs VERSION INTEGRITY` | Download `pdfjs-dist` VERSION from the npm registry, check the archive against INTEGRITY — the `sha512-…` the registry lists (`npm view pdfjs-dist@VERSION dist.integrity`) — and replace `assets/public/pdfjs/` with its files, under `{VERSION}/`. Commit the result. |

pdf.js runs in the application's origin, which reads every tree, on files
users supplied, so its security releases are taken as soon as they are
published (CVE-2024-4367 was code execution through a font). Renovate
proposes each release by bumping `VERSION` alone, and
`.github/workflows/pdfjs.yml` finishes the bump on its branch: it reads the
release's integrity from the npm registry, vendors it with `scripts/pdfjs.sh`,
commits the files and dispatches CI on the new commit, the pull request's
head. The pull request is then reviewed and merged as any other; `just pdfjs`
remains for an update made by hand. Watch the
[pdf.js security advisories](https://github.com/mozilla/pdf.js/security) too:
an advisory may come before the bot's pull request, which waits a week. After
an update, open a text PDF and a scanned PDF on the web and the desktop.

### 2.7 Test Categories

| Category | What | Command | CI job | Gates `CI` |
|----------|------|---------|--------|------------|
| Unit | The `#[cfg(test)]` modules of every library and binary, then the documentation examples, which nextest does not run | `just test-unit` | Unit tests | Yes |
| Functional | The integration test targets under `crates/*/tests` and `apps/*/tests`: REST and GraphQL scenarios against an in-memory SQLite database (on PostgreSQL under `just test-postgres`), repositories, migrations — on an empty database, and on one where every table of the schema, read from the schema itself, holds a row (`populated_migration_test.rs`) — GEDCOM, MCP, and the SQL statement counts of `query_scaling_test.rs` | `just test-functional` | Functional tests | Yes |
| Browser JavaScript | The dependency-free Node.js tests of the browser glue under `crates/oxidgene-ui/tests/*.test.mjs` — downloads, history keys, the archive tab, the PDF viewer's transfer, preview queue and page names, the modal dialog's opening, closing and focus, the charts' arrow keys, the crash screen, the browser storage, the page helpers (focus, scroll, measures, waits), the print snapshot and sheet plan, the pedigree canvas's measure and drag, the events panel's width, the media stage's fit and zoom, the import dialog's uploads, the scroll clamps, the home page's fold, the wheel and network listeners — and of the desktop archive window's scripts — page classification, cookie consent, progress overlay, banner and the go-to-view driver — under `apps/oxidgene-desktop/tests/*.test.mjs` | `just ui-js` | UI JavaScript tests | Yes |
| Performance | The `#[ignore]`d timing tests of `algorithm_scaling_test.rs`, in release mode (§2.1) | `just scaling` | Weekly: Scaling and import memory | No |
| Memory | The `#[ignore]`d `import_memory_test.rs`: a Geneanet import of a generated tree, in release mode, against its memory budgets (§2.8) | `just import-memory` | Weekly: Scaling and import memory | No |
| Large trees | The `#[ignore]`d `large_tree_test.rs`: a generated tree of 100,000 persons imported, rebuilt, read, edited and exported, in release mode, against its time and memory budgets (§2.1) | `just scale-large` | Weekly: Large trees | No |
| Export memory | The `#[ignore]`d `export_memory_test.rs`: the export jobs of a generated tree of 100,000 persons, in release mode, against their memory budget ([Architecture §6.2](architecture.md#62-export-job-flow)) | `just export-memory` | None | No |
| Crop timing | The `#[ignore]`d benchmark of `portrait_crop_test.rs`: a pedigree view's portraits cut and then read back stored, in release mode | `just crop-bench` | None | No |
| End-to-end | The Playwright suite of `e2e/`, driving every page and major dialog of the web application in Chromium, its request budgets and trace continuity included | `just e2e` | Nightly: E2E (chromium); Release: End-to-end tests of the images (§6) | No |
| End-to-end, other engines | The same suite in WebKit, the engine of the desktop's window on Linux and macOS and of Safari (`webkit` project), and the touch gestures of the pedigree chart, the statistics map and the media viewer with real touches in a phone-sized Chromium (`touch` project) | `E2E_BROWSERS=webkit just e2e --project=webkit`, `just e2e --project=touch` | Weekly: E2E (webkit), E2E (touch) | No |
| Service suites | The `#[ignore]`d and PostgreSQL-backed tests that need a service: the migrations and the functional tests on PostgreSQL, sessions on Redis, media and crops on RustFS | `just test-postgres`, `just test-redis`, `just test-s3` | Weekly: PostgreSQL suite, Redis suite, S3 suite | No |
| Desktop feature set | The unit tests of `oxidgene-service` and the unit and functional tests of `oxidgene-api` built as the desktop builds them — `mcp` and the telemetry context, without GraphQL, authentication, PostgreSQL or S3 — a configuration the workspace build of `just test` never produces | `just test-desktop-api` | Weekly: API tests in the desktop's feature set | No |
| Fuzzing | libFuzzer on the Geneanet session decoder (`crates/oxidgene-geneanet/fuzz`), synthetic inputs only (§5.7) | `just fuzz` | Weekly: Fuzz the session decoder | No |
| End-to-end sign-in | The Playwright project of `e2e/playwright.auth.config.ts` against the development Compose stack and its Rauthy, which the recipe starts ([Authentication §12](authentication.md#12-tests)); every test skips itself while the server has no OpenID Connect sign-in | `just e2e-auth` | None | No |
| Helm chart | `helm lint` with each values file of `charts/oxidgene/ci/` and the rendering tests of `scripts/chart-tests.py`: every `auth.idp.mode`, the values each requires and refuses, the Ingress paths, the Rauthy workload, and the setup it bootstraps against the development one | `just chart-test` | Validate Helm chart (Renovate); Release: Publish Helm chart | No |
| Archive portals (live) | The live end-to-end checks of every catalogued archive against its real portal: the `#[ignore]`d `live` test of `oxidgene-archives` over the native transport, then the Playwright project of `e2e/playwright.archives.config.ts` in Chromium | `just archives-live [archive…]` | Archive portals (weekly) | No |

`just test`, and through it `just check`, runs the unit and functional tests;
`just check` also runs the browser JavaScript ones.

**Browser glue.** What the interface asks of the page it runs in — focus,
scroll, storage, a measure, a listener, an upload — is a `.js` file beside
the component it serves, never logic inside a Rust string. Two shapes, both
run by `crate::browser`: a module building one object per page
(`window.oxidgeneX ??= (() => { … })()`, called by `Module::call`, the
values handed over as JSON arguments), and a script run as the body of an
async function that answers with `dioxus.send` (`browser::script`, the values
handed over as constants). A value never reaches a script by being pasted into
its text. Each file is tested on Node.js with hand-made fakes of `window` and
`document` (no jsdom), and what only a real DOM settles is left to the
Playwright suite. An inline `document::eval` is a one-line question of at
most 80 characters of script with no control flow, timer, listener or
`await`, such as `history.go(-1)`; the `inline_scripts` guard (§2.8) fails
on anything larger and on a script file no Node test names. The desktop
archive window's scripts (`apps/oxidgene-desktop/src/archives/*.js`) follow
the same rule with their own tests.
The selection is by Cargo target (`--lib --bins`, `--doc`, `--test '*'`)
rather than by a nextest filter, so each category builds only its own test
binaries. Other `#[ignore]`d tests need private data, PostgreSQL or RustFS, or
only time something; each one's ignore reason names the `just` recipe that
runs it (`just bench`, `just test-postgres`, `just test-s3`, `just test-redis`,
`just session-check`, `just geneanet-harness`, `just geneanet-proto-pin`,
`just theme-preview`,
`just real-import`, `just scaling`, `just scale-large`, `just import-memory`, `just crop-bench`,
`just archives-live`), and a guard fails on a reason that names none.

Each crate builds a single integration test binary, `tests/integration.rs`,
which declares the other files of `tests/` as its modules: Cargo would
otherwise build every file as an executable of its own, each linking the
crate and all its dependencies again, some 200 MB apiece for
`oxidgene-api`. The manifests turn `autotests` off for that, and the Test
targets guard fails on a file no root declares, which would never run. A
test is named after its file, as `rest_test::test_create_tree`, so one
file's tests run with `--test integration -E 'test(/^rest_test::/)'`; nextest
still runs every test in a process of its own.

What a crate's tests need of another crate's internals is compiled behind
that crate's `test-support` feature, which only the dependent's
`[dev-dependencies]` entry enables, never on a production build:
`oxidgene-service`'s gives `oxidgene-api`'s tests a job registered as
running (`service::background_job::test_support`).

The GEDCOM round trip of oxidged's "every structure" conformance files
(`crates/oxidgene-gedcom/tests/conformance_round_trip.rs`, fixtures and their
licence in `fixtures/conformance/`) imports each file, exports it for its own
version, and checks that the export is conformant and that what it loses is
exactly the list in `fixtures/conformance/known_gaps.tsv`: a new loss fails,
and so does a listed loss that no longer happens, so fixing a gap means
deleting its row. Idempotence (importing the export and exporting it again
gives the same text, header aside) has its own test per fixture. The list records accepted
losses, not a goal, and it is not empty.

The opt-in tests and the golden checks read these variables:

| Variable | Read by |
|----------|---------|
| `OXIDGENE_TEST_DATABASE_URL` | `just test-postgres`: an empty disposable PostgreSQL database, which `oxidgene-db`'s `migration_test` migrates up and down; the recipe then passes it on as `OXIDGENE_TEST_POSTGRES_URL` |
| `OXIDGENE_TEST_POSTGRES_URL` | The functional tests of `oxidgene-db` and `oxidgene-api`: set, `setup_db` and `setup_app` give each test a migrated schema of its own in that PostgreSQL database instead of a SQLite one, so the suite exercises the SQL the web deployments run. The schemas are left behind, hundreds per run, and a container needs more shared memory than Docker's default 64 MB (`--shm-size=1g`). The few tests that read SQLite's own catalogue or statistics, its FTS5 key table or its read pool keep SQLite (`setup_sqlite_db`) |
| `OXIDGENE_LARGE_TREE_PERSONS` | `large_tree_test.rs` (§2.1): the number of persons of the generated tree, which `just scale-large` sets; unset, the run skips itself. Its database and files go under `target/tmp/large-tree-N`, deleted afterwards |
| `OXIDGENE_EXPORT_MEMORY_PERSONS` | `export_memory_test.rs`: the number of persons of the generated tree, which `just export-memory` sets; unset, the run skips itself. Its database and files go under `target/tmp/export-memory-N`, deleted afterwards |
| `OXIDGENE_REAL_*` | `just real-import` (§3, *Real-data import check*), which also sets `OXIDGENE_REAL_WORKDIR` to its staging directory under `target/` |
| `OXIDGENE_GENEANET_ARCHIVES`, `OXIDGENE_RENDITION_WIDTH` | `oxidgene-geneanet`'s `phash_separation` (§3, *Geneanet content matching*); the width of the simulated rendition defaults to 600 pixels |
| `OXIDGENE_GNT_PROTO_DIR` | `oxidgene-geneanet`'s `proto_pin`: the `src/assets/` directory of a clone of the GeneWeb plugin's `gnt` branch, which `just geneanet-proto-pin` sets |
| `OXIDGENE_GW`, `OXIDGENE_REFERENCES` | `oxidgene-geneanet`'s `unkeyed_references`: a `.gw` export and a dump of Geneanet's media references, to measure which unkeyed references the name alone would join |
| `OXIDGENE_PHASH_JPEG` | The `compare_jpeg_phash_decode_strategies` test of `oxidgene-geneanet`'s `phash` module: a JPEG, or a ZIP holding one, to time the decode strategies on |
| `OXIDGENE_PREVIEW_DIR` | The `theme_preview` test of `oxidgene-ui`, which writes an HTML preview of every theme there (default: the current directory) |
| `OXIDGENE_BLESS` | The pedigree layout golden tests of `oxidgene-ui`: set, they print fresh golden blocks instead of comparing |
| `OXIDGENE_BLESS_E2E_FIXTURE` | `rest_test.rs`: set to `1`, it rewrites the end-to-end fixture (below) |
| `OXIDGENE_LIVE_ARCHIVE` | The live checks of the archive portals: the one archive to check (default: every one); `scripts/archives-live.sh` sets it for each archive in turn |
| `OXIDGENE_LIVE_REPORT_DIR` | The live checks: where `native.json` and `report.json` land, in a directory per archive when several are checked (default `target/archives-live`) |
| `OXIDGENE_LIVE_HOST_PAUSE` | The live checks: the seconds paused before an archive whose portal shares the previous one's address (default 120) |
| `OXIDGENE_LIVE_BRIDGE` | The Playwright live check: the `archives-live-bridge` binary (default `target/debug/archives-live-bridge`) |

CI runs the unit, functional and browser JavaScript categories as jobs of
their own on every change outside the documentation; the end-to-end suite
runs every night in Chromium, and the performance, memory, service,
desktop-feature, fuzzing and other-engine categories every week (§2.8); the
archive portal checks run every week in their own workflow. The `CI` job, the one status check
branch protection requires, gathers the jobs of tiers 1 and 2.

**Archive portal fixtures.** The adapter tests of `oxidgene-archives` run
offline, on portal answers committed under
`crates/oxidgene-archives/fixtures/<platform>/`
([Archive Portals §9](archives.md#9-testing)). A `generate.py` beside them
writes them with the markup and JSON shapes of recorded answers and
fictitious localities, parishes, call numbers, records and ARK names, keeping
only the portals' public engine and filter references; `python3
generate.py` rewrites them after a change. A recorded answer is research
material and is never committed: it names real localities and registers, and
internal hosts of the archive.

**Archive portal live checks.** `just archives-live [archive…]` runs
`scripts/archives-live.sh`, which checks the catalogued archives, one at a
time, against
their real portals ([Archive Portals §9.1](archives.md#91-live-checks)):
it builds the `archives-live-bridge` binary, runs the `#[ignore]`d `live`
test of `oxidgene-archives` (features `native` and `live`) for the
collections any client may reach, then the Playwright project of
`e2e/playwright.archives.config.ts`, which runs the browser-only
collections' steps through the bridge binary in a Chromium page and opens
every resolved target in the portal's viewer. Nothing in the repository
names a locality or a register: each check builds its citation from what the
portal lists. Archives whose portals resolve to one address — a vendor's
hosting, rate-limited as a whole — are checked one after another with a
pause between them ([Archive Portals §9.2](archives.md#92-scheduled-run)).
The reports land in `target/archives-live/` (`report.json` for the run, in
a directory per archive when several are checked), the Playwright traces in
`e2e/test-results/archives/` (`archives-<archive id>/` for several). The
recipe fails on a drift only; an unreachable or challenged portal is
reported. It contacts the portals, sequentially and with the identifying
`User-Agent`, so it runs on demand and from the weekly
`.github/workflows/archives.yml`, never from `just check`, a pull request
or the nightly and weekly workflows. An adapter brings its live check with it: a
`live::Probe` in `platform/<platform>/live.rs`, its entry in `live::probe`,
and its viewer in `crates/oxidgene-archives/src/platform/viewers.json`
([Archive Portals §9.1](archives.md#91-live-checks), *Adding an adapter's
live check*).

**End-to-end suite.** `e2e/` holds a Node.js project whose only dependencies
are a pinned `@playwright/test` and a pinned `@axe-core/playwright`, the
accessibility checker of `tests/accessibility.spec.ts`
([Common UI §5](ui-common.md#5-accessibility)). `just e2e` builds the debug web bundle for the
API on `http://127.0.0.1:18080` and the server, installs the dependencies and
Chromium when missing, and runs the suite; extra arguments go to Playwright
(`just e2e --headed`, `just e2e tests/home.spec.ts`). The configuration
declares three projects and a run names the one it wants: `chromium` (the
default, which `just e2e` selects when no `--project` is given, so that the
other browsers are never needed), `webkit` (the same suite in the engine of
the desktop's window on Linux and macOS and of Safari, which
`E2E_BROWSERS=webkit` installs) and `touch` (a phone-sized Chromium with a
finger and no mouse, running only `tests/touch.spec.ts`: real touches
dispatched through the DevTools protocol, since Playwright has no pinch). The
ports stay clear of
`just dev-web`'s 8080 and 8081, so both can run at once; `E2E_API_PORT` and
`E2E_WEB_PORT` move them. Playwright starts two servers and refuses to reuse
one already listening on those ports:

- `e2e/scripts/backend.mjs` runs `oxidgene-server` on a SQLite database, a
   media root and a working directory (`OXIDGENE_WORK_DIR`) inside a fresh
   temporary directory, removed when it stops, with
   the web origin as its CORS origin. The suite never sees a developer's data.
- `e2e/scripts/static-server.mjs` serves `target/dx/oxidgene-web/debug/web/public`,
   answering client-side routes with `index.html`, plus the web image's
   `docker/runtime-config.js`, with the security headers of
   `docker/security-headers.conf`: the suite runs under the deployed
   Content-Security-Policy, which it extends only with what the debug bundle
   adds (the hash of `dx`'s inline development-toast script and its web
   font).

With `E2E_EXTERNAL` set, Playwright starts neither and the suite drives
servers already running on those ports: the release workflow sets it to run
the suite against the images it built (§6), started with
`docker/docker-compose.e2e.yml` — PostgreSQL, the server keeping its media
on its own disk (so it runs the import jobs itself), the web image, and a
Caddy ingress routing `/api`, `/graphql` and `/healthz` to the server and
everything else to the web image, as the Helm chart's ingress does. The
release bundle calls the API on its own origin, so both ports name the
ingress:

```bash
OXIDGENE_SERVER_IMAGE=<image> OXIDGENE_WEB_IMAGE=<image> just e2e-images
```

`just e2e-images` starts the stack and waits for it, runs the suite with
`E2E_EXTERNAL` on the ingress's port (`E2E_WEB_PORT`, 18081 by default),
writes the containers' logs to `e2e/test-results/containers.log` and removes
the stack, whatever the outcome; its arguments go to Playwright.

The request recorders of the budgets and of the trace continuity tell an
API call by its path (`isApiCall` of `e2e/tests/fixtures.ts`), not by its
origin alone, so they count the same requests under one origin as under
two.

Each test that needs data seeds its own tree through the REST API, as an
import job the backend's embedded worker runs, from
`e2e/fixtures/family-blocks.ged`: thirty fictitious persons in three
unrelated families, block 0's root as the SOSA root. The file is the
functional tests' `family_blocks_gedcom(3)`; `rest_test.rs` fails when the
two drift apart and rewrites the file when run with
`OXIDGENE_BLESS_E2E_FIXTURE=1`. Every test also fails on a console error, an
uncaught exception, or a translation key left untranslated on the page, and
the browser is cut off from the network (the debug bundle's
development-toast font is the only outside request). Tests select elements by role and accessible name,
falling back to a title or a class where the markup offers no name.

Every route of `crates/oxidgene-ui/src/router.rs` and every major dialog —
import, person form, union form, merge wizard — has a test that opens it on
the fixture, checks the content it shows and drives its main interaction, in
the spec named after the page; a smoke load does not count. A new page or
dialog brings its test in the same change.

A test that documents a known defect is marked `test.fail()` with a comment
naming it: it passes while the defect stands and fails once it is fixed,
which is the signal to remove the mark.

**Screenshots.** `just screenshots` takes the images of the README, of
[Features](features.md) and of the documentation site (§7) with the suite's
servers and browser, through its own
Playwright configuration (`e2e/playwright.screenshots.config.ts`), so
`just e2e` never runs it. `e2e/screenshots/family.ts` builds the fictitious
Landrevel family from a seeded generator — some 400 persons over eight
generations, invented names and dates on real place names so the map can
locate them, notes, sources, repositories, witnesses, a few deliberate
anomalies and a pair of duplicates — and imports it as a GEDZIP with the
public-domain portraits and document scans of `e2e/fixtures/media/`, whose
sources and licences `e2e/fixtures/media/CREDITS.md` lists. A handful of
edits through REST then give the home page its recently modified persons and
the root a history. `e2e/screenshots/screenshots.spec.ts` opens each page at
1440 × 900 pixels, once in English and once in French, the site's two
languages, finding the controls by their text in `assets/i18n/`, in the
light or dark theme it names, with the browser clock and every timestamp the
API returns pinned to fixed instants, and saves the captures under
`target/screenshots/raw/`, the French ones in its `fr/` folder.

One image, `archive-register`, is composed rather than captured, and depends
on a live portal. The fixture cites, for a fictitious grandmother's birth, a
real register of the Loire-Atlantique archives (`AD44`, the births of
Guérande in 1842), whose portal answers a plain browser without an anti-bot
check and opens the register's viewer on the cited view, with no licence in
front of it. The screenshot script captures her profile with that source,
clicks it, and captures the tab the web application opens on the portal,
after blurring with a CSS filter the viewer's canvas (its selector,
`archiveCitation.viewer` in `family.ts`, is the portal platform's), every
other large picture or canvas and every table, so that no handwriting and no
indexed name is legible. It leaves both captures and the link's position in
`target/screenshots/raw/parts/<language>/`, from which
`scripts/screenshots.py` draws the profile with the link outlined in the
light theme's accent colour, the portal's tab over it as a window — a title
bar with the portal's address, a drop shadow — down and to the right, and
an arrow from the link to the window. When the portal is unreachable,
challenges the browser or does not open the register within 45 seconds, the
capture is skipped with a message and the committed image kept; the run goes
on. Look at that image before committing it too: the blur must leave no word
of the register readable.

`scripts/screenshots.py` then writes each image to `assets/screenshots/` (the
French ones to `assets/screenshots/fr/`) as a
lossless WebP, about half the size of the same PNG, and assembles the README
carousel, `readme-carousel.webp`: an animated WebP of seventeen frames, three
seconds each, 1200 pixels wide, lossy. A capture that differs from the
committed image only by Chromium's occasional rounding — at most 200 pixels,
two levels apart — keeps the committed file, so a run over unchanged pages
leaves the repository untouched. Re-run it after a visible change to a page
it shows, and look at every image before committing it: the fixture is
fictitious, and a screenshot must never show anyone's real data.

The E2E workflow (`.github/workflows/e2e.yml`) runs one Playwright project:
`chromium` from the nightly workflow, the others (`webkit`, `touch`) from the
weekly one, both before a release, and any on demand. A project the Playwright
configuration does not define is reported and skipped. On a tag, the release workflow
runs the suite once more against the images it built (§6). It installs the toolchain of
`rust-toolchain.toml` with its WebAssembly target and the Dioxus CLI itself,
runs `just e2e --project=<project>` with `E2E_BROWSERS` naming the browsers
to install, uploads the request report of every run, and the Playwright
report and traces when a test fails.

### 2.8 Guards

Guards are checks that fail when the codebase drifts from a rule of
AGENTS.md — the layering, the REST/GraphQL symmetry, the specification
format, privacy — rather than when one feature breaks. Each one documents in
its source what drift it prevents and how to fix a failure. They run in
four tiers, by cost, so that a pull request and a push to `main` wait only
for what is fast:

- **Tier 1** — every pull request and push to `main`, blocking, fast. Rust
  tests that read the sources, most of them part of `just check`, plus quick
  tools.
- **Tier 2** — every pull request and push touching code, blocking, in
  parallel CI jobs: the functional guards that need a database and the SQL
  plans, the dependency audit, the duplication budget.
- **Tier 3** — every night (`.github/workflows/nightly.yml`), never on a
  pull request: the browser suite in Chromium, with its request budgets,
  trace continuity and picture cache. It is the one heavy check kept daily:
  nearly every commit reaches `main` without a pull request, nothing else
  drives the web application end to end, and a week of commits is too many
  to search for the one that broke a page.
- **Tier 4** — every week (`.github/workflows/weekly.yml`), never on a pull
  request: the suites that need PostgreSQL, Redis or S3, the API in the
  desktop's feature set, fuzzing, the browser suite in the other engines,
  the release builds against their budgets, timing and memory, the large
  trees, the reports and the next toolchains.

A scheduled run of tier 3 or 4 runs only when `main` moved since the
workflow's previous run (its `changes` job compares the commits, cancelled
runs aside, and skips the others); a run on demand always runs, and so does
a release, which every tier gates.

The tiers follow what the jobs cost on GitHub's standard runners, measured
on the runs of November 2026. With the build cache warm — a change to the
workspace's own crates — tiers 1 and 2 take three and a half to eight
minutes, five on average, the functional and unit tests being the longest
jobs at three to five and a half minutes; a change to `Cargo.lock`, which
rebuilds the dependencies in every job, takes twenty. The browser suite
takes twenty-three minutes; the release builds of the budgets fifteen to
twenty-two with a cache, the timing and memory runs eight to eleven each,
`cargo-udeps` twelve and each next toolchain six to fourteen. The scheduled
jobs of tier 4 keep no build cache: one read once a week would be evicted
before its next use, after pushing the pull requests' caches out of the
repository's ten gigabytes.

A push recompiles only what it touched. Each CI job that compiles restores
its build through `.github/actions/rust-build-cache`: the dependencies
whole, keyed on the lockfile, then the workspace crates as the last build of
`main` left them, keyed on its commit, with the files their build scripts
write beside the sources (`crates/oxidgene-ui/assets/web/`): a build script
Cargo finds fresh does not run again. The sources that commit compiled
unchanged are dated back, so Cargo rebuilds only the crates the change
touched and those depending on them; a change to a manifest, the toolchain,
the justfile or the CI workflow starts the workspace crates afresh. Only `main` saves its
build, which pull requests reuse. CI builds carry no debug information.

`.github/workflows/release.yml` runs on a `v*` tag, and on a push to a
`release/**` branch to rehearse one: it calls the CI workflow with every job
forced on, the nightly workflow and the weekly one, and publishes nothing
unless every job of the three passed (the next-toolchain jobs report without
failing).

| Check | Tier | Command | CI job | What it guards |
|---|---|---|---|---|
| Layering | 1 | `just test` (`oxidgene-guards`) | Repository guards | `oxidgene-service`, `oxidgene-config` and `oxidgene-worker` name no transport crate (`axum`, `tower`, `tower-http`, `http`, `async-graphql`, `async-graphql-axum`, `rmcp`) nor `oxidgene-api`, in their manifests (and `oxidgene-service` in its sources), and their resolved graphs with every feature reach none of them but below the HTTP clients they speak to other servers through (`reqwest`, `object_store`, `opentelemetry-otlp`); REST handlers and GraphQL mutations call no repository write and open no transaction |
| One declaration per wire type | 1 | `just test` (`oxidgene-guards`) | Repository guards | No crate speaking the API declares a type under the name of one of `oxidgene-contract`'s, nor the API, its services or the UI under the name of an enum `oxidgene-core` derives GraphQL on; no GraphQL enum is derived in `oxidgene-api/src/graphql/` but the GraphQL-only ones the guard lists, no GraphQL input object there is declared but the ones the guard lists (a file sent as base64, which REST takes as a multipart upload) and none converts into a contract type, and no output object named after a core or contract record (`GqlPerson`) declares any of that record's fields beside the flattened record; the UI client declares no response it deserializes, REST no response body and GraphQL no output object of fields of its own (a wrapper flattens or skips what it shows), beyond the few the guard lists with their reason: REST's error envelope, the connection envelopes, GraphQL's view of the archives crate's union and the shapes only GraphQL has ([API Contract, Contract types](api.md#contract-types)) |
| Migration policy | 1 | `just test` (`oxidgene-guards`) | Repository guards | The initial migration is the only one until a release (`RELEASED` lifts it) |
| Web-only features | 1 | `just test` (`oxidgene-guards`) | Repository guards | The desktop's resolved dependency graph enables neither `oxidgene-api`'s `auth` nor its `graphql` feature, nor `oxidgene-service`'s `auth`, and links neither `jsonwebtoken` nor `redis` ([Authentication §7](authentication.md#7-web-build-only-the-desktop-is-unchanged)) |
| Lint discipline | 1 | `just test` (`oxidgene-guards`), `just clippy` | Repository guards, Clippy | Every crate takes the workspace lints; no `#[allow]` (Clippy's `allow_attributes`), no crate-wide allow or cap; every `#[ignore]` names an existing `just` recipe |
| Specification format | 1 | `just test` (`oxidgene-guards`) | Repository guards | `docs/` is a conformant OKF bundle; every link, `#anchor` and `§N` resolves; on a pull request, an edited specification carries a new `generated.at` |
| Delivery status | 1 | `just test` (`oxidgene-guards`) | Repository guards | A specification is described as planned, in its frontmatter and so in the index, exactly while its `**Status:` line says so; the roadmap's status table and section titles call planned only what has delivered nothing, and complete nothing whose specification is planned; [Architecture §9](architecture.md#9-project-structure) and the root manifest name exactly the workspace's crates |
| Dead CSS | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every class of the style files (`crates/oxidgene-ui/styles/`) is a token of a string literal of the UI's code, not an identifier, a comment or part of another class; every `var(--x)` is defined; every file is one block of the layer its directory names |
| Select styling | 1 | `just test` (`oxidgene-guards`) | Repository guards | One global rule draws every select without its native appearance; no rule restyling a select erases its arrow (`background` shorthand) or takes back the arrow's room (`padding`) |
| Raw HTML | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every `dangerous_inner_html` is declared with its sanitizer |
| Inline scripts | 1 | `just test` (`oxidgene-guards`) | Repository guards | No `document::eval` holds more than 80 characters of script or any control flow, timer, listener or `await`: logic is a `.js` file run through `crate::browser`; every script file is named by a Node.js test (§2.7) |
| UI tracing coverage | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every route opens its page's load trace; no plain `use_resource` |
| Docker image assets | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every file under `assets/` that a crate of the server's, the worker's or the web frontend's image embeds or reads at build time is copied into that image's builder stage; the server's and the worker's images are the `server` and `worker` targets of `docker/Dockerfile.backend`, which Compose and the release build, and are built with the `server` Cargo profile, which unwinds on a panic |
| Vendored pdf.js | 1 | `just test` (`oxidgene-guards`) | Repository guards | `assets/public/pdfjs/` holds one release of pdf.js's legacy build, in the directory named after the release its `VERSION` names, holding every file the PDF viewer loads and its licences (§2.6) |
| Versioned assets | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every file the web bundle serves under a stable name is the page or the deployment's configuration: the rest are `dx`'s hashed files and the files of `assets/public/` under a release directory; nginx answers those immutable and the page `no-cache`; every picture the UI addresses carries its version ([Architecture §4.3](architecture.md#43-versioned-assets)) |
| Continuous listeners | 1 | `just test` (`oxidgene-guards`) | Repository guards | No markup listens to pointer moves, hovers or wheel turns (`onmousemove:`, `onpointermove:`, `onwheel:`…) for as long as it is mounted ([Common UI §6.5](ui-common.md)) |
| Typed text | 1 | `just test` (`oxidgene-guards`) | Repository guards | No `input` or `textarea` of the markup is bound to its text by `value` while listening to `oninput`: typed fields are `TextInput` and `TextArea` ([Common UI §6.6](ui-common.md)) |
| Remote pictures | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every `img`, SVG `image`, `video` and `audio` of the interface is written by a component that asks the remote gate, is handed the address a gate let through, or draws an address of the application's own, each file declared with its count; the web's and the desktop's Content-Security-Policy allow plain `http` pictures from the archive catalogue's plain-`http` portals and no other ([Cross-cutting §7.2](cross-cutting.md#72-remote-media)) |
| Conditional hooks | 1 | `just test` (`oxidgene-guards`) | Repository guards | No interface hook (`use_…`) is called on the right of `&&` or `\|\|`, where a render could skip it and shift the hooks after it |
| Test targets | 1 | `just test` (`oxidgene-guards`) | Repository guards | Every crate builds at most one integration test binary, whose root declares every file of `tests/` (§2.7) |
| Workflows | 1 | `just test` (`oxidgene-guards`) | Repository guards | No workflow step runs cargo, npm, uv, Helm's or Docker's checks or a script of `scripts/` itself: it calls `just <recipe>`, a recipe that exists; every action installs, caches, builds an image or publishes, and is pinned to a commit (§5.10); the jobs of `ci.yml` run exactly what `just check` runs; the CI image and the runners install the same `just` (§2.9) |
| i18n keys | 1 | `just test-unit` | Unit tests | The eight tables carry the same keys and placeholders; every literal key exists; every key is used |
| Projection shape | 1 | `just test` | Functional tests | `PersonProfile`'s JSON shape changes only with `PROJECTION_SCHEMA_VERSION` |
| REST/GraphQL parity | 1 | `just test` (`guards` of `oxidgene-api`) | Functional tests | Every route is mapped to its GraphQL twin in a declared table, every root field to a route |
| api.md and schema | 1 | `just test` (`guards` of `oxidgene-api`), `just graphql-schema` | Functional tests | docs/api.md's tables list exactly the router's routes; `docs/schema.graphql` is the schema's SDL; every property of a body the OpenAPI document describes has a type |
| MCP tool schemas | 1 | `just test` (`mcp_test` of `oxidgene-api`), `just mcp-schema` | Functional tests | `docs/mcp-tools.json` is the tool list a session that may write receives, input schemas included |
| Clippy matrix | 1 | `just clippy` (`just clippy-workspace`, `just clippy-archives`, `just clippy-api`, `just clippy-desktop-minimal`), `just wasm` | Clippy (5 variants) | Every build variant compiles without a warning: native, WebAssembly, desktop without telemetry, API without GraphQL, archive portals with the native transport and the live checks |
| Cyclomatic complexity | 1 | `just cyclomatic` | Cyclomatic complexity | No function above 15 paths |
| Rustdoc | 1 | `just doc-check` | Rustdoc | The rustdoc the documentation site publishes builds without a warning: no broken or private intra-doc link |
| Stack depth | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | Every REST route, GraphQL root field and the background jobs they queue run on a 1 MiB stack in a debug build, half a tokio worker's |
| Cross-tree access | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | No REST route or GraphQL field reaches a record of another tree |
| Pagination | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | Every collection clamps `first` to 1–100 and pages by cursor; every whole list is declared |
| Purge completeness | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | A purged tree leaves no row in any table and no file in the media store, the crops stored of its vignettes included |
| History without duplicates | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | An import stores no version, no stored version copies the live record, deletion markers carry no snapshot |
| Statement counts | 2 | `just test` (`query_scaling_test`) | Functional tests | No REST or GraphQL request issues statements per record; a batch of 64 ids costs what one of 4 does; no request runs more than four statements at once ([Architecture §4](architecture.md#4-backend-architecture)) |
| Privacy of logs | 2 | `just test` (`guards` of `oxidgene-api`) | Functional tests | No span or event field carries a name, place, note or SQL value |
| SQL plans | 2 | `just sql-plans` | Functional tests | No statement scans a large table without an index; no page of one (a `LIMIT`) sorts what it read in a temporary B-tree, but the pages declared with their reason, whose order is computed; the person searches the search page sends read the search's words as a range of their key (`person_search_token`'s primary key) |
| Dependencies | 2 | `just deps` | Dependencies | No dependency declared and unused (`cargo machete`); no advisory, licence, wildcard or source `deny.toml` refuses; no known vulnerability; duplicated crates within `scripts/budgets.json` |
| Duplication | 2 | `just duplication` | Code duplication | The duplicated share of the Rust code stays within its budget |
| Request budgets | 3 | `just e2e tests/request-budgets.spec.ts` | Nightly: E2E | Every page's API requests, waterfall depth, duplicates and bytes within `e2e/budgets/requests.json`; the pictures the browser fetches from their versioned addresses are counted by the picture cache check instead. The depth does not depend on the machine's speed: the check holds back the client's requests and lets them go level by level, a level being what the page issues once it has the answers of the previous one, so a loaded client measures what an idle one does. `E2E_CPU_THROTTLE=<rate>` slows the page's main thread to prove it, and `E2E_SCENARIO=<regex>` measures only the scenarios whose name matches. Nor does it depend on the trees the suite has created by then: the home page draws every tree of the database and reads the list a hundred at a time, so its budget is for one page of the list, and each page past the first allows two requests (the page and its trees' recent persons) and one level, the batches of recent persons going out together; a request sent twice counts as a duplicate, never as a page |
| Trace continuity | 3 | `just e2e tests/trace-continuity.spec.ts` | Nightly: E2E | Every page display's API requests share one trace of their own |
| Picture cache | 3 | `just e2e tests/asset-cache.spec.ts` | Nightly: E2E | A person page and a pedigree view visited again, after a reload, draw every picture from the browser's cache; `E2E_ASSET_REPORT=1` writes the requests, bytes and times of both visits to `e2e/test-results/asset-cache-report.json`, never a gate ([Architecture §4.3](architecture.md#43-versioned-assets)) |
| Binary budgets | 4 | `just budgets` | Weekly: Binary budgets | The size of the desktop, server, worker and web bundle, and the crates each links, within `scripts/budgets.json`; the web bundle also file by file (WebAssembly, script, a language's locale file and year words, lexicon, fonts, stylesheet, pdf.js) |
| Scaling | 4 | `just scaling` | Weekly: Scaling and import memory | No tree-wide computation grows faster than linear |
| Import memory | 4 | `just import-memory` | Weekly: Scaling and import memory | A Geneanet import of a generated tree peaks, and keeps once done, within the budgets of `import_memory_test.rs` |
| udeps | 4 | `just udeps` | Weekly: Unused dependencies (udeps) | No dependency the compiler finds unused |
| Reports | 4 | `just report-updates`, `just report-size` | Weekly: Reports | The pending and held-back updates, the size of the code (artifacts, never failing) |
| Next toolchains | 4 | `just next-toolchain beta`, `just next-toolchain nightly`, `just future-incompat` | Weekly: Next toolchain | Lints and warnings of the next Rust releases, seen before they break the pinned one (reported, never failing) |
| PostgreSQL | 4 | `just test-postgres` | Weekly: PostgreSQL suite | The migrations run up and down, on an empty database and over a row in every table, and the repository and API functional tests pass on PostgreSQL, the database of the web deployments: every backend-specific branch and raw statement the SQLite suites of tiers 1 and 2 never execute; the person searches' statements read the search tables through an index, `EXPLAIN` showing no sequential scan of them with sequential scans priced out (`person_search_test`); jobs and notifications cross processes |
| Redis | 4 | `just test-redis` | Weekly: Redis suite | Sessions are kept, indexed, expired and ended on Redis as in memory |
| S3 | 4 | `just test-s3` | Weekly: S3 suite | Media and stored crops live and die on an S3 store as on disk |
| Desktop feature set | 4 | `just test-desktop-api` | Weekly: API tests in the desktop's feature set | The API's tests pass built as the desktop builds it, without the features the workspace build unifies into it. A failure fails the weekly run. The tests that call GraphQL are compiled only with the `graphql` feature, so they do not run in this build; the workspace build runs them |
| Fuzzing | 4 | `just fuzz 900` | Weekly: Fuzz the session decoder | The Geneanet session decoder survives a quarter of an hour of libFuzzer; a crash leaves its input as an artifact (§5.7) |
| Other engines | 4 | `E2E_BROWSERS=webkit just e2e --project=webkit`, `just e2e --project=touch` | Weekly: E2E (webkit), E2E (touch) | The browser suite passes in WebKit, and the pedigree chart, the statistics map and the media viewer pan and pinch under real touches, and the chart long-presses; a project the Playwright configuration does not define is skipped with a warning |
| Large trees | 4 | `just scale-large` | Weekly: Large trees | A generated tree of 100,000 persons is imported, rebuilt, read, edited and exported within the time and memory budgets of `large_tree_test.rs` |

**Updating a budget.** A budget moves only with an intended change, in the
commit that makes it, whose message says why:

- request budgets: `E2E_BUDGET_UPDATE=1 just e2e tests/request-budgets.spec.ts`
  rewrites `e2e/budgets/requests.json`. Requests, depth and duplicates
  compare exactly, bytes within a quarter; the time to content, measured
  under 50 ms of added latency and including the pauses between the
  levels, lands in `e2e/test-results/request-report.json` and the nightly
  artifact (`request-report-chromium`), a trend to read, never a gate;
- binary budgets: `just budgets --update`, which builds what ships first
  (5 % on sizes and three crates of margin);
- duplicated crates: `python3 scripts/budgets.py dependencies --update`,
  and a direct dependency that cannot be aligned is declared with its
  reason in `scripts/budgets.json`;
- duplication: lower `BUDGET` in `scripts/duplication.py` when a
  refactoring brings the rate down;
- import memory: `PEAK_BUDGET_MIB` and `RETAINED_BUDGET_MIB` in
  `crates/oxidgene-api/tests/import_memory_test.rs`, set about a quarter
  above what `just import-memory` measures, with that measurement in their
  comments;
- large trees: the `BUDGETS` table of
  `crates/oxidgene-api/tests/large_tree_test.rs`, per step, memory about a
  quarter above what `just scale-large` measures and time four times it —
  a shared runner is slower than the machine measured on, and a time
  budget there only has to catch a change of order;
- GraphQL schema, MCP tool schemas and projection shape: `just graphql-schema`,
  `just mcp-schema`, and
  `OXIDGENE_BLESS=1` on `projection_shape_test` with the version bump.

**The pinned toolchain.** `rust-toolchain.toml` pins the Rust release every
build uses, locally and in CI; the CI image installs it, and rebuilds when
the file changes. Renovate proposes each new release. Take it once the
weekly Next toolchain jobs are green on beta — they show the new lints and
warnings weeks before — fix what they report, then merge the bump.

### 2.9 Workflows and the justfile

**Every check a workflow runs is a recipe of the justfile.** A step that
checks something is `just <recipe>` and nothing else, so CI runs the command
a developer runs, with the same flags; a workflow never retypes a `cargo`,
`npm`, `npx`, `uv` or `helm` command, nor calls a script of `scripts/`
itself. A new check is first a recipe, then a step that calls it.

What a workflow does itself is what is not a check: installing a tool
(`rustup toolchain install`, an install action), restoring and saving a
build cache, keeping a run's files, and packaging or publishing what the
recipes built and tested (the release's archives, images, chart and
attestations).

Where CI needs something else than a developer, the difference is a recipe,
a recipe's argument or a variable a recipe reads, never another command:

- **Parallel jobs.** The gate is split into recipes a job each runs:
  `just clippy` is `clippy-workspace`, `clippy-archives`, `clippy-api` and
  `clippy-desktop-minimal`, `just test` is `test-unit` and `test-functional`.
- **Arguments.** The nightly suite is `just e2e --project=chromium`; a run
  of another Playwright project names its browser with `E2E_BROWSERS`.
- **Environment.** `CI`, which GitHub sets, makes the end-to-end recipes
  install the system libraries of Playwright's browsers (`--with-deps`,
  which needs root); `CARGO_PROFILE_DEV_DEBUG=0`, set by the CI workflow,
  drops the debug information, so a test failure reports its panic message
  and function names while the objects to compile, link and cache stay a
  fraction of the size.

The checking recipes pass `--locked`, so a lockfile behind its manifests
fails locally as it does in CI, and the test recipes `--no-fail-fast`, so a
run reports every failure.

`just` itself comes with the CI image (`docker/Dockerfile.ci`, the release
checked against its published digest) and, on the runners' own images —
the release's macOS and Windows legs among them — from
`.github/actions/setup-just`, which every job runs first and which installs
the same release only where it finds none. A push to `main` that changes the
image rebuilds it before the jobs that use it; a pull request runs in the
image `main` built, where the action supplies what a newer `Dockerfile.ci`
would add.

**The gate.** `just check` is the CI gate in one command: it runs every
recipe the `CI` status check gathers, and `ci.yml` runs each of them in a
job of its own.

| Job of `ci.yml` | Recipe |
|---|---|
| Format | `just fmt-check` |
| Cyclomatic complexity | `just cyclomatic` |
| UI JavaScript tests | `just ui-js` |
| Code duplication | `just duplication` |
| Dependencies | `just deps` |
| Clippy (workspace, archives live checks, api without graphql, desktop without default features) | `just clippy`: `clippy-workspace`, `clippy-archives`, `clippy-api`, `clippy-desktop-minimal` |
| Clippy (wasm) | `just wasm` |
| Rustdoc | `just doc-check` |
| Unit tests | `just test-unit` |
| Functional tests | `just test-functional`, then `just sql-plans` |
| Repository guards | `just guards`, a part of `just test`, in a job of its own that a documentation-only change runs too |

Two more jobs gate Renovate's pull requests only and are not part of
`just check`, as they need Docker or Helm: `just compose-check` with the
image builds, and `just chart-test`. The `workflows` guard fails when a job
of `ci.yml` runs a recipe `just check` does not, or the reverse. `just deps`
reads the advisory databases, so the gate needs the network.

Nearly every commit reaches `main` by a direct push, where the `CI` check
runs after the fact. `just hooks` installs an opt-in pre-push hook, the
clone's and so shared by its worktrees, which runs
`scripts/pre-push.sh` of the checkout being pushed: `just check` when the
push changes code; `just guards` alone when it changes only documentation,
Dockerfiles, Compose files or workflows, for which `just check` is not
required; nothing when it changes no file. Either way it sets
`OXIDGENE_SPEC_BASE` to what the remote already has, so an edited
specification without a new `generated.at` stops the push. The checks read
the working tree, not the commits pushed. `git push --no-verify` skips the
hook, `just hooks remove` removes it, and a pre-push hook that is not
OxidGene's is never replaced.

The workflows, each a caller of recipes:

| Workflow | Runs | Jobs | Duration |
|---|---|---|---|
| `ci.yml` | Every pull request and push to `main`; gates a release with every job forced on | Tiers 1 and 2: Format, Clippy (five variants), Rustdoc, Unit tests, Functional tests with the SQL plans, Repository guards, Dependencies, Cyclomatic complexity, Code duplication, UI JavaScript tests; on Renovate's pull requests, the image builds and the chart. `CI` gathers them into the one required status check | 5 minutes with a warm cache, 20 after a lockfile change |
| `nightly.yml` | Every night when `main` moved; on demand; gates a release | Tier 3: E2E (chromium), through `e2e.yml` | 23 minutes |
| `weekly.yml` | Every week when `main` moved; on demand; gates a release | Tier 4: PostgreSQL, Redis and S3 suites, API tests in the desktop's feature set, Fuzz, E2E (webkit), E2E (touch), Large trees, Scaling and import memory, Binary budgets, udeps, Reports, Next toolchains | An estimated 40 minutes, the jobs in parallel and none cached |
| `e2e.yml` | Called by the two above with a Playwright project; on demand | E2E | 23 minutes |
| `release.yml` | A `v*` tag; a `release/**` branch to rehearse | Every tier as a gate, then the images, the suite against them, the chart, the desktop on three platforms and the release (§6) | As long as it takes |
| `archives.yml` | Every week; on demand | The live checks of the archive portals (§2.7) | About an hour |
| `pages.yml` | A push to `main` touching the site, the specifications or the crates | The documentation site (§7) | 3 to 8 minutes |
| `build-ci-image.yml` | A push to `main` changing the CI image, through `ci.yml`; every month | The image the jobs run in | 2 minutes |
| `pdfjs.yml` | Renovate's pdf.js branches | The vendored release (§2.6) | Under a minute |

The `workflows` guard (§2.8) enforces the rule: it reads every `run` script
of `.github/workflows/` and `.github/actions/`, fails on a command that
calls a wrapped tool directly or names a recipe the justfile lacks, and
fails on an action it does not know — a check must be a recipe, so an action
joins its list only when it installs, caches, builds an image or publishes.

## 3. Local Web Workflow

1. Start the database with `just dev-db-up`.
2. Run `just dev-web` for frontend hot reload, or `just dev-web-watch` to also
   restart the backend when its Rust sources change.
3. Open `http://127.0.0.1:8081` in a browser.
4. Stop the database with `just dev-db-down` when it is no longer needed.

For the complete containerized web stack, run:

```bash
docker compose -f docker/docker-compose.yml up -d --wait --remove-orphans
```

Compose builds and exposes the browser frontend on `http://localhost:8081` and
explicitly selects the S3 media backend. The server and frontend containers
have no persistent volumes: PostgreSQL and RustFS own durable state, while
import upload spooling uses disposable container storage. Redis holds the
server's sessions.

The stack signs in against Rauthy, bootstrapped with OxidGene's clients and
with fictitious users named after their role (`owner@example.invalid`,
password `owner`…), and a Mailpit relay keeps every mail on
`http://127.0.0.1:8025`. The web container proxies the API and `/auth`
paths, so the application is opened on one origin,
`http://localhost:8081`; `just dev-web` keeps authentication off unless
asked ([Authentication §8.5](authentication.md#85-development-stack)). The
end-to-end journeys that sign in against that Rauthy are an opt-in suite,
`just e2e-auth` ([Authentication §12](authentication.md#12-tests)).

While working on the code, the same stack runs from the checkout instead of
release images: `just dev-stack` adds the overlay
`docker/docker-compose.dev.yml`, and `just dev-stack-down` stops it. Rebuilding
the base stack's images compiles the whole workspace in release mode, with no
cache, at every `up --build`; the overlay compiles in the debug profile,
incrementally, in containers that watch the sources:

- `backend-build` (the image of `docker/Dockerfile.dev`: the pinned Rust
  release with its WebAssembly target, clang and mold, the Dioxus CLI and
  watchexec) runs one `cargo build` of the server and the worker whenever a
  file under `crates/`, `apps/` or `assets/` changes, restarting a build an
  edit overtakes. One build for both keeps one feature resolution, so neither
  rebuilds the other's dependencies;
- `server` and `worker` run those binaries (`docker/dev-run.sh`) and run them
  again when a build replaces them;
- `frontend` runs `dx serve`, which rebuilds the bundle and hot-reloads the
  page, and `web`, a plain nginx (`docker/nginx-dev-frontend.conf`), serves
  it with the API, sign-in and assistant paths on one origin,
  `http://localhost:8081`, as the base stack does.

The checkout is mounted read-only; the builds write to their own volumes
(`dev_target`, `dev_target_web`, `dev_cargo_registry`, and `dev_dx_tools` for
the tools `dx` downloads), which
`just dev-stack-down` keeps. The first start builds the image and every crate
— several minutes; later starts and edits rebuild what changed. The data
services, Rauthy and their volumes are the base stack's, shared with it.
`docker compose -f docker/docker-compose.yml -f docker/docker-compose.dev.yml
logs -f backend-build frontend` shows the builds.

RustFS exposes its S3 API on `http://127.0.0.1:9000` and its console on
`http://127.0.0.1:9001`. The one-shot `rustfs-init` service creates the
`oxidgene-media` bucket idempotently. Run the ignored storage tests — the
round trip of media and crops, then the stored crops' lifecycle (stored and
read back, deleted when a rectangle moves, swept) — with the recipe below,
which starts the RustFS service and its bucket when the stack is not up:

```bash
just test-s3
```

### Geneanet content matching

Three opt-in harnesses measure the perceptual matcher against real data. All
are `#[ignore]`d and self-skipping, because a data archive and a saved session
are hundreds of megabytes of someone's family photographs and are never
committed. Point them at your own and run them in `--release`: the decoders and
the resampler are an order of magnitude slower otherwise, and in different
proportions, so a development build misattributes the cost.

`phash_separation` answers whether the matcher is correct, on renditions it
generates itself. `phash_cost` answers where a hash spends its time, phase by
phase. `phash_real_session` replays a saved session and its archives through
the whole pipeline — exact size claims, target shapes, index build, per-page
lookup — and prints how many pages resolved plus a digest of the pairing.

That pairing is the point: judge a candidate change to the hashing by whether
it survives, never by whether it feels faster. Record a reference with
`OXIDGENE_GENEANET_PAIRING_OUT`, then run the variant against it with
`OXIDGENE_GENEANET_PAIRING_REF`. The comparison separates the two ways a
variant can differ, which are not equivalent: a page the reference resolved and
the variant declined costs one download, while a page both resolved to
different entries means one of them attached the wrong picture. The first is a
number to weigh, the second fails the run.

One account is also one account — a tree with no multi-page deposit exercises
nothing here, and a green run means "this change did not regress that account",
not a general guarantee.

```bash
OXIDGENE_GENEANET_SESSION=/path/geneanet-session.zip \
OXIDGENE_GENEANET_ARCHIVES=/path/a.zip:/path/b.zip \
OXIDGENE_GENEANET_PAIRING_OUT=/tmp/pairing-reference.tsv \
  just geneanet-harness phash_real_session
```

### Geneanet protocol pin

`oxidgene-geneanet` declares the protobuf messages of Geneanet's online
editing it reads with `prost`'s derive macros ([Geneanet Synchronisation
§3](geneanet-sync.md#3-geneanet-surfaces-used)). The contract is the
`.proto` files of the GeneWeb plugin's `gnt` branch, whose repository
declares no licence: they are not copied into this one. The default suite
proves every declared field's number and wire type with hand-written
expectations (`sync_wire`); the opt-in `proto_pin` reads the `.proto` files
of a clone and checks every declared field's number, label and type and
every enum value against them, and fails when Geneanet changes them. Run it
after changing a declaration, and before a release:

```bash
git clone -b gnt https://github.com/geneanet/geneweb-plugin-api /tmp/gnt
just geneanet-proto-pin /tmp/gnt
```

### Real-data import check

`crates/oxidgene-api/tests/real_import_test.rs` imports your own exports the
way the desktop does — the router with local file access and the in-process
background worker — over a file-backed SQLite database and a media root on
disk, then checks the trees they produce. Every test is `#[ignore]`d and skips
itself when the variables naming its files are unset; `just real-import` runs
them in release mode, one at a time, and passes extra arguments to nextest
(`just real-import gedcom` runs the GEDCOM test alone).

| Variable | File |
|----------|------|
| `OXIDGENE_REAL_GW` and `OXIDGENE_REAL_SESSION` | A GeneWeb `.gw` export of a Geneanet tree, and a saved session of the same account |
| `OXIDGENE_REAL_ARCHIVES` | That account's media archives, comma-separated (optional) |
| `OXIDGENE_REAL_FIDELITY` | `originals` or `renditions`; defaults to `originals` when archives are given |
| `OXIDGENE_REAL_GED` | GEDCOM files, comma-separated |
| `OXIDGENE_REAL_GDZ` | A GEDZIP archive |

The Geneanet test walks the wizard's REST calls — inspect, archive index,
session decode, preview, plan, import — and follows the job as the wizard
polls it; the GEDCOM and GEDZIP tests upload through the import jobs. Each
imported tree is then checked: the receipt against the stored rows, no media
row pointing at nothing or missing its file, every person projected
(`is_materialized`) and searchable, no record version written by the import,
and the tree-wide reads (statistics, anomalies, duplicates, dictionaries,
search, the SOSA root's pedigree when one is set) answering. The Geneanet tree
and the GEDZIP one are also exported as GEDZIP and re-imported into a second
tree, and every count that changed on the way fails the run.

The recipe stages everything, `TMPDIR` included, under `target/real-import`,
on disk rather than in a RAM-backed `/tmp`, and deletes it on exit. The tests
print aggregates only — timings, the peak resident memory of each phase and
what the process still holds after it, counts and error codes — never a row,
a name or an error message, which can quote the file.

**Import memory check.** `just import-memory` measures the same Geneanet
import on a tree it generates itself, so it runs anywhere and every week:
ten thousand fictitious people, 160 photographs (a group photo every eighth,
an identification box on every other one) matched in the archive by size,
and two scanned documents of 48 and 8 pages matched by the content of their
renditions. It stages the fixture and the job's files under
`target/import-memory`, runs the job with the worker's own loop step, and
reports each import phase's time and peak resident memory, by the tracing
span it runs under. It fails when the job's peak, or what the process keeps
once the job has ended, exceeds its budget (§2.8, *Updating a budget*).

The Compose stack includes an OpenTelemetry Collector. It receives OTLP on
loopback ports `4317` (gRPC) and `4318` (HTTP), exposes its health endpoint on
`13133`, and writes log, trace, and metric summaries to its logs:

```bash
docker compose -f docker/docker-compose.yml logs -f otel-collector
```

Replace the `debug` exporters in `docker/otel-collector.yaml` with the desired
telemetry backend exporters for persistent storage. Native host processes can
export to it with
`OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4317`; export remains disabled
when the variable is absent.

Kubernetes deployment and both supported S3 modes are documented in the
[OxidGene Helm chart](../charts/oxidgene/README.md).

## 4. Responsive Visual Validation

Changes to shared layout, responsive CSS, modals, cards, or dense controls
require browser validation at a representative desktop width and at a narrow
mobile viewport such as `390x844`. Also test the exact breakpoint boundaries
affected by the change, including both sides of a threshold.

For each viewport:

- inspect the bounding rectangles of the page's principal children, not only
   `body.scrollWidth`; a child can overflow a clipped container without changing
   the document width;
- verify that cards, grid tracks, toolbars, modals, and fixed-format controls
   remain within their containing block and do not overlap;
- verify that long names, places, labels, and translated strings wrap without
   hiding adjacent content;
- verify that every action remains visible or otherwise directly reachable,
   and that icon-only actions keep their accessible name and tooltip;
- exercise loading, validation, progress, expanded, and collapsed states to
   detect layout movement that is absent in the initial screenshot; and
- recheck the desktop layout after mobile changes so compact overrides do not
   leak into wider viewports.

Use anonymized content in screenshots and measurements. A responsive change is
not complete when only the outer page fits; its significant descendants must
fit and remain usable as well.

## 5. Secure Development Practices

These rules apply whenever code accepts network input, imported files, archive
entries, media, local paths, WebView messages, environment variables, or
storage keys. Security controls preserve legitimate genealogy workflows: a
scanner finding alone does not justify removing a supported developer surface
or imposing an arbitrary limit that rejects valid large exports.

### 5.1 Trust boundaries and secure defaults

- Treat request bodies, GraphQL documents, uploaded files, archive metadata,
   decoded media, external URLs, WebView IPC, environment variables, and
   persisted object keys as untrusted at their first application boundary.
- Put enforcement in the component that performs the sensitive operation, not
   only in the UI or a caller. Comments such as `desktop-only` are not access
   controls.
- Model privileged local behavior as an explicit runtime capability. The
   local-file capability defaults to disabled in shared API constructors and
   the standalone server; only the embedded desktop backend enables it.
- Check the capability before opening, indexing, decoding, deleting, or
   returning any local path. REST handlers and GraphQL resolvers enforce and
   test the same rule.
- Keep public constructors and default configurations on the least-privileged
   path. A more capable constructor remains crate-internal unless external
   callers have a documented need for it.
- OpenAPI and GraphiQL are intentional developer surfaces. Do not remove them
   as a substitute for authentication or network isolation; control exposure
   at the actual deployment and authorization boundaries. GraphiQL loads its
   page from a public CDN, so it is off unless `OXIDGENE_GRAPHIQL` enables it
   — `just dev-web` does, the server's default and the Helm chart
   (`backend.graphiql`) do not — and never served where users sign in: the
   Compose stack and `OXIDGENE_AUTH_MODE=oidc just dev-web` have none.
- A mode that trusts its network says so or does not start. The `none`
   mode refuses an address other than loopback without
   `OXIDGENE_EXPOSE_WITHOUT_AUTH=true`; a new setting that widens who may
   reach the data follows the same rule, never a warning alone.

### 5.2 Bounded input and resource use

- Enforce request and file limits while reading or streaming, before an
   untrusted payload is fully buffered. On rejection, remove partial spool
   files and other operation-owned state.
- For archive entries, validate both the declared uncompressed size and the
   bytes actually produced. Read at most `limit + 1` when detecting overflow;
   never trust a ZIP central-directory size for allocation or acceptance.
- Prefer structural and per-entry limits plus sequential processing over a
   cumulative archive cap. A GEDZIP may legitimately contain a large media
   collection, so process one medium at a time instead of retaining every
   decompressed entry in memory; what bounds the whole is the quota of the
   tree it fills ([API Contract, Intake limits](api.md#intake-limits)).
- Bound an archive's directory before counting its entries. A ZIP reader
   builds a record per entry as it opens, so an archive made of entries
   alone exhausts memory before any count can refuse it: open it through
   `oxidgene_core::archive::Budgeted`, within the bytes the accepted
   entries take, then count.
- A compressed-size bound does not by itself prevent decompression bombs.
   Bound expanded output independently and reject declared/decoded size
   mismatches where the format provides both values.
- Before allocating an image buffer, inspect `ImageDecoder::total_bytes()` and
   compare it with the documented decoded-byte budget. Also configure
   `image::Limits`; codec allocation limits are defense in depth, not a
   substitute for the explicit decoded-size check.
- Detect media formats from their bytes rather than trusting a MIME type or
   filename extension. Keep parsing and decoding errors sanitized at API
   boundaries.
- Validate storage keys with a strict grammar before joining paths or issuing
   object-store operations. Reject traversal segments and cross-namespace
   identifiers rather than trying to normalize them.
- Bound recursive or user-shaped computation as well as bytes. GraphQL schemas
   retain explicit depth, complexity, and recursion limits, with regression
   tests that assert rejection behavior.

Endpoint-specific budgets and exceptions remain authoritative in the
[API Contract](api.md). New limits must be justified by actual memory, storage,
or protocol constraints and must account for existing large genealogy exports.

### 5.3 Temporary files and ownership

- Stage every working file through `oxidgene_service::workdir::WorkDir`
   (`job_scratch`, `staged_file`, `staged_directory`, `anonymous_file`),
   never `std::env::temp_dir()` or a bare `tempfile::tempfile()`: the system
   temporary directory is often a RAM-backed `tmpfs`, and an import stages
   files as large as its archives ([Architecture §8.3](architecture.md#83-local-files)).
   Those helpers create private, collision-resistant `tempfile` entries; do
   not construct predictable names and then open them separately. Tests may
   use `tempfile::tempdir()` for small fixtures; anything large goes under
   `target/`, as `just real-import` does.
- Transfer ownership explicitly when a temporary input moves from a request or
   WebView session into a durable background job. A worker must not depend on a
   login window or request-owned temporary directory remaining alive.
- Delete only files and directories created and registered by the current
   process. Never accept an arbitrary client path as cleanup authority.
- Prefer RAII cleanup and retain explicit cleanup on success, failure,
   cancellation, and startup recovery where durable staging is involved.
- Keep temporary paths, original filenames, and archive contents out of client
   errors, logs, fixtures, and committed artifacts.

### 5.4 Desktop WebView and external content

- Validate application-controlled download and IPC URLs at the action boundary:
   require HTTPS and an approved Geneanet host before native code fetches or
   writes anything.
- Do not confuse an action allowlist with a global WebView network filter. The
   authenticated page may load required scripts, styles, redirects, and other
   subresources from its provider's related domains, such as `geneacdn.net`.
- Never move cookies, tokens, passwords, page HTML, or session archives through
   logs or ordinary application telemetry. Keep authenticated network requests
   inside the WebView session when direct clients are intentionally rejected.
- Treat every filesystem path received from JavaScript as untrusted even when
   the top-level page URL was validated; native handlers still apply capability,
   ownership, and path checks.

### 5.5 Build secrets and generated artifacts

- Invoke Dioxus through `scripts/dx.sh`, including in local recipes and image
   builds. Dioxus serializes rustc arguments and environment data under
   `target/dx/.captured-args`; the wrapper removes credential-shaped variables
   before those files are generated.
- Do not pass credentials through compile-time frontend environment variables.
   A WASM bundle and its build metadata are client-visible artifacts.
- Keep fuzz corpora, crash artifacts, and fuzz build targets ignored. Commit the
   harness and its reproducible manifest, not generated inputs or binaries.
- Never use real genealogy exports, media, sessions, or files under `samples/`
   as a fuzz corpus, fixture, screenshot source, or committed reproduction.

### 5.6 API symmetry and regression coverage

- Security behavior is part of the REST/GraphQL symmetry requirement. Apply
   equivalent capability checks, size rules, error codes, and tests to both
   surfaces in the same change.
- Test both sides of a security boundary: secure defaults must reject the
   operation, while the explicitly capable desktop path must retain its
   legitimate workflow.
- Bug fixes include a focused test that would fail without the fix. Resource
   tests exercise declared-size lies, expanded-output overflow, decoder memory
   budgets, traversal attempts, and cleanup after failures as applicable.
- Keep public errors generic and stable. Tests may assert the machine-readable
   code and absence of internal paths, request IDs for expected validation
   failures, SQL, archive details, or source chains.

### 5.7 Static analysis, dependency audit, and fuzzing

Install or make the optional security tools available before running their
checks. Semgrep, Trivy, `cargo-audit`, and `cargo-fuzz` are declared in
`mise.toml`; fuzzing requires a nightly Rust toolchain.

```bash
just setup
rustup toolchain install nightly
```

Run a repository scan without generated build trees or fuzz outputs:

```bash
semgrep scan --config p/rust --config p/security-audit \
   --jobs 1 --max-target-bytes 2000000 \
   --exclude target --exclude '*/fuzz/target' \
   --exclude '*/fuzz/corpus' --exclude '*/fuzz/artifacts' .

trivy fs --scanners vuln,misconfig,secret \
   --skip-dirs target --skip-dirs crates/oxidgene-geneanet/fuzz/target .

cargo audit
```

For an explicit local session-load check, set `OXIDGENE_GENEANET_SESSION` to
an absolute archive path and run `just session-check`. The check streams the archive through REST, verifies staged files,
and removes them without printing genealogy content. It is not part of normal CI.

`just fuzz SECONDS` runs the session decoder fuzz target with synthetic
libFuzzer inputs for an explicit time budget:

```bash
just fuzz 30
```

Fuzzing is opt-in and never part of `just check`. The weekly workflow runs
it for a quarter of an hour (§2.8) and keeps the inputs of a crash as an
artifact of the run. A crash is not fixed until a minimal anonymized
regression test covers it; generated corpora remain local.

### 5.8 Triage findings before changing code

- Confirm that a dependency advisory is in an active target's normal or build
   graph with `cargo tree -i <crate>@<version> -e normal,build`. A lockfile-only
   package is tracked but is not linked into the current binaries.
- Trace active transitive advisories to their owning framework. Do not force an
   incompatible isolated upgrade; document the residual risk and update the
   framework when a compatible path exists.
- Distinguish a dangerous source/sink flow from a syntactic match. A static
   analysis result is accepted only after checking how the value reaches a
   filesystem, process, network, authorization, parser, or allocation boundary.
- Render templated deployment files before accepting a template-scanner result.
   For Helm, use `helm lint charts/oxidgene` and inspect `helm template`; values
   injected through `toYaml` may be invisible to a raw-template scanner.
- Do not hard-code a Helm namespace merely to satisfy a scanner; namespace is
   an installation choice. Treat the configured project registry as a trust
   decision, and prefer immutable tags or digests where release policy requires
   stronger provenance.
- Kubernetes startup, readiness, and liveness probes provide workload health
   checks. A Dockerfile `HEALTHCHECK` is separately useful for direct
   `docker run`, but duplicating probes or inventing a worker HTTP endpoint is
   not a security fix.

Record confirmed defects, contextual findings, false positives, residual
dependency risks, and commands actually executed separately. Never weaken a
scanner globally to hide one understood exception.

### 5.9 Validation sequence

During implementation, run the cheapest focused test that can falsify the
current fix immediately after the edit. Then run the affected crate tests and
finish code changes with:

```bash
just check
```

For changes to the web application's pages or the API they call, also run
`just e2e`.

`just check` includes the dependency-free Node.js tests (`just ui-js`), to
run on their own after a change to the browser download transport, the web
client's archive tab or the archive window's scripts. They exercise stream
delivery, picker cancellation, failed writes and requests,
the local-Blob fallback, and the archive scripts over a minimal DOM
([Archive Portals §9](archives.md#9-testing)). After changing an archive
adapter or a catalogue entry, also check the archives concerned against their
portals with `just archives-live <archive id…>` (§2.7). Native transfer tests run in the normal Rust suite
and verify that data reaches disk before the response ends, and that failures
preserve existing destination files. Real-browser save-dialog interaction still
requires a manual check on supported desktop and mobile browsers.

For deployment changes, additionally lint and render the chart. For parser,
archive, image, or session changes, run the relevant focused regression tests
and fuzz target where practical. Do not run concurrent Cargo builds in the same
workspace target directory; they add contention and make failures harder to
attribute.

### 5.10 Build supply chain

What builds and publishes OxidGene is pinned, so that a release is made of
the tagged sources and of inputs somebody reviewed:

- **Actions.** Every action of a workflow or composite action is named by
  the commit of its release, the release in a trailing comment
  (`actions/checkout@<40 hexadecimal digits> # v7.0.1`), never by a tag its
  publisher can move. The `workflows` guard (§2.8) fails on any other form.
  Renovate proposes the next release with its commit
  (`helpers:pinGitHubActionDigests`). It merges by itself, once CI is
  green, the non-major updates of the actions the pull-request tier alone
  runs — those of `ci.yml` and of the `rust-build-cache` action only it
  uses: every job that runs them holds read-only tokens and publishes
  nothing, and the release builds restore none of its caches. Every other action waits for a
  review, since it runs with the tokens of the release, of a scheduled
  tier or of the CI image build; so does the `setup-just` action, which
  the release's publishing jobs share. The same action can therefore sit
  at two releases, the pull-request tier's a step ahead, until the
  reviewed update is merged.
- **Base images.** Renovate pins the base images of the Dockerfiles by
  digest (`rust:1-slim-trixie@sha256:…`) and proposes each new digest; it
  merges by itself only those of the CI and development images, never those
  of the images a release publishes.
- **Tools.** A tool a workflow installs is a named release — `just` checked
  against its published digest in the CI image, the others by
  `taiki-e/install-action`, which checks the digest of each tool it has a
  manifest for — and the Rust toolchain is the one `rust-toolchain.toml`
  pins.
- **Published artifacts.** The release jobs that build the images and the
  desktop restore no build cache and no image layer cache: a cache is
  written by other runs, and what is signed, attested and published is
  compiled from the tag's sources and the lockfile's crates alone. The
  gates the release calls keep their caches, since nothing they build is
  published.
- **The CI image.** The jobs name `ci-runner` by its `latest` tag, not by a
  digest. The image is this repository's own, built from
  `docker/Dockerfile.ci` by `build-ci-image.yml` in the very run that
  changes it, before the jobs that use it, and again every month without a
  cache; untagged versions are pruned after each push. A digest written in
  the workflows could only name the image of an earlier run, which the
  prune would have deleted, and every rebuild would need a second commit to
  follow it. Its inputs are pinned instead — its base image by digest, its
  tools by release — and nothing published is built in it.

## 6. Release Automation

Pushing a tag that matches `v<workspace-version>` starts
`.github/workflows/release.yml`. The workflow rejects a tag whose version does
not match both the Cargo workspace version and the Helm chart `appVersion`.

A successful run publishes:

- `oxidgene-server`, `oxidgene-worker` and `oxidgene-web` multi-architecture
   images to GitHub Container Registry with immutable version tags and a moving `latest` tag,
   once the end-to-end suite passed against them (below);
- the OxidGene chart as an OCI artifact under `ghcr.io/trois-six/charts`;
- the desktop for Linux, macOS, and Windows; and
- a GitHub Release containing the desktop downloads, packaged chart, generated
   release notes, and `SHA256SUMS`; and
- a signed SLSA build provenance attestation of every file `SHA256SUMS` lists,
   stored with the repository's attestations (`actions/attest`), which
   `gh attestation verify <file> --repo trois-six/oxidgene` checks. The
   images carry their own provenance and SBOM in the registry.

Before anything is built or published, the release gates run tiers 1 to 4
of the guards (§2.8). Its own checks are recipes like the others (§2.9):
`just release-version` on the tag, `just e2e-images` on the images,
`just chart-test` on the chart, `just build-desktop-release` or
`just build-desktop-macos-app`, then `just desktop-smoke`, on each platform. The release is created only after every platform build
and publication job has succeeded. A push to a `release/**` branch builds,
packages and smoke-tests the desktop as well, unsigned, and publishes
nothing.

The deliverables are tested as they ship, before anything carries the
release's version:

- **Images.** The `images` job builds each image for both architectures —
  the server and the worker from the `server` and `worker` targets of
  `docker/Dockerfile.backend`, the web image from `docker/Dockerfile.web` —
  and pushes it to the registry by digest only, untagged. The `e2e` job starts
  those very digests with `docker/docker-compose.e2e.yml` — PostgreSQL, the
  server, the web image and an ingress serving both from one origin, as the
  chart's does — and runs the whole Playwright suite of `e2e/` against them
  with `E2E_EXTERNAL` (§2.7); a failure uploads the Playwright report and
  the containers' logs. Only then does `publish-images` give the tested
  digests the version and `latest` tags (`docker buildx imagetools create`,
  which copies each image index whole, its provenance and SBOM with it), and
  the chart job publishes the chart that deploys them.
- **Desktop.** Each platform's job runs `scripts/desktop-smoke.py` on its
  download as packaged — the Linux archive, the macOS disk image, the
  Windows archive after signing — without opening a window: `--version`
  must name the workspace's version, the macOS executable must hold both
  architectures, and an MCP session over standard input and output
  (`oxidgene-desktop mcp`, [MCP §4](mcp.md#4-transport-and-process)) must
  answer `list_trees` with the empty list of a fresh database, writing
  nothing but protocol messages to standard output and exiting cleanly when
  its input closes. The script gives the session a database where the
  platform keeps it: under a temporary `XDG_DATA_HOME` on Linux and a
  temporary `HOME` on macOS; Windows reads its application data folder from
  no variable, so there it uses the runner's own `%APPDATA%\oxidgene`, refuses
  to run when a database is already there, and removes what it created.

The job graph is `gates` → `metadata` → `images` → `e2e` →
`publish-images` and `chart`; `gates` → `desktop` (build, package, sign,
smoke-test) on each platform; `release` needs `publish-images`, `chart` and
`desktop`, so a failed end-to-end run or desktop smoke test leaves the
version untagged in the registry and creates no release.

The desktop downloads are portable, not installers:

- **Linux:** the x86-64 executable in a `.tar.gz` archive.
- **macOS:** `scripts/macos-app.sh` joins the Apple silicon and Intel
  executables, built for macOS 11, into one universal executable, wraps it in
  `OxidGene.app` (bundle identifier `io.github.trois-six.oxidgene`, the icon
  of `assets/desktop/icon.png`), signs the bundle ad hoc, and puts it in a
  disk image beside a link to Applications. Without an Apple Developer ID
  signature and Apple's notarization, Gatekeeper asks the user to allow the
  first opening ([Quickstart §1](quickstart.md#1-download-a-desktop-binary)).
- **Windows:** the x86-64 executable in a `.zip` archive, signed once
  signing is on (below). Its
  resources (`assets/desktop/windows.rc`, completed by the crate's
  `build.rs`) carry the icon and the version information: product name
  `OxidGene` and the workspace version.

On a tag, the Windows executable is signed through
[SignPath](https://about.signpath.io) under the SignPath Foundation's free
certificate for open source projects. Signing is on only while the
repository variable `SIGNPATH_ORGANIZATION_ID` is set: until the SignPath
project exists, a tag publishes the executable unsigned, and the release's
notes say so. The job uploads the unsigned
executable as a short-lived artifact (`windows-unsigned`, never published),
submits it with `signpath/github-action-submit-signing-request`, waits up to
three hours for a maintainer to approve the request in SignPath, then checks
that the returned executable carries a valid Authenticode signature before
packaging it. The SignPath side needs:

- the repository connected to SignPath as a trusted build system, with the
  GitHub Actions connector;
- a project `oxidgene` with a signing policy `release-signing` that requires
  manual approval, and an artifact configuration signing the executable at
  the root of the artifact and enforcing its metadata, the version being the
  tag's, which the workflow passes:

  ```xml
  <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
    <parameters>
      <parameter name="version" required="true" />
    </parameters>
    <zip-file>
      <pe-file path="oxidgene-desktop.exe" product-name="OxidGene" product-version="${version}">
        <authenticode-sign/>
      </pe-file>
    </zip-file>
  </artifact-configuration>
  ```

- in the repository's Actions settings, the variable
  `SIGNPATH_ORGANIZATION_ID` and the secret `SIGNPATH_API_TOKEN` (a CI user's
  token with submitter rights on the policy).

The SignPath Foundation's terms also require the code signing policy that
the README publishes, linked from each release's notes.

### 6.1 First Release: the Schema

Until the first release the schema is the single initial migration, edited
in place, and a database of an earlier edit is recreated and its genealogy
imported again ([Data Model](data-model.md)). Nothing in the code prepares
an in-place upgrade beyond what this policy needs. From the first release
on, a user's database outlives the build that created it, and the release
that ships it must first:

1. **Freeze the initial migration.** Set `RELEASED` in the migration policy
   guard (§2.8): from then on a schema change is a new migration, and the
   initial one is never edited again.
2. **Freeze the schema's digest.** A SQLite file is opened today only when
   the digest it recorded at its creation is the one this build creates,
   computed by migrating a scratch database
   ([Architecture §8.4](architecture.md#84-desktop-database-safety)); the
   comparison stops as soon as a second migration exists, since a migrated
   file's schema then no longer reads like a fresh one's. Replace it by
   golden values: the digest of the schema at the end of each released
   migration, kept in the code and checked by a test that migrates an empty
   database; each migration records its digest in `schema_meta`, and a file
   whose digest is none of the released ones is refused as today.
3. **Test the upgrade on a populated database, on both backends.** The
   populated migration test (§2.7) gives every table of the schema a row and
   runs the migrations over them; it builds the current schema only. Keep,
   for each released schema N, a populated fixture of fictitious data — a
   SQLite file and a PostgreSQL dump made by release N — and a test that
   upgrades each to N+1, checks that every row survived with its
   constraints, and runs the functional checks of the derived rows on it.
   It joins `just test` for SQLite and `just test-postgres` for PostgreSQL.
4. **Introduce one derived epoch.** The search rows (`person_search`, `person_search_token`),
   the visibility rows (`person_visibility`) and the SOSA rows
   (`sosa_ancestor`) are derived from the records, as the projections are,
   which `PROJECTION_SCHEMA_VERSION` already rebuilds when their shape
   changes. Rather than a data migration for each, add one integer, the
   derived epoch, which a migration raises when the way any of them is
   computed changes, and which a process finding it above the epoch its
   derived rows were built at answers by rebuilding all three for every
   tree.
5. **Migrate nothing unseen.** The desktop already copies its file before a
   pending migration ([Architecture §8.4](architecture.md#84-desktop-database-safety)).
   The assistant's session (`oxidgene-desktop mcp`) applies migrations
   itself and takes no copy: make it refuse a file with a pending
   migration, telling the user to open the application. On the web, the
   migrations run under an advisory lock while older replicas still serve
   ([Architecture §4](architecture.md#4-backend-architecture)): a migration
   adds before it removes, so that the previous release runs on the new
   schema until it is replaced.
6. **Say it.** Remove the recreate-and-reimport rule from the Data Model and
   the user guide, and describe the upgrade and its copy instead.

## 7. Documentation Site

The documentation site, published on GitHub Pages at
<https://trois-six.github.io/oxidgene/>, gathers in English and French the
user guide, the workflows and a FAQ, and in English the technical
documentation: these specifications, a REST reference, the GraphQL schema
and the rustdoc of the library crates. [Zola](https://www.getzola.org/)
builds it from `site/`; its version is pinned in `mise.toml` and in
`.github/workflows/pages.yml`.

| Path | Contents |
|---|---|
| `site/content/guide/`, `site/content/workflows/` | The user guide and the workflows, one Markdown page per subject, `name.md` in English and `name.fr.md` in French |
| `site/content/_index.md`, `_index.fr.md` | The home page's text, in its front matter, the tour's captions among it |
| `site/templates/` | The layout, and the components the pages call, such as the screenshot (`{{ <screenshot name="pedigree" alt="…" lang={lang} /> }}`) |
| `site/static/` | The stylesheet, in the application's colours and typefaces, the search script and the tour's script (`tour.js`) |
| `site/config.toml` | The site, its two languages and the template texts in each |

`uv run scripts/site.py build` (`just site`) documents the library crates
with rustdoc — which also builds the API crate and so writes its OpenAPI
document — and fails on any rustdoc warning, a broken intra-doc link first
among them, since the site would publish it as a dead link. It then generates the technical section into `site/content/tech/`:
each specification with its OKF front matter turned into Zola's, its links
to other specifications turned into internal links that Zola checks, its
links to other files of the repository pointed at GitHub, and its headings
given their GitHub anchors; the section index from [the index](index.md);
the REST reference from the OpenAPI document; the GraphQL schema from
`docs/schema.graphql`. It copies the screenshots, fonts and logo from
`assets/` and the rustdoc into `site/static/`, then runs Zola. The
generated files are ignored by Git, so a specification has one source.
`just site-serve` does the same and previews the site with live reload.

The site shows the product as it is, so a change keeps it current like the
specifications: a change to what a user sees or does updates the guide pages
that describe it, in both languages, quoting the interface's labels from
`assets/i18n/en.json` and `fr.json`, and `just screenshots` retakes the
images it changes. A page shows the French capture of a screenshot when there
is one, the English one otherwise. Zola fails on a broken internal link or
anchor, so `just site` checks the pages' links.

The home page opens on a tour of the application (`id="tour"`): the
screenshots of the README carousel, in the order of `CAROUSEL` in
`scripts/screenshots.py`, as stills rather than the animated image, each in
the page's language when it was captured in it and with a caption from the
front matter's `tour` list. One shows at a time, its caption beneath, then a
row of controls: a pause and play button, previous and next, and a dot per
screenshot, the current one an elongated accent-coloured pill marked
`aria-current` (below 640 pixels wide, a counter such as "3 / 17" replaces
the dots). `site/static/tour.js` drives it, without dependencies, after the
WAI-ARIA carousel pattern: the arrow keys, Home and End while the focus is in
it, a horizontal swipe on a touch screen, and a rotation every five seconds
that runs only while the tour is on screen, pauses under the mouse or the
keyboard focus, stops once the reader picks a screenshot, and starts off when
the system asks for reduced motion, which also drops the cross-fade. The
address names the screenshot shown, `#tour-N` counting from 1: the page
opens at it, the tour scrolled into view, and the hash follows the reader
without adding to the history. The tour is never wider than lets it fit the
window whole, caption and controls included, below the sticky header, so
that a link to `#tour` (the README's carousel links there) shows all of it.
The images are lazy, with their dimensions,
so nothing moves as they load; only the one shown and its two neighbours are
fetched. Without JavaScript the first screenshot shows alone, its controls
hidden. `scripts/site.py` fails when either language's `tour` names other
screenshots than `CAROUSEL`, or in another order.

`.github/workflows/pages.yml` builds the site and deploys it on every push to
`main` that touches the site, the specifications, the screenshots or the
crates, and on demand. The repository's Pages source must be **GitHub
Actions** (Settings → Pages).
