---
type: "Data Model Specification"
title: "Data Model"
description: "Canonical domain entities, enums, and relationship model used by OxidGene services and UI."
tags: [oxidgene, specification, data-model, domain]
generated: { by: human:maintainer, at: 2026-12-29T13:07:43Z }
---


# Data Model

> Part of the [OxidGene Specifications](index.md).
> See also: [Architecture](architecture.md) · [API Contract](api.md)

Source of truth in code: `crates/oxidgene-core/src/types/` (domain structs), `crates/oxidgene-core/src/enums.rs` (enums), `crates/oxidgene-db/src/entities/` (SeaORM entities), `crates/oxidgene-db/src/migration/m20250101_000001_initial.rs` and the migrations after it (the schema).

The initial migration creates every current table, index, the person
search's tables, and background-job trace context; a schema change is a new
migration after it, which upgrades existing databases in place and keeps
their data ([Architecture §9](architecture.md#9-project-structure)). A SQLite
file says which schema it holds — `schema_meta` holds, under the key
`schema_digest`, the digest of the schema its last migration left — and one
whose schema this version does not know is refused rather than opened
([Architecture §8.4](architecture.md#84-desktop-database-safety)).
`schema_meta` exists on SQLite only: a PostgreSQL schema is the migrator's
alone.
Runtime projection versioning remains independent of the migrations (see
§4.1).

---

## 1. Entities

### Tree

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `name` | String | Required |
| `description` | String? | Optional |
| `default_privacy` | TreeDefaultPrivacy | Tree-wide privacy of the records that have not chosen (`Public` by default), enforced by [Privacy §3](privacy.md#3-record-privacy) |
| `sosa_root_person_id` | UUID v7? | FK → Person (`SET NULL`) — SOSA 1 root for Sosa-Stradonitz numbering, set in [Settings](ui-settings.md) §7 |
| `self_person_id` | UUID v7? | FK → Person (`SET NULL`) — person representing the current user, used for the blue pedigree badge and as the default GEDCOM submitter, set in [Settings](ui-settings.md) §7 |
| `submitter_name` | String? | Who the tree's GEDCOM exports say they are from (`SUBM.NAME`); when unset, the "Who am I?" person's name, else `Not Provided`. Set in [Settings](ui-settings.md) §10 |
| `submitter_email` | String? | The submitter's email (`SUBM.EMAIL`), written only when set |
| `submitter_address` | Text? | The submitter's postal address over several lines (`SUBM.ADDR`), written only when set |
| `anomaly_thresholds` | Text? | The thresholds of the anomaly rules ([Tools §3.3](ui-tools.md)), as the JSON of `AnomalyThresholds`: seventeen whole numbers named as in the domain type. `NULL` while they are the defaults, so a tree that never changed them follows the defaults of every later version; a threshold the JSON leaves out reads as its default. Set in [Settings](ui-settings.md) §8b, versioned with the tree's other settings |
| `trusted_media_hosts` | Text? | The hosts whose pictures the tree's readers load without being asked ([Cross-cutting §7.2](cross-cutting.md#72-remote-media)), as a JSON array of host names: lowercase, sorted, each once, at most 256. `NULL` for none. Gains the host of an address somebody who may edit the tree adds themselves; never read from an import, a GEDZIP or a duplicated tree, never written to an export. Set in [Settings](ui-settings.md) §8, versioned with the tree's other settings |
| `created_at` | DateTime | Creation time. Native OxidGene records use the current time; a Geneanet import preserves the deposit's `date_create` when it is valid |
| `updated_at` | DateTime | Auto |
| `deleted_at` | DateTime? | Set when the tree is deleted: the queue of the background purge, which removes the tree with everything it holds (§4.5). Every read leaves such a tree out. The only record that is not deleted at once |

Displayed in: [Homepage](ui-home.md) (tree cards) · [Settings](ui-settings.md) (tree & roots section)

### Integrity constraints

The rules below are held by the schema itself, so that no code path — a
service, an import, a merge, a restore, a hand edit of the file — can store a
row that breaks them. Each write path produces valid rows before the
database sees them; the constraint is what stays true when one does not.

| Rule | Constraint |
|---|---|
| A record attached to other records names the right number of them: an event at most one owner, a note, a citation and a media link exactly one, a person at most one portrait | `CHECK` on `event` (`ck_event_owner`, `ck_event_related_family`), `note` (`ck_note_owner`), `citation` (`ck_citation_owner`), `media_link` (`ck_media_link_target`), `person` (`ck_person_portrait`), `record_tag` and `geneanet_identity` (`ck_geneanet_identity_record`); each table's section says which columns |
| A row names records of its own tree only | Every table attached to a record carries `tree_id`, and its foreign keys are composite: `(person_id, tree_id)` references `person (id, tree_id)`, and likewise for families, events, sources, repositories, media, media links, identification boxes, places, notes, citations, tags, family memberships and access scopes, each of which is unique on `(tree_id, id)`. It holds for `person_name`, `family_spouse`, `family_child`, `event_witness`, `event_spouse_age`, `citation`, `source_repository`, `media_link`, `vignette`, `access_scope_person`, for the owner columns of `event`, `note` and `record_tag`, and for the record columns of `geneanet_identity`. A `NULL` column is not checked, so an optional owner stays optional. The two `SET NULL` references of an event, its place and its related family, stay single-column: SQLite could only null the tree with them |
| A pointer names a row that exists | Foreign keys on `tree.sosa_root_person_id` and `self_person_id` (`SET NULL`), `tree.visitor_scope_id` (no action), `person.portrait_media_id` and `portrait_vignette_id` (`SET NULL`), `media.parent_media_id` (cascade), `media.place_id` (`SET NULL`), `note.media_id` (cascade) and `tree_membership.self_person_id` (`SET NULL`). The first five name a table created after their own: SQLite declares them in `CREATE TABLE`, which accepts a forward reference, and PostgreSQL adds them once every table exists |
| A deletion leaves nothing behind | Every row naming a record is deleted with it or stops naming it, by the foreign keys' actions or by the deletion itself, in its transaction — see [Deletion](#deletion) |
| A person is a spouse, and a child, of a family once | Unique `(family_id, person_id)` on `family_spouse` and on `family_child` |
| A person witnesses an event once per relation | Unique `(event_id, person_id, COALESCE(relation, ''))` on `event_witness` |
| A person has at most one primary name | Unique `(person_id)` on `person_name` where `is_primary` |
| An enumerated column holds one of its enum's values | `CHECK … IN (…)` on every column stored from an enum of §2, on `media.document_category`, `privacy_exclusion.kind`, `record_version.record_type`, `geneanet_base.kind` and `audit_entry`'s `category`, `action`, `entity`, `subject` and `author_kind`, beside the access columns of §6. The migration writes each list from the Rust enum itself, so the two cannot differ |

The columns of the job, mail, notification and access-log tables that hold
a kind or a status are written from enums too and carry no `CHECK` yet.

A write that would break a rule is refused before it reaches the database
where the request alone says so — a note attached to two records is a
`validation_error`, a person added twice to a family a `conflict` — and an
import corrects its rows instead of failing: it keeps the first of a
repeated link, the most specific owner of a row naming several (the event,
then the person, the family and the others), demotes a second primary name,
leaves out a row attached to nothing, and reports each correction as one
import warning with its count ([API Contract §4](api.md#4-gedcom-compatibility-reference)).

### Deletion

A record inside a tree is deleted for real: its row goes, and with it, in
the same transaction, every row that is its alone, so that no row is left
naming it — a `PRAGMA foreign_key_check` after any deletion finds nothing.
What the user may want back is kept by the [change history](#5-change-history)
instead: the deletion's audit entry stores the record's last state, with
what hung off it — its tags, media links, portrait, identification boxes,
distinct-person confirmations and kept GEDCOM — the version a restore
re-creates it from under its ID (§5.2, §5.3). A tree is
the exception: deleting one flags it (`tree.deleted_at`), and a background
purge removes it with everything it holds (§4.5).

Most dependent rows go through the schema's `ON DELETE CASCADE`, whatever
code path deletes their owner; the others are written by the deletion itself,
before the record's row goes. Per record deleted:

| Deleted | Goes with it | Stays, no longer naming it |
|---|---|---|
| Person | Their names; their own events, each with what goes with an event; the witness rows naming them on others' events; their spouse and child links, a spouse link with the spouses' ages kept by that membership; the notes and citations about them; their media links and tags; their distinct-person confirmations; their projections — `person_denorm`, `sosa_ancestor`, `person_visibility`, `excluded_person`, `access_scope_person`, `person_search` with its words — by cascade, and their kept GEDCOM, written by the deletion | The identification boxes showing them, or standing as evidence for one of their events: the region stays on its page and loses that attribution, written by the deletion (the foreign keys refuse a deletion that did not). The tree's SOSA root and "self", a member's "Who am I?" (`SET NULL`). Their families: a family left with no spouse and no child stays, with its own events, notes and citations, as the family of nobody a restore may link the person back to. A sharing exclusion or an access scope rooted at them keeps its root by ID and covers nobody until a restore brings the person back ([Privacy §6.5](privacy.md#65-kept-in-sync), [Authorization §6.5](authorization.md#65-access-scopes)) |
| Family | Its spouse and child links, with the spouses' ages; its own events, each with what goes with an event; the notes and citations about it; its media links and tags; its kept GEDCOM, written by the deletion | Its members. An individual event naming it as its related family (`SET NULL`). The identification boxes standing as evidence for one of its events, as for a person's |
| Event | Its witnesses, spouses' ages, notes, citations, media links and tags | The identification boxes standing as evidence for it, as for a person's |
| Source | The citations of it, its notes, media links, repository links and tags; its kept GEDCOM, written by the deletion | — |
| Repository | Its links to the sources it held, its notes and tags; its kept GEDCOM, written by the deletion | The sources it held |
| Note, citation | Their tags | — |
| Place | Its tags | The events and media at it (`SET NULL`) |
| Media | Its pages, links, identification boxes, notes and tags; its kept GEDCOM, written by the deletion; the stored files no other medium of the tree uses, and the crops of its boxes, once the deletion commits ([Architecture §4.2](architecture.md#42-stored-crops)) | Portraits naming it or one of its boxes (`SET NULL`) |

A person, a family, a medium or page, a media link and an identification box
also take their [Geneanet identities](#geneanet-synchronisation) with them,
by cascade — and so do the links and boxes that go with a person or a
medium.

Four references name a row by ID without a foreign key, by design, and are
read knowing it may be gone: the change history's (`audit_entry.entity_id`
and `subject_id`, `record_version.record_id`), which has to outlive what it
records; the root of a sharing exclusion (`privacy_exclusion.person_id`);
the root an access scope's definition names; and the Geneanet
synchronisation's (`geneanet_base.entity_id`, `geneanet_link.local_cursor`),
whose base outlives the record so that a sync knows to delete it on
Geneanet. A notification names its subject by ID likewise (§6.11).

A deletion versions, beside the record deleted, every record whose state it
changes (§5.2): a person's relatives, whose unions and parent families no
longer list them, and the owners of the events they witnessed; a family's
members and the owners of the events naming it; the records citing a source;
the sources held at a repository; the tree's settings when the person
deleted was its SOSA root or its "self".

### Person

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `sex` | Sex | Enum |
| `privacy` | Privacy | Enum — per-person privacy override (default `Default`) |
| `portrait_media_id` | UUID v7? | FK → Media (`SET NULL`) — the media representing the person, when their portrait is a whole media (see [Media](#media), "Which image represents a person") |
| `portrait_vignette_id` | UUID v7? | FK → Vignette (`SET NULL`) — the vignette representing the person, when their portrait is a crop; never set together with `portrait_media_id` (`CHECK`) |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Displayed in: [Tree View](ui-genealogy-tree.md) (person cards) · [Person Edit Modal](ui-person-edit-modal.md) (edit form)

### PersonDistinct

Two same-named persons the user has confirmed to be different people. Without
it, a father and a son bearing one name would be offered to each other as
homonyms after every edit of either.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `person_id` | UUID v7 | FK → Person (cascade) — the lower ID of the pair |
| `other_person_id` | UUID v7 | FK → Person (cascade) — the higher ID of the pair |
| `created_at` | DateTime | Auto |

One row per unordered pair, stored lower ID first, unique on
`(person_id, other_person_id)`. Confirming a pair versions nobody, but each
person's stored states keep the persons they were confirmed different from,
so that the restore of one deleted brings the pair back (§5.3). The confirmation is tree data rather than
genealogy: it is not exported to GEDCOM, so a duplicated tree starts without
it.

Homonyms are the persons whose primary surname and primary given names fold
([Cross-cutting Rules §3.6](cross-cutting.md)) to the same values — the normalized columns of
`person_search` (§4.3) — less the pairs recorded here. A person missing
either half of that name has none.

### Person merge

Merging keeps one person and deletes the other, the duplicate, after moving
everything it carried onto the kept person:

| Data | Rule |
|---|---|
| Sex | The duplicate's when the user chose it; otherwise the kept person's, unless it is `Unknown` and the duplicate's is not |
| Portrait | The kept person's, unless they have none |
| Privacy | The kept person's |
| Names | The kept person's primary name stays primary; the duplicate's names become secondary names after theirs, except a name identical in every piece to one the kept person bears — ignoring case, not accents — which is dropped. When the kept person has no name at all, the duplicate's primary stays primary. When the user chose the duplicate's surname, given names or both, the primary name becomes that composition — an existing name promoted, or a new one — and the former primary stays secondary |
| Events, notes, citations, identification boxes | Re-pointed; the own events of either person the user left out are deleted first. Nothing else is deduplicated |
| Family links | Re-pointed; a link to a family the kept person is already a spouse (or a child) of is dropped instead of doubled |
| Witness links | Re-pointed; dropped when the kept person already witnesses that event or the event is now their own |
| Media links | Re-pointed; dropped when the kept person is already linked to that media |
| Tags | The duplicate's tags move to the kept person; a tag both carry stays once |
| Tree SOSA root, "self" person, and members' "Who am I?" | Follow the duplicate onto the kept person |
| Distinct confirmations | The duplicate's move to the kept person — whoever differs from one differs from the other — and the pair joining the two is dropped |
| Kept GEDCOM | The duplicate's rows move to the kept person (see [GedcomKept](#gedcomkept)) |
| Geneanet identities | The duplicate's move to the kept person, who then holds both until a sync writes the merge to Geneanet; a media link dropped because the kept person already has one to that medium gives its identities to that link (see [Geneanet synchronisation](#geneanet-synchronisation)) |

A merge is refused when both are the same person, when they are spouses of the
same family, or when one is an ancestor of the other: each would leave somebody
married to, or descended from, themselves. It runs in one transaction with the
projection refresh of both persons' relatives.

### PersonName

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `person_id` | UUID v7 | FK → Person |
| `name_type` | NameType | Enum |
| `given_names` | String? | GEDCOM `GIVN`. Multiple given names stay in one string (`<given name 1> <given name 2>`) rather than becoming separate names |
| `surname` | String? | GEDCOM `SURN` — the surname **root**, particle excluded ("Cruz") |
| `surname_prefix` | String? | GEDCOM `SPFX` — the surname particle ("de la", "van der") |
| `prefix` | String? | GEDCOM `NPFX` — title of address ("Dr.", "Rév. Père") |
| `suffix` | String? | GEDCOM `NSFX` — generational ordinal or epithet ("Jr.", "III") |
| `nickname` | String? | GEDCOM `NICK` |
| `is_primary` | bool | Default true. At most one name of a person is primary (partial unique index): creating a primary name, or making one primary, turns the person's previous primary name into a secondary one in the same write |
| `sort_order` | i32 | Display order among a person's secondary names; the primary name always comes first |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

**One row = one complete name the person bore**, not one name *piece*. The pieces
only mean anything relative to each other, which is why a birth name and a
married name are two rows rather than shared columns: splitting `given_names`
into its own table would lose which given names go with which surname.

**Particles are derived, not typed.** The UI keeps a single "surname" field and
calls `oxidgene_core::types::split_surname_particle` on save, showing the
detected split with a **Modifier** button beside it. Detection is a guess over a
fixed word list, so the override is part of the contract, not a nicety: someone
actually surnamed "Le", or a "Da Silva" that should file under D, clears the
particle to opt out, and an unusual particle can be declared by hand. The
override can only *cut* the single field, never add to it (`split_surname_at_head`):
the field's text is the complete surname, so a particle absent from it is
reported rather than applied — accepting it would inject a word the user never
typed, and clearing the particle afterwards could not remove it. GEDCOM import
uses the looser `split_surname_with`, since a file may legitimately state
`2 SPFX de la` beside a bare `2 SURN Cruz`. A stored particle that
detection disagrees with pins the override on load, so saving an unrelated field
never silently re-splits it. The per-name editor, already a multi-field form,
exposes `surname_prefix` as its own input instead. GEDCOM/GeneWeb import does the
same when the file carries no `SPFX`. Display always rejoins the two parts
(`PersonName::full_surname`), so a name entered as "de la Cruz" still reads
"de la Cruz" — only *filing* changes. Whether the particle counts when sorting is
a per-viewer preference ([App Settings](ui-app-settings.md), route `/settings`, Names section), defaulting to "included".

### Family

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `privacy` | Privacy | Per-family privacy (default `Default`), enforced by [Privacy §3](privacy.md#3-record-privacy) |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Displayed in: [Tree View](ui-genealogy-tree.md) (connectors) · [Person Edit Modal](ui-person-edit-modal.md) (couple edit)

### FamilySpouse

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `family_id` | UUID v7 | FK → Family |
| `person_id` | UUID v7 | FK → Person |
| `role` | SpouseRole | Enum |
| `sort_order` | i32 | For ordering |

A person is a spouse of a family once, whatever the role: `(family_id,
person_id)` is unique, and adding them again is a `conflict`.

### FamilyChild

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `family_id` | UUID v7 | FK → Family |
| `person_id` | UUID v7 | FK → Person |
| `child_type` | ChildType | Enum |
| `sort_order` | i32 | For ordering |

A person is a child of a family once: `(family_id, person_id)` is unique, and
adding them again is a `conflict`.

### Event

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `event_type` | EventType | Enum |
| `date_value` | String? | GEDCOM date phrase (free text, e.g. "ABT 1842") |
| `date_sort` | Date? | Normalized date for sorting: the Gregorian day the date stands for, whatever its calendar, and the first day of its period for a year or a month alone (the Republican year VII sorts from 22 September 1798) |
| `date_qualifier` | DateQualifier | Enum — precision/shape of the date (default `Exact`) |
| `date_value2` | String? | Second date, used by the `Or` and `Between` qualifiers |
| `calendar` | Calendar | Enum — calendar system the date was recorded in (default `Gregorian`) |
| `cause` | String? | Cause of event (GEDCOM `CAUS`), e.g. cause of death |
| `age` | String? | The age the record gives for the person at an individual event (GEDCOM `AGE`), stored in the canonical GEDCOM form `oxidgene_core::types::AgeAtEvent` writes: `34y`, `< 1y 6m`, `> 80y`, `3m 2w 5d`, `CHILD`, `INFANT`, `STILLBORN` (at most 999 years and 255 months, weeks or days). Always NULL on a family event, whose spouses' ages are kept per spouse |
| `agency` | String? | The authority responsible for the event's record (GEDCOM `AGNC`), e.g. a parish or a registry office |
| `classification` | String? | What an attribute's value is, when the record says it apart from the value: GEDCOM's `TYPE` beneath a `FACT`, an `IDNO`, an `OCCU` and the other attributes (`Hobby` for `FACT Sample fact`). Kept only beside a non-empty value; `NULL` for an event, whose `TYPE` is its description. Written back as that attribute's `TYPE` |
| `place_id` | UUID v7? | FK → Place |
| `person_id` | UUID v7? | FK → Person (individual event) — never set together with `family_id` (`CHECK`); an event may have no owner |
| `family_id` | UUID v7? | FK → Family (family event) — never set together with `person_id` |
| `related_family_id` | UUID v7? | FK → Family, `SET NULL` when the family is deleted. For an individual event, a family it names without belonging to it, GEDCOM's `FAMC` beneath the event: the adoptive family of an adoption (`ADOP.FAMC`), the family of a birth or a christening (`BIRT.FAMC`, `CHR.FAMC`), the family a child is sealed to (`SLGC.FAMC`). Never set together with `family_id`, which makes an event a family's own; refused on a family event, and on an event with no individual owner (`CHECK`) |
| `description` | String? | Free text; also holds occupation title for `Occupation` events |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

An age is read leniently — `1y6m`, `34 Y`, a bare `34` for years, keywords in
any case — and stored canonically; anything else is refused. `AgeAtEvent::bounds`
turns it into the interval of ages in days it allows: an exact age spans its
smallest unit (`34y` is any day from the 34th birthday to the eve of the 35th),
`<` and `>` open one side, `CHILD` is under eight years, `INFANT` under one and
`STILLBORN` zero days.

**Tags.** An event's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. A tag put on or taken off an event refreshes the profiles that
show it: the owning person's, or both spouses' for a family event.

`Event::year()` / `oxidgene_core::types::year_from_date` provide the shared display-year logic (prefer `date_sort`, fall back to the first 4-digit token of `date_value`) used by pedigree cards, the person narrative, dictionary usage lists, and search results.

Displayed in: [Tree View](ui-genealogy-tree.md) (events sidebar) · [Person Edit Modal](ui-person-edit-modal.md) (event blocks)

### EventSpouseAge

The age a family event's record gives for one of the family's spouses —
GEDCOM `HUSB.AGE` / `WIFE.AGE`. Exposed on the event as `spouse_ages`, a list
of `{ person_id, age }` that every event read fills for a family event.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `event_id` | UUID v7 | FK → Event, cascade |
| `family_spouse_id` | UUID v7 | FK → FamilySpouse, cascade: keyed by the spouse's membership, not the person, so the age follows the membership through a merge |
| `age` | String | Canonical GEDCOM age, as for `event.age` |

One row per event and membership (unique index).

### EventWitness

Join table mirroring GEDCOM's `ASSO`/`RELA` associations — a witness, godparent, or other role-holder linked to an event as a real `Person` in the tree.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `event_id` | UUID v7 | FK → Event |
| `person_id` | UUID v7 | FK → Person |
| `relation` | String? | Free text (e.g. "Godmother", "Witness") |
| `sort_order` | i32 | For ordering |

A person witnesses an event once per relation — a godparent may also be a
witness of the same baptism, as two rows — and a missing relation counts as
one: `(event_id, person_id, relation)` is unique, a `NULL` relation read as
the empty text, and adding the same witness again is a `conflict`. An import
compares relations trimmed and without case, so it never stores two rows the
index tells apart only by spelling.

Exposed via `GET/POST /events/{id}/witnesses` (REST) and `addEventWitness`/`removeEventWitness` (GraphQL). Round-trips through GEDCOM import/export beneath the event it witnesses in GEDCOM 7.x, and as a top-level `ASSO` on the INDI record in GEDCOM 5.5.1 (see [API Contract §4](api.md#4-gedcom-compatibility-reference)).

### Place

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `name` | String | Required single free-text hierarchy, for example `<locality>, <postal code>, <region>, <country>` |
| `latitude` | f64? | Filled when selected from offline database or geocoding |
| `longitude` | f64? | Filled when selected from offline database or geocoding |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

The `name` is a single string. The recommended format is comma-separated from
most specific to least specific (see [Common UI §4.4](ui-common.md)), but any
text is valid.

**Tags.** A place's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. Its links go with it when it is deleted, as every record's
do. A tag change on a place refreshes no profile: profiles carry a place's
name, not its tags.

### Source

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `title` | String | Required |
| `author` | String? | |
| `publisher` | String? | |
| `abbreviation` | String? | |
| `agency` | String? | The organisation responsible for the source's data (GEDCOM `SOUR.DATA.AGNC`) |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

The repositories holding a source are `SourceRepository` links, not a field
of the source. A cleanup delete (`only_if_unused`) keeps a source a citation,
note, media link or repository link still names.

**Tags.** A source's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. A source's tags are its own: its citations and events carry
theirs separately.

### Repository

An archive, library or registry office holding sources (GEDCOM `REPO`).

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `name` | String | Required, never blank |
| `address` | Text? | Postal address over several lines |
| `phone` | String? | |
| `email` | String? | |
| `website` | String? | |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Notes about a repository are `Note` rows carrying `repository_id`.

**Tags.** A repository's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. They are the repository's own, not those of the sources it holds.

### SourceRepository

That a source is held at a repository under one call number (GEDCOM
`SOUR.REPO` with `CALN` and `MEDI`): a source held under several call numbers
at one repository has one row per call number.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `source_id` | UUID v7 | FK → Source (cascade) |
| `repository_id` | UUID v7 | FK → Repository (cascade) |
| `call_number` | String? | The repository's reference for the source |
| `media_type` | SourceMediaType? | The medium the source is kept on there |
| `sort_order` | i32 | Order among the source's links |

Deleting the source or the repository deletes the link. A link is part of
its source's state (§5.2): restoring a version of the source brings it back
while the repository exists.

### Citation

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `source_id` | UUID v7 | FK → Source |
| `person_id` | UUID v7? | FK → Person — a citation about the person |
| `event_id` | UUID v7? | FK → Event — a citation about one event, a person's or a family's |
| `family_id` | UUID v7? | FK → Family — a citation about the family itself, not about one of its events |
| `page` | String? | Where in the source |
| `confidence` | Confidence? | Enum; NULL when the evidence is not assessed |
| `text` | String? | Extracted text |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Exactly one of `person_id`, `event_id` and `family_id` is set (`CHECK`): a
citation hangs off one record. A family event's citation names the event
alone and is reached through it, as the event's notes and media are.

**Tags.** A citation's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. They are the citation's own, not its event's or its source's.

### Media

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `file_name` | String | Original filename |
| `mime_type` | String | MIME type, decided from the file's magic bytes at upload: one of the types the upload accepts ([API](api.md), Upload rules), `image/jxl` included, whose display falls back as [Architecture §4.4](architecture.md#44-jpeg-xl) says |
| `file_path` | String | GEDCOM `OBJE.FILE` value — the producer's own path, kept verbatim so an export round-trips. Not where our copy lives |
| `storage_key` | String? | Key of the stored bytes in the media store. Null for a record that names a file we have never received — every GEDCOM import starts that way |
| `sha256` | String? | Hex SHA-256 of the stored bytes. The deduplication key; its first 16 digits are the medium's version, which its picture addresses carry ([Architecture §4.3](architecture.md#43-versioned-assets)) |
| `thumbnail_key` | String? | Key of the generated thumbnail. For a PDF, a thumbnail of the scan its first page paints: the largest image that page draws (see [API](api.md), PDF uploads). Null for byte-less records, for a PDF whose first page paints no image we decode, and wherever generation failed |
| `card_key` | String? | Key of the card rendition: the picture scaled so its shorter edge is 132 pixels (its longer at most 528, never enlarged), what a portrait on a pedigree card, a result row or the events panel needs at device pixel ratio 2. Generated with the thumbnail of every raster page, from the thumbnail unless the picture is more elongated than 3:1, and stored the same way. Null wherever `thumbnail_key` is, and for a PDF, which is never a portrait; a page without one is drawn at card size from its thumbnail |
| `thumbnail_url` | String? | For a page held only as an `http(s)` URL, the `http(s)` address of a small picture of it that its server also serves — an archive's thumbnail of a view. Gallery tiles draw it instead of the full picture. Null for every other row; cleared when the page is repointed without a new one, or receives our own bytes |
| `width` | i32? | Intrinsic pixel width, after applying any EXIF orientation, or a JPEG XL's orientation field. Decoded at upload for a file we hold; for a page held only as a URL, given when the page is added by a client that knows it (an archive's image service states it), or recorded from the browser that first displayed it |
| `height` | i32? | Intrinsic pixel height |
| `page_count` | i32 | On a document, its live pages. On a page, the pages inside its file: a multi-page TIFF's images, a PDF's pages read from its page tree; `1` for photos, single-page files and a PDF that cannot be opened |
| `parent_media_id` | UUID v7? | FK → Media (cascade: a page goes with its document) — the document this row is a page of; null when the row is a document itself |
| `page_index` | i32 | Zero-based position of the page within its document |
| `file_size` | i64 | Bytes |
| `title` | String? | |
| `description` | String? | |
| `date_value` | String? | Date of the media (GEDCOM date phrase, same format as Event) |
| `date_sort` | Date? | Normalized date for sorting |
| `date_qualifier` | DateQualifier | Same as Event |
| `date_value2` | String? | Second bound of a range, same as Event |
| `calendar` | Calendar | Same as Event |
| `source_media_type` | Enum | What the medium physically is — GEDCOM's `SOURCE_MEDIA_TYPE`. Default `other` |
| `document_category` | Enum? | What kind of *record* it is. Null when unclassified |
| `place_id` | UUID v7? | FK → Place (`SET NULL`) — where the media was created/taken |
| `privacy` | Privacy | Enum — per-media privacy override (default `Default`), see **Privacy** below |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Displayed in: [Person Edit Modal](ui-person-edit-modal.md) (media section)

**Why two type columns.** GEDCOM has a field for this and its vocabulary is
fixed: `OBJE.FILE.FORM.TYPE` in 5.5.1, `FORM.MEDI` in 7.0, enumerating `PHOTO`,
`MANUSCRIPT`, `TOMBSTONE`, `FICHE`, `FILM`, `MAP`, `NEWSPAPER`, `BOOK`, `CARD`,
`MAGAZINE`, `AUDIO`, `VIDEO`, `ELECTRONIC`, `OTHER`. Supporting it exactly is
what makes an export readable by other genealogy software, so `SourceMediaType`
is GEDCOM's list and nothing else is ever written there.

But that vocabulary describes the *carrier*, not the record. A census return, a
marriage contract and a conscription register are all `MANUSCRIPT` to GEDCOM,
and to a genealogist they are three different things — the distinction
Geneanet's own media types draw. `DocumentCategory` holds it: `portrait`,
`group_photo`, `family_document`, `civil_record`, `parish_record`,
`notarial_archive`, `military_archive`, `census`, `coat_of_arms`, `grave`,
`other`. It is nullable because a photograph somebody uploaded needs no
classification.

Each category knows the medium it implies, so choosing only a category still
produces a correct export — a census return exports as `MANUSCRIPT`, not
`OTHER`. Where both are set explicitly, the stored medium wins: the user
answered GEDCOM's question directly and that answer is not ours to discard.

`source_media_type` defaults to `other` rather than to `photo`: the table holds
scans and PDFs as readily as photographs, and a default that guessed would
mislabel every existing row instead of admitting it does not know.

**Tags.** A document's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list sorted by label. A
multi-page document owns its tags; its page rows carry none, so every page
presents the document's same labels.

**Storage.** Files live on the filesystem, content-addressed under
`{tree_id}/{aa}/{bb}/{sha256}.{ext}` beneath `OXIDGENE_MEDIA_ROOT` (default: the
platform user-data directory). Uploading the same scan twice writes one file and
two rows — what a census page documenting eight siblings needs. Keys are scoped
per tree rather than globally: deduplication stops at the tree boundary, which is
the price of purging a tree by removing one directory, with no reference counting.
The crops cut out of a page for its vignettes are stored under the same prefix,
`{tree_id}/crops/{vignette_id}/…` ([Architecture §4.2](architecture.md#42-stored-crops)).

**Privacy.** `Person`, `Family` and `Media` each carry a `privacy` enum
(`default` / `public` / `private`), defaulting to `default` — follow the tree's
own setting. A couple needs its own: a living pair's marriage is a fact about
two living people, and withholding both their person records does not withhold
the union that names them. A document needs one for the same reason a photograph
of living children does.

`Default` means "follow the tree", and the tree says which: `tree.default_privacy`
is `public` | `private`, defaulting to **public**. It is deliberately *not* a
`Privacy` — that enum's own `Default` variant would make a tree follow itself —
so it has two variants and the circular state cannot be written down.
`TreeDefaultPrivacy::resolve(privacy)` is the one place the pair is combined: a
record saying `Default` takes the tree's answer, and `Public` / `Private` on the
record override it.

The default publishes. A record nobody classified is public, and the living are
protected by the contemporary rule instead, which hides from visitors a person
who cannot be shown to have died or to be born long enough ago, whatever their
own privacy; an explicit `Private` or an exclusion hides more
([Privacy §3.1](privacy.md#31-precedence)). A tree set to `private` limits
visitors to what was published explicitly.

**Not enforced for viewers yet.** Privacy is meaningful only against a viewer,
and viewers arrive with the web build's roles and sharing; until then every
picker that sets it says so. How the web build enforces it — with contemporary
persons and the owner's exclusions — is specified in [Privacy](privacy.md).

### Tag

The tree's vocabulary: one row per label, shared by every kind of record. The
links are [RecordTag](#recordtag) rows; the picker and the badges are in
[Common UI §4.18](ui-common.md#418-tags-picker-and-badges).

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade), with `(id, tree_id)` unique so a link can pair a tag with its tree |
| `label` | String | The trimmed spelling entered by whoever first created the tag, 1–80 characters |
| `normalized_label` | String | The label folded as every word of the application is ([Cross-cutting Rules §3.6](cross-cutting.md)), or its lowercased text when it holds no letter or digit to fold (`★`, `!!`); unique with `tree_id` |
| `color` | i16 | Index of the tag's colour in the palette, 0–11 ([Common UI §3.2](ui-common.md)) |
| `created_at` / `updated_at` | DateTime | Auto |

Labels that fold alike are one tag. Deleting a tag deletes its links; a merge
moves them into the kept tag. The tree purge removes the vocabulary with the
tree.

### RecordTag

One tag on one record. Exactly one of the nine record columns is set, enforced
by a `CHECK` constraint.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `tag_id` | UUID v7 | FK → Tag (cascade), paired with `tree_id` so a link never names a tag of another tree |
| `person_id`, `family_id`, `event_id`, `place_id`, `source_id`, `citation_id`, `repository_id`, `media_id`, `note_id` | UUID v7? | FK → the tagged record (cascade); exactly one is set |
| `created_at` | DateTime | Auto |

- One partial unique index per record column on `(tag_id, <column>)` where the
  column is set: adding a tag twice is idempotent, and concurrent additions
  cannot duplicate it.
- One index per record column leading with that column, so a record's tags are
  one index range.
- Each record column is a foreign key paired with `tree_id`, as the tag's
  is: a link cannot name a record of another tree. The repository still
  checks the record first, to answer `not_found` rather than a conflict.
- Writing a link does not touch the tagged record's `updated_at` nor version it.

The interface tags persons, couples (families), documents, events, places,
sources, citations, repositories and notes. A bulk change over persons
([API Contract](api.md), Tags) adds or removes their links in one transaction: it
writes only the links that change, so the count it returns and audits is exact,
and a link already present or already absent is not counted. The model accepts
all nine kinds, so a further kind needs no schema change.

These rules hold for every kind:

- A record's links go with it when it is deleted. They are not part of a
  snapshot, so putting a tag on or taking it off versions nobody, but every
  state the history stores keeps the tags of the record and of what its
  snapshot holds beside it (§5.2), and a restore brings back those whose
  tag still exists (§5.3).
- A tree duplication copies the tag links of each record it copies, with their
  tags, so the copy's records carry the same tags as the original's.

### Vignette

A rectangular region of a media file, kept as coordinates rather than as a second
copy of the pixels. One parish-register page routinely documents several unrelated
families; each entry is a vignette on the single stored scan, so a better scan can
replace it without orphaning anything, and the crop is still served as if it were
its own image. The picture cut for it is stored in the media store once it is
first viewed, as derived data no row names: read back while the vignette, its
rectangle and its page's file stay as they were, and deleted when any of them
changes or goes ([Architecture §4.2](architecture.md#42-stored-crops)).

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `media_id` | UUID v7 | FK → Media (cascade) — always a page, the row holding the pixels, never the document grouping pages |
| `x` | i32 | Crop origin, in the source image's own pixel coordinates |
| `y` | i32 | |
| `width` | i32 | |
| `height` | i32 | |
| `person_id` | UUID v7? | FK → Person — who the region shows, if attributed |
| `event_id` | UUID v7? | FK → Event — the event this region is evidence for. Independent of `person_id`: a region may name a person, an event, both — the person an event's record shows — or neither |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

A vignette is a coordinate annotation, not a record anyone cites, and the
history does not version it. It belongs to its page and goes with it; the
person it shows and the event it is evidence for are attributions, which
their deletion clears (see [Deletion](#deletion)), the region staying. The
history keeps them with the person's state, and with the state of the person
owning the event, so that a restore attributes the box again (§5.3).
Creation and updates require a live page of a live document in the same tree;
document shells cannot be cropped. Person and event attributions must be live
records in that tree. Coordinates must be nonnegative, dimensions positive, and
the rectangle's extent must not overflow or exceed either known page dimension.
Imported pages and PDFs with unknown dimensions retain their annotations without
inventing pixel bounds. Attaching or replacing a page's file validates existing
crops against the new dimensions before changing the row, and so does recording
the dimensions of a page held only as a URL: that is the first moment its
existing crops can be checked at all.

**Cropping a page we do not hold.** A region may be drawn on a page whose file
is somebody else's. The region, its attribution and its box over the image
belong to us and need none of the bytes. What cannot be produced here is the
*cropped image*: cutting means re-decoding our own copy, and a remote file is
never fetched. So the region travels to the client as the picture's address plus
the rectangle to take out of it — see [API](api.md) — and the client cuts it.
That needs the picture's pixel size, which nothing here has ever measured: the
browser drawing the crop records it on `media.width` / `media.height` the first
time somebody identifies a person on that page. A region on a page nobody has
measured has no scale to be cut at, and the whole picture is shown instead.

**Which image represents a person.** At most one of `portrait_media_id` /
`portrait_vignette_id` is ever set, which a `CHECK` holds. Both columns are written together through a
single `Portrait` value (`Media(id)` / `Vignette(id)` / `None`), so "both set"
is not a state a caller can produce. The API refuses a request carrying both
rather than silently picking one, leaving the existing assignment unchanged.

It lives here rather than as a flag on `MediaLink` because a person is very
often identified *inside* a larger photograph — a group portrait, a wedding
party — and that region is already a first-class row: a `Vignette`. A second
`is_profile` on `Vignette` would spread the invariant "at most one portrait per
person" across two tables, where it can no longer be established in a single
statement; a pointer on `Person` makes it structural instead of enforced.

The portrait pointers and `media.place_id` are foreign keys with `SET NULL`:
deleting a medium, a crop or a place clears the pointers naming it, in the
statement that deletes it, so none dangles. A person's crop portrait and the
crop's own `person_id` name each other: an import writes the persons first,
without their crop, and points them at their vignettes once those are
stored.

**What is stored, and what is read back.** `portrait_media_id` holds whatever
the caller chose, which is normally a document: a gallery tile is a document,
and that is what a reader stars. A document holds no bytes, so every read path
resolves the stored pointer to the first page beneath it that can actually be
drawn — one whose thumbnail was generated, or whose `file_path` is a remote
image URL — and reports that page. A PDF is never that page, even with the
thumbnail of its scan: it is a record, not a picture of somebody, and choosing
one as a portrait is refused. A page chosen directly resolves to itself. A
person who chose nothing falls back to their first linked photograph, resolved
by the same rule, in `media_link.sort_order` order. Chosen and inferred
portraits therefore always name a row whose file exists, and the portrait
endpoints and the `PersonProfile` projection cannot disagree about the same
person.

### MediaLink

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | The tree of the record the row is attached to; every foreign key of the row pairs it with the record's own `tree_id` |
| `media_id` | UUID v7 | FK → Media |
| `person_id` | UUID v7? | FK → Person |
| `event_id` | UUID v7? | FK → Event |
| `source_id` | UUID v7? | FK → Source |
| `family_id` | UUID v7? | FK → Family |
| `sort_order` | i32 | For ordering |

Exactly one of `person_id`, `event_id`, `source_id` and `family_id` is set
(`CHECK`): a link attaches a medium to one record, and a medium shown on
three persons has three links.

A link to the parent `Media` row attaches the complete multi-page document. A
link to one of its child `Media` rows attaches that page only. The link needs no
separate page column because a page is already a media in its own right. A
`Vignette` identifies a rectangular region of one page media, and carries no
page number of its own: the page it belongs to is the media it points at.

### Note

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree |
| `text` | String | Required. Sanitized HTML (see below) |
| `person_id` | UUID v7? | FK → Person |
| `event_id` | UUID v7? | FK → Event |
| `family_id` | UUID v7? | FK → Family |
| `source_id` | UUID v7? | FK → Source |
| `media_id` | UUID v7? | FK → Media (cascade: the note goes with its medium) — a note about one media record, distinct from `Media.description`, which is the caption under its tile. On a multi-page document, the parent id carries the general document note while a page id carries that page's transcript. |
| `repository_id` | UUID v7? | FK → Repository (cascade) — a note about a repository |
| `shared_group` | UUID v7? | The shared GEDCOM note record (`NOTE` in 5.5.1, `SNOTE` in 7.x) this note was read from; the same for every note read from that record, `null` for a note of its own. Set by a GEDCOM import only: no write API accepts it, and a history restore writes back the stored value. An export writes the notes of one group that say the same thing as one shared record again (see [Round-trip fidelity](api.md#round-trip-fidelity)). Indexed (`idx_note_shared_group`) |
| `confidential` | Boolean | Default `false`. Withheld from every viewer without `read_confidential` — Guests and Visitors — and from the exports made for them ([Privacy §3.2](privacy.md#32-records)); recorded in the note's history snapshot |
| `created_at` | DateTime | Auto |
| `updated_at` | DateTime | Auto |

Exactly one of `person_id`, `event_id`, `family_id`, `source_id`, `media_id`
and `repository_id` is set (`CHECK`): a note is about one record.

**Tags.** A note's labels are [RecordTag](#recordtag) links to the tree's
[Tag](#tag) vocabulary, returned as its `tags` list (`{id, label, color}`) sorted
by folded label. A tag on a note is its own: it is not the tag of the record the
note is about.

A note body is rendered as HTML, because imported notes carry markup, so it
is stored already sanitized (`oxidgene_db::html::sanitize_note_html`). Every
write path applies it: the note repository behind REST, GraphQL and the
assistant, imports, and a history restore writing back a stored version. It
keeps structure and inline formatting and links with an `http`, `https` or
`mailto` target; it drops scripts, event handlers, every other URL scheme,
every relative URL and every image (see [Cross-cutting Rules
§7](cross-cutting.md#7-privacy-and-anonymization)), and stores every line
break as `\n`.

### GedcomKept

The GEDCOM structures an import found that the model has no place for,
kept per entity so that an export writes them back (see [API Contract,
Kept GEDCOM](api.md#kept-gedcom)). One row holds the kept nodes of one
entity; it is not a domain record a user edits.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `entity_kind` | String | `person`, `family`, `source`, `repository`, `media`, `submitter`, `record` or `note` (a shared note record, by its group) |
| `entity_id` | UUID v7 | The person, family, source, repository or medium, or the group of a shared note record; the tree's id for its submitter; for a `record`, an id of its own, which the pointers to that record name. No foreign key: one column names several tables |
| `nodes` | Text | The kept nodes, as `oxidgene_gedcom::kept::to_json` writes them |
| `created_at` | DateTime | Set at import |

Indexes: `tree_id`, and `(entity_kind, entity_id)`.

Lifecycle:

- **Import** inserts the rows in the import's transaction, after the entities
  they name.
- **Tree duplication** carries them to the copy.
- **Person merge** moves the duplicate's rows onto the kept person, in the
  merge's transaction, and a repository merge the absorbed repository's.
- **Deletion** of a person, a family, a source, a repository or a medium
  removes its rows, in the deletion's transaction: no foreign key does.
- **Restore** of a person, a source or a repository from its history puts
  back the rows its version kept, its own and those of the families a
  person's version holds (§5.3).
- **Purge** removes them with their tree (cascade).

Editing an entity leaves its rows in place.

### Geneanet synchronisation

The state of the synchronisation of a desktop tree with the user's own
Geneanet tree ([Geneanet Synchronisation §4](geneanet-sync.md)): four
tables, none of them a domain record a user edits nor a cache — what a sync
needs to find a record again on the other side, and what both sides last
agreed on. They have no REST, GraphQL or MCP surface.

**`geneanet_link`** — one per linked tree.

| Column | Type | Notes |
|---|---|---|
| `tree_id` | UUID v7 | PK; FK → Tree (cascade) |
| `base` | String | The GeneWeb base name; unique (`uq_geneanet_link_base`): a Geneanet account holds one tree, linked to one tree at a time |
| `editing_cursor_at`, `editing_cursor_count` | DateTime?, i32 | The date of the newest edit-history entry the last sync read, in UTC (the history gives its offset), and how many entries of that date it read |
| `media_cursor_at`, `media_cursor_count` | DateTime?, i32 | The same for the media history, whose dates are Geneanet's local time without an offset, kept as written |
| `local_cursor` | UUID v7? | The newest `audit_entry` of the tree the last sync covered, by ID alone |
| `synced_at` | DateTime? | When the last sync finished |
| `record_writes` | bool | Whether record-by-record writes to Geneanet are on; `false` by default |
| `outside_tree` | bool | Whether a sync imports the persons Geneanet's media identify outside the tree; `false` by default |
| `place_format` | String? | Geneanet's place format for the tree |
| `replaced_at` | DateTime? | When OxidGene handed the user the file that replaces the Geneanet tree; set until the tree is linked again after the replacement or the replacement is cancelled, the tree syncing meanwhile no more ([Geneanet Synchronisation §9.2](geneanet-sync.md)) |

**`geneanet_identity`** — what names one record of the tree on Geneanet.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `person_id`, `family_id`, `media_id`, `media_link_id`, `vignette_id` | UUID v7? | FK → the record (cascade), paired with `tree_id`; exactly one is set (`ck_geneanet_identity_record`). `media_id` names a document or one of its pages |
| `remote_key` | String? | A person's GeneWeb key, `surname\|first name\|occurrence` folded as Geneanet folds it ([Geneanet Media Import §6](geneanet-media-import.md)) |
| `remote_index` | i64? | The person's or family's index in the GeneWeb base, once a sync has read it |
| `deposit_id`, `view_id`, `reference_id` | i64? | A document's deposit; a page's deposit and view; a link's or an identification box's deposit, view and reference |
| `local_only` | bool | A person the reader left out of the synchronisation; `false` by default |
| `reference_person`, `reference_box` | String?, String? | A link's or a box's base: the key of the person its reference names, and the box as Geneanet draws it (JSON `[x1, y1, x2, y2]`, percentages) |
| `transcript_hash` | String? | A page's base: the SHA-256 of its transcript's text |
| `refusal` | Text? | What keeps a person or family OxidGene created from being created on Geneanet, in Geneanet's words or as a code starting with `@` ([Geneanet Synchronisation §9.1](geneanet-sync.md)) |
| `chosen` | bool | The user asked for it to be sent: a person or family to create on Geneanet, a medium to upload, or the changes of a medium it holds; `false` by default, and once sent |
| `read_until` | datetime? | A person's: the date, in UTC, up to which the entries of Geneanet's edit history listed under them are known, and read nobody again ([Geneanet Synchronisation §6.2.2](geneanet-sync.md)) |

Indexes: one per record column, which is a record's identities and what the
cascade of its deletion reads; and, each led by `tree_id`, `remote_key`,
`remote_index`, `(deposit_id, view_id)` and `reference_id`, the lookups of a
sync. None is unique: two imports of one `.gw` into a tree give two persons
the same key, and a sync settles which is the counterpart.

A record holds one identity, except a person after a merge (the person
merged's moves to the person kept), and a media link standing for several
Geneanet references, which holds one per reference: a couple's link, made
of both spouses' references, or a person's link on a document naming them
on several pages. A reference whose person was boxed is also the box's
identity.

**`geneanet_base`** — one per remote person and family both sides last
agreed on: the base of the three-way merge, recorded by an import that
records identities and by a link, rewritten by each sync's apply, kept by an
unlink.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `kind` | String | `person` or `family` (`CHECK`) |
| `entity_id` | UUID v7 | The local record, by ID alone: the row outlives its deletion |
| `remote_key`, `remote_index` | String?, i64? | As on the identity |
| `record` | Text | The record as both sides agreed on it, in the canonical form ([Geneanet Synchronisation §7](geneanet-sync.md)), as JSON |
| `format_version` | i32 | The version of the canonical form `record` is written in |
| `digest` | String? | The Geneanet `digest` read with the record |
| `waiting` | bool | OxidGene's state differs from `record` and waits to be sent to Geneanet; `false` by default |
| `remote_record` | Text? | Geneanet's state found since `record` and not yet reviewed, in the same form: the export's record at a link whose base predates it |
| `refusal` | Text? | Why Geneanet refused OxidGene's last write of the record, in Geneanet's words, or what keeps it from being written, as a code starting with `@` ([Geneanet Synchronisation §9.1](geneanet-sync.md)) |
| `chosen` | bool | The user asked for the waiting change to be sent; `false` by default, and once written |

Indexes, each led by `tree_id`: `entity_id`, `remote_key`, `remote_index`.

**`geneanet_held`** — one per deposit, and per reference, Geneanet holds of
a linked tree's media, by its Geneanet ids alone: the row outlives the
local record, so that its deletion can be written on Geneanet
([Geneanet Synchronisation §10.3](geneanet-sync.md)).

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `deposit_id` | i64 | The deposit |
| `view_id`, `reference_id` | i64? | The page and the reference; both null for the deposit itself |
| `label` | Text? | The deposit's title, shown when its deletion is asked |
| `boxed` | bool | The reference has a box on Geneanet |
| `delete_confirmed` | bool | The user confirmed the deletion of the deposit, which the next writes send |

Lifecycle:

- **Import**: a Geneanet import records, in its transaction, the key of each
  person of its `.gw` and the deposit, view and reference of each document,
  page, link and box it creates ([Geneanet Media Import §9](geneanet-media-import.md));
  a `.gw` file import records the persons' keys. A `.ged` or `.gdz` records
  none: GEDCOM carries no occurrence. No import writes a link or a base row.
- **Deletion** of a record deletes its identities (cascade); its base row
  stays.
- **Person merge** moves the duplicate's identities, and those of a media
  link it drops, as [Person merge](#person-merge) says.
- **Tree duplication** copies none of the four: the copy is linked to
  nothing.
- **Restore** of a record from its history does not bring its identities
  back: the next sync finds it again
  ([Geneanet Synchronisation §6.3](geneanet-sync.md)).
- **Unlink** deletes the link and the `geneanet_held` rows.
- **Purge** removes the four with their tree (cascade).

### Ancestry traversal (no table)

There is no closure table. Ancestor and descendant traversal is a recursive
CTE over `family_child` ⋈ `family_spouse` (`AncestryRepo`): a person's parents
are the spouses of the family in which they are a child. Both back-ends support
`WITH RECURSIVE`. Each reached person is returned once, at their **shortest**
generation distance, as `AncestryLink { person_id, depth }`.

Traversal is bounded at 64 generations when no depth is given, because the
schema does not prevent a cycle in the family links.

Used by: ancestor/descendant [API endpoints](api.md) · pedigree assembly (§4).
The SOSA root's ancestry is not walked per request: it is stored (§4.8).

### person_search and person_search_token (Search Tables)

The person search's read model; not domain entities, maintained by
`PersonSearchRepo` from each person's projection. `person_search` holds one
typed row per person, keyed by `person_id` (FK → Person, cascade), with the
folded keys of the name order and the fields a result is rendered with;
`person_search_token` holds one row per folded word of a person and the
fields that hold it, keyed `(tree_id, token, person_id)` (FK → the person's
row, cascade). The same tables, indexes and statements serve SQLite and
PostgreSQL. See §4.3 for their columns, maintenance and queries.

---

## 2. Enums

The enums and their variants are defined in
`crates/oxidgene-core/src/enums.rs`, which is authoritative; this section
does not copy them. `Sex`, `NameType`, `SpouseRole`, `ChildType`, `Privacy`,
`TreeDefaultPrivacy`, `DateQualifier`, `Calendar`, `DateDisplayFormat`,
`DateInputFormat`, `EventType`, `Confidence`, `SourceMediaType`, `DocumentCategory` and
`MediaFileKind` live there.

**Representation.** Every variant has one stable English `snake_case`
value (`also_known_as`, `from_age`, `marriage_bann`), used in REST JSON and
in the database's string columns (`crates/oxidgene-db/src/entities/sea_enums.rs`),
each of which a `CHECK` holds to its enum's values ([Integrity
constraints](#integrity-constraints)).
GraphQL writes the same value in upper case (`ALSO_KNOWN_AS`). Clients
localize the values; they are never stored translated.

**GEDCOM mapping.** The conversions live in `oxidgene-gedcom`: `import.rs`
reads GEDCOM into the enums, `export.rs` writes them back, and `date.rs`
handles dates. They follow these rules:

- **Event types.** A type GEDCOM 5.5.1 and 7.0 give a tag is written and
  read with it, in a `.ged` of either version and in a GEDZIP alike: events
  (`BIRT`, `CHR`, `CONF`, `FCOM`, `MARR`, `DIVF`, `ADOP`, …) as events —
  `BarBatMitzvah` as `BARM` and `BasMitzvah` as `BASM`, whatever the sex — with the description as
  the `TYPE` refining the tag (`1 GRAD` / `2 TYPE College`), and the
  individual attributes (`CAST`, `DSCR`, `EDUC`, `IDNO`, `NATI`, `NCHI`,
  `NMR`, `OCCU`, `PROP`, `RELI`, `SSN`, `TITL`, `FACT`) as attributes, the
  description in their value. `Adoption` is an individual event, never a
  family one: its nested `FAMC`, the adoptive family, is the event's
  `related_family_id`, never its `family_id`.
- **Generic events.** Every other type is a generic `EVEN`, classified by a
  `TYPE`, which 7.0 requires: a fixed label naming the type — `Military
  service`, `Civil union`, `Separation`, `Other`, and the labels GeneWeb uses
  (`Funeral`, `SLGC`, `nomen`) — kept in `export.rs`'s `even_type_label`.
  A `TYPE` naming one of the tags above in any case (`PROB`, `fact`) reads
  as its type, as a GeneWeb export writes an event GeneWeb has no tag for.
  Neither version defines `MILI` or `SEP`. A description that reads back as
  this very type (`PACS` for a civil union, `Land lease` for `Other`) is
  written as the `TYPE` itself, as other software writes it; any other
  description goes on the `EVEN` line, GEDCOM's event descriptor (`1 EVEN
  Sample detail` / `2 TYPE Military service`). So every type keeps its type
  and description through a round trip. The LDS ordinances are the exception:
  see the next bullet.
- **LDS ordinances.** `BAPL`, `CONL`, `ENDL`, `INIL` (7.x) and `SLGC` under an
  individual, and `SLGS` under a family, are written as GEDCOM's ordinance
  structures (`LdsBaptism`, `LdsConfirmation`, `Endowment`, `LdsInitiatory`,
  `SealingChild`, `SealingSpouse`). GEDCOM's ordinance structure has no room
  for an event's description, media, age, agency or cause: such an event is
  written as `EVEN` + `TYPE` instead. An ordinance holding nothing else is
  written as its bare tag in 5.5.1, and left out of 7.x, which permits no
  structure without a value or a substructure. A child sealing names the family it is sealed to through
  `related_family_id`, which is written as its `FAMC`; a sealing written as
  an `EVEN` has no `FAMC` in GEDCOM, so `oxidged` writes it as `_FAMC` and
  reads it back. 5.5.1 has no `INIL`
  and requires a child sealing's `FAMC`: `oxidged` writes an initiatory, and
  a child sealing naming no family, under the extension tags `_INIL` and
  `_SLGC`, and reads them back as the ordinances they stand for.
- **Reading a generic event.** Its `TYPE` gives its type: a tag name
  (`CONF`, `MILI`), a label above, or a phrase naming a type in English or
  French; anything else is `Other`. Its description is the line value and the
  `TYPE` together (`Civic appointment: Appointed chair`), else the one given,
  the `TYPE` counting only when it says more than the type. On a tag of its
  own the line value is the `Y` asserting the event, never a description; an
  attribute's value (a family's `NCHI 3`) is its description.
- **Structures read as generic events.** An LDS ordinance (`BAPL`,
  `CONL`, `ENDL`, `INIL`, `SLGC`, `SLGS`) is read as its LDS type, typed by
  its tag as a generic `EVEN` with that `TYPE` is, so it keeps its date, place,
  notes and citations. Its temple and its status are not in the description:
  they are kept GEDCOM beside the event. A person's or family's tag that no GEDCOM version
  defines, which `oxidged` keeps whole, untyped, is read as an `EVEN` typed
  `Military service` for `MILI`, `Separation` for `SEP` (GeneWeb's) and by
  the tag itself otherwise, a `TYPE` beneath it joining the line value (a
  `Y` describes nothing); its date, place, notes, citations and media are the
  event's. An event of the other kind of record (a `MARR` on a person, a
  `PROP` or `BIRT` on a family), which some software writes, is read as it is
  on the record that holds it. A custom `_` tag, any other standard tag `oxidged`
  keeps aside (a second `SEX`) and an undefined tag other than `MILI` and
  `SEP` with nothing beneath it are left alone.
- **Events out of their record.** An event whose tag GEDCOM does not permit
  on its record — a person's `Marriage`, a family's `Property` — is written
  as the generic `EVEN` its tag names (`1 EVEN Farm lease` / `2 TYPE PROP`),
  which reads back as the same type and description; so is a count (`NCHI`,
  `NMR`) that GEDCOM 5.5.1's number cannot hold (`1 EVEN About a dozen` /
  `2 TYPE NCHI`).
- **Date qualifiers.** `About` is `ABT`, `Calculated` `CAL`, `Estimated`
  `EST`, `Before` `BEF`, `After` `AFT`, and `Between` `BET … AND …`; on
  import, `FROM … TO …` is a `Between` and a lone `TO` a `Before`. GEDCOM has
  no form for three of them: `Perhaps` (a GeneWeb reading) is written `EST`
  and returns as `Estimated`, `Or` is written `BET … AND …` and returns as
  `Between`, and `FromAge` writes the date bare. `Or` and `Between` hold two
  dates; the others one.
- **Calendars.** Each calendar is GEDCOM's escape (`@#DJULIAN@`,
  `@#DHEBREW@`, `@#DFRENCH R@`), written after the qualifier and before each
  date; GEDCOM 7.0's keywords (`JULIAN`, `FRENCH_R`) are read too. A date of
  a calendar OxidGene has no value for (`@#DROMAN@ 1700`) is kept whole, as
  written, in `date_value`.
- **Date values.** `oxidged`'s date grammar splits a date into the columns:
  each bound it reads is stored in GEDCOM 5.5.1's canonical words without its
  calendar (`7 SEP 1830` for `07 sep 1830`, `44 B.C.`), wording it does not
  understand as written (`vers 1850`). A 5.5.1 date phrase (`(text)`), an
  interpreted date (`INT 1850 (text)`) and a GEDCOM 7.0 date known only by
  its `PHRASE` (stored as `(text)`) keep their whole text.
- **Name types.** `Birth`, `Married`, `Maiden`, `Religious` and
  `AlsoKnownAs` are GEDCOM's `NAME.TYPE` values (`aka` for the last).
  `GivenName`, `Alias`, `Byname` and `Sobriquet` refine "also known as" for
  the UI and are written `aka` as well, so the refinement does not survive a
  round trip. `Religious` is the free 5.5.1 value `religious`. `Other` has no
  type; GEDCOM's `immigrant`, `professional` and other free values import as
  `Other`.
- **Child types.** `Biological`, `Adopted` and `Foster` are `PEDI` `birth`,
  `adopted` and `foster`; `Step` and `Unknown` write no `PEDI`. On import a
  `step` value is `Step`, and `sealing`, 7.0's `OTHER` and any other value
  `Unknown`.
- **Confidence.** A citation's `Confidence` is `QUAY` `0` (`VeryLow`) to `3`
  (`High`); `VeryHigh` is written `3` too, as GEDCOM has no higher level, and
  a citation without a confidence is written without `QUAY`.
- **Media types.** `SourceMediaType` is GEDCOM's source media type vocabulary
  and nothing else ([Media](#media) explains `DocumentCategory` beside it).
  `Other`, which 5.5.1 does not have, is written as no medium, which reads
  back as `Other`.

`Privacy` is a per-record override whose `Default` follows the tree, and
`TreeDefaultPrivacy` the tree's own answer ([Media](#media), "Privacy").

---

## 3. Entity Relationship Diagram (Mermaid)

```mermaid
erDiagram
    Tree ||--o{ Person : contains
    Tree ||--o{ Family : contains
    Tree ||--o{ Event : contains
    Tree ||--o{ Place : contains
    Tree ||--o{ Source : contains
    Tree ||--o{ Media : contains
    Tree ||--o{ Note : contains
    Tree }o--o| Person : "sosa_root_person_id"

    Person ||--o{ PersonName : "has names"
    Person ||--o{ FamilySpouse : "spouse in"
    Person ||--o{ FamilyChild : "child in"
    Person ||--o{ Event : "individual events"
    Person ||--o{ EventWitness : "witnesses"
    Person ||--o{ Citation : "cited by"
    Person ||--o{ MediaLink : "linked media"
    Person ||--o{ Note : "has notes"
    Person ||--o{ PersonDistinct : "confirmed distinct from"

    Family ||--o{ FamilySpouse : "has spouses"
    Family ||--o{ FamilyChild : "has children"
    Family ||--o{ Event : "family events"
    Family ||--o{ Citation : "cited by"
    Family ||--o{ MediaLink : "linked media"
    Family ||--o{ Note : "has notes"

    Event }o--o| Place : "occurred at"
    Media }o--o| Place : "taken at"
    Event ||--o{ EventWitness : "has witnesses"
    Event ||--o{ Citation : "cited by"
    Event ||--o{ MediaLink : "linked media"
    Event ||--o{ Note : "has notes"

    Source ||--o{ Citation : "has citations"
    Source ||--o{ MediaLink : "linked media"
    Source ||--o{ Note : "has notes"

    Media ||--o{ MediaLink : "linked to"
    Media ||--o{ Vignette : "cropped into"
    Person ||--o{ Vignette : "shown in"
    Event ||--o{ Vignette : "illustrated by"

    Tree ||--o{ GedcomKept : "kept GEDCOM"
    Person ||--o{ GedcomKept : "kept GEDCOM"
    Family ||--o{ GedcomKept : "kept GEDCOM"
    Source ||--o{ GedcomKept : "kept GEDCOM"
    Repository ||--o{ GedcomKept : "kept GEDCOM"
    Media ||--o{ GedcomKept : "kept GEDCOM"

    Tree ||--o| GeneanetLink : "linked to Geneanet"
    Tree ||--o{ GeneanetBase : "sync base"
    Person ||--o{ GeneanetIdentity : "named on Geneanet"
    Family ||--o{ GeneanetIdentity : "named on Geneanet"
    Media ||--o{ GeneanetIdentity : "named on Geneanet"
    MediaLink ||--o{ GeneanetIdentity : "named on Geneanet"
    Vignette ||--o{ GeneanetIdentity : "named on Geneanet"

```

---

## 4. Read Models and Projections

### 4.0 Durable background jobs

`background_job` stores import and export work that may execute in another
process after the originating request has completed. Its nullable
`trace_parent` and `trace_state` columns contain W3C Trace Context captured when
the job is created. They contain no user or genealogical data and do not affect
job execution when absent. A worker restores them only as the parent of its
consumer span; retries retain the original context.

An export job keeps the options it was queued with in
`include_notes_and_sources` and `include_media` (both `true` by default), for
the worker that packs the archive; an import job leaves them at their
defaults. A GEDZIP has no destination to keep: it is always the complete,
standard GEDCOM 7.0 export ([API Contract §4](api.md#gedzip)).

`attempt` counts the times a worker started the job; a worker asked to
stop hands its start back when it gives the job back to the queue.
`interrupted_phase` is the phase the job was in when a worker last
disappeared under it — found `running` past its lease — and `NULL`
otherwise: a job is failed unrun when that happens twice in the same phase,
or after three starts
([Architecture §6.6](architecture.md#66-stopping-a-worker)).

A job's `payload_json` is cleared when it ends; its `result_json` stays for
the status poll. Workers delete the rows of jobs ended more than a day ago,
and an export's `artifact_key` is cleared when its artifact is deleted, an
hour after completion whatever the downloads (see
[Architecture §6](architecture.md)). A job ends `completed`, `failed` or
`cancelled`. `cancel_requested` is the request that a running job stop, set
under PostgreSQL for the worker to read with its next progress report; under
SQLite a running job's request reaches its worker in memory instead
([Architecture §6.3](architecture.md#63-job-cancellation)).

Read models are durable database data. They are derived from the normalized
entities above, refreshed with mutations, and rebuilt when their schema
version changes. The same design is used by SQLite and PostgreSQL. An API
process may keep a tree's decoded projections in memory between requests
(the tree cache, [Architecture §4.1](architecture.md#41-tree-cache)); it
uses them only while the tree's projection generation (§4.1) says the table
still holds them.

### 4.1 Person projection: `person_denorm`

`person_denorm` stores one `PersonProfile` JSON payload per active person.

| Column | Purpose |
|---|---|
| `person_id` | Primary key and FK to `person`. |
| `tree_id` | Tree scoping and whole-tree rebuild selection. |
| `payload` | Serialized `oxidgene_core::projection::PersonProfile`. |
| `schema_version` | Version of the payload shape written by the current build. |
| `updated_at` | Time the projection was derived. |
| `generation` | The tree's projection generation as of the row's last write, set by the projection triggers. |

The payload contains the person's primary and alternate names, sex, complete
birth/death/baptism/burial events, other events, family links, portrait
reference, the person's tags and each event's tags (`{id, label, color}`), and
aggregate citation, note, and media counts. A tag change refreshes the profiles
that show the tagged record in the same transaction; a rename, recolour or
merge refreshes every profile carrying the tag. Nested event values
retain qualifier, both date bounds, calendar, place ID, and place display name,
and `age`: the age the record gives for the profile's person — an individual
event's own, or this spouse's age at a family event.

The payload is compact. A field holding nothing — `None`, an empty list, a
zero count, the `exact` qualifier, the Gregorian calendar, a biological child
link — is left out and reads back as that value. Nothing is stored twice
within one profile: a union's marriage is one of its family link's `events`
(`ProfileFamilyLink::marriage()` finds it), its number of children is the
length of `children_ids`, and the occupation a card shows is the description
of the person's last occupation event (`PersonProfile::occupation()`). The
payload also leaves out `person_id`, `tree_id` and `built_at`, which are the
row's `person_id`, `tree_id` and `updated_at`; reading the row puts them back.
A union's events are still held by each spouse's profile: their `age` is that
spouse's, and a profile stays one primary-key read (§4.7).

`PROJECTION_SCHEMA_VERSION` is incremented whenever `PersonProfile` or any
nested projection type changes. Reads filter by the current version. An older
row is treated as absent and rebuilt lazily, because `#[serde(default)]` alone
would deserialize a missing new field as if it were genuine empty data. A
tree counts as materialized only when it has rows and none of them is of
another version, older or newer: rebuilding one person on demand never stands
for the whole tree, which stays outdated after a bump until every row is
rebuilt at once, by a worker's maintenance pass or by the first tree-wide
read that comes before it (§4.4). The check is two index range reads, below and above the current version,
since an index answers `<>` only by reading every row of the tree.
The initial schema defaults `schema_version` to `0`, so a row without an
explicit current version is stale rather than assumed to contain a current
payload. The schema migrations never replace this runtime version check.

**Projection generation: `projection_state`.** One row per tree, inserted
with it by a trigger, deleted with it (cascade):

| Column | Purpose |
|---|---|
| `tree_id` | Primary key and FK to `tree`. |
| `generation` | Moved by every write to the tree's `person_denorm` rows. |
| `redaction_generation` | Moved by every write to a row a restricted viewer's redaction reads. |

Triggers on `person_denorm` move `generation` in the transaction of the write
itself, whatever code path or process makes it — a mutation's refresh, an
import, a whole-tree rebuild after a `PROJECTION_SCHEMA_VERSION` change, a
person's or a tree's deletion, a cascade: under SQLite one bump per row
inserted, updated or deleted, SQLite having no statement-level trigger;
under PostgreSQL one bump per statement and tree, through the statement's
transition tables, since an import's thousands of updates of one row in one
transaction would leave as many row versions for every later read to walk.
A reader that read the generation and the rows in one read transaction
holds the rows as of that generation; while the generation it reads again
has not moved, the rows are still the table's. The tree cache relies on it
([Architecture §4.1](architecture.md#41-tree-cache)). It is one primary-key
read. The audit log could not serve: projection maintenance writes no audit
entry (§5.1).

**Row generation: `person_denorm.generation`.** The same triggers stamp
each row inserted or rewritten with the generation its write moves the tree
to, so that a reader holding the tree's rows as of generation *g* finds the
rows written since with `generation > g` — an index range read
(`idx_person_denorm_tree_generation`: `tree_id`, `generation`,
`person_id`, which also answers the tree's person ids alone). The
application never writes the column. A stamp is past every generation
committed before its own transaction commits, which is what makes the
range read complete:

- under SQLite the insert and update triggers stamp the row after moving
  the generation, by an update of `generation` alone — the update trigger
  is declared on the other columns, so the stamp does not fire it — and
  the single writer lets no other transaction commit in between;
- under PostgreSQL a `BEFORE INSERT OR UPDATE` row trigger locks the tree's
  `projection_state` row and stamps the row with the generation it reads
  plus one; the statement trigger then moves the generation, once or, for
  an upsert, twice. The lock is the one the first write of a transaction
  to the tree takes anyway (below), so two writers of a tree stamp one
  after the other and the second reads what the first committed.

A row deleted leaves no stamp: a reader tells a deletion from the tree's
row count, and then reads the person ids from the index to find whose.

`redaction_generation` is the same contract for the redactions the tree
cache keeps for restricted viewers. Triggers move it on every insert,
update and delete of the tree's rows in `tree` (updates), `person`,
`family`, `family_spouse`, `family_child`, `event`, `citation`, `note`,
`media`, `media_link`, `vignette`, `source`, `source_repository`,
`repository`, `place`, `person_visibility`, `privacy_exclusion`,
`excluded_person`, `access_scope` and `access_scope_person`, and on the
changes of `tree_membership` (`role`, `scope_id`, `expires_at`, deletion)
and `share_link` (`revoked_at`, `scope_id`, `expires_at`, deletion) that
end or change a viewer's access. Each of those rows names its tree in its
own `tree_id`. Under SQLite one bump per row, as above. Under PostgreSQL one bump per transaction and tree: a write
statement's transition tables name the trees it touched, and a
transaction-local setting (`oxidgene.redaction_touched`) records those
already moved, since a reader stamping a redaction needs the value to
differ once the transaction commits, not once per row. The first write of
a transaction to a tree therefore locks the tree's `projection_state` row
until it commits; the SOSA triggers on family links and on deleted
families and persons, and the rebuilds of an exclusion union and of an
access scope, take it before `sosa_state` and the scope's row, so every
writer takes the three in that one order and two writers of a tree never
wait on each other in a cycle.

### 4.2 Pedigree assembly

Pedigrees are computed on request and are never stored as a second projection.
The API:

1. runs the bounded recursive ancestry/descendant traversal;
2. loads reached `person_denorm` rows in a batch — or borrows them from the
   tree's decoded projections when the tree cache keeps them and the
   projection generation has not moved, in which case the tree's
   materialization check is skipped too, the cached projections having been
   read from a materialized tree at that generation
   ([Architecture §4.1](architecture.md#41-tree-cache));
3. lazily rebuilds missing or stale profiles;
4. assembles nodes and family edges for the requested depth window.

Nodes carry whole projected birth and death events rather than extracted year
and place strings. A missing birth date may fall back to baptism; a missing
death date may fall back to burial. Each event retains its own precision.

A family's children who are not nodes — siblings of the window's persons,
read from one parent's projection — are its `members`, reduced to what a
chart draws of them: name, sex, and birth and death as a
`PedigreeMemberEvent` (kind, whole date, the line written under it, tags),
without the event, place and name identifiers or ages of a node's events
([API](api.md)).

Each family lists its spouses husband first, wife after, whichever person
the window was drawn around, so a pedigree reads the same on every request.

A batch of pedigrees runs these steps once for all its roots: one recursive
traversal per direction seeded with every root, then one batch read per
step for the union of the windows, each window then assembled from what was
read. Its cost follows the depth, never the number of roots.

A node's `sosa_ancestor` mark is read from the stored SOSA ancestry (§4.8),
one indexed lookup for every node of the windows.

Expansion returns only nodes and edges beyond the depth already held by the
client. The opposite loaded depth is part of the request so crossing edges are
complete.

### 4.3 Search projection: `person_search` and `person_search_token`

Search rows are rebuilt or upserted by `PersonSearchRepo` whenever names,
identity events, or related display fields change. Every name they match is
folded once, in Rust, as in [Cross-cutting Rules §3.6](cross-cutting.md) —
queries are folded the same way — so the database compares bytes and never
folds; original-cased fields are kept for display, and the UI never
reconstructs a name by splitting `display_name`. Search ordering, filters,
and API pagination are documented in [API](api.md).

**`person_search`, one typed row per person.**

| Column | Type | Notes |
|---|---|---|
| `person_id` | UUID v7 | PK; FK → Person (cascade) |
| `tree_id` | UUID v7 | |
| `surname_key` | Text, byte order | The primary surname, particle included, folded: the name order's first key and half of a homonym's name |
| `given_key` | Text, byte order | The primary given names, folded: the name order's second key |
| `maiden_key` | Text? | The maiden name, folded |
| `sex` | `Sex` | |
| `birth_year`, `death_year` | Integer? | The years a pedigree card shows (below), as numbers |
| `birth_qualifier`, `death_qualifier` | `DateQualifier` | The precision of each year |
| `date_sort` | Date? | What the birth order sorts by |
| `display_name`, `surname_display`, `given_names_display` | Text | As written |
| `birth_place` | Text? | |
| `spouse_names` | Text | Every spouse's display name, joined by U+001F, a control character no name contains |
| `father_name`, `mother_name` | Text? | |
| `children_count` | Integer | Across every family the person is a spouse in |

Indexes: `(tree_id, surname_key, given_key, person_id)` — a page of a browse
or of a name order is one range of it, a tree's rows are counted from it
alone, and a homonym is one equality on it — and `(tree_id, birth_year,
person_id)`, for a search on birth years alone.

**`person_search_token`, the words.** One row per distinct folded word of a
person: the words of their primary surname, given names and maiden name,
of their birth and death years as shown (four digits at least, `0850`), and
of their spouses', father's and mother's surnames and given names.

| Column | Type | Notes |
|---|---|---|
| `tree_id` | UUID v7 | Key, first column |
| `token` | Text, byte order | One folded word; key, second column |
| `person_id` | UUID v7 | Key, third column; FK → `person_search` (cascade) |
| `fields` | Integer | The fields holding the word, one bit each: surname 1, given names 2, maiden name 4, birth year 8, death year 16, a spouse's surname 32 and given names 64, the father's 128 and 256, the mother's 512 and 1024 |

The key `(tree_id, token, person_id)` is the table on SQLite (`WITHOUT
ROWID`); on PostgreSQL its index carries `fields` (`INCLUDE`), so a range
is read from the index alone. An index on `person_id` finds a person's
words when their row is replaced or deleted, and serves the foreign key's
cascade.

**Byte order.** The keys and the words are compared byte by byte on both
backends — SQLite's default `BINARY` collation, PostgreSQL's `COLLATE "C"`
on those columns — which is code point order, as UTF-8 is. A word prefix is
then one range of the key: `token >= 'abc' AND token < 'abd'`, the upper
bound being the prefix with its last character moved to the next code
point. A linguistic collation would ignore spaces and interleave cases, and
make neither the range nor the name order the same on both backends.

**How a search reads.** Each word to match — a word of the free text, in
the person's own fields (mask 31), or a word of a name filter, in that
filter's field — is one range of the words' key, filtered on `fields`; the
ranges are intersected (`INTERSECT`), and the matching rows are read by
primary key (`person_id IN (…)`). Those ranges are already the tree's, so
the rows are not filtered by tree again: the only index the planner is
offered for them is their primary key. A search without a word — browse,
birth years alone, an event, media or tag filter — reads the tree's rows
through their own indexes. The other filters (sex, years, events, media,
tags, the viewer's hidden persons) are conditions on those rows. A page is
in the order asked for with `person_id` last, so that every page of one
search is in one order. A search with words reads and sorts all its
matches for the page, so the page counts them as it reads them (`COUNT(*)
OVER ()`), and a separate count runs only for a page past the last match.
A search without words counts from the tree's index alone first, then,
unless the page lies past the last match, reads it: a browse in name order
reads a page of the name index and sorts nothing. The SQL plans guard checks the statements on
SQLite and the repository tests check them on PostgreSQL ([Development
§2.8](development.md#28-guards)).

The close relatives' names are words of the person's own row, so a result
can name who someone married or descends from without a second request,
and the `spouse_*`, `father_*`, and `mother_*` filters are folded exactly
like the subject's own name. The free text never matches a relative's
word: searching a name must return that person, not everyone related to
someone of that name. Each spouse's name is its own words, so a filter
cannot match across two spouses.

Birth and death years are dated the way a pedigree card dates them — falling
back to the baptism and the burial when the primary event carries no date — and
each year is stored beside its own `DateQualifier`. The qualifier stays a
separate column rather than being folded into the year, because only the
UI knows how to word it in the reader's language.

The tables have no `schema_version` of their own. They are repopulated by
way of `PROJECTION_SCHEMA_VERSION`: a bump makes `person_denorm` read as
stale, which makes `ensure_materialized` rebuild the tree, which replaces
every search row and word. Changing the set of columns therefore needs both
a schema change and a version bump.

**Measured.** On the generated tree of 100,000 persons of `just
scale-large` (release build with LTO, SQLite, on a loaded machine; the
median of seven requests through the API), against the FTS5 table and
`LIKE` filters this replaced: a surname typed (`surname=Ash`, 3,880
matches) 34 ms against 119 ms; a given name with it (14 matches) 12 ms
against 181 ms; a surname with birth years (926 matches) 30 ms against
146 ms; free text (`q=Arthur Ash`, 175 matches) 24 ms against 15 ms; the
browse of the whole tree in name order 22 ms against 749 ms, its page read
from the name index instead of sorting the tree. Those searches with words
were measured counting their matches in a statement of their own, since
folded into the page. On PostgreSQL, timed in the database
(`EXPLAIN ANALYZE`) on a loaded machine, a surname typed takes 25 to 40 ms
against 21 to 24 ms, the planner joining the word range to the tree's rows
by hash, and a given name with it 6 ms against 22 ms. The price is room: on SQLite 115 MiB for the
rows, their indexes and the words (the words' key 42 MiB, their person
index 40 MiB) against 52 MiB; on PostgreSQL the words' heap and key take
more, and a whole-tree rebuild leaves them bloated until autovacuum runs
(384 MiB measured right after one, against 74 MiB); and about 20 s more
processor time to write a tree's rows on import.

### 4.4 Refresh and consistency

Every mutation that can affect a profile computes the affected person set and
refreshes those rows in the same database transaction as the normalized write.
The response is returned only after commit, guaranteeing that a subsequent
read cannot observe new domain data with an old projection.

The affected set includes the directly changed person and any relatives whose
display name, family link, portrait, event, aggregate count, or pedigree card
depends on that change. The algorithm lives in
`oxidgene-service/src/profile/invalidation.rs`; repository methods accept a generic
SeaORM `ConnectionTrait` so they work on a transaction as well as a pooled
connection.

How far the set reaches depends on what changed. A family *event* alters no
name and no count, so rebuilding the two spouses is enough. Deleting a family
also removes its children's parent link, so the set covers every member. Either
way the set stays one hop wide, which is exactly as far as a projection reaches.

**A refresh reads what its persons need, whatever their number.** An
affected set is 2 to 10 persons for an ordinary mutation and thousands for
a place, a tag, a source or a surname many persons carry. It is refreshed
500 persons at a time: each slice reads the rows those persons'
projections are made of — the persons, their families and those families'
members with their names, their events and places, portraits and tags, and
their citation and note counts, grouped by person — builds the
projections, on the blocking pool past a few dozen persons, and writes
them with their search rows before the next slice is read. Nothing of the
tree outside the set and its families is read and no more than a slice is
held, so a refresh costs what its set does and nothing for the tree around
it: there is no size past which a refresh reads the whole tree. On a
generated tree of 100,000 persons (release build, SQLite), renaming a
place 60 persons were born at went from 14 s of processor time and 2.3 GiB
of resident memory, the whole tree read and held, to 0.05 s within the
memory the process already had, and one 2,000 were born at from 15 s to
2.1 s.

Whole-tree imports and explicit maintenance rebuilds perform idempotent bulk
work. On every tree-wide read, `ensure_materialized` checks that the tree is
materialized (§4.1) and rebuilds it when it is not.

**A whole-tree rebuild is that refresh over every person.** It reads the
tree's live person ids — 16 bytes each, all that stays in memory from one
end to the other — and builds them in id order, the order persons were
created in, so that a slice's relatives are mostly in it; each slice is
read, built and written as above, within the rebuild's one transaction.
Its memory is therefore a slice's, whatever the tree. Importing a
generated tree of 100,000 persons (release build, SQLite), the projection
phase peaked at 280 MiB of resident memory, and at 300 MiB for 300,000
persons, where reading all the tree's rows to build it from peaked at
1.9 GiB for the 100,000; a rebuild alone peaked at 120 MiB against
1.6 GiB. It pays for that in reads: a slice reads its persons' relatives,
most of whom another slice builds, so a rebuild takes about twice the
processor time it did — 61 s against 32 s for those 100,000 persons,
5.6 s against 2.7 s for 10,000.

**A whole-tree rebuild is atomic and runs once.** It deletes the tree's
projections and search rows and writes them again in one transaction on the
writer — the import's or the duplication's own, or one the rebuild opens
(`ProfileService::rebuild_tree`: the lazy rebuild, the admin operation, a
surname re-cut at its particle). Readers therefore see the tree as it was
until the rebuild commits, never a part of it: no read finds the tree
materialized on a subset of its rows. One rebuild runs at a time per tree.
The transaction first takes the tree's `projection_state` row — a lock on
PostgreSQL, the single writer on SQLite — then checks again whether the
tree is materialized, so a rebuild that waited for another finds its work
done and writes nothing, whichever process ran it. Within a process the
requests that find a tree unmaterialized wait at a gate for the one
rebuild instead of each holding a connection (one gate per tree on
PostgreSQL, one for every tree on SQLite, whose rebuilds hold the only
writer one after another). The rebuild runs on a task of its own: a
request that stops waiting — a client gone, a timeout — does not undo it
for the others.

**What the first read after an upgrade returns.** Current, complete data:
there is no "being rebuilt" answer, on either API surface, so a read that
finds its tree outdated waits for the tree's rebuild. To spare readers that
wait, every worker — the web worker pods, the worker embedded in the
desktop and in a SQLite server — rebuilds the trees holding projections of
another version in its maintenance pass, at start and every six minutes
([Architecture §6](architecture.md#6-asynchronous-processing)), one tree at
a time through the same rebuild. Which trees are outdated is read from the
rows themselves (two index probes per tree), so the work to do survives a
restart without a job of its own; a read arriving before the worker
reached its tree runs or awaits that tree's rebuild. Rows an older process
still running writes during a rolling upgrade outdate their tree again, and
the next pass rebuilds it.

### 4.5 Deletion and recovery

Deleting a tree flags it and returns; a background worker then purges its rows,
its media files with the crops stored of its vignettes, and its jobs' files. On SQLite nothing of the purged tree
stays readable in the database file. Its deletions run with
`PRAGMA secure_delete` on, set for their transaction's connection and restored
after, so SQLite overwrites the deleted bytes with zeros as it frees them: the
cost is that of the tree, not of the file; the search rows and their words go
with the tree's persons, by cascade, like every other row. The purge then gives
the freed pages back to the file system with
`PRAGMA incremental_vacuum` and empties the write-ahead log, whose older frames
still hold the pages as they were, with a `TRUNCATE` checkpoint. The
incremental vacuum needs `auto_vacuum = INCREMENTAL`, which only takes effect
when set before the first table: every connection sets it, so a database file
the application creates has it. In an older file it does nothing until the
startup reclaiming pass rewrites the file with `VACUUM`, which that pass does
only past 20 MB of free pages; a file in incremental mode reclaims its free
pages at every start instead.
On PostgreSQL deleted rows' space is reused by autovacuum over time; nothing
rewrites it at once.

- A deleted person's `person_denorm`, `sosa_ancestor`, `person_visibility`
    and search rows, with the search row's words, go with them (cascade);
    their relatives' are rewritten in the deletion's transaction.
- Dropping projections does not remove domain data; rows rebuild lazily.
- A failed or rolled-back mutation leaves neither normalized changes nor new
    projection payloads.
- Projection rows survive application restart in the same database.
- There is no Redis or disk-snapshot projection backend. The tree cache's
    decoded projections are a copy of the table's rows, used only while the
    projection generation (§4.1) has not moved.

### 4.6 Code ownership

| Area | Location |
|---|---|
| Projection types | `oxidgene-core/src/projection.rs` |
| `person_denorm` entity and repository | `oxidgene-db` |
| Search entity and repository | `oxidgene-db` |
| Builder, invalidation, and service | `oxidgene-service/src/profile/` |
| SOSA ancestry: tables and triggers, repository | migration, `SosaRepo` in `oxidgene-db` |
| SOSA ancestry: walk and numbering | `oxidgene-service/src/profile/sosa.rs` |
| REST and GraphQL contract | [API](api.md) |

`oxidgene-ui` depends on projection types through `oxidgene-core`; it does not
depend on the database or API implementation crates.

### 4.7 Performance targets

- A single current profile read should be a primary-key lookup.
- Pedigree assembly should issue bounded traversal and batched profile reads,
    never one profile query per node.
- An index exists for a read that uses it. The unique `(tree_id, id)` index
    of a record table, the target of the composite foreign keys, is also what
    a list of the tree's records pages through in id order; a `tree_id`
    index of its own is
    not created where a composite index already leads with `tree_id`, and a
    column no read filters by equality or range is not indexed: every index
    is paid for by every import's inserts. A person name's surname is
    indexed with its tree, `(tree_id, surname)`, so the dictionary's usage
    list and descent read one tree's names. The person name's given names
    (read only by substring) and the event's `date_sort` (whose one range read,
    the media library's year filter, is answered faster from the tree's media
    than by scanning every tree's dated events) carry none.
- A page of a list sorts nothing: the index it reads leads with the
    filter's equalities and ends with the column it orders by, so a page
    costs its rows, not the tree's. `(tree_id, id)` serves the record lists,
    a tree's invitations and its share links, `(tree_id, person_id)` a page
    of projections, `(audit_entry_id, id)` the versions of a history entry.
    The persons last edited, ranked by their latest history entry, are an
    order computed per person that no index holds. The SQL plans guard
    checks the large tables ([Development §2.8](development.md#28-guards)).
- Search reads its words as ranges of their key and its rows by primary key
    or through their tree's indexes, the same statements on both backends
    (§4.3); ordinary list APIs avoid offset scans.
- A whole-tree rebuild holds a slice of the tree in memory, never the tree
    (§4.4).
- Refresh latency is part of mutation latency and must remain bounded to the
    affected set — in statements, in time and in memory, whatever the size
    of the tree around it (§4.4); whole-tree rebuilds are reserved for
    imports, maintenance, or schema-version changes.

### 4.8 SOSA ancestry: `sosa_ancestor`

The tree's SOSA root and every ancestor of it are stored, with their
SOSA-Stradonitz numbers, so that marking the SOSA ancestors of a pedigree or a
person page, or numbering a person, is an indexed read rather than a walk of
the root's whole ancestry (thousands of persons and tens of milliseconds on a
real tree, once per request).

| Table | Column | Purpose |
|---|---|---|
| `sosa_ancestor` | `person_id` | Primary key and FK to `person` (cascade). |
| | `tree_id` | FK to `tree` (cascade), indexed: a rebuild replaces a tree's rows. |
| | `sosa_number` | The person's number, or `NULL` for an ancestor the numbering cannot place. |
| `sosa_state` | `tree_id` | Primary key and FK to `tree` (cascade); one row per tree, inserted with it. |
| | `generation` | Moved by every change to an input of the ancestry. |
| | `built_generation` | The generation the stored rows were built from; `NULL` before the first build. |

**What is stored.** The root, when it is a person of the tree, and every
person reached from it upwards — a person's parents are the spouses of the
families they are a child of — at most 64 generations up, since the
schema does not prevent a cycle. The root is 1; a husband is `2n` and a wife
`2n + 1` of the child numbered `n`. Through pedigree implex a person is reached
by several paths: the shortest wins, then the lowest number. A spouse who is a
family's partner, neither husband nor wife, is an ancestor without a number, and
so is every ancestor reached only through one; so is any ancestor beyond
generation 62, whose number would not fit the signed 64-bit integers both
backends share.

**Keeping it current.** Database triggers move the tree's `generation` on
every write that can change the ancestry, whatever code path makes it —
mutations, imports, merges, restores and purges alike: a `family_child` or
`family_spouse` row inserted or deleted, or updated in its family, its person or
(a spouse's) role; a family or a person deleted; the tree's
`sosa_root_person_id` changed. The rows are current while `built_generation`
equals `generation`. The first read that finds them stale rebuilds them in one
transaction on the writer, one query per generation, reading the generation
before any family link, so a change committed meanwhile leaves the result stale
rather than marked current. On PostgreSQL the rebuild holds the state row
locked, which also keeps two rebuilds of one tree from interleaving. A
mutation therefore pays only the trigger's one-row update; the rebuild is paid
once, by the next read that needs the marks.

A migration that ships another way of numbering moves the `generation` of every
tree itself (`UPDATE sosa_state SET generation = generation + 1`): the rows an
earlier build stored are then stale like any other. The exclusion unions and
the access scopes, stamped with the same generation, are rebuilt with them.

The family links move the generation once per statement and tree under
PostgreSQL, through the statement's transition tables, as the projection
triggers do (§4.1): an import writes a tree's links in a few statements, and
one update of the state row per link would leave as many dead versions of
that one row for every later read to step over. An update that changes
neither a link's family, nor its person, nor a spouse's role names no tree
and moves nothing. The move is per statement and not once per transaction,
unlike the redaction generation's: the exclusion union and the access
scopes (§6.5, §6.9) are rebuilt inside the transaction that changes the
links and stamped with the generation they read, so a link written after
such a rebuild has to move it again. SQLite has no statement-level trigger
and moves the generation per link, an update in place that leaves nothing
behind. Its redaction triggers stay per row for the same reason, and stay
in the schema: a web deployment can run on SQLite — the chart's ephemeral
mode ([Quickstart §4](quickstart.md#4-deploy-to-kubernetes-with-helm)) —
and redacts there as it does on PostgreSQL.

**Readers.** The person page bundle's `sosa_number` and `sosa_ancestor_ids`,
the person read's `sosa_number`, and the pedigree nodes' `sosa_ancestor`
([API](api.md)). The lookup by SOSA number (`/persons/sosa/{number}`) walks
down from the root one parent at a time and does not read the table: it
answers for any of a person's numbers, not only the lowest.

---

## 5. Change History

Every write to a tree is recorded, and the past states of the tree's
genealogical records are kept so that any two states can be compared field by
field and an earlier one restored. The history holds no copy of live data: it
stores the states writes replaced, and a record's current state is its live
rows. Source of truth in code: `oxidgene-core/src/history.rs` (types),
`oxidgene-db/src/repo/history.rs` (storage and presentation),
`oxidgene-db/src/repo/snapshot.rs` (building and restoring snapshots), and
`oxidgene-service/src/service/history.rs` (recording and restore).

### 5.1 Audit log: `audit_entry`

One row per write, in the write's own transaction: a write that rolls back
leaves no entry, and no entry describes a write that did not happen.

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK — its time order is the log's order |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `occurred_at` | DateTime | |
| `category` | String | `data`, `settings`, `media`, `import`, `export`, `history`, `access` |
| `action` | String | `create`, `update`, `delete`, `merge`, `import`, `export`, `revert` |
| `entity` | String | Kind of row written: `person`, `person_name`, `event`, `event_witness`, `family_spouse`, `record_tag`, `tag`, `vignette`, `portrait`, `family_name`, `occupation`, … |
| `entity_id` | UUID? | The row written, when there is a single one |
| `subject` | String? | Kind of record the write is about: `person`, `family`, `place`, `source`, `repository`, `media`, `tree` |
| `subject_id` | UUID? | That record |
| `label` | String? | The subject's display name at the time — it outlives a later rename or deletion |
| `details` | JSON? | `AuditDetails`: `format`, `file_name`, `count`, `event_type`, `version`, `other_label`, `new_label` (the name a family-name rename gave), `scope` (the target JSON text an export was limited to) — only what applies |
| `author_kind` | String | `user`, `api_client`, or `local` — the desktop's user and the `none` mode's ([Authorization §9.1](authorization.md#91-authors-in-the-change-history)) |
| `author_user_id`, `author_api_client_id` | UUID? | The user and the API client; no foreign key, an erased user stays a tombstone |
| `author_client_id` | String? | The OAuth client the write came through |

What is recorded:

| Category | Writes |
|---|---|
| `data` | Persons, names, distinct-person confirmations, merges, families, spouse and child links, events, witnesses, places, sources, repositories, sources' repository links, citations, notes, surname particle re-cuts, family-name renames, and tags: the vocabulary (`tag`) and the tags put on or taken off records (`record_tag`), except a medium's tags, which are `media` |
| `settings` | Creating, updating and deleting the tree itself |
| `media` | Documents, pages, uploads, metadata, page order, vignettes, media links, portraits, notes about a media, and the tags put on or taken off a document |
| `import` | Completed GEDCOM, GEDZIP, GeneWeb and Geneanet imports, and the tree a duplication creates (`format: duplicate`) |
| `export` | Completed GEDCOM and GEDZIP exports, and the tree a duplication copies |
| `history` | Restores |
| `access` | Who may see and do what with the tree, web build only: memberships granted, changed or ended and the ownership handed over (entity `membership`, about the tree), exclusions from sharing created or removed (entity `privacy_exclusion`, about the root); no version |

Projection maintenance (rebuilding or dropping `person_denorm`) derives data and
changes none, so it is not recorded. Every entry names its author, the viewer
the write acted for, and the OAuth client it came through; a job's entries
name the actor recorded at submission. The desktop and the web build's `none`
mode record author `local`, so a write by an assistant through the stdio MCP
write tools is recorded exactly as the same write made in the application or
over REST or GraphQL ([Assistant Access §7.5](mcp.md)). Reading the log
fills the author's `display_name` from the user row, `null` for an erased
user.

A bulk tag change writes one entry for the whole change, in its transaction:
`entity` `record_tag`, `entity_id` the tag, `action` `create` when it adds the
tag and `delete` when it removes it, `details.count` the persons changed, and no
subject, since the change names no single record. Nothing is versioned, as for
any tag write. A change that alters no link writes no entry.

An event write names the event's owner as its subject and its type in
`details.event_type`; a write on a note or citation names what the note or
citation hangs off. Imports and exports run in transactions of their own and
record their entry once they complete; an import or an export is about the
tree, its subject.

The log is read newest first, by tree, optionally narrowed to one category or
to one subject; an index leads with `tree_id` for each of those three reads
and ends with `id`, so a page of the log is an index range in its own order.

### 5.2 Versions: `record_version`

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `audit_entry_id` | UUID v7 | FK → `audit_entry` (cascade) — the write that replaced this state; its `occurred_at` is the state's end |
| `record_type` | String | `person`, `place`, `source`, `repository`, `tree` |
| `record_id` | UUID v7 | The record; the tree's own ID for `tree` |
| `version` | i32 | 1 for the oldest state stored, then one more per state; unique with `(record_type, record_id)` |
| `deleted` | bool | The record did not exist in this state: a *deleted state*, the record's absence between a deletion and the restore that ended it |
| `snapshot` | JSON? | `RecordSnapshot`, tagged by `type`; null for a deleted state |
| `labels` | JSON? | `[{ id, label }]` for everything the snapshot names by ID; null with the snapshot |
| `attachments` | JSON? | `Attachments`: what hung off the record in this state besides its snapshot (below); null when nothing did, and for a deleted state |

Neither table references the records it describes: a history must outlive
them. A deleted record's history is all that is left of it.

**What a snapshot holds.** A person's snapshot is everything their profile shows
except media and tags: sex, privacy, every name, their own events with each event's
witnesses, notes and citations, their own notes and citations, the families
they are a child of, and the families they are a spouse in — each with its
privacy, all its spouses and children, and its events, notes and citations.
A place's snapshot is its name and coordinates; a source's,
its fields and notes; the tree's, its name, description, default privacy, SOSA
root, "self" person and submitter. A source's snapshot also lists its repository links —
repository, call number, medium, order — with the repositories' names in
`labels`; a repository's holds its name, address, contact details and notes. A
family event's snapshot lists the spouses' ages, by membership.

**What hangs off a record.** Tags, media links, a portrait, identification
boxes, distinct-person confirmations and kept GEDCOM are not part of a
snapshot: writing any of them versions nobody — a tag put on, a medium
linked, a box attributed are audited, never versioned — two states are
compared on their snapshots alone, and the history's reads never return
them. But a deletion takes them, so each stored state keeps them beside its
snapshot, in `attachments`, as they were when the write replaced the state,
for the record and for every record its snapshot holds:

| Attachment | Kept with the state of | Restored (§5.3) |
|---|---|---|
| Tags | The record, and what its snapshot holds: a person's events, notes, citations and unions (the families) with their events, notes and citations; a source's and a repository's notes; a place | When the tag still exists |
| Media links | A person, their events, their unions and the unions' events; a source | When the medium still exists and is not linked to that record already, and an event's when the medium documents no other event since — a medium documents one event; under its ID, or a new one when a merge moved that row onto another person |
| Portrait | A person: the medium or the box they chose | When they chose none since and the picture is still there; otherwise their other pictures stand in, as for anyone who chose none |
| Identification boxes | A person, for the boxes showing them; their events and their unions' events, for the boxes standing as evidence for them | When the box still exists and has no other attribution since |
| Distinct-person confirmations | Both persons of the pair | When the other person exists: restoring the second of two deleted persons brings the pair back |
| Kept GEDCOM | A person and the families of their unions; a source; a repository | Under its ID, or a copy under a new one when a merge moved the row onto the person kept |

Left out: a medium's place (`media.place_id`), a field of the medium, which
is not versioned; notes about a medium, which are the medium's; the
witnesses a person was on others' events, which are those owners' states;
the tree's own kept GEDCOM (its submitter).

**References are IDs.** A snapshot names places, sources, witnesses, spouses,
children and parent families by ID only, and their display labels travel beside
it in `labels`. Renaming a place or a relative therefore versions nobody else,
while a version still reads as it did when it was stored.

**When a state is stored.** Before it writes, a write names what it will touch
— a person, a family (its spouses), an event (its owner), a place, a source, the
settings — and those records are read as they are: families and events resolve
to persons through the links as they stand before the write, and a record the
write links in, such as a new spouse, is named directly. After the write each
one is read again, and what it was before is stored only when the write changed
it:

- a record the write left equal stores nothing, so a write can name generously;
- a record the write created had no prior state and stores nothing;
- a changed record stores the state it had, unless that state equals the
  latest one already stored;
- a record the write deleted — a deletion, a merged duplicate, a place or a
  repository merged into another — stores the state it had, always, so that
  a deleted record's history ends on its last state, which is all a restore
  needs;
- a deleted record brought back by a restore stores a **deleted state**:
  deleted, no snapshot, the record's absence the restore ended.

A deletion is therefore one shape in the history: a stored state, which the
write that deleted the record produced the version after, and that version
deleted — the current one while the record stays deleted, a stored deleted
state once a restore brought it back.

Adding a child to a family therefore stores the prior state of both spouses
and of the child; renaming the father stores only his. Imports store nothing —
what they bring is live, and a record nobody changed has no past state — and
nor do exports and media writes. Everything happens in the write's transaction.

**Reading versions.** A record's versions are its stored states, numbered from
1, followed by its live state, numbered one past the last stored one and marked
`current`. A record with no stored state has a single version, its live one.
The current version is deleted when the record is gone; a deleted state,
stored or current, has no snapshot. Each version carries the write that
produced it: the one that stored the version before it, or for version 1, the
write that created the record — its `create` entry — or else the first import
completed once the record existed, or nothing when neither was recorded. A
record a deletion took has no row to tell when it was created: its ID, a UUID
v7, carries the instant it was minted, which is when. The
changes of one audit entry are the states it stored, each beside the version
that follows it.

A person is *recently modified* when a recorded write names them as its
subject; imports and exports are about the tree and do not count.

### 5.3 Restoring a version

A restore writes a version's snapshot back over the live rows, keeping every
ID, in one transaction with the projection refresh of everyone it reaches. It
is a write of its own: it records a `revert` entry naming the restored version
and stores the states it replaces, so a restore can itself be undone; the state
it restores becomes the record's current version. Restoring the version a
deletion stored re-creates the record under its ID, with the creation time its
ID carries. Before writing, the restore names everyone it can change: the
person's relatives now, the relatives and families the snapshot names with
their members, and the places and sources it may bring back.

| Record | What a restore does |
|---|---|
| Person | Re-creates the person if a deletion took them, and sets sex and privacy. Names are replaced by the snapshot's. Own events, notes and citations absent from the snapshot are deleted, and the snapshot's come back, updated or re-inserted, with their witnesses, notes and citations. Parent links to families that still exist are restored and others dropped. For each union, the family is updated or re-created with its privacy, spouses, children, events, notes and citations; the person leaves the families the snapshot does not list |
| Place | Updates the place, or re-creates it with its ID if it was deleted |
| Source | Updates the source, or re-creates it with its ID if it was deleted, and restores its notes and its links to the repositories that still exist |
| Repository | Updates the repository, or re-creates it with its ID if it was deleted, and restores its notes |
| Tree | Restores the settings; a SOSA root or "self" person who no longer exists is cleared |

References to persons that no longer exist — a witness, a spouse, a child — are
dropped rather than resurrected: restoring one person never brings back
another. A deleted place an event needs is re-created from the last snapshot
its history stored, or from the label recorded with the snapshot; a deleted
source a citation needs likewise, from its last stored state or its title —
each with what its last state kept hanging off it. A deleted state cannot
itself be restored: the version before it is the state to go back to.

Once the rows are written, the restore brings back what the version kept
hanging off them (§5.2) and the tree lacks. It only adds: a tag, a link, an
attribution made since stays, whatever the state restored — writing them
versions nobody, so a version cannot tell when they changed, and taking one
away would undo a write the history does not show. A link whose other end is
gone — a tag, a medium, a box or a person deleted since, a medium documenting
another event, a box attributed to someone or some event else — is skipped,
and the restore's entry lists each in `details.skipped`, as `{ kind, id }`
(`kind` `tag`, `media`, `identification` or `distinct_person`, `id` the
record at the other end). A link to one of the record's own rows the restore
could not bring back — a citation of a source it could not re-create — goes
with that row, unreported.

---

## 6. Accounts and Access

The tables of EPIC G, specified in [Authentication](authentication.md),
[Authorization](authorization.md), [Privacy](privacy.md) and
[Messaging and Notifications](messaging.md). `app_user` (§6.1),
`tree_membership` (§6.2), the invitations (§6.3), the share links (§6.4),
the access scopes (§6.5), `access_event` (§6.7), `person_visibility`
(§6.8), the exclusions (§6.9), the authors, actors and tree visibility
of §6.10, and the notifications, their preferences and the mail outbox of
§6.11 exist; the others are planned and arrive with their phase. Each
is added by a migration. They are part of the one schema both
backends share; only the web build writes them, and they stay empty on the
desktop ([Authentication §7](authentication.md#7-web-build-only-the-desktop-is-unchanged)).
Every key is a UUID v7. The enumerated columns access is decided on —
`app_user.instance_role` and `status`, the `role` of `tree_membership` and
`tree_invitation`, `person_visibility.privacy` and `tree.visibility` — carry
a `CHECK` holding them to their values, and a reader meeting any other value
takes the least privilege: role `visitor`, status `deactivated`, privacy
`private`, visibility `private`. A tree's purge deletes its rows of §6.2 to §6.9 —
but its access events, which outlive it until their retention (§6.7) — and
deprovisions its API clients at the provider.

### 6.1 `app_user`

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `issuer`, `subject` | String? | The identity: unique together while set; cleared on erasure |
| `email` | String? | As the provider gives it, compared case-insensitively |
| `email_verified` | bool | |
| `provider_name`, `username` | String? | `name` (else `preferred_username`) and `preferred_username`, refreshed at sign-in |
| `display_name` | String? | The name the user set on their profile; when null, `provider_name` is shown |
| `locale` | String? | The language chosen on the profile, else the provider's `locale` |
| `avatar_sha256` | String? | The uploaded avatar's hash, naming its files `users/{id}/avatar/{sha256}-{256,64}.jpg` in the `MediaStore`; null for the generated avatar ([Authentication §6.7](authentication.md#67-profile-and-avatar)) |
| `avatar_updated_at` | DateTime? | |
| `instance_role` | String | `admin` or `user` |
| `can_create_trees` | bool | |
| `status` | String | `active`, `deactivated`, `erased` |
| `created_at`, `updated_at`, `last_sign_in_at`, `deactivated_at?`, `erased_at?` | DateTime | |

Sessions are not stored here: they live in the session store
([Authentication §4.5](authentication.md#45-session-store)).

### 6.2 `tree_membership`

| Column | Type | Notes |
|---|---|---|
| `id` | UUID v7 | PK |
| `tree_id` | UUID v7 | FK → Tree (cascade) |
| `user_id` | UUID v7 | FK → `app_user`; unique with `tree_id` |
| `role` | String | `owner`, `editor`, `guest`; a unique partial index allows one `owner` per tree |
| `scope_id` | UUID v7? | FK → `access_scope` (cascade: removing a scope ends the membership it limited, never widens it) |
| `self_person_id` | UUID v7? | FK → Person (`SET NULL`): the member's "Who am I?" person. A merge moves it to the person kept |
| `expires_at` | DateTime? | Past it the membership grants nothing; the worker's maintenance pass deletes it |
| `created_by` | UUID v7? | The user who shared |
| `created_at`, `updated_at` | DateTime | |

### 6.3 `tree_invitation`

`id`, `tree_id` (cascade), `email` (lower-cased), `role` (`editor`, `guest`),
`scope_id?` (cascade), `membership_expires_at?`, `expires_at`, `created_by?`,
`created_at`, `last_sent_at?`, `accepted_at?`, `accepted_by?`,
`declined_at?`, `revoked_at?`. Indexed by `email` for the matching at
sign-in, and by `(tree_id, id)`, the order the owner's list pages in; a
unique partial index allows one unanswered
invitation (none of `accepted_at`, `declined_at`, `revoked_at`) per
address and tree, so concurrent invitations of one address mail it once,
and inviting an address again first deletes its invitation that expired
unanswered. The worker's maintenance pass deletes the
invitations no longer pending: expired, answered or revoked. Erasing an
account deletes those addressed to its verified address and clears it as
their author or acceptor.

### 6.4 `share_link`

`id`, `tree_id` (cascade), `token_hash` (the token's SHA-256,
base64url, unique), `label?`, `scope_id?` (cascade), `expires_at?`,
`created_by?`, `created_at`, `revoked_at?`, `last_used_at?`, `use_count`.
Indexed by `(tree_id, id)`, the order a tree's links are listed in. The grants a browser holds are not stored here but in
the session store, by the digest of its `__Host-oxidgene-share` cookie
([Authorization §6.3](authorization.md#63-share-links)).

### 6.5 `access_scope` and `access_scope_person`

`access_scope`: `id`, `tree_id` (cascade), `definition` (JSON: `kind`,
`person_id`, `depth?`, `include_self`, `include_spouses`, `collateral`),
`built_generation?`, `created_at`; indexed by `tree_id`.
`access_scope_person`: `tree_id`, `scope_id` (cascade), `person_id`
(cascade), each paired with `tree_id` in its foreign key, primary
key on `(scope_id, person_id)`, indexed by `person_id`. Rebuilt when `built_generation` differs
from the tree's `sosa_state.generation` (§4.8). A scope belongs to the one
membership, invitation, share link or tree visibility holding it; a merge
re-roots the scopes of the person it absorbs; the worker's maintenance pass
deletes the scopes nothing holds any more.

### 6.6 `api_client` and `api_client_credential`

`api_client`: `id`, `kind` (`tree`, `user`), `tree_id?` (cascade), `user_id?`,
`name`, `role?` (`editor`, `guest`, tree clients), `scopes` (JSON list),
`tree_ids?` (JSON list, user clients), `scope_id?`, `expires_at?`,
`created_by`, `created_at`, `last_used_at?`, `revoked_at?`.
`api_client_credential`: `id`, `api_client_id` (cascade), `client_id` (the
provider's, unique), `provisioning` (`keycloak_admin`, `dcr`, `manual`),
`registration` (encrypted RFC 7592 access token and URI, `dcr` only),
`created_at`, `ends_at?`, `revoked_at?`, `last_used_at?`.

### 6.7 `access_event`

`id`, `occurred_at`, `kind`, `principal_kind` (`user`, `api_client`,
`link`, `anonymous`, `local`), `user_id?`, `api_client_id?`,
`share_link_id?`, `client_id?`, `tree_id?` (no foreign key: events outlive
trees until their retention), `route?` (template or GraphQL root fields),
`permission?`, `outcome`, `request_id?`. Indexed by `(tree_id, id)`,
`(user_id, id)` and `occurred_at` for the retention sweep. No address, email,
name or token. `share_link_id` stays empty until share links ship.

### 6.8 `person_visibility`

`person_id` (PK, cascade), `tree_id` (cascade), `privacy`, `deceased`,
`latest_birth_year?`, `earliest_birth_year?`, `recorded_birth_year?` (the
bound the person's recorded dates give their ancestors),
`kin_birth_year?` (the bound of their own and their close relatives'
dates), `descent` (the bounds their descendants give, one per generation
down to ten, comma-separated), `rule_version`, `updated_at`; indexed by
`(tree_id, rule_version)` — the inputs of the contemporary rule
([Privacy §4.5](privacy.md#45-stored-inputs)), refreshed in the transaction of
every write that changes them. Built: written by the web build only.

### 6.9 `privacy_exclusion` and `excluded_person`

`privacy_exclusion`: `id`, `tree_id` (cascade), `kind` (`person`,
`ancestors`, `descendants`), `person_id` (the root, by ID alone, as an access
scope's definition names its root: deleting the root keeps the exclusion,
which covers nobody until a restore brings the root back under its ID; a
merge moves it to the person kept; the tree's purge takes it), `depth?`, `include_root`,
`include_spouses`, `created_by?`, `created_at`; indexed by `tree_id` and
`person_id`. `excluded_person`: `tree_id`, `person_id` (both cascade),
primary key on both, indexed by `person_id`, the union of the tree's
exclusions; `exclusion_state`: `tree_id` (PK), `built_generation?`, the
`sosa_state.generation` the union was built from
([Privacy §6.5](privacy.md#65-kept-in-sync)). Built: written by the web
build only.

### 6.10 Changes to existing tables

| Table | Added |
|---|---|
| `tree` | Done: `default_privacy` defaults to `public` ([Privacy §3.1](privacy.md#31-precedence)); `contemporary_rule` (default `true`), `contemporary_years` (default 100), `hidden_display` (`stub`, `initials`, `hidden`; default `stub`), `hidden_navigation` (default `true`), `contemporary_photos` (default `false`), `guests_may_export` (default `false`) ([Privacy §9](privacy.md#9-tree-settings)), written on both builds and versioned in the tree's history. `visibility` (`private`, `site`, `public`; default `private`) and `visitor_scope_id?` (FK → `access_scope`, without an action: the scope visitors are limited to cannot be deleted while the tree names it, since nulling the pointer would widen them to the whole tree; a replacement points the tree at the new scope first), written by the web build only and recorded in the history under `access`, unversioned |
| `note` | Done: `confidential` (default `false`), see [Note](#note) |
| `audit_entry` | `author_kind` (`user`, `api_client`, `local`), `author_user_id?`, `author_api_client_id?`, `author_client_id?`; the `access` category ([Authorization §9.1](authorization.md#91-authors-in-the-change-history)) |
| `background_job` | `actor_issuer?`, `actor_subject?`, `actor_user_id?`, `actor_client_id?`, `actor_api_client_id?`, `actor_scopes?`, `actor_session?` (the session id's hash) — never a token ([Authentication §5.5](authentication.md#55-background-jobs)) |
| `person_search`, `person_search_token` | Nothing: visibility is joined from `person_visibility` ([Privacy §7](privacy.md#7-enforcement-points)) |

### 6.11 Notifications, mail and messaging

`notification`, `notification_preference`, `mail_outbox`,
`messaging_identity`, `messaging_device`, `key_package`, `key_backup`,
`conversation`, `conversation_member`, `mls_message`, `mls_delivery`,
`message_archive`, `user_block` and `message_report`, whose columns are
listed in [Messaging and Notifications §10](messaging.md#10-data-model).
The first three exist:

- `notification` — `user_id` cascades with the user; `tree_id`,
  `actor_user_id` and `subject_id` have no foreign key, a notification
  outliving what it names until its 90 days end. Indexed by
  `(user_id, id)` for a user's list and the long poll's cursor, and by
  `created_at` for the retention sweep.
- `notification_preference` — keyed by `(user_id, kind)`; `kind` `all` is
  the switch of all email, `on` or `off`.
- `mail_outbox` — `user_id` cascades with the user (an invitation's mail has
  none); `params` holds JSON ids; `status` `pending`, `sent`, `failed` or
  `dropped` (no longer applying: a revoked invitation, a notification read
  meanwhile); `next_attempt_at` holds when a finished row ended. Indexed by
  `(status, next_attempt_at)` for the claim and the retention sweep, and by
  `(user_id, kind)` for a user's pending digest.

Erasure deletes a user's notifications, preferences and mail, and the mail
to their address ([Authentication §6.6](authentication.md#66-erasure-and-account-data)).
A tree's purge leaves its notifications, which name it by id only and read
*no longer shared* from then on.
