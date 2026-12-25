# OxidGene Development Guide

## Project

OxidGene is a multiplatform genealogy application written entirely in Rust. It
uses Dioxus for the WASM and desktop frontend, Axum for the REST and GraphQL
backend, SeaORM with PostgreSQL on the web and SQLite on desktop, `oxidged` for
GEDCOM, and `geneweb` for GeneWeb `.gw` imports.

## Development Principles

### Specifications are authoritative

- Read the relevant document in `docs/` before changing a
  feature, data model, API, workflow, or visual behavior.
- Update the affected specifications in the same change as the implementation.
- Specifications describe the current product, its contracts, and exceptional
  workflows. They are not a chronological development journal.
- Keep delivery status, active work, and future milestones in
  `docs/roadmap.md`, not in this file or in product
  specifications.
- Update `docs/index.md` whenever a specification is added,
  removed, renamed, or superseded.
- Keep the user guide of the documentation site (`site/content/`) current
  in the same change as a user-visible behavior: update the pages that
  describe it in English and French, and retake the screenshots it changes
  with `just screenshots` (`development.md` §7).
- Keep `docs/` a conformant
  [OKF v0.2](https://github.com/GoogleCloudPlatform/open-knowledge-format/blob/main/SPEC.md)
  bundle: every specification needs YAML frontmatter with a `type`, and
  `generated.at` must be updated on every substantive edit. Read the full rules
  in `cross-cutting.md` §9 before adding a specification or changing
  frontmatter or `index.md`.

### Language and internationalization

- Write all Git commit subjects and bodies, code comments, identifiers, logs,
  and technical documentation in English.
- Route every user-visible string through the existing i18n mechanism. This
  includes labels, tooltips, placeholders, validation messages, errors, empty
  states, accessibility text, and text produced by backend workflows for the
  UI.
- Keep every translation table (English, French, German, Spanish, Italian,
  Dutch, Polish, Portuguese) at exact key parity. Add or update every
  language in the same change.
- Do not translate user-provided genealogical content, imported source data, or
  standard protocol values.

### Privacy and anonymization

- Anonymize every provided or committed artifact: tests, fixtures, examples,
  screenshots, logs, comments, commit messages, documentation, sample commands,
  and exported files.
- Do not commit real names, account names, email addresses, identifiers, family
  relationships, locations, archive references, or other personal data.
- Use clearly fictitious neutral data when an example needs people or places.
- Treat imported genealogy and media as sensitive data even when the source is
  publicly accessible.

### Git and delivery

- Follow the Conventional Commits specification.
- Use an imperative English subject and a detailed English body explaining the
  implementation, important design decisions, migrations, compatibility
  impact, and verification performed.
- Before committing code, run the checks of what the change touches, and do
  not commit until they pass: the tests of the crates changed and the
  integration tests of the feature, Clippy, the format, and the recipes
  `just check` gathers that concern it (`development.md` §2.9). Do not run
  the whole suite over code the change cannot reach: CI runs everything on
  every push. Say in the commit body what was run and what was not.
- `just check` runs the whole CI gate in one command. Keep it for a change
  that reaches most of the workspace: a dependency or toolchain update, a
  type of `oxidgene-core`, a migration. `just hooks` installs an opt-in
  pre-push hook that runs it.
- After a push, a failure in CI is fixed first, before other work.
- A change limited to documentation, the `README`, Dockerfiles, Docker
  Compose files, or GitHub Actions workflows needs only the validation
  appropriate to the changed files.
- Every check a GitHub workflow runs is a recipe of the `justfile`, called
  as `just <recipe>`: CI and a developer's machine run the same command. Add
  a check as a recipe first, then call it from the workflow; never retype a
  `cargo`, `npm`, `uv` or script command in a workflow. What CI needs
  differently is a recipe argument or an environment variable the recipe
  reads (`development.md` §2.9).
- Create a commit after each substantial feature. Split work earlier when the
  uncommitted change becomes difficult to review or when the work changes
  focus.
- Keep commits cohesive. Do not mix unrelated cleanup with a feature or fix.

### Rust quality and dependency discipline

- Keep dependencies to the strict minimum. Prefer the standard library and
  dependencies already present in the workspace when they solve the problem
  cleanly.
- Consider feature flags, transitive dependency cost, compile time, and release
  binary size before adding or expanding a dependency.
- Never hide compiler errors or warnings with broad `allow` attributes or loose
  lint configuration. Fix the underlying cause. A narrowly scoped exception
  requires a documented technical reason.
- Remove code, CSS, components, API endpoints, feature flags, translations, and
  dependencies made obsolete by a change. Do not leave dead compatibility paths
  unless a specification explicitly requires them.
- Keep changes minimal and consistent with existing crate boundaries and local
  patterns.

### API and test completeness

- Keep REST and GraphQL strictly symmetric: the same capabilities, validation,
  behavior, errors, and test coverage must be available through both surfaces.
- Add focused regression tests for bug fixes and behavior tests for new
  features. Use anonymized test data only.
- Keep benchmarks, performance tests, load tests, and tests requiring external
  infrastructure opt-in. Mark test-harness cases `#[ignore]` (or use an
  equivalent dedicated target) and run them only through an explicit command;
  `just check` must never execute them.
- Keep fast correctness assertions extracted from performance or load scenarios
  in the normal test suite when they provide useful regression coverage.
- Update API and data-model specifications whenever a public contract or stored
  shape changes.
- Bump `PROJECTION_SCHEMA_VERSION` whenever `PersonProfile` or any nested
  projection type changes. Existing payloads use `#[serde(default)]`, so a
  version bump is required to make the change visible on existing installs.
  `oxidgene-core`'s projection shape test fails on a shape change without
  one; rewrite its snapshot with the bump.

## Specification Map

All specifications live in `docs/`. Start with
`docs/index.md`, then read the documents relevant to the change:

| Area | Primary specification |
|------|-----------------------|
| Vision and product scope | `general.md` |
| Architecture and crate boundaries | `architecture.md` |
| Entities, enums, and relationships | `data-model.md` |
| REST and GraphQL contracts | `api.md` |
| Delivery status and planned work | `roadmap.md` |
| Data, projections, and search | `data-model.md` |
| i18n, errors, logs, privacy, and spec format | `cross-cutting.md` |
| Shared UI behavior and styling | `ui-common.md` |
| Pages and major workflows | `ui-*.md` |
| User guide and documentation site | `development.md` §7 |

## Workspace and Dependency Flow

The workspace's layout — the library crates under `crates/`, the binaries
under `apps/`, what each one holds — and the dependency graph between them
are specified once, in `docs/architecture.md` §9 (§9.1 the layout, §9.2 the
graph). A guard keeps both naming exactly the workspace's members. Read it
before adding a crate or a dependency between crates.

### Architecture invariants

- `oxidgene-ui` is platform-independent and must continue to compile to WASM.
  It must not depend on `dioxus-desktop` or `oxidgene-geneanet`, nor enable the
  `native` transport of `oxidgene-archives`. Desktop-only capabilities are
  declared as UI traits and injected by the desktop binary.
- `oxidgene-geneanet` performs no HTTP. Geneanet requests run inside the
  desktop login window because direct clients are rejected by Cloudflare.
- Durable read models live in `person_denorm`, `person_search` (with its
  words, `person_search_token`) and `sosa_ancestor`; pedigrees are assembled per request from family links and
  denormalized profiles. The only cache of tree data, the UI client's answers
  aside (`architecture.md` §5.1), is the in-process tree cache
  (`oxidgene-service::tree_cache`, `architecture.md` §4.1), which holds per tree
  the place dictionary's reading of each place label the tree uses — a value
  of the label alone, which no write makes wrong — and the tree's decoded
  projections, used as they are only while `projection_state.generation`,
  which triggers move in the transaction of every `person_denorm` write, has
  not moved since they were read, and otherwise patched with the rows written
  since — the same triggers stamp each row with the generation of its last
  write (`person_denorm.generation`) — read with the generation and the
  tree's row count in one snapshot, so that the set is the table as of that
  generation exactly, deletions included; and on the web the redactions of
  restricted viewers, one per viewer class (the access's redacting
  permissions, its scope and the year, never anything a client sends), used
  only while `projection_state.redaction_generation`, which triggers move in
  the transaction of every write to a table a redaction reads, has not
  moved, rebuilt whole otherwise and never patched, their per-request
  pseudonyms never kept. Never bypass those triggers, copy the cached
  projections or redactions (share the `Arc`s: a patched set shares every
  projection it did not replace), or let a redaction's build read anything
  about the viewer but its class. It keeps one tree at a time on the desktop
  and trees on the web, within a byte budget on both (least recently used
  dropped first on the web; a tree past the budget alone is not kept, only
  shared by the requests reading it at once), drops a tree after an idle
  delay, and hands what it drops back to the system. The place dictionary's index, built by the first
  place search, is released after the same idle delay. Cache nothing else,
  there or elsewhere, without specifying what, its bound and its
  invalidation first.
- A schema change is a new migration, `mYYYYMMDD_NNNNNN_<what>.rs`, appended
  to `Migrator` and `SCHEMA_DIGESTS` (`oxidgene-db/src/migration/mod.rs`),
  for SQLite and PostgreSQL. It upgrades existing databases in place, keeps
  their data, and is tested on the rows it changes. Never edit a migration
  already committed, nor a list of the code it reads: a test compares the
  schema each one leaves with its digest (`architecture.md` §9).
- All primary keys use UUID v7.
- Collection list endpoints use cursor-based pagination; the exceptions,
  such as offset-paged person search, are listed in `api.md` (Pagination).
- Deleting a record inside a tree deletes it for real, with every row that is
  its alone, in one transaction (`data-model.md`, Deletion); the change
  history keeps its last state, from which a restore re-creates it. Only a
  tree is flagged first (`tree.deleted_at`), the queue of its purge.
- Persons exist independently; families connect spouses and children.
- Authentication, per-tree roles, sharing and privacy enforcement exist in
  the web build only: the `auth` features of `oxidgene-service` and
  `oxidgene-api`, which the server and the worker enable, and the
  capabilities the web frontend injects. The desktop has one local user and
  none of it; a guard keeps the features out
  of its dependency graph (`authentication.md` §7).
- A year displayed alone must retain its precision. Use
  `Event::qualified_year()`, not `Event::year()`. Birth may fall back to baptism
  and death to burial when the primary event has no date.

## Frontend Rules

- Reuse shared components for repeated interactions. There must be one canonical
  implementation of common controls such as context menus, dialogs, pickers,
  media controls, and date inputs.
- Reuse the design tokens (`crates/oxidgene-ui/styles/tokens/`) and the shared
  CSS (`styles/base/`, `styles/components/`). A rule goes in the file of the
  component or page that draws its classes, in the layer its directory names
  (`docs/ui-common.md` §3.5). Do not introduce duplicate colors, spacing
  values, or component variants without a documented design requirement.
- Remove obsolete CSS selectors and translation keys when removing UI.

### Dioxus 0.7 notes

- `use_signal` returns `Copy` handles; closures capture them by copy.
- Quote camelCase SVG attributes in `rsx!`, such as `"viewBox"`,
  `"strokeWidth"`, and `"fillOpacity"`.
- Use `EventHandler<T>` for component callbacks.
- Do not use an SVG `<title>` directly in `rsx!`; Dioxus resolves it as the HTML
  element. Use escaped `dangerous_inner_html` so the browser parses it in the
  SVG namespace, following the existing pedigree card implementation.
- Never leave a listener for a continuous bubbling event (`onmousemove`,
  `onpointermove`, `onwheel`, `onmouseover`…) in the markup: on desktop each
  one sends every such event of the window to Rust synchronously. Attach drag
  listeners with `listeners::while_active`, read a wheel with
  `listeners::forward_wheel` (`ui-common.md` §6.5).
- Draw every field the user types into with `TextInput` or `TextArea`
  (`components/text_field.rs`), never an `input` or `textarea` bound by
  `value`: fast typing would lose keystrokes (`ui-common.md` §6.6).

## Backend Rules

- Keep one REST handler module per resource under `oxidgene-api/src/rest/`.
- Mirror every REST operation in `oxidgene-api/src/graphql/` and test both.
- Keep business workflows in `oxidgene-service/src/service/` and durable
  read-model logic in `oxidgene-service/src/profile/`. `oxidgene-service`
  names no HTTP, Axum, tower, async-graphql or rmcp type: what names one is
  `oxidgene-api`'s, a thin adapter over the service call
  (`architecture.md` §9.2).
- Keep storage concerns behind the existing media and repository traits.
- Refresh affected projections in the same transaction as each mutation.

## Build and Verification

```bash
just build          # Build the workspace
just test           # Run all tests
just check          # The CI gate: format, complexity, duplication, dependencies, Clippy on every variant, rustdoc, and all tests
just fmt            # Format the workspace
just clippy         # Run Clippy
just server         # Run the development web server
just desktop        # Run the development desktop app
```

Run the checks of what a change touches, while iterating and before
committing; CI runs the whole gate on every push (Git and delivery).

Guards enforce several rules of this file mechanically: the layering, the
REST/GraphQL parity table, the migration and lint policies, the
specification format, the workflows calling the justfile, dead CSS and i18n keys, cross-tree access, pagination,
purge completeness, log privacy, SQL plans, dependency and size budgets.
They run in four tiers — every pull request, every code pull request,
nightly, and weekly, all of them before a release — listed with their
commands in `development.md` §2.8. A failing guard says what drifted and how to fix it;
do not weaken a guard to make it pass. The recipes `just check` gathers run
on their own: `just wasm` after a change touching
the web application, `just deps` after one touching dependencies, and
`just sql-plans` after one touching queries.

## Assets

The application logo is available as `assets/brand/OxidGene.png` and
`assets/brand/OxidGene.svg`.
