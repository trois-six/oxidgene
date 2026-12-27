---
type: "Integration Specification"
title: "Geneanet Synchronisation"
description: "Two-way synchronisation of a desktop tree with the user's own Geneanet tree: the Geneanet surfaces it uses, the identity and base snapshot it keeps, the projection onto the GeneWeb model, the three-way merge and its conflicts, record-by-record writes guarded by digests, the full push, media, privacy, tests and delivery phases."
tags: [oxidgene, specification, geneanet, synchronisation]
generated: { by: human:maintainer, at: 2026-12-27T11:30:00Z }
sources:
  - id: geneweb-plugin-api
    title: "geneanet/geneweb-plugin-api, branch gnt — the plugin behind Geneanet's online editing"
    url: "https://github.com/geneanet/geneweb-plugin-api/tree/gnt"
  - id: geneweb-gnt
    title: "geneweb/geneweb, branch gnt — Geneanet's GeneWeb"
    url: "https://github.com/geneweb/geneweb/tree/gnt"
  - id: geneanet-cgu
    title: "Geneanet — Conditions générales d'utilisation (November 2023)"
    url: "https://www.geneanet.org/legal/cgu/"
  - id: geneanet-help-update
    title: "Geneanet help — updating a tree from genealogy software"
    url: "https://www.geneanet.org/aide/comment-mettre-jour-mon-arbre-partir-mon-logiciel-2"
---

# Geneanet Synchronisation

![OxidGene](../assets/brand/OxidGene.png)

**Status: in progress. Phases 0 and 1 are implemented — the tables of §4,
the identities imports record, the link, the reading of both histories and
the records they name, the merge, the review and Geneanet's changes applied
to OxidGene. Phase 2, the full push, is implemented and was verified on a test
account's fictitious tree, the links to Geneanet's indexed archives apart
(§12, V5). Phase 3, the
record-by-record writes to Geneanet, writes the changes, deletions and
creations of persons and families (§9.1), and the media (§10.3).** The delivery phases are in §13
and in the [Roadmap](roadmap.md). The surfaces of §3 were observed in a
browser on 2026-12-07 and are recorded, anonymized, in [Geneanet Upload API
§14](geneanet-upload-api.md).

## 1. Purpose and scope

A tree of the desktop application stays in step with the same user's own
tree on Geneanet. Every kind of change travels in both directions: persons,
their names, sex, titles, occupation and privacy, their events, families
with their spouses, children and events, witnesses, notes, sources, places,
dates, and the media with their links to persons, their identification
boxes and their transcripts.

A synchronisation lists what changed on each side since the previous one,
applies to each side what changed on the other, and hands every change made
differently on both sides to the reader, who settles it (§8). Nothing is
written on either side before the reader has seen the list and confirmed it.

Out of scope: trees of other Geneanet members (only the signed-in user's
own tree, which their account may edit), Geneanet's indexed records
(registers, transcriptions, monuments) beyond the links of §10.4, and the
web build.

## 2. Constraints

1. **Desktop only.** The web build has no Geneanet window and shows nothing
   of this feature.
2. **Every request runs in the Geneanet login window**, on the user's own
   session, as the import's collection does
   ([Import §9.6](ui-import.md)). `oxidgene-geneanet` performs no HTTP; the
   server never talks to Geneanet. Cloudflare refuses direct clients, and
   OxidGene neither impersonates a browser nor defeats a challenge.
3. **Geneanet's terms of use.** Article 4 of Geneanet's CGU forbids "tout
   outil d'accès automatique"[^geneanet-cgu]. The owner of OxidGene has
   decided, knowing it, to deliver every phase of §13; the record-by-record
   writes of phase 3 stay behind a setting the user turns on themselves, with
   that clause shown beside it (§11.1). The user's own data is theirs to
   export and change (CGU art. 8.1 and 13)[^geneanet-cgu]; the full push of
   §9 uses the path Geneanet documents for updating a tree from
   software[^geneanet-help-update].
4. **Pace.** One request at a time, never two in flight, with at least one
   second between two requests, and a sync's reads bounded by what changed
   (§6.2). A whole-tree read happens only at the link (§5) and is the
   user's GeneWeb export, which they download themselves. The application
   hands the window each saisie call and history page alone, a second after
   the previous one's answer, with a pause of its own: a page shown behind
   another window has its timers suspended, minutes at a time (observed
   2026-12-15), so a pause the page keeps would outlast the requests. The
   page keeps the pace too, as a guard: every script that sends a request
   waits its turn on a queue the page holds, a second after the previous
   request ended, so that no way of calling the scripts can send two closer
   together; with the application's pause before it, it has nothing left to
   wait. Each of these requests has 90 seconds to be answered, a media write
   10 minutes; past that the conversation ends and says so, nothing more is
   sent, and what was chosen stays chosen. A write sent and not answered may
   have been taken: the next sync reads what became of it. The log says the
   kind of each request handed to the window and how long its answer took.
5. **The user is the author.** Writes on Geneanet are made under their
   account and appear in Geneanet's history as theirs. Writes in OxidGene go
   through the ordinary services, with their projections, triggers and
   change history (§11.3).
6. **One tree per account.** A Geneanet account holds a single tree, its
   GeneWeb base. That tree is linked to one tree of OxidGene at a time
   (§5), and replacing it (§9.2) replaces the account's only tree.

## 3. Geneanet surfaces used

All of them are reached from `https://gw.geneanet.org` with the session
cookie of the login window and the `X-Requested-With: XMLHttpRequest`
header. `<base>` is the user's GeneWeb base name.

| Purpose | Request | Format |
|---|---|---|
| Changes to persons and families | `GET /my-tree/api/history/editing?basename=<base>&limit=&offset=` | JSON, newest first |
| Changes to media | `GET /my-tree/api/history/media?basename=<base>&limit=&offset=` | JSON, newest first |
| Read and write records | `POST /setup/api/index.php?sourcename=<base>&type=w&lang=<lang>&iz=<reference>&arbre=<mode>` with the form body `data=<message>` | protobuf messages of `api_saisie_write.proto` |
| Find a person's index from its key | the same request with `arbre=graph_v2` and `GraphTreeParams{identifier_person{n, p, oc}}` | protobuf `GraphTree` of `api_saisie_read.proto` |
| Media and their links | `www.geneanet.org/media/api/…` | JSON ([Geneanet Media Import §4](geneanet-media-import.md)) |
| A whole tree | the GeneWeb export the user downloads | `.gw` |

