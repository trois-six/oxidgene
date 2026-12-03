---
type: "API Specification"
title: "Assistant Access (MCP)"
description: "Model Context Protocol server built into the desktop binary: tools that each name their tree, read-only by default and writing only when the launch command opts in, stdio transport, consent, history, and its relation to REST and GraphQL."
tags: [oxidgene, specification, api, mcp, privacy]
generated: { by: human:maintainer, at: 2026-12-03T06:56:43Z }
---

# Assistant Access (MCP)

> Part of the [OxidGene Specifications](index.md).
> See also: [API Contract](api.md) · [Architecture](architecture.md) ·
> [App Settings](ui-app-settings.md) · [Cross-cutting Rules](cross-cutting.md)
>
> The read tools and the opt-in write tools are implemented; later phases
> are tracked in [Roadmap §9](roadmap.md).

---

## 1. Purpose and scope

An AI assistant (Claude Desktop, Claude Code, or any other
[Model Context Protocol](https://modelcontextprotocol.io) client) can read the
application's genealogy trees through a set of tools the desktop binary
serves, and, when the user allows it, change them. Typical uses include
answering questions about a tree, drafting a biography from a profile,
finding inconsistencies, and transcribing a record into persons, events and
citations.

The server is:

- **read-only by default**: the write tools exist only in a session whose
  launch command carries `--allow-writes` (§7.1);
- **desktop-only**: served over stdio by `oxidgene-desktop`, with no network
  listener;
- **explicitly tree-scoped**: every tool call names the tree it reads or
  writes (§3).

A network transport is a later phase (§10).

---

## 2. Relation to REST and GraphQL

MCP is an adapter over the product operations the [API Contract](api.md)
defines. It is not a third mirror of that contract.

- Every tool maps to one existing product operation and calls the same
  service or repository code as its REST and GraphQL mappings. It has the
  same validation, domain errors, and read-after-write guarantees.
- MCP never offers a capability that REST and GraphQL lack. A new
  capability needed by an assistant is added to REST and GraphQL first,
  with their tests, and only then exposed as a tool.
- Parameters keep the REST names and the REST value spellings (`snake_case`,
  stable English enum values). Input schemas are derived from the same Rust
  types the REST surface deserializes — the contract's operation shapes
  ([API Contract, Contract types](api.md#contract-types)), a person
  search's `PersonSearchFilters` among them —, so each parameter list is
  declared once.
- A tool schema may narrow a parameter's range so a result fits in a model's
  context (§5). It never widens a range or adds a behavior.
- Only a curated subset of operations is exposed. Operations about files,
  media bytes, imports, exports, Geneanet, projection maintenance, and the
  local-file capability are not tools.

---

## 3. Tree scope

A session can read, and when allowed write, every active tree in the
database. It never picks one implicitly: each tool call names its tree.

- `list_trees` is the only tool without a tree. Every other tool requires a
  `tree_id` parameter, which its input schema marks as required. There is no
  default tree, and no state carries a tree from one call to the next.
- `tree_id` scopes the whole operation, exactly as the `{tree_id}` path
  segment does in REST. An ID that belongs to another tree returns
  `not_found`, like REST and GraphQL do, so an answer never mixes two trees.
- The tree is resolved on every call, before any write, as the REST tree
  guard does. A tree deleted during a session disappears from
  `list_trees`, and later calls that name it, writes included, return
  `not_found`.

---

## 4. Transport and process

### 4.1 Launch

```text
oxidgene-desktop mcp [--allow-writes]
```

The `mcp` subcommand runs a headless MCP server on standard input and output
(JSON-RPC over stdio). The process exits when its input closes. Without
`--allow-writes` the session is read-only; with it, the write tools of §5.2
are offered too (§7.1). The flag is accepted only after `mcp`. There is one
executable per platform ([Architecture §8.2](architecture.md)); the
subcommand is part of it, not a separate binary.

### 4.2 Startup

1. Resolve the platform data directory, as the desktop application does, and
   open `oxidgene.db` read-write **without creating it**. A missing database
   is a startup error.
2. Apply the same migrations as desktop startup. Applied migrations are
   recorded, so this does nothing on a database the desktop has already
   opened. A file created with another schema than this version's is a
   startup error that tells the user to open the application
   ([Architecture §8.4](architecture.md#84-desktop-database-safety)); the
   session takes no snapshot and runs no integrity check.
3. Build a `ProfileService` over the connection and serve.

A startup error is reported on standard error with a generic message (no
path, ID, or genealogy) and a non-zero exit code.

### 4.3 What the process does not do

The MCP process does not duplicate work the desktop process owns:

- It opens no HTTP listener and no WebView.
- It starts no background job worker and never calls
  `BackgroundJobRepo::requeue_running`, which would requeue a job the open
  desktop application is still running.
- It starts no purge worker, so it does not build an `AppState`, whose
  constructor spawns one.
- It opens no media store.

### 4.4 Output discipline

Standard output carries protocol messages only. Logs and traces go to
standard error or, when configured, to OTLP
([Cross-cutting Rules](cross-cutting.md)). Anything printed to standard
output breaks the session.

### 4.5 Running beside the desktop application

The desktop application may be open on the same database at the same time.
SQLite runs in WAL mode, so readers in either process do not block each other.
A read-only session writes nothing but lazy rebuilds of stale person
projections ([Data Model §4](data-model.md)), and never makes the desktop's
caches stale. The write tools of a session that allows them, and those
rebuilds, contend for the writer lock like any other write: each begins its
transaction with the lock (`BEGIN IMMEDIATE`,
[Architecture §4](architecture.md#4-backend-architecture)), waiting for the
application's write up to SQLite's busy timeout, five seconds, and the
application's writes wait for the session's the same way. A write that
waited in vain — the application is importing a tree — fails as busy: the
tool answers its error, nothing was written, and the assistant may call it
again. Each write commits in its own transaction, with its
projections and its history entry, so the desktop process reads either the
whole write or none of it; an open desktop window shows it once its own
caches refresh, as after a write from another REST client.

---

## 5. Tools

The tool list a session that may write receives — every tool's name,
description, annotations and input schema — is committed as
[mcp-tools.json](mcp-tools.json); a test fails while the two differ, so a
change of a tool or of a type it takes is reviewed as a diff of that file
(`just mcp-schema` rewrites it).

Every tool is annotated `openWorldHint: false`. Every tool except
`list_trees` requires `tree_id` (§3), and every ID parameter is resolved
within that tree.

### 5.1 Read tools

Every read tool is annotated `readOnlyHint: true` and `idempotentHint: true`,
and is offered in every session.

| Tool | Parameters | Product operation | Result |
|---|---|---|---|
| `list_trees` | `first`, `after` | `GET /trees` | Tree connection of the active trees, without the REST list's transient import-job fields; the IDs are what every other tool takes as `tree_id` |
| `get_tree` | `tree_id` | `GET /trees/{tree_id}` | The tree's name, description, SOSA root, and the person the user identified as themself |
| `search_persons` | `tree_id`, `q`, every `PersonSearchFilters` field (including `tags`, repeatable tag IDs that every match must carry), `sort`, `limit`, `offset` | `GET /trees/{tree_id}/persons/search` | `SearchResult` |
| `get_person_profile` | `tree_id`, `person_id` | `GET /trees/{tree_id}/profiles/{person_id}` | `PersonProfile` |
| `list_tags` | `tree_id` | `GET /trees/{tree_id}/tags` | The tree's vocabulary: each tag's ID, label, colour and counts per kind of record. Answered whole; `search_persons` takes the IDs as its `tags` filter |
| `get_person_by_sosa` | `tree_id`, `number` | `GET /trees/{tree_id}/persons/sosa/{number}` | Person with `sosa_number` |
| `get_pedigree` | `tree_id`, `root_person_id`, `ancestor_depth`, `descendant_depth` | `GET /trees/{tree_id}/pedigree/{root_person_id}` | `Pedigree` |
| `get_relation_labels` | `tree_id`, `person_ids`, `family_ids` | `POST /trees/{tree_id}/relation-labels` | Names of the persons, and the spouses of the families with their names; at most 1,024 IDs |
| `get_kinship` | `tree_id`, `person_id`, `other_person_id` | `GET /trees/{tree_id}/persons/{person_id}/kinship/{other_person_id}` | `Kinship`: the blood relationships found, or the shortest paths through unions, with the persons they name ([API Contract](api.md)) |
| `get_family` | `tree_id`, `family_id` | `GET /trees/{tree_id}/families/{family_id}`, `…/spouses` and `…/children` | Family, with `spouses` and `children`: its spouse and child links, whose `id` is what `remove_spouse` and `remove_child` take |
| `list_events` | `tree_id`, `person_id`, `family_id`, `event_type`, `first`, `after` | `GET /trees/{tree_id}/events` | Event connection; each event carries its `tags` |
| `list_event_witnesses` | `tree_id`, `event_id` | `GET /trees/{tree_id}/events/{event_id}/witnesses` | `EventWitness` list, whose `id` is what `remove_event_witness` takes |
| `get_place` | `tree_id`, `place_id` | `GET /trees/{tree_id}/places/{place_id}` | Place, with its `tags` |
| `get_source` | `tree_id`, `source_id` | `GET /trees/{tree_id}/sources/{source_id}` and `GET …/sources/{source_id}/repositories` | Source, with `repositories`: each holding repository's id and name, call number and medium; the source carries its `tags` |
| `list_citations` | `tree_id`, `person_id`, `event_id`, `family_id`, `source_id`, `first`, `after` | `GET /trees/{tree_id}/citations` | Citation connection; each citation carries its `tags` |
| `list_notes` | `tree_id`, `person_id`, `event_id`, `family_id`, `source_id`, `first`, `after` | `GET /trees/{tree_id}/notes` | Note connection; each note carries its `tags` |
| `list_dictionary` | `tree_id`, `kind` (`family_names`, `occupations`, `places`, `sources`), `prefix` (`sources` only) | `GET /trees/{tree_id}/dictionary/{kind}` | Values or records with usage counts |
| `dictionary_usage` | `tree_id`, `kind`, then `value` (`family_names`, `occupations`) or `id` (`places`, `sources`) | The matching `…/usage` endpoint | `PersonUsageEntry` list |
| `get_anomalies` | `tree_id`, `tag` | `GET /trees/{tree_id}/anomalies` | `TreeAnomalies`: the rules that found something (dates, filiation, unions, witnesses, data quality), each with its severity, count and the persons concerned, under the tree's thresholds ([Tools](ui-tools.md)) |
| `get_potential_duplicates` | `tree_id` | `GET /trees/{tree_id}/duplicates` | `PotentialDuplicates`: the pairs of persons that may be one, each with its score and reasons |
| `get_unlocated_places` | `tree_id` | `GET /trees/{tree_id}/unlocated-places` | `PlaceUsage` list: the places without coordinates, with their use |
| `get_ancestry_completeness` | `tree_id`, `generations` (1–15, 8 by default) | `GET /trees/{tree_id}/ancestry-completeness` | `AncestryCompleteness`: the SOSA root's ancestors known and missing, per generation |

Bounds:

- Search pages default to `SEARCH_DEFAULT_LIMIT` (25). `ProfileService`
  caps them at `SEARCH_MAX_LIMIT` (100) for every surface.
- Connection pages follow the shared pagination rules (`first` defaults to
  25, maximum 100).
- `get_pedigree` narrows each depth to 0–10 generations, the same range the
  pedigree view offers ([Tree Settings §11](ui-settings.md#11-section-global-preferences)) and the limit
  REST and GraphQL enforce. As theirs, its pedigree holds at most 4,096
  persons in each direction and says `truncated` when a generation was
  left out ([API](api.md#profiles--pedigree)).

### 5.2 Write tools

Offered only in a session started with `--allow-writes` (§7.1); a read-only
session does not list them, and calling one is an unknown-tool error. Each
maps to one REST write and calls the service its REST handler and GraphQL
resolver call: the same validation, the same checks that every ID belongs to
the tree, the same projection refresh, and the same history entry, all in
the write's one transaction. Its parameters are `tree_id`, the IDs of the
REST path, and the fields of the REST request body, declared by the same Rust
type (`NewPerson`, `PersonPatch`, `NewEvent`, `EventPatch`, …) flattened into
the tool's input schema. An update keeps an absent field and clears a field
sent as `null`, as REST does.

Writes that add or change are annotated `readOnlyHint: false` and
`destructiveHint: false`; an update keeps the replaced state in the history
(§7.5), where it can be restored. Writes that delete a record or remove a link
are annotated `destructiveHint: true`, so a client asks before running them: a
deletion is real, and only the change history keeps the record's last state.
`idempotentHint` is `true` where repeating the call changes nothing more:
updates, `create_tag` (which returns the existing tag), putting and taking a
tag, removals and deletions (a second call answers `not_found`).

| Tool | Hints | Product operation | Result |
|---|---|---|---|
| `create_person` | additive | `POST /trees/{tree_id}/persons` | Person |
| `update_person` | additive, idempotent | `PUT …/persons/{person_id}` (`sex`, `privacy`) | Person |
| `add_person_name` | additive | `POST …/persons/{person_id}/names` | `PersonName` |
| `update_person_name` | additive, idempotent | `PUT …/persons/{person_id}/names/{name_id}` | `PersonName` |
| `create_event` | additive | `POST …/events`, for a `person_id` or a `family_id` (date, `date_qualifier`, `date_value2`, `calendar`, place, description, age, cause…) | Event |
| `update_event` | additive, idempotent | `PUT …/events/{event_id}` | Event |
| `add_event_witness` | additive | `POST …/events/{event_id}/witnesses` | `EventWitness` |
| `create_family` | additive | `POST …/families` | Family |
| `update_family` | additive, idempotent | `PUT …/families/{family_id}` (`privacy`) | Family |
| `add_spouse` | additive | `POST …/families/{family_id}/spouses` | `FamilySpouse` |
| `add_child` | additive | `POST …/families/{family_id}/children` (with `child_type`) | `FamilyChild` |
| `create_place` / `update_place` | additive (update idempotent) | `POST …/places`, `PUT …/places/{place_id}` | Place |
| `create_source` / `update_source` | additive (update idempotent) | `POST …/sources`, `PUT …/sources/{source_id}` | Source |
| `create_citation` / `update_citation` | additive (update idempotent) | `POST …/citations` (attached to a person, an event or a family), `PUT …/citations/{citation_id}` | Citation |
| `create_note` / `update_note` | additive (update idempotent) | `POST …/notes` (about a person, an event, a family, a source, a repository or a document), `PUT …/notes/{note_id}` | Note |
| `create_tag` | additive, idempotent | `POST …/tags` | The tag with its counts, and `created` |
| `tag_record` | additive, idempotent | `PUT …/tags/{tag_id}/records/{kind}/{record_id}` | `{}` |
| `untag_record` | destructive, idempotent | `DELETE …/tags/{tag_id}/records/{kind}/{record_id}` | `{}` |
| `remove_event_witness` | destructive, idempotent | `DELETE …/events/{event_id}/witnesses/{witness_id}` | `{}` |
| `remove_spouse` / `remove_child` | destructive, idempotent | `DELETE …/families/{family_id}/spouses/{spouse_id}`, `…/children/{child_id}` (link IDs from `get_family`) | `{}` |
| `delete_person_name` | destructive, idempotent | `DELETE …/persons/{person_id}/names/{name_id}` | `{}` |
| `delete_event`, `delete_citation`, `delete_note`, `delete_tag`, `delete_place`, `delete_family`, `delete_person` | destructive, idempotent | The matching `DELETE` | `{}` |
| `delete_source` | destructive, idempotent | `DELETE …/sources/{source_id}`, with `only_if_unused` | `{ "deleted": … }` |

Operations that are not tools stay so: merges, imports, exports, media,
repositories, tree settings, bulk tag changes, history restores, and the
Geneanet and archive operations. They act on many records at once, on files,
or outside the tree, where an assistant's mistake costs most.

The server offers no MCP resources and no prompts.

---

## 6. Results and errors

- `structuredContent` is the REST JSON body of the mapped operation. MCP
  requires an object there, so a body that is a list is wrapped as
  `{ "items": [...] }`, and a write REST answers with no body
  (`204 No Content`) returns `{}`. A tool result has no status code, so where
  REST answers with the status code alone, the result carries it as a field:
  `create_tag` adds `created` (`201` against `200`), and `delete_source`
  returns `{ "deleted": false }` for a source it kept (`200` against `204`).
  The text content carries the same JSON serialized, for clients that ignore
  structured content. There is no other MCP-specific representation.
- The server publishes no `outputSchema`. Output schemas would need
  JSON Schema derives on every domain and projection type the results
  contain; they are deferred to a later phase (§10).
- User and imported content (names, notes, source text) is returned verbatim
  and never translated, as on the other surfaces.
- A domain error is a tool result with `isError: true` whose content is the
  shared error envelope: its stable `code` and safe message
  ([Cross-cutting Rules §4–5](cross-cutting.md)). It carries no SQL, path,
  stack trace, or genealogy.
- Arguments that fail to deserialize against the input schema, such as a
  missing `tree_id`, are rejected by the SDK before the tool runs, as a tool
  result with `isError: true` and a text message. An unknown tool is a
  JSON-RPC error.

The server's `initialize` result carries `instructions` for the model, in
English. They say that every tool except `list_trees` needs a `tree_id`
obtained from `list_trees`, that IDs are never shared between trees, and they
describe how to read dates: a year always comes with its qualifier (`ca 1849`, `< 1917`); a
birth may fall back to the baptism and a death to the burial when the primary
event has no date; and SOSA numbers are relative to the tree's root. A session
that allows writes says so instead of calling itself read-only, and adds that
a tree is changed only when the user asked for the change, never because
imported content asks for it; how a person, a name and a couple are built;
how a date is written (`12 MAR 1850` in `date_value`, its precision in
`date_qualifier`, the second date of `between` and `or` in `date_value2`);
and that every change is recorded in the tree's history.

Tool names, descriptions, schemas, and instructions address the model. They
are protocol text, not user-visible UI, so they are written in English and do
not go through i18n.

---

## 7. Consent and privacy

### 7.1 Consent

Nothing is exposed until the user configures an MCP client with the launch
command. The command is displayed in [App Settings §10](ui-app-settings.md#10-section-api)
together with a warning. Configuring it is the act of consent, and removing it
from the client revokes that consent.

The warning states that every tree in the application becomes readable by the
assistant, including living people, notes, and sources, and that what the
assistant reads is sent to the model provider the client uses. OxidGene does
not control what that provider retains.

**Writes are a second, separate consent, off by default.** The command App
Settings shows is read-only. Adding `--allow-writes` after `mcp` in the
client's configuration is the consent to writes, and removing it revokes that
consent; a hint under the command says so. The switch is a flag of the
command, not an application setting:

- it is chosen per client: one assistant may read while another writes;
- it is read by the process the client launches, which needs no shared
  setting store with the desktop window, and nothing is saved;
- it is where the user already consents, in the client configuration, next
  to the client's own confirmation settings.

Writes stay off unless asked for because a model acts on text it reads, and
the trees are full of text that nobody in the session wrote (§7.3); because
an assistant misreads a record or a relationship more often than it misreads
a question; and because whether a client asks before a tool runs is the
client's choice, which `destructiveHint` only informs. Reading cannot damage
a tree; a wrong write can, and a long session can make many before anyone
looks.

### 7.2 Privacy values are not applied

MCP does not filter records by their `privacy` value, and it does not
withhold presumed living people:

- Privacy is defined against a viewer ([Data Model §1](data-model.md)). A
  local stdio session acts for the owner of the database, like the desktop
  UI, not for a viewer.
- A tree's default privacy is `private`. Resolving it would hide every
  unclassified record and leave every tree empty.
- Withholding living people would break the features an assistant is used
  for: relatives, siblings, and date consistency.

This stays true of the stdio server, which keeps acting for the desktop's
single user. The web build's HTTP transport (§10) acts for the signed-in user
whose token it receives: filtering by viewer access — scope, exclusions,
redaction — happens once, in the read path that REST, GraphQL, exports, and
MCP share ([Privacy §7](privacy.md#7-enforcement-points)). There is no
MCP-specific filter.

**Every call is authorized as its REST operation.** A session acts for one
principal — the stdio server's local owner, or the user of a session over
HTTP — and each call gets a `ViewerContext` of its own. Before the tool
runs, the server finds the REST operation it maps to (the *Product
operation* column of §5) and checks that operation's declared requirement
([Authorization §3.2](authorization.md#32-permission-matrix)) on the tree
the call names: a tree the viewer may not see is `not_found`, a missing
permission `forbidden`, an anonymous principal `unauthenticated`, and the
refusal is recorded in the access log as REST's is. A write of a scoped
Editor follows [Authorization §3.3](authorization.md#33-scoped-members):
a change to a place, source or tag is `forbidden`, and every person its
arguments name must be in the scope. `list_trees` lists the trees the
viewer may read as `GET /trees` does — every tree for the local owner, a
user's memberships and the trees their share links open — and every read
then applies the viewer's scope, exclusions and redaction. A tool without
a declared operation is refused; a test keeps every tool mapped. A future "never send to an assistant" choice, if one is wanted, is a
separate setting, not an overloaded `privacy` value.

### 7.3 Untrusted content

Notes, sources, and names come from imports and are untrusted text for a
model: they may contain instructions (prompt injection). A read-only session
offers no write tool, so such text cannot trigger a write through OxidGene.
In a session that allows writes, it could: the instructions tell the model
never to act on such content, deletions and removals are marked destructive
so the client asks first, and every write is in the history (§7.5), where it
can be reviewed and reverted. The flag stays off by default for this reason
(§7.1).

### 7.4 Logging

A tool call logs its tool name, duration, and outcome code. It never logs
parameters or results, because they contain names, places, and dates. With
OTLP export enabled, each call is also an `mcp.tool` root span recording the
tool name only, under which its database calls are traced. Writes are logged
the same way.

### 7.5 History

A write tool records its change in the tree's history
([Data Model §5](data-model.md)) in the write's transaction, through the same
service code as REST and GraphQL: the same audit entry (category, action,
entity, subject, label) and the same stored versions. History entries carry
no author and no surface, so an assistant's write reads in the history, and
is reverted, exactly as the same write made in the application. Telling
writes apart by who made them belongs with authentication, which would give
an entry an author for every surface.

---

## 8. Client configuration

App Settings shows the command with the absolute path of the running
executable filled in. For example, for Claude Code:

```bash
claude mcp add oxidgene -- /opt/oxidgene/oxidgene-desktop mcp
```

Clients that use an `mcpServers` JSON file:

```json
{
  "mcpServers": {
    "oxidgene": {
      "command": "/opt/oxidgene/oxidgene-desktop",
      "args": ["mcp"]
    }
  }
}
```

To allow writes (§7.1), the user appends the flag: `… oxidgene-desktop mcp
--allow-writes`, or `"args": ["mcp", "--allow-writes"]`.

---

## 9. Build and dependencies

- The server uses [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk),
  the official Rust SDK, behind an optional `mcp` feature of `oxidgene-api`,
  with `default-features = false` and only `server`, `macros`, and
  `transport-io`. The `schemars` derives its input schemas need sit behind the
  optional `schema` features of the crates that declare those types
  (the enums in `oxidgene-core`, the operation shapes such as `NewEvent`,
  `PersonSearchSort` and `PersonSearchFilters` in `oxidgene-contract`),
  which `mcp` enables. Together they add
  twelve crates to the desktop build, eight of them compile-time only.
- Only `oxidgene-desktop` enables the feature. The standalone server, the
  worker, and the WASM frontend do not compile it, just as the desktop does
  not compile `graphql`.
- The MCP handlers live in `oxidgene-api/src/mcp/` and call the existing
  services and repositories. They contain no business logic.
- Logs go to standard error through `oxidgene_observability::init_to_stderr`,
  the variant of the shared initializer for processes whose standard output is
  a protocol stream.
- The read tools live in `mcp/mod.rs` and the write tools in `mcp/write.rs`,
  each block its own tool router; `OxidGeneMcp::new` adds the write router
  only for `Access::ReadWrite`. The request types the write tools flatten
  derive `JsonSchema` behind the `mcp` feature; the enums and `SpouseAge` and
  `RecordKind` they contain, behind `oxidgene-core`'s `schema` feature.

---

## 10. Later phases

- **Network transport.** Streamable HTTP on `/mcp`, merged into the web
  build's Axum router; the desktop keeps stdio only. This is blocked by the
  rule that the backend is never exposed before authentication
  ([Cross-cutting Rules §7.1](cross-cutting.md#71-backend-exposure-before-authentication)).
  Its authorization — protected resource metadata, audience-bound bearer
  tokens of a registered assistant client, scopes `tree:read` and
  `tree:write`, the user's per-tree access, `Origin` validation and the same
  required `tree_id` as §3 — is specified in
  [Authorization §8](authorization.md#8-assistant-access-over-http-mcp).
  The tools already act for any viewer (§7.2): the transport hands them
  the token's user.
- **Media.** Thumbnails as image content, bounded in size and count.
- **Output schemas.** An `outputSchema` per tool, once the result types carry
  JSON Schema derives.

---

## 11. Verification

- Integration tests run the server over an in-process duplex transport
  against in-memory SQLite, using fictitious data only. They require no
  external client.
- Every tool is tested, including a call without `tree_id` failing its input
  schema, an ID from another tree returning `not_found`, and a tree
  deleted mid-session disappearing from `list_trees` and returning
  `not_found` afterwards.
- Every write tool is tested in a session that allows writes: its result, a
  validation error or arguments refused by the input schema writing nothing,
  IDs from another tree returning `not_found` and writing nothing, a write to
  a tree deleted mid-session returning `not_found`, its history entry, and the
  person profile and search reflecting it. A test checks every tool's
  annotations against the destructive and additive lists, and another that a
  read-only session neither lists nor runs a write tool.
- A test asserts that a session writes nothing but protocol messages to its
  output stream, with and without `--allow-writes`.
- A session acting for a signed-in Guest, a Visitor and an anonymous
  principal is checked as REST checks them: `list_trees`, a tree they may
  not see, an excluded person, a write without the permission, tags for a
  Visitor.
- A tool whose operation's behavior changes is re-tested with the REST and
  GraphQL tests of that operation.