The `arbre` parameter carries the plugin's mode in lower case without its
`API_` prefix: `edit_person` is `API_EDIT_PERSON`. The proxy maps these
names, and not always so: the website calls `API_GRAPH_TREE_V2`
`graph_v2`. `edit_family_request` and `edit_family` were observed on the
website (2026-12-07): opening a family's form sends `AddChildRequest{index}`
with `arbre=edit_family_request`, answered by the person's families
(`EditFamilyRequest`, the family's `digest` present but empty), and choosing
another spouse sends `IndexPersonAndFamily{index_person, index_family}`
with `arbre=edit_family`. `get_config` follows the rule until observed
(§12, V10). The names live in one place
(`oxidgene_geneanet::sync::request::Mode`), and an answer that is not the
mode's message ends the sync with a failure the reader sees, never a
silent skip. The message names the record (`IndexPerson{index}` for a person, of
the same shape as `api.proto`'s `Index`); `iz` is the base's Sosa
reference (`indexz`), which the plugin only uses to number Sosas and which
the tree page gives in its configuration. The served
`api_saisie_write.proto` is identical to the one of the plugin's `gnt`
branch[^geneweb-plugin-api], which is therefore the contract;
the repository declares no licence, so its files are not copied into
OxidGene's. `oxidgene-geneanet` states the field numbers and types it uses
in its declarations, which its default tests prove with hand-written wire
expectations, and an opt-in test checks every field and enum value of them
against the `.proto` files of a clone of the branch (`just
geneanet-proto-pin`, [Development §3](development.md)), the first to fail
if Geneanet changes them. The declarations were pinned against the branch
at commit `8d59ec03` (2026-11-19).

Modes used:

| Mode | Message sent → received | Use |
|---|---|---|
| `API_EDIT_PERSON` | `IndexPerson` → `Person` | Read a person with its `digest` and the indexes of their families |
| `API_EDIT_PERSON_OK` | `Person` → `ModificationStatus` | Write a person |
| `API_DEL_PERSON_OK` | `IndexPerson` → `ModificationStatus` | Delete a person |
| `API_EDIT_FAMILY` | `IndexPersonAndFamily` → `EditFamily` | Read a family through one of its spouses: its spouses whole, each with their `digest`; the family's own `digest` is always empty |
| `API_EDIT_FAMILY_REQUEST` | `AddChildRequest` → `EditFamilyRequest` | List a person's families, each with its index and the other spouse, the first one whole |
| `API_GRAPH_TREE_V2` | `GraphTreeParams` → `GraphTree` | Find a person's index from their key (§6.2) |
| `API_GET_CONFIG` | nothing → `Config` | The tree's place format (§5) |
| `API_EDIT_FAMILY_OK` | `EditFamilyOk{index_person, family}` → `ModificationStatus` | Write a family, through the spouse `index_person` |
| `API_ADD_FAMILY_OK` | `AddFamilyOk{index_person, family}` → `ModificationStatus` | Create a family, with its spouses created or linked; `index_person` is the spouse it is added to, `-1` when both are new |
| `API_ADD_CHILD_OK` | `AddChildOk{index_person, index_family, new_family, child}` → `ModificationStatus` | Create a child in a family of `index_person` |
| `API_ADD_PARENTS_OK` | `AddParentsOk{index_person, family}` → `ModificationStatus` | Create the family of a person's parents, the parents created or linked |
| `API_DEL_FAMILY_OK` | `IndexPersonAndFamily` → `ModificationStatus` | Delete a family, through one of its spouses; its spouses and children stay, unlinked |

Observed on the website (2026-12-21, §12 V2, V3) for each write mode, on
persons created for the test and deleted after it:

- A person the message creates is a `Person` whose `digest` is empty,
  `index` `-1` and `create_link` `CREATE_DEFAULT_OCC`; a family created is
  a `Family` of `index` `-1`. A person linked carries their index,
  `create_link` `LINK` and the `digest` read with them. The website sends
  every field of the person it read back, the ones the `.proto` of 2023
  lacks included (`is_contemporary`, `name_is_hidden`,
  `name_is_restricted`, the parents' summaries): a write rebuilds them from
  the person read and never drops them.
- `ModificationStatus` answers `is_base_updated` true with the record's
  `index_person`, `index_family`, names and key (`n`, `p`, `occ`), its
  `base_miscs` (a notice such as missing sources, not a failure), and a
  summary of the persons written. A person written from a stale `digest`
  is refused: `is_base_updated` false and the reason in `base_warnings`,
  in the base's language ("La base a changé…"), with no HTTP error. A
  family's write is refused alike when one of its spouses' digests is stale.
  Its `digest` changes with every write, which is how a sync tells its own
  writes from the user's (§6.2).
- Deleting a family leaves its spouses and children as persons without it;
  deleting a person deletes them alone, whose families must be deleted
  first, as the website does.
- No mode creates a lone person: the website creates persons with a family,
  a child or parents. A person OxidGene creates alone is created on
  Geneanet with the first family that links them, and waits until one does.
- The website's request bodies percent-encode the bytes twice
  (`%2508` for the byte `08`; a browser's tools show the form decoded once,
  `%08`): the server decodes the form, then the data. OxidGene encodes every
  call so, reads included. Encoded once, the reads' short messages went
  through, but a byte `%` before two hexadecimal digits, as a string 37
  bytes long starting with one holds, would be decoded a second time.
- The website reads the person data of the family form from a JSON endpoint
  of its own (`/api/saisie/edit-person-data/<base>/<index>.json`), which
  the synchronisation does not use: the saisie modes say the same.
- Every write appears in the edit history as the owner's own (§12, V7),
  with the person's key and the kind of change.

The payload format is protobuf, as the website sends it. The plugin
itself also speaks JSON, but the proxy ignores `output=json` and answers
protobuf (verified 2026-12-07). `oxidgene-geneanet` therefore declares the
subset of messages it uses as Rust structures with `prost`'s derive macros,
without a build script or `protoc`.

An answer may come back converted to text: on a real account
(2026-12-15), every `graph_v2` answer was whole UTF-8, each byte over 127
written as two, so that no length of the message held. Where the
conversion happens is not established (V11, §12). An answer that does not
decode, and is whole UTF-8 past ASCII, is read back character by
character, each the Latin-1 or Windows-1252 byte it stands for, and decoded
again; one that lost bytes (a replacement character) cannot be, and its
person is listed as not found (§6.2). A decode failure is logged by the
answer's shape only: the decoder's field path, whether it is UTF-8, its
count of bytes over 127 and an outline of its fields and lengths, never a
value.

## 4. Data kept by OxidGene

Four tables, deleted with their tree and purged
with it; none of them is a cache ([Architecture §4.1](architecture.md#41-tree-cache)): they are the
synchronisation's own state.

**`geneanet_link`**: one per linked tree.

| Column | Content |
|---|---|
| `tree_id` | The tree, unique |
| `base` | The GeneWeb base name, as the history and the saisie API take it; unique, an account's one tree being linked to one tree at a time |
| `editing_cursor` | The date and the number of entries at that date of the newest edit history entry the last sync read, or, before the first sync, where it starts reading (§5) (two columns, [Data Model](data-model.md#geneanet-synchronisation)) |
| `media_cursor` | The same for the media history |
| `local_cursor` | The id of the newest `audit_entry` of the tree the last sync covered |
| `synced_at` | When the last sync finished, or `null` before the first |
| `record_writes` | Whether phase 3's record-by-record writes are enabled (§11.1) |
| `outside_tree` | Whether a sync imports the persons Geneanet's media identify outside the tree (§10.2, §11.1) |
| `place_format` | Geneanet's place format for the tree, from `API_GET_CONFIG` (`gwf_place_format`); none for a link an import made without the window, which the first write to Geneanet (phase 3) reads |
| `replaced_at` | When OxidGene handed the user the file that replaces the Geneanet tree, until the link after the replacement or its cancellation (§9.2) |

**`geneanet_identity`**: one per linked record.

| Column | Content |
|---|---|
| `tree_id`, and one column per kind of record: `person_id`, `family_id`, `media_id`, `media_link_id`, `vignette_id` | The OxidGene record: a person, a family, a media or one of its pages, a media link or a vignette. Exactly one is set, a foreign key, so that the record's deletion deletes its identities whatever deletes it |
| `remote_key` | A person's GeneWeb key `n`, `p`, `oc` as Geneanet folds it; a family has none of its own, its spouses' keys naming it |
| `remote_index` | The person's or family's index in the GeneWeb base, when known |
| `deposit_id`, `view_id`, `reference_id` | A media's deposit; a page's deposit and view; a link's or a vignette's deposit, view and reference |

A remote identity names one record, but for a reference, which names both
the link it became and the vignette it drew, if any. A record has one
identity, except:

- after a merge in OxidGene, the person kept takes the identity of the
  person merged into it, and holds both until the next sync writes the
  merge to Geneanet (§8.1) and drops the second; a media link the merge
  drops gives its identities to the kept person's link to that medium;
- a media link standing for several references holds one per reference:
  Geneanet links media to persons only, so a couple's link stands for both
  spouses' references, and a person's link to a document for each page
  naming them.

The schema does not make a remote identity unique: the sync keeps it so.
A record deleted in OxidGene loses its identities with it; the base keeps
its last state, from which the sync knows what to delete on Geneanet. A
restore from the change history does not bring identities back; the sync
finds the record again (§6.3).

The index changes when Geneanet rebuilds the base, which a full
replacement does (§9); the key changes when the person is renamed. Both are
kept, and §6.3 says how either is found again.

**`geneanet_base`**: one per remote person and family both sides last
agreed on, the base of the three-way merge: whether it is a person or a
family, its remote key and index, the
local record's id (kept as a plain value, so that the row outlives the
record's deletion), the record as both sides agreed on it in the canonical
form of §7 (JSON, versioned by a `format_version`), and the Geneanet
`digest` read at that moment. An import that records identities (§13 phase
0: a Geneanet import, a `.gw` file import) also records, in its
transaction, a row for each person its identity keys and for each family,
the record as imported: what the tree and Geneanet's tree held alike that
day, the base a later link merges from. A sync's apply rewrites the rows
it settles. `remote_record` holds Geneanet's state found since the base
and not yet reviewed, in the same form: the export's record at a link
whose base predates it (§5, step 4). Media keep
their base beside their identity in `geneanet_identity` (the reference's
person, box and the transcript's text hash, columns phase 1 adds), and a
deleted medium's in the base of the persons it was linked to.

Phase 1 adds, on `geneanet_identity`, `local_only` (a person the reader
left out of the synchronisation at the link) and the media base
(`reference_person`, the key of the person a reference names;
`reference_box`, its box as Geneanet draws it; `transcript_hash`, the hash
of a page's transcript), and on `geneanet_base`, `waiting`: OxidGene's state
differs from the base, which is Geneanet's, and waits to be sent (§6.5). A
person identity without a key or an index, not local only, is a person
created in OxidGene that Geneanet does not hold. `chosen`, on both tables,
says that the user asked for the record, the medium or the deposit's changes
to be sent to Geneanet (§6.5): what waits without it is only listed.
`read_until`, on a person's identity, is the date up to which their entries
of the edit history are known (§6.2.2). A media base
never recorded — media imported before the columns existed — is taken as it
is at the next sync, without a change.

**`geneanet_held`**: one per deposit and per reference Geneanet holds of
the tree's media, by their Geneanet ids alone, so that it outlives the
deletion of the local record, which takes the identity with it: the
deposit's title, whether the reference has a box there, and whether the
user confirmed the deletion of the deposit. The rows follow the identities
at a link, at each sync's apply and at each pass of writes; a row whose
deposit or reference is no longer in the media collection read goes. An
unlink deletes them all.

## 5. Linking a tree

A tree imported from Geneanet is linked by its import; any other tree is
linked once, from the Geneanet section of the tree's settings
([Tree Settings](ui-settings.md)).

**The import's link.** A Geneanet import ([Geneanet Media
Import](geneanet-media-import.md)) whose export bears the name Geneanet
gives its exports, `<base>_<YYYY-MM-DD>.gw` (a browser's ` (1)` for a second
download of one name tolerated), links the tree in its own transaction, once
its records and their base are written, when neither the tree nor that base
is linked: the base from the name, each export person the person the import
wrote for them, the persons it created for identifications outside the tree
kept local (step 3), and the histories' cursors the export's day, as below.
The window is not asked for anything: the first sync checks the base
against the account's (`wrong_tree`), and `place_format` waits for the first
write to Geneanet. The import's summary says the tree is linked. The link
of the settings is for a tree imported otherwise, a `.gw` or GEDCOM file,
or imported before the import linked, or whose export was renamed.

1. **The GeneWeb export.** The user gives the `.gw` file of their Geneanet
   tree, as for an import. It is the whole remote tree, read without a
   request.
2. **The window.** The user signs in; OxidGene reads the base name, the
   Sosa reference `iz`, the newest entry of each history (the starting
   cursors when the export's name gives no day, below) and
   `API_GET_CONFIG`. A base another tree is linked to ends
   the link at once (`linked_elsewhere`): the account's one tree is
   unlinked from that tree first. The link's last step checks it again.
3. **The matching.** Each person of the export is matched to a person of
   the tree:
   - by the identity an import recorded (§13 phase 0 makes every Geneanet
     import and every `.gw` file import record the GeneWeb key of each
     person it creates);
   - otherwise by the folded key against the tree's names, accepted only
     when the birth and death years and the parents' keys agree;
   - otherwise by the structural matching of §6.3;
   - otherwise as a couple: an export family and a tree family none of
     whose spouses is matched yet, with the same children, all matched,
     and as many spouses, are one when no other tree family has those
     children, and their spouses pair by role (husband, partner, wife, each
     in the family's order), each pair of the same sex and life dates. Two
     unknown spouses (`? ?`) of one family, each the other's only unmatched
     neighbour, are found so. The last two rules run again as long as
     either finds more.

   A tree person without a GeneWeb key, a family, an event or a testimony,
   whose every media link, one at least, stands for a reference of
   Geneanet's media is a person Geneanet identifies on a medium outside its
   tree (*hors de l'arbre*, which an import of the media creates, [Geneanet
   Media Import](geneanet-media-import.md)): no person of the export,
   matched by no rule, it is counted apart and recorded local only.

   Families follow their spouses. What stays unmatched on either side is
   listed, an export person GeneWeb names by no key (`? ?`) included,
   without a key: a remote person can be created in the tree, or matched by
   hand when it has a key; a local person can be created on Geneanet
   (phase 3) or left out of the synchronisation, which records it as local
   only.
4. **The base.** A matched pair whose tree record has a base in the current
   form — the one its import recorded, or the one an earlier link and its
   syncs agreed on — keeps it, and the export's record goes beside it as
   Geneanet's state to review (`remote_record`) when it differs: the first
   sync then merges the three states, Geneanet's changes since that base
   going to OxidGene, OxidGene's to Geneanet, and a field both changed
   differently a conflict (§8). Any other pair takes the export's record as
   its base, a base of an older form included: a difference between the
   pair then shows at the first sync as a local change, which the reader
   sees in the review before anything is sent, and can turn around (§8.3).
   Records the link creates take the export's record.

The link is one transaction: the export's persons left unmatched are
created in the tree with the families between persons of both sides, every
identity and base row is written, and the link with its cursors and no
change history cursor. The export is the remote tree as of its day, not as
of the link: an export that bears Geneanet's name for this base starts each
history's cursor at the beginning of that day, for the edit history two
hours before its midnight in UTC, Geneanet's local midnight summer and
winter, and for the media history, which writes local time, at its midnight;
the first sync then reads every change Geneanet recorded since, the export's
own included, which agree with the base and show nothing. Otherwise, an
export renamed, or a link after a replacement, which takes a fresh export
(§9.2), the cursors are the newest entry of each history the window read,
none for a history still empty, whose every later entry is new; a change
made on Geneanet between such an export and the link is then not read.
The first sync compares every
linked record, which is how the differences found at the link show; a
record Geneanet's history does not name takes as Geneanet's state the one
the link found beside its base, else the base, and a record still holding
one comes back at each sync until a review settles it. The
export is read in memory as a `.gw` import would write it, so that both sides
are gathered and projected by the same code.

A tree imported from Geneanet before phase 0 links like any other tree. A
tree whose Geneanet tree was replaced (§9.2) is linked again so, its old
base dropped.
Unlinking deletes the tree's link and the identities naming no Geneanet
record: a person left local or waiting to be created, a family's index. It
keeps what each other record is on Geneanet — a person's key, a medium's
deposit, view and reference —, which an import recorded and a new link
matches by, and the base, the last state both sides agreed on, which a new
link merges from; without the synchronisation's indexes, choice
(`local_only`), waiting marks, unreviewed Geneanet states (`remote_record`)
and media base. Nothing of the tree is deleted.

## 6. A synchronisation

### 6.1 Steps

1. Sign in through the window.
2. **Remote changes**: read the two histories from the newest entry back to
   the cursors (§6.2), then each record they name.
3. **Local changes**: the records of the tree's change history after
   `local_cursor`, projected (§7).
4. **Merge** (§8) and **review** ([Tree Settings](ui-settings.md)).
5. **Apply**: the local writes in one transaction, then the remote writes
   one at a time (§9, §10).
6. Advance the cursors and the bases of what was applied.

The steps run again from 2 if the reader leaves the review for longer than
the history allows to trust (§6.4).

A link and a sync are conversations of steps between the client and the
server ([API](api.md), Geneanet synchronisation): the server builds each
step's requests, the client runs them in the Geneanet window and hands their
answers back, and the next step follows from them. While it waits on the window, the
client wakes every 200 ms, as the import does: the desktop's window hands its page's answers
over on the application's event loop, which otherwise runs only on the
next event of the user's, and an answer then waited minutes (observed
2026-12-15). The server holds each
tree's conversation — what it read, then the review — in memory, one per
tree, until the review is applied, another conversation starts, the tree is
unlinked or the application stops; it is the sync's working state, read in
place of nothing the database holds. Leaving the settings keeps the review,
which **Synchronise** replaces.

### 6.2 Reading the remote changes

The edit history lists the persons and families added, modified, deleted or
merged, the images received or deleted, the notes, places and sources
modified, with the date to the second, the editor and the person's key, and
whether the person still exists[^geneweb-plugin-api]. It is read 25 entries
at a time from the newest until an entry older than the cursor, or of the
cursor's date past its count, is reached; one request is the usual case.
The history keeps everything since the tree was created, and a sync that
has not run for a long time reads more pages, not more records. Entries of
one second keep their order, the newest first, so the new entries of the
cursor's second are the first of it. The link (§5) starts the cursor at the
export's day, or at the newest entry it read when the export's name does
not give its day.

The new entries name the records to read, each key once:

- a person added, modified, merged, or whose image, occupation, notes,
  place or source changed, and an entry of a kind the plugin's
  `ModificationType` does not list: the person;
- a family added, modified, deleted, inverted or merged, its children's
  names changed or parents added: the families of the person it is listed
  under;
- a key that no longer exists (`exists` false): a deletion when a `person
  deleted` entry names it, otherwise the first half of a rename (§6.3); a
  key no identity holds is a person created on Geneanet or the second half.

Each person named is read with `API_EDIT_PERSON`, which takes the
person's index; each family with `API_EDIT_FAMILY`, through one of its
spouses, by the spouse's index and the family's, which the spouse's
`families` list. A
person whose identity has no index yet, or whose key the history names for
the first time, is first found by its key with `API_GRAPH_TREE_V2`: the
plugin resolves `IdentifierPerson{n, p, oc}` to the person, and every node
of the answer is a `PersonTree` with its index and key, so one request
records the indexes of the person's parents, spouses and children
too[^geneweb-plugin-api]. The export carries no index, so the first
synchronisation reads them this way, for the persons it reads only. A
person the plugin does not find by their key (an empty graph, or an
answer that is no graph, which the log describes by its structure) is not
read:
the review lists them by key, a replacement waits (§9.2), and applying
keeps the edit history's cursor before the oldest entry naming them, as for
a record left alone (§6.5), so that the next sync reads them again. The
review also says what the sync read: the date its edit history was read
back to, the number of new entries of the edit history and the media
history, and the persons and families read.

The edit history dates its entries with their offset
(`2026-01-01T10:00:00+01:00`) and its cursor keeps them in UTC; the media
history writes Geneanet's local time without an offset
(`2026-01-01 10:00:00`) and its cursor keeps it as written: across the
autumn's change of time, an entry of the repeated hour may look older than
the one before it and end the walk early, which the media collection that
follows (§10.1) makes up for. A `place modified`, `source modified` or `notes
modified` entry names no record: the persons of the tree that use that place
or source string are those of the last export and of the bases, whose
strings are compared again (§7.4). A deleted person is not read: its absence
is the change.

A record that the history names and whose `digest` equals its base's is
unchanged.

### 6.2.1 Which local records

The local changes are the persons and families the change history names
after `local_cursor`: as an entry's entity or subject, by a version it
stored, through a place or a source it wrote (their users), and the families
of every person named. Add the records whose base waits (§6.5) and the
persons and families created in OxidGene that Geneanet does not hold. With no
`local_cursor`, the first sync after a link, every linked record, those
deleted since the link included. A person of no name (`? ?`) Geneanet does
not hold is not listed: no key names them, and they are created with their
family. Neither is a family with a spouse kept in OxidGene only.

### 6.2.2 What is already known

A record is read for an entry of the history once. The synchronisation's own
writes appear in the history as the user's, and a change left alone holds
the cursor before it (§6.5), with every later entry: each person's identity
therefore keeps `read_until`, the date up to which the entries listed under
them, theirs and their families', are known. An entry known names nothing to
read, and the review does not count it. The date moves:

- once a sync has read a person, unless an entry of theirs is one of a
  record left alone, which is read again; for a person who is, with their
  families, as the base says, as soon as the review is ready, whether or not
  it is then applied;
- after a pass of writes, which read each record again after writing it
  (§9.1). The pass ends by reading the edit history back to its cursor, one
  request in the usual case, and knows the entries of each person it wrote,
  or whose family it wrote, when there are no more of them than it made
  writes. One more is someone else's change: the next sync reads the person.
  A family's write may give its spouses another `digest`: their bases take
  it, from the family read after the write, when their state is still the
  base's; a spouse whose state is not is left to the next sync.

A pass that sends media reads the media history before its first media
write and after its last. When it held nothing new before, and holds no more
entries now than the pass made media writes, its cursor moves past them, and
the next sync does not read the media collection (§10.1) for them.

A history that cannot be read then fails nothing: what was written is
written, and the next sync reads the records again.

### 6.3 Finding a record again

A key that no longer exists, and a key never seen, are the two halves of a
rename: Geneanet records a renamed person as modified under its new key. The
pair is matched by its index, when the base has not been rebuilt, and
otherwise by its place in the families of the base (same parents, same
spouses, same children) and its dates, offered to the reader when the match
is not unique. The same matching finds the local person of a remote one that
OxidGene merged or split.

Geneanet lists the rename under the new key alone, so the old key is among
the new entries only when an earlier change of it is; a key never seen
whose index is a base's is therefore paired with that base's key even when
the history does not name it.

### 6.4 Concurrency

The review takes time, during which either side may change.

- **Local**: the plan names the last `audit_entry` it read; applying it
  checks that the tree has no later entry for the records it writes, and
  otherwise recomputes those records' part of the plan and returns to the
  review with them marked.
- **Remote**: every person write carries the `digest` read with it;
  Geneanet refuses it when the person changed in between, answering
  `is_base_updated = false` with a warning, not an HTTP error[^geneweb-gnt].
  The person is read again, merged again, and returned to the review. A
  family carries no digest of its own: its write re-checks its spouses'
  digests, and OxidGene reads the family again just before writing it and
  compares it with the one the plan read.
- A base locked by another write answers `409`: the write waits and is
  retried once, then left pending.

### 6.5 Applying the review

Nothing is synchronised unless the reader chose it. A record of the review
is given one direction, to OxidGene or to Geneanet, or none:

- **None**, the default: the record stays as it is on both sides. Its base
  is kept, `waiting` and not `chosen`, or, for one created in OxidGene, its
  identity, so that the next sync lists it again; when Geneanet changed it,
  the edit history's cursor stops before the oldest entry naming it, which
  the next sync reads again.
- **To OxidGene** (`side` `geneanet`): the record is written to the tree
  from its agreed state (§7). Its base becomes Geneanet's state as read,
  with its `digest` and index.
- **To Geneanet** (`side` `oxidgene`): the same, and what OxidGene's state
  then has that Geneanet's does not is `chosen`: the writes of §9 send it.

A direction settles the conflicts of a record both sides hold, and only
those: what the other side alone changed is kept, never reverted. A record
created, deleted or merged on one side goes whole. A direction in which the
record has nothing to send is refused, as is a choice by line that leaves a
conflict without a side. A record changed alike on both sides is not listed,
and its base moves alone.

A change left in OxidGene's favour without being sent — the record went to
OxidGene, one line kept — stays `waiting`, and is asked again. A record
deleted in OxidGene and still on Geneanet keeps its base; one Geneanet
deleted and OxidGene kept loses its base and its identity's key, and is
created there again. A choice not sent yet, the writes being off, is shown
chosen at the next review, unless Geneanet changed the record since.

The media work alike (§10): a change from Geneanet is applied when ticked,
one left keeping the media history's cursor, and a medium is sent when
ticked. The change history cursor then takes the sync's own entry.

## 7. The canonical form

Both sides are compared in the GeneWeb model, cut down to what both
models hold and both sides say alike. `oxidgene-geneanet` defines it as
plain structures (`GwPerson`, `GwFamily`, `GwEvent`, `GwDate`…) with the
fields below, and projects onto it a record read from Geneanet and an
OxidGene record, which `oxidgene-service` hands it with what it links to
already read (names, events, place names, citations, notes, and every
other person it names as the reference their identity gives);
`oxidgene-service` applies a change of it back, through the same mappings
(`oxidgene_geneanet::sync::vocabulary`), so that a record written from the
canonical form projects back onto it. The mappings are those of an import
of a `.gw` file: a tree imported from Geneanet projects onto the remote
records. What only OxidGene can say is never sent, never compared and never
overwritten: tags, research items, place coordinates and hierarchy,
repositories, source records' own fields, citation quality, media links to
events, families and sources, DNA, name prefixes and suffixes, event
causes, ages and agencies, and everything the GeneWeb model has no field
for. What only GeneWeb can say is not compared either, and phase 3's
writes, which send the person read with only the changed fields replaced,
keep it: a title's holder name, a related parent's source, a witness's
note, an event's reason (which the plugin never sends), a date's `delta`.

### 7.1 Persons

| GeneWeb | OxidGene |
|---|---|
| `lastname`, `firstname`, `occ` | The primary name, its surname with its particle; `occ` is kept in the identity, never shown |
| `public_name`, `firstname_aliases`, `surname_aliases`, `aliases` | The other names, each a given name and a surname as an import makes them: the public name and the first-name aliases with the surname, the surname aliases with the first name, an alias whole as a given name; compared as a set |
| `qualifiers` | The nicknames, the primary name's and the bynames'; compared as a set |
| `sex` | Sex |
| `occupation` | The occupation facts that have a value and no date, place, note or citation, as an import makes them: one string, an import splitting GeneWeb's on its commas into one fact per profession (`oxidgene_core::occupation`), each with its first letter upper case. Their values joined by `, ` are the string compared, Geneanet's split and joined the same way, so that a string neither side changed never shows as a change and a profession never as an occupation event; applied, the string is split again, the facts there taking its professions in order, the missing created, the extra deleted |
| `titles` | Title facts: their value `title, fief, nth` and the period they were held |
| `access` | Whether the person is private: GeneWeb's private access is OxidGene's private privacy, its public and if-titles accesses both OxidGene's default, as an import makes them. `name_is_hidden` and `name_is_restricted` are worked out by the plugin for the reader, are not stored, and are not compared |
| `death_type` | Whether the person is known dead: dead, dead young, dead without a known date or of course dead, or a death, burial or cremation event; alive and not known both read as not known dead |
| `notes` | The person's notes (§7.5) |
| `psources` | The person's citations (§7.4) |
| `image` | The portrait (§10) |
| `pevents` | Individual events (§7.3). The plugin adds an empty birth to a person who has none, and an empty death to one not known alive: an empty birth or death is not compared |
| `rparents` | Adoptive, recognising, candidate and foster parents, which the service reads from OxidGene's adoptions, and godparents, the birth's witnesses an import marks `GODF` and `GODM`; compared as a set |

### 7.2 Families

| GeneWeb | OxidGene |
|---|---|
| `father`, `mother` | The spouses |
| `children` | The children, in order |
| `fevents` | Family events: marriage, engagement, banns, contract, licence, PACS, separation, divorce, annulment, no marriage, residence and the custom ones |
| `fsources`, `comment` | The family's citations and notes |

### 7.3 Events

An event is its type (one of the ~50 `PeventName` or 12 `FeventName`, or a
custom name in `event_perso`), date, place, reason, note, source string and
witnesses with their type and note. GeneWeb events carry no identity: an
event of the base is matched to an event of the new state by its type and
its rank among the events of that type, and then by date and place when
events of one type were added or removed. Events are compared in the order
of their types, those of one type in the order each side gives them.
Event types map one to one where both models have one, as an import maps
them; the others travel as custom events under a fixed English name
(`Probate`, `Christening`…), or the type's own name for an individual type
on a family and a family type on a person, and come back as the type they
left; an OxidGene `other` event travels under its description, and a
GeneWeb custom event comes to OxidGene as an `other` event of that
description. A witness's part maps to the relation an import records
(`Witness`, `GODP`, `Civil officer`…), a relation GeneWeb has no part for
reading as `other`.

Dates map field for field: the calendar (Gregorian, Julian, French
republican, Hebrew, Islamic), the precision (sure, about, maybe, before,
after, or, between), day, month and year, the second date of a range, and a
date in words. The plugin's read API keeps only the year of a range's second
date[^geneweb-plugin-api]; the saisie `Date` carries the whole second date
(`dmy2`), and is the one the synchronisation reads. OxidGene's calculated
and estimated dates read as `about`, an age without a date as no date, and
a date in words drops the parentheses OxidGene keeps around it. OxidGene has
no Islamic calendar: a remote Islamic date is not written to OxidGene, and
the review shows it to be settled by hand. A date, an event's type and a
witness's part are compared whole.

### 7.4 Places and sources

GeneWeb holds both as strings. A place is compared as its name, which an
import takes whole from GeneWeb's string; the tree's `place_format` is the
form a place written to Geneanet takes (phase 3). A citation list is
rendered as each citation's source title, followed by `, ` and its page
when it has one, joined by `; `: an import of a GeneWeb source string makes
one source titled by the whole string, without a page, which renders back
as it came. A changed string read from Geneanet becomes:

- the existing place or citations whose rendering it is, when there is one;
- otherwise a new place, read by the place dictionary, or a new source named
  by the string, which the review shows as such.

A string corrected or deleted on Geneanet exists nowhere there any more, so
a write leaves no source or place it made unused: when a sync is applied or
a tree linked, a source cited before the writes that no citation, note,
media link, repository or tag uses after them is deleted, and so is a place
an event named before them that no event, medium or tag names after them.
The old title of a corrected source and the place and source of an event
Geneanet deleted go that way. The sync's history entry keeps each one's
last state, from which a restore re-creates it. A source or a place the
tree held without using it before the writes stays.

### 7.5 Notes

A record with one note maps it to the GeneWeb note one to one. A record with
several renders them joined by a blank line; a change made to that text on
Geneanet is shown in the review against the local notes and is not split by
guesswork: the reader keeps either side's text (§8.2).

Notes compare in the form OxidGene stores them
([Data Model](data-model.md), Note): sanitized HTML whose line breaks are
newlines (`oxidgene_db::html::sanitize_note_html`). A GeneWeb note is
HTML-ish text whose lines end with a break tag, spelled `<br>`, `<br/>`,
`<br />` or `</br>` in any case, usually followed by the file's own
newline, with bare `&` in its URLs; an import stores it sanitized: each
break, with the newline beside it, one newline, `&` as `&amp;`, a no-break
space as `&nbsp;`, the tags a note keeps (links, emphasis…) kept and the
others unwrapped. Every note read from Geneanet — the export a link reads
and each record a sync reads, a person's, a family's and their events' —
is put in that form before it is compared, so that a note neither side
changed never shows as a change, and a base recorded in another form is
read again ([`FORMAT_VERSION`](#76-format) 2). The other way, a note
written to Geneanet (phase 3) goes back to GeneWeb's form: each newline a
`<br>` followed by a newline, the entities of the stored HTML kept, which
Geneanet displays as the characters they stand for.

### 7.6 Format

A record of the canonical form is stored as JSON in `geneanet_base.record`,
under `format_version` 3 (notes in their stored form, §7.5; the occupation string of every profession, §7.1), bumped
whenever a field appears or changes meaning; a base of another version
is not compared but read again. Every
field is written, an absent value as `null`; strings are trimmed, Windows
line breaks made plain, and an empty string is absent; the lists compared
as sets are sorted, and events ordered as §7.3 says. Another person is
named by their key (`n|p|oc`, the form of `geneanet_identity.remote_key`),
or by `#<index>` when GeneWeb does not name them (`?`).

## 8. Merge

### 8.1 Per record

For each record named by either side, with base B, local state L and remote
state R, each field and each list element is:

| B → L | B → R | Result |
|---|---|---|
| same | same | Nothing |
| changed | same | Sent to Geneanet |
| same | changed | Applied to OxidGene |
| changed | changed, equal to L | Nothing; the base takes the new value |
| changed | changed differently | **Conflict** |

A change is reported where it happened, at the deepest field both sides
still share. A list's elements are first matched to the base's (§7.3:
within a kind, by rank when both have as many, otherwise by content); the
elements the base does not have are then matched across the two sides by
content alone, equal or of the same date or place, so that two additions of
one type are two elements unless they look alike. A list whose order means
something, a family's children, also compares the order of the elements
all three have: moved on one side, it takes that side's order; moved
differently on both, the order is a conflict; an element added keeps its
place before the element that followed it. A record found on both sides
without a base, alike, only becomes the base.

A change inside an event — its date, place, note, source or witnesses —
carries the event it belongs to, so that the review names it.

Record-level cases:

- created on one side: created on the other, with its families as far as
  they are linked;
- deleted on one side and unchanged on the other: deleted on the other,
  shown in the review as a deletion to confirm;
- deleted on one side and changed on the other: **conflict** (keep and
  restore, or delete);
- two persons merged on Geneanet (`person merged`): proposed as the same
  merge in OxidGene ([Merge](ui-merge.md)), which the reader confirms or
  turns down (the remote merge is then a conflict to settle record by
  record); two persons merged in OxidGene: the merged person is written on
  Geneanet and the other deleted there.

### 8.2 Conflicts

A conflict is settled per field or per list element by keeping the
OxidGene value or the Geneanet value; a record can also be settled whole.
A record given no direction is left out of this sync and comes back at the
next (§6.5). Nothing is merged by guesswork, notably no two
texts.

### 8.3 Direction of a whole sync

The review can give one direction to every record it lists, which is how
the differences found at the link are settled at once.

## 9. Writing to Geneanet

### 9.1 Record by record (phase 3)

When `record_writes` is on, each person or family to write is sent with the
mode of §3 that matches the change, one request at a time. The records
written are those the user chose (`chosen`, §6.5), that Geneanet holds and
whose Geneanet state is not left to review (`remote_record`): a pass of writes
starts after **Apply** when the switch is on, and from the card's **Send
the waiting changes**, in the Geneanet window as a sync runs
(`POST …/geneanet/sync/writes`, `oxidgene-service`'s
`geneanet_sync::writes`). Families are deleted first, then persons and
families written, then persons deleted, as the website deletes a person
only once their families are gone. Each record goes through:

1. its index, when its identity has none (a link from an export, which
   carries no index, leaves them unknown): the graph of the person's key,
   or of a family's first spouse, whose other spouse's node names the
   family (§6.2); a record Geneanet does not find so waits. The indexes the
   graph shows of the person's relatives, and of their families, are kept
   too: the records written after need no graph of their own;
2. a read just before the write: a person whose `digest` is not the base's,
   or a family whose state is not the base's, changed on Geneanet since,
   and is left waiting for the next sync, which merges it — nothing is
   overwritten;
3. the write, sent again once when the base answers `409` (§6.4);
4. after a write Geneanet took, another read: the base takes Geneanet's
   state and `digest` as written, waiting still when it differs from
   OxidGene's — to be chosen again — and the person's identity the key and
   index it then has (a write may rename them). A deletion's base goes.

Every base is saved as its answer arrives: a pass interrupted keeps what
it wrote, and the next one goes on from the records still waiting. A person
write
sends the whole `Person` read at step 2 with the changed fields replaced;
links to other persons use `PersonLink` with the index of the linked person,
or `create_link = create` for a person created by the same sync. A write
succeeds when `ModificationStatus.is_base_updated` is true; the base and the
identity then take the written state and the index and key it reports.

The agreed record goes back onto the one read
(`oxidgene_geneanet::sync::outbound`), field by field, so that what GeneWeb
holds and the canonical form does not goes back as it came:

- a field whose canonical value is the agreed one is left as read; the
  others are replaced, a note in GeneWeb's form (§7.5);
- an event the agreed record still has is kept whole; an event whose
  content moved is patched onto the one of its type at its rank, keeping
  its reason and its witnesses' notes; an event the agreed record adds is
  built anew. The empty birth and death the plugin adds go back when the
  agreed record has none of their type;
- other names go back to GeneWeb's fields as §7.1 reads them: a name
  without surname as an alias, one of the person's surname as the public
  name it was or a first-name alias, one of the person's first name as a
  surname alias; a name of another first name and another surname, which
  GeneWeb has no field for, as an alias of the whole name;
- a title, a related parent or a witness the agreed record keeps goes back
  as read; a new one is built, the linked person by index;
- the death type says what the agreed record says: a person known dead
  whose type said alive or unknown becomes dead (at an unknown date when no
  death, burial or cremation is recorded), one no longer known dead becomes
  of unknown death; another type keeps its nuance (dead young, of course
  dead). Privacy writes the private access, or the if-titles access when
  it is lifted;
- a family goes back with its spouses as read, each with their `digest`;
  a change of spouse is no write of the family alone and waits, as does a
  record naming a person Geneanet does not hold yet.

The persons and families OxidGene created, which Geneanet does not hold
(identities without key, index nor base, not kept local), and which the user
chose, are created there as the website creates them, before the other writes of the pass
(`geneanet_sync::writes::create`): no mode creates a lone person.

- A child created in a family Geneanet holds is created in it with
  `API_ADD_CHILD_OK`, the family's index found on the other parent's node
  of the graph of one parent's key; this comes first, so that a family of
  the child's own, created after, links them.
- A person chosen whom only a new family relates to Geneanet brings that
  family, chosen or not, with its two spouses; its other new children are
  created only if chosen.
- A family created is created with `API_ADD_FAMILY_OK` through a spouse
  Geneanet holds, read just before and sent back as read; without one, with
  `API_ADD_PARENTS_OK` through a child Geneanet holds, linked with it;
  without either, with both spouses created (`index_person` `-1`). Its
  children Geneanet holds are linked with it; the new ones are then
  created in it as above.
- A person is created bare — names, sex, whether dead, privacy — and a
  family without its events. The family read after its creation (through
  the spouse it was created through, or the parent the child read names)
  gives each new person their index and key, which their identity takes,
  with a base waiting for their write whole; the family's identity takes
  its index and its base Geneanet's state. The persons, then the family, are
  then written as any waiting record, events, notes and sources included,
  the records naming a new person naming them by the key Geneanet gave.
  A held family a child was created in takes, as its base, the state read
  after, so that its own write does not mistake the child for a change of
  Geneanet's.
- A new person whom nothing Geneanet holds is a spouse, child or parent of
  waits, and so does a new family of one spouse: their identity says why
  (`geneanet_identity.refusal`).

A write Geneanet refuses leaves the record waiting with Geneanet's
reason (`geneanet_base.refusal`, its `base_warnings` in its own words);
one OxidGene cannot make yet keeps a reason of its own: a record naming a
person not on Geneanet, a family whose spouses changed, a person whose
families remain on Geneanet. The others go on. The status lists them
(`refused`), and the card shows them until a pass writes them.

### 9.2 Full push (phase 2)

Without record writes, and for a tree that has no Geneanet counterpart yet,
OxidGene writes the merged tree as a file that Geneanet's "Remplacer
l'arbre" takes[^geneanet-help-update] — the tree's GeneWeb export
([API Contract, GeneWeb export](api.md#geneweb-export)), read whole with
nothing left out for privacy, without the persons left out of the
synchronisation (`local_only`) — and sends it in the window, replacing the
account's only tree (§2), behind a confirmation that says what it puts at
risk. Geneanet keeps
the media and their links across a replacement, by the GeneWeb key the file
keeps for every person (observed 2026-12-25 on a fictitious tree, §12, V5):
the references keep their ids, boxes and transcripts, homonyms and accented
names included. The links of a person renamed since, whose key changed, are
kept too, attached to no one: Geneanet says so when the replacement ends and
lists them on its repair page (`my-tree/operations/repair`), where the user
chooses the new person. That page says it covers records, monuments and the
tree's root as well, which was not observed. What a `.gw` cannot hold may be
lost, and Geneanet restores a previous tree for Premium accounts only.
Geneanet announces a success even for a file it read no person in: the
number of persons it shows is what tells. Record-by-record writes (§9.1)
touch none of this.

While the record writes are off, the review's Apply does it all, and the
card offers it at any time. The interface leads the conversation
(`geneanet_settings/replacement.rs`): the requests on the tree's operations
are built there and run by the window, the rest is the server's.

1. **The review is applied**, when there is one. It goes on only when that
   leaves nothing of Geneanet's (the receipt's `can_replace`; what was kept
   from OxidGene's side in a conflict is settled, not left).
2. **Nothing of Geneanet's is lost.** A sync is run: its review must list
   nothing for OxidGene: no record changed on Geneanet, no rename, no media
   change, no person Geneanet did not find by their key. Otherwise the
   review shows, and the server refuses the file (`review_pending`).
3. **The Geneanet tree is kept.** The window asks for its export (`POST
   my-tree/operations/api/export`, `type` `tree`, `format` `geneweb`), whose
   answer gives a key, and reads `…/export/download/<key>` every 5 seconds:
   a page until the export is ready, then a ZIP archive holding the `.gw`.
   The archive is written as it is to `geneanet-backups/` in the data
   directory (`architecture.md` §8.3), then the file sent beside it;
   OxidGene deletes neither. A file that cannot be written ends the
   replacement.
4. **The file.** The server reads the backup again, refusing one it cannot,
   answers the `.gw`, how many persons it and the backup hold, and what the
   file could not hold, and marks the replacement pending
   (`geneanet_link.replaced_at`, §4); the review held goes.
5. **The confirmation** gives both numbers of persons and the backup's
   folder. Declined, or when sending fails, the mark is taken back and
   nothing was replaced.
6. **Sending.** On `my-tree/operations/update`, a script gives the file to
   the page's own form, mode `replace`, with the option that rewrites the
   capitals of the given names off: Geneanet turns it on by default. The
   form uploads the file as it does for the user. A page that shows the end
   of an earlier replacement has no form: it is loaded once more.
7. **Waiting.** The same page holds the element `progress-step-10` while
   Geneanet rebuilds the tree, whatever the language; it is read every 5
   seconds, for an hour at most.
8. **The link after the replacement.** The replacement rebuilds the base
   on Geneanet: its indexes change, and its history holds the replacement's
   own entries. The tree is linked again to a fresh export (§5), read as in
   step 3: the same base (otherwise `wrong_tree`), the same
   matching — the recorded keys first, a person created in OxidGene since by
   their name, years and parents under the key the file gave them. When
   every person of either side has theirs on the other, which is what says
   that the replacement is whole, it is confirmed at once; otherwise the
   matching shows. The
   confirmation first drops the synchronisation's state as an unlink does,
   and the whole base: the replaced tree agrees on nothing the old base
   says. Every pair then takes the export's record as its base, the
   identities their key with no index, and the link the newest entry of
   each history as its cursors and no change history cursor, `replaced_at`
   cleared. What Geneanet changed when it read the file shows at the first
   sync as OxidGene's change, to send again.
9. **The documents without their person**, which
   `my-tree/operations/api/repair/get-broken-links` lists, are counted for
   the user, who is offered Geneanet's repair page.

Interrupted after step 6 — the window closed, OxidGene quit, no answer in
time —, the tree syncs no more (`replacement_pending`). Its card offers to
finish, which goes on from step 7; to link again to an export the user
downloaded; Geneanet's page, to send the file kept themselves should
Geneanet's form change; and to cancel, which clears `replaced_at`.

## 10. Media

### 10.1 Reading

The media history says which persons' media changed; the media collection of
[Geneanet Media Import §4](geneanet-media-import.md), whose cost is a few
requests for a whole account, is then run again and compared with the
identities: new deposits and pages, new, moved and removed references and
boxes, and changed transcripts. The page tells each read it made, which the
section counts. A collection that fails, or reads nothing more for a minute,
is asked again after 1, 3, 9 and 27 seconds, and goes on from what the page
already read; the application keeps these pauses, not the page (§2, pace).
Past the last, the sync ends, nothing being written. The log gives the reason
of a read that failed, without the deposits' numbers.

### 10.2 Applying in OxidGene

A new medium is fetched through the window as the import fetches it, and
kept as Geneanet's rendition of each page (the import's `renditions`
answer, [Import §9.3.1](ui-import.md)): a sync has no data archive to read
originals from. It is joined onto the tree's persons by the keys their
identities hold; links, vignettes and transcripts follow the import's
rules. A reference new on a known page becomes a link of the medium (and
the box drawn round the person); a reference gone removes its link or box
unless another reference holds it; a reference naming another person moves
its link; a box redrawn moves its vignette; a transcript changed replaces
the note the import wrote of it. Each of these is applied when the reader
ticked it.

A photograph may identify somebody outside the Geneanet tree, by a name
without a key. Unless the link's `outside_tree` is set (§11.1), those
identifications are left out of a new medium, and a medium with no other is
not listed. When it is set, each becomes the tree's person of that name
already outside the tree, or a new one without family, kept in OxidGene
only (`local_only`).

### 10.3 Writing to Geneanet (phase 3)

The media are written in the same pass as the records (§9.1), after them:
a person the pass created has a key by then. What is written is what the
tree and what Geneanet holds (§4) differ by, computed again after each
write, whose result is saved as its answer arrives: an interrupted pass
goes on where it stopped.

The review lists the media with the records they are about: under each
person a medium is linked to, by one of their events or not, or shows in a
box, and under the family whose event it is linked to, with that event. A
medium of several records is one medium: ticked under one, it is ticked
under all, and sent once. Ticking a medium is apart from the direction given
to the record (§6.5): sending a person does not send their media. A change
made on Geneanet (§10.1) is listed the same way, under the persons it is
about.

- a medium Geneanet does not hold, showing a person it holds: uploaded as
  a new deposit, its pages in order, only once the user chose it. Geneanet
  takes JPEG, PNG, GIF and PDF and answers `400` to anything else: a page of
  another format, JPEG XL, TIFF or WebP, is sent as a JPEG, or as a PNG when
  it has transparent pixels, and stays as it is in OxidGene. It also
  refuses a long title (81 characters observed refused, 2026-12-25; 70 the
  longest seen there): one over 70 characters is sent without its middle,
  cut between words, its end whole, which holds an act's number and view. Its
  `deposit[type]` is the one of its document category ([Geneanet Media
  Import](geneanet-media-import.md), Media classification), `etat_civil` for
  a parish register, which Geneanet has no type for, and `autres` for a
  medium of no category. The
  review lists these media, whether or not the switch of §11.1 is on, none
  ticked: some may not be shared, an archive's image under a licence that
  forbids it. Those left out are listed again at the next sync. Once the
  deposit is made, its links and boxes follow;
- of a medium Geneanet holds, the changes below are sent once the user
  ticked the medium, which the review lists with how many there are;
- a link added or removed on a medium Geneanet holds: `POST` or `DELETE`
  of the reference of its view, a vignette with its box. A person has one
  reference on a page, for their link and their box alike; a box given to
  another person is the removal of one reference and the creation of
  another. A reference whose base names no person, as an import leaves it,
  names the person of its link or box in the tree;
- a box moved by more than one percent of the page: removed, then drawn
  again;
- a transcript Geneanet holds, changed or deleted in OxidGene: `POST` of
  the view's transcript, the note's text without its formatting. A note
  written in OxidGene on a page without a transcript stays there, and so
  does a confidential one;
- a medium deleted locally: its deposit deleted, after the review's
  confirmation: the review lists the deposit, and only a deletion the user
  confirms there is sent; the others are asked again at the next sync.

Every deposit OxidGene creates is private from its upload
(`deposit[private]`): without it Geneanet publishes the medium at once.
Making it public is the user's choice, on Geneanet. An upload answered as
public is made private at once.

A removal answered `404` is done: what it removes is gone already. A write
Geneanet refuses is sent up to three times in a pass, after the others, as
a deposit just made may not answer yet, then waits for the next pass; an
upload is sent once, since a second one would make a second deposit, and
one refused is listed with the records left waiting (§9.1), with what
Geneanet answered when its answer says why. A `401` or a
network failure ends the pass.

What Geneanet holds outlives the local record: the identity of a medium or
a link goes with its deletion, so the deposits and references the tree
holds are also recorded where no deletion of a local record removes them.
A deposit or reference recorded so, whose identity is gone, was deleted in
OxidGene: it is removed on Geneanet, never offered as a new medium or link.

Observed on the website (2026-12-21 and 2026-12-22, §12 V6), on `www.geneanet.org` with
the window's session:

| Change | Request | Answer |
|---|---|---|
| Upload | `POST /media/api/deposits`, a multipart form: `deposit[type]` (`autres` from a person's form; one of the media manager's list), `deposit[username]` (the account; not required), `deposit[private]` (`1`; absent, the deposit is public), `deposit[title]`, `deposit[views][<n>][uploadedFile]` (the file of each page, from 0) | `201`, the deposit: `id`, `slug`, `title` (the file's name), `type`, `private`, `views[]` (`id`, `page`, `files`), `date_create` |
| Link to a person | `POST /media/api/deposits/<deposit>/views/<view>/references`, a form: `reference[firstname]`, `reference[lastname]`, `reference[geneweb][ref]` (the person's key `n\|p\|oc`), `reference[geneweb][public]` | `201`, the reference: `id`, names, `reference_extra_geneweb{id, ref, link_tree}` |
| Link with a box | The same, with `reference[face][position][x1]`, `[y1]`, `[x2]`, `[y2]` (whole percentages of the page, rounded up) and `reference[face][image]=regenerate` | `201`, the reference with its `face` |
| Box a reference without one | `PATCH …/references/<reference id>`, the same `reference[face]` fields | `200` |
| Remove a box | `PATCH …/references/<reference id>`, `reference[face]` empty | `200` |
| Move a box | Its removal, then the new box: a `PATCH` of a boxed reference answers `200` with the new box and keeps the old one | |
| Unlink | `DELETE /media/api/deposits/<deposit>/views/<view>/references/<key, percent-encoded>`, or the reference's id in place of the key | `204` |
| Transcript | `POST /media/api/deposits/<deposit>/views/<view>/transcripts`, a form: `transcript[content]`; each write is a new transcript, an empty one clears the text | `200`, `id` and `content` (absent once cleared) |
| Make private | `PUT /media/api/deposits/<deposit>`, a form: `deposit[title]`, `deposit[type]`, `deposit[private]=1` | `200` |
| Delete | `DELETE /media/api/deposits/<deposit>` | `204` |

The website uploads a medium added in a person's form when the form is
saved, after the person's own write, and links it then; the person's
`Person` carries no medium. A read just after a write may still answer the
state before it, a `404` for a new private deposit included: what a write
did is read from its own answer. A private deposit takes references, boxes
and transcripts as a public one does, and answers anyone else `403`.

Geneanet links media to persons only. A medium linked to an event is linked
there to the event's person, or to both spouses for a family's event, each
once whatever the number of links that name them; the references of a link
go with it. A local link of a medium to a family or a source stays local.

### 10.4 Indexed records

The media history's links to Geneanet's indexed registers, transcriptions
and monuments are listed in the review for information. The attachment of an
event to its register is the roadmap's separate item.

## 11. Settings, history and privacy

### 11.1 Settings

The Geneanet section of the tree's settings links and unlinks the tree,
starts a sync, and holds two switches: the record writes, off by default,
beside Geneanet's article 4 quoted in the user's language, and the import of
the persons identified outside the tree (`outside_tree`), off by default and
kept by a new link.

The status reads what the user chose alone: opening the settings costs
nothing by the size of the tree or by what waits unchosen, and a pass of
writes reads the chosen media only. The task that writes belongs to the
section, not to the review it started from, which its receipt replaces.

### 11.2 Privacy

Nothing leaves the user's machine but the requests of the window, which
carry the user's own data to their own account. The window has a web
profile of its own, `geneanet-webview/` in the user's private state
directory (`architecture.md` §8.3), which keeps the sign-in between two
runs of OxidGene as a browser does, until Geneanet ends the session or the
user signs out: **Sign out of Geneanet** and Unlink delete the profile, and
so does a conversation Geneanet refused as signed out (a password changed,
an account deleted) or that found another account's tree, so that the next
one asks to sign in. OxidGene reads no cookie of
it and never receives the password. A link or a sync over, the window is
hidden rather than closed: the next one
takes the same window, which checks hidden on the media manager whether it
is still signed in, and shows itself only to sign in again; once on the
tree it is the status panel as a new window is. The panel covers every page
the window goes to from then on, from the start of its loading. The window
goes when OxidGene quits, on Unlink, when the user closes it, and when the
import opens its own window; never on a delay, however long OxidGene stays
open between two syncs. Shown as a browser on the page where Geneanet
replaces the tree (§9.2), it goes when the user closes it, and the next
link takes it.
Logs name no person, key, base or Geneanet identifier (`cross-cutting.md`).

### 11.3 History

A sync's local writes are recorded in the change history under the `import`
category with the `geneanet sync` source (one entry per sync, action
`import`, about the tree, `details.format` `geneanet_sync`, storing the prior
state of every person it changes; a person merge it makes records its own
entry), so that the [Person
History](ui-person-history.md) shows which state came from Geneanet and a
restore can undo it. A pass of writes (§9.1) that wrote anything records,
in the tree's history, one entry of what it sent to Geneanet: action
`export`, about the tree, category `export`, `details.format`
`geneanet_sync` and `details.count` the records Geneanet took. The writes
change nothing in the tree, so the entry stores no version.

## 12. Verifications before each phase

Observations still needed, each from a capture of the website doing the same
thing, on the user's own tree:

| | Question | Needed by |
|---|---|---|
| V1 | Does `index.php` honour `input=json` and `output=json`? **No** for `output` (2026-12-07): protobuf | Done |
| V2 | The `edit_person_ok` request and its answer, accepted and refused on a stale digest: **observed** (2026-12-21, §3) | Done |
| V3 | Reading and writing a family; adding a child and parents; deleting: **observed** (2026-12-21, §3) | Done |
| V4 | How a key is resolved to an index without the person's page: `API_GRAPH_TREE_V2` by `IdentifierPerson{n, p, oc}` (§6.2); `iz` is the Sosa reference, not the record (2026-12-07) | Done |
| V5 | "Remplacer l'arbre" with a `.gw` OxidGene wrote, the same keys, a person renamed and a homonym added: **observed** (2026-12-25, on a test account with a fictitious tree, §9.2): the occurrences, media links, boxes and transcripts are kept, the renamed person's links wait on the repair page; the page is `my-tree/operations/update`. **Still open:** the links to Geneanet's indexed archives, and what the history shows | Phase 2, partly done |
| V6 | The website's upload of a new deposit, and the deletion of a reference and of a deposit; its boxes, transcripts and privacy: **observed** (2026-12-21 and 2026-12-22, §10.3) | Done |
| V7 | Does the edit history show the user's own writes made through the API, and under which editor? **Yes**, as ordinary entries of the owner (2026-12-21) | Done |
| V8 | The first path segment of the media history: `/my-tree/`, as the edit history's (2026-12-07) | Done |
| V9 | Does the proxy answer `API_ALL_PERSONS` (every person with its key and index, paged) and `API_LAST_MODIFIED_PERSONS` (a date range)? Either would save requests at the first synchronisation; §6.2 does without them | Phase 1 |
| V10 | The `arbre` names of `API_EDIT_FAMILY`, `API_EDIT_FAMILY_REQUEST` and `API_GET_CONFIG`: `edit_family_request` and `edit_family` **observed** (2026-12-07, §3); `get_config`, never called by the forms observed, and whether `API_GRAPH_TREE_V2` resolves a key folded as `oxidgene-geneanet` folds it, **still open** | Partly done; the rest before a release |
| V11 | Where `graph_v2` answers are converted to text (whole UTF-8, every byte over 127 doubled, 2026-12-15): the proxy, for which requests, and whether the website's own calls are; whether `edit_person` and `edit_family` answers are too. The website reads every saisie answer as text, one character per byte (2026-12-21) | Phase 1, open: worked around by reading the answer back |

## 13. Delivery phases

| Phase | Delivers |
|---|---|
| 0 | A Geneanet import records each person's GeneWeb key and its media identities, and a `.gw` file import each person's key; the three tables of §4. The index is not in a `.gw`: the first sync reads it (§6.2) |
| 1 | Linking (§5), by the settings or by a Geneanet import, from the export's day; reading both histories and the changed records, the merge, the review and conflicts, and applying Geneanet's changes to OxidGene; local changes are listed as waiting for a push |
| 2 | The full push (§9.2) and the re-link after a replacement |
| 3 | Record-by-record writes of persons, families and media (§9.1, §10.3), behind the setting of §11.1 |

## 14. Tests

- The merge and the projection have unit tests on fictitious records: every
  row of §8.1, renames, merges, event matching, dates in every calendar and
  precision, place and source strings.
- The protobuf or JSON messages are tested against payloads built from the
  public `.proto`, never captured from a real tree.
- The REST and GraphQL operations the review uses are tested on both
  surfaces, on a fake remote that the tests feed with fictitious history and
  records.
- No test reaches Geneanet. A manual check against a test account, before a
  release, runs the verifications of §12 again.

[^geneweb-plugin-api]: `geneanet/geneweb-plugin-api`, branch `gnt`: `src/assets/api_saisie_write.proto` (messages `Person`, `Family`, `ModificationStatus`), `src/assets/api.proto` (`HistoryEntry`, `ModificationType`), `src/assets/api_saisie_read.proto` (`GraphTreeParams`, `IdentifierPerson`, `PersonTree`), `src/plugin_api.ml` (modes and access levels), `src/api.ml` (`API_HISTORY`), `src/api_saisie_read.ml` (`print_from_identifier_person`, `indexz`).
[^geneweb-gnt]: `geneweb/geneweb`, branch `gnt`: `lib/update.ml` (digest check and the "the base has changed" warning), `lib/history.ml` (history records), `lib/gwdb-legacy/gwdb_driver.ml` (indexes kept on deletion).
[^geneanet-cgu]: Geneanet CGU, article 4 "Utilisation du Site" and articles 8.1 and 13 (November 2023).
[^geneanet-help-update]: Geneanet help, "Comment mettre à jour mon arbre à partir de mon logiciel": "Remplacer l'arbre" is the recommended option, and photos and linked documents are kept.
