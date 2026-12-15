---
type: "UI Specification"
title: "Visual & Functional Specifications — Import"
description: "The import modal for GEDCOM, GEDZIP, GeneWeb, and Geneanet trees with media."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-12-15T09:00:00Z }
---


# Visual & Functional Specifications — Import

> Part of the [OxidGene Specifications](index.md).
> See also: [Geneanet Media Import](geneanet-media-import.md) (the pipeline
> behind the Geneanet tab) · [Geneanet Upload API](geneanet-upload-api.md) ·
> [Homepage](ui-home.md) · [Settings](ui-settings.md) (export) ·
> [API Contract](api.md)

---

## 1. Overview

Everything that brings data *into* a tree arrives through one modal, opened
from a tree card's `⋮` → **Import** on the [Homepage](ui-home.md), and from
nowhere else. It never creates a tree: it is opened from a tree's own menu, so
the destination is already chosen. Every request the modal sends names that
tree, from the first step of the Geneanet tab to the import itself, and
takes its `import` permission
([Authorization §3.2](authorization.md#32-permission-matrix)): whoever is
offered **Import** on a tree completes it, whether or not they may create
trees.

Two tabs, because there are two genuinely different jobs:

| Tab | What it is |
|---|---|
| **A file** | Pick or drop a `.ged`, `.gdz` or `.gw` and import it. Seconds, one decision. |
| **From Geneanet** | Five guided steps that import a GeneWeb tree and recover its media through an authenticated desktop session. |

Splitting them across a modal and a page was tried and rejected: they are one
decision made at one moment, and separating them made the cheap route feel like
the real one and the complete route like an excursion.

---

## 2. The modal

~820 px wide, `max-height: 90vh`, header + tab strip fixed while the body
scrolls.

```
┌─ Import into "<tree name>" ───────────────────────────── [×] ─┐
│  ● A file        ○ From Geneanet                              │
├───────────────────────────────────────────────────────────────┤
│  ┌─────────────────────────────────────────────────────────┐  │
│  │   📄  Drop a file here, or click to browse               │  │
│  │       .ged · .gdz (with media) · .gw                    │  │
│  └─────────────────────────────────────────────────────────┘  │
│                                              [ Import ]       │
└───────────────────────────────────────────────────────────────┘
```

**It cannot be dismissed while an import is running.** Neither the backdrop nor
the ✕ responds — dismissing would throw away however many steps had been
settled and orphan a request still writing to the tree, and a stray click on
the page behind is all it would take.

**The way out of a running import is its own Cancel.** Once the server job
exists — after the file tab's upload has returned its job, and as soon as
the Geneanet import step has queued its import — the progress view offers
**Cancel import** beside the progress bar. It opens the shared confirmation
dialog, which says what is undone: everything the import has added so far —
people, families, events, sources and media — is removed, and the tree is
left exactly as it was before the import. Its two buttons are **Continue
importing** and **Cancel the import**, so neither reads a bare "Cancel".
Confirming sends `POST /import-jobs/{job_id}/cancel` ([API Contract](api.md))
and the poll goes on: while the job reports `cancelling` the progress label
reads that it is removing what the import added, the bar is indeterminate and
the button is gone; at `cancelled` the poll stops, the view reads **Import
cancelled. The tree is unchanged.**, and the modal can be closed again. A
cancellation that arrives once the job has ended changes nothing: the poll
reads the job's real end, and a completed import shows its receipt as usual.

Dismissal is on *press*, not click: a click fires on the common ancestor of
mousedown and mouseup, so selecting text inside the modal and releasing outside
it would otherwise close the modal.

---

## 3. The file tab

A drop zone that is also a button. Accepts one `.ged`, `.gdz` or `.gw`;
drag-and-drop and the native picker both work.

Selection retains the platform file handle and metadata, not the file bytes.
When the user starts the import, the file is streamed directly from that
handle with upload progress, then the modal polls a server-side job. Rust/WASM
never materializes the complete file in memory. The browser uses its native
`File` object; the desktop app uses the platform file stream so its custom
WebView origin does not turn the loopback request into a cross-origin browser
upload.

The three are told apart by extension and sent to the one import-job endpoint
with the matching `format`, as raw bytes, because each must be read
differently: a `.ged` is decoded in the character set its header declares
(UTF-8, ANSEL, ANSI and the rest — see [API Contract §4](api.md)), a `.gw` is
ISO-8859-1 unless it declares otherwise so only its reader can decode it, and
a `.gdz` is a ZIP. There is no other way in: the backend imports a file only as
a job. Anything with an unrecognised extension is read as GEDCOM — the reader
says so soon enough if it is not, and a renamed `.ged` is common. See
[API Contract](api.md#import--export).

**Only `.gdz` brings the photographs.** A GEDZIP is a `gedcom.ged` and the
media files it references in one archive, so the media arrive held: stored,
thumbnailed, croppable, exactly as if they had been uploaded. A `.ged` and a
`.gw` name files nobody handed us, and those stay unheld records the user can
attach bytes to later. A file the archive turns out not to carry, or one no
`OBJE` names, is a warning on the result — never a failed import.

**A `.gw` maps like a GEDCOM.** It is converted to the GEDCOM model and
imported through the same mapping; what GeneWeb's own structures become is
listed in [API Contract §4](api.md). A malformed block is skipped whole and
is one warning on the result, so the rest of a partly broken export still
imports. Each person it creates keeps their GeneWeb key — surname, first
name and occurrence, folded as Geneanet folds them — as their Geneanet
identity, which a later link of the tree to Geneanet starts from
([Geneanet Synchronisation §4](geneanet-sync.md)). A `.ged` and a `.gdz`
record none: GEDCOM carries no occurrence, and none is invented.

The association between an event and its media is standard GEDCOM: the event
carries an `OBJE` reference to the global multimedia record. It therefore
survives both formats. The difference is only the bytes: a `.ged` keeps the
`FILE` reference, while a `.gdz` embeds each stored file it names. Remote
media remain references in either format. Unheld media remain references in
a `.ged`; a `.gdz` can name no file outside the archive but by a web address,
so it keeps them, with their paths and links, as an OxidGene extension,
which other software ignores and an OxidGene import restores as unheld
records ([API Contract §4](api.md#gedzip)).

A multi-page document has no GEDCOM tag: its pages export as separate `OBJE`
records, which OxidGene's `_OXIDGENE_DOC` extension regroups on import (see
below). The archive path remains `media/{uuid}.{ext}` so two scans called
`photo.jpg` cannot collide, while the original file name is preserved
separately in OxidGene's media metadata extension.

### What this tab does not do

An earlier version of this spec described a three-step wizard — upload and
validate, preview with sample persons and stat cards, then import — and **none
of it was built**. What exists is: choose, import, see the counts.

That is recorded rather than quietly dropped, because the preview step is
genuinely useful for a GEDCOM from an unknown source. It is unbuilt, not
rejected. The Geneanet tab has its own preview (§9.7) because there the
question — *do these two halves belong to each other?* — has a real answer that
cannot be guessed at.

### Result

One receipt for every import, whatever the source — a file here, Geneanet in
§9.8: people, families, events, sources, places, **images** and
**documents**. Media are counted over the records the import stored, the same
way for GEDCOM, GEDZIP, GeneWeb and Geneanet: a record of a single page — a
photograph, a single scan — is an image; any other is a document, and the
label gives their pages ("documents (38 pages)") when there are any. Images
plus document pages are the pictures stored; images plus documents are the
tiles the gallery shows. Warnings collapse behind a disclosure with a count.

---

## 4. Errors

| Condition | Message |
|---|---|
| The file cannot be read | The reader's own message |
| The import fails | The API's message, and the modal stays open with the file still chosen; the failed import has written nothing |
| The import is cancelled | **Import cancelled. The tree is unchanged.**, with the file still chosen |

---

## 5. Data mapping & fidelity

The import uses `oxidged` to read GEDCOM files. It reads any file as it is —
any character set (decoded by what the bytes hold, then by `HEAD.CHAR`), any
line terminators, extension and unknown tags, structures out of place — and
never fails on content: what the import does not map is left out. See
[API Contract §4](api.md) for the full round-trip fidelity table, which is
authoritative where this summary is shorter.

Media title, format, physical medium, and description use the standard `TITL`,
`FORM`, `FORM.TYPE`, and `NOTE` structures. OxidGene additionally writes one
versioned `_OXIDGENE_MEDIA` value beneath each top-level `OBJE` so an OxidGene
export/import also restores the original file name, structured media date,
document category, privacy, tags, media place with its coordinates, record
timestamps, and notes attached specifically to the media. Other GEDCOM readers
can ignore that extension while retaining all standard fields.

### What imports cleanly

| GEDCOM records | Mapping |
|---|---|
| INDI (individuals) | → Person + PersonName(s) + Events |
| FAM (families) | → Family + FamilySpouse + FamilyChild links |
| All standard event tags (BIRT, DEAT, BAPM, MARR, etc.) | → Event with matching EventType |
| SOUR (sources) | → Source (title, author, publisher, abbreviation) |
| Citation references with QUAY | → Citation with Confidence mapping |
| NOTE (notes), inline or pointing at a note record | → Note linked to the parent record, one per `NOTE`; a pointer's notes share the record's group, so an export writes the shared record again |
| ASSO / RELA (associations) | → EventWitness on the witnessed event |
| RELI as an individual attribute | → Event of type Religion |
| OBJE (multimedia) | → Media (file path, MIME type, title, description, physical medium, and OxidGene extended metadata) |
| PLAC with MAP coordinates | → Place (name + latitude + longitude) |
| Event CAUS (cause) | → Event.cause field |
| REPO (repositories) | → Repository (name, address, phone, email, website) + notes |
| SOUR.REPO with CALN / MEDI | → SourceRepository link (call number, medium); a pointerless one names a repository by its text |
| Event and attribute AGE | → Event.age, in canonical form |
| Event and attribute AGNC, source DATA.AGNC | → Event.agency, Source.agency |
| FAMC PEDI (pedigree type) | → FamilyChild.child_type (Biological / Adopted / Foster) |
| FAMC or FAMS on the individual's record that the family does not list back | → FamilyChild or FamilySpouse, linked all the same, with a warning naming the individual and the family |

### What is kept (not imported)

GEDCOM structures the model has no place for are not skipped: an import keeps
them, and the export writes them back beneath the records they belong to, with
the records OxidGene has no entity for. The mechanism is described in
[API Contract, Kept GEDCOM](api.md#kept-gedcom). Only the header is regenerated
on export.

The import warnings name only what the import could not read or resolve (an
unreadable `AGE`, a dangling note pointer, a missing spouse or source, a GEDZIP
file it does not hold).

| GEDCOM structure | Treatment |
|---|---|
| Structures the model has no field for: identifiers (`REFN`, `RIN`, `UID`, `EXID`), `CHAN` and `CREA`, `FONE` and `ROMN`, an event's `ADDR`, `SUBN` and other `SUBM` records, `RELI` under an event, custom and extension tags | Kept, and written back on export |
| AGE that is not a GEDCOM age | Left out with a warning naming its record (a loosely spelt age such as `1y6m` or `child` is read in GEDCOM's form instead); an empty `AGE` says nothing and is ignored |
| Anything a GeneWeb `.gw` file holds beyond what its conversion maps | Nothing is kept: a `.gw` holds no GEDCOM structures of its own |

### GEDCOM version handling

- **Import**: oxidged auto-detects GEDCOM 5.5.1, 7.0 and 7.1, in a `.ged` and
  in a `.gdz` alike
- **Export**: a `.ged` is written for its destination program, standard
  GEDCOM 5.5.1 (LINEAGE-LINKED format) by default, the version every
  genealogy program reads ([API Contract §4](api.md#export-destinations));
  a `.gdz` holds standard GEDCOM 7.0, as GEDZIP requires
  ([API Contract §4](api.md#gedzip)). Both are conformant: `oxidged`'s
  writer repairs, as extension structures, what the version does not permit
  (an association with a family, Gramps' convention, is `_ASSO`)
- Files imported from GEDCOM 7.0 export as 5.5.1 in a standard `.ged` — no
  data is lost in the conversion for supported tags

---

## 6. File size handling

| File | Behavior |
|---|---|
| A `.ged` or a `.gw` up to 350 MiB | Native streamed upload, then an asynchronous server job with phase progress |
| A `.gdz` of any size on the desktop; on the web, up to what the tree's media quota can hold (10 GiB and its GEDCOM by default) | The same: the archive is spooled to disk and read entry by entry, so its size costs disk and time, not memory |
| Over its bound | Rejected while streaming, with *The file is too large* (`error.too_large`); any partial upload is removed |
| A `.gdz` whose `gedcom.ged` inflates past 350 MiB, or that holds more than 100,000 files (1,000,000 on the desktop) | The job fails with *The file is too large*; nothing is imported |
| Media past the tree's quota (web) | The job fails with *This tree has reached its media storage limit* (`error.quota_exceeded`); nothing is imported |

The bounds are the server's settings
([API Contract, Intake limits](api.md#intake-limits)); the desktop has no
quota. A photograph added to a tree at its quota is refused with the same
message.

The asynchronous path applies equally to `.ged`, `.gw`, and `.gdz`. Large text
exports are real product inputs: Geneanet accepts GEDCOM uploads up to 350 MB,
so archive-only handling would merely move the same renderer crash to `.ged`.

Upload progress is measured in bytes but its visible readout is a percentage;
raw byte counters are not shown. Server progress then names the parsing,
media-storage, database, and projection phases. A file import is streamed
into the database a batch of records at a time ([Architecture §6.1](architecture.md#61-import-job-flow)):
the parsing phase is the first reading of the file, which gives every
record its identifier, the database phase counts the records written, and
a GEDZIP's media are stored as the batch naming them is written, so its
progress reads media-storage while it stores some, the count of records
going on beneath. A cancellation adds an indeterminate cancelling phase
(§2). The modal cannot be dismissed while the
run is active; it offers Cancel instead.

The modal follows the job by long poll rather than on a timer. Its first
status read answers at once; every later one passes the `version` it last
read (`?since=<version>&wait=25`), and the server answers as soon as the job
changes or ends, or after 25 seconds with the state unchanged ([API
Contract](api.md)). The next read leaves at once, unless the server answered
an unchanged state in under a second — it declined to hold the request, as it
does when too many already wait — in which case the client pauses a second
first. A job that does not move costs one request every 25 seconds; one that
does is shown as soon as it moves. The status requests are never cached, and
no client timeout cuts them short: the desktop and native client's is
300 seconds, the browser's fetch has none. The Geneanet tab (§9.8) and the
GEDZIP export ([Settings](ui-settings.md)) follow their jobs the same way.

The temporary filename is the operation's server-generated UUIDv7, with no
original-name component. Concurrent uploads of identically named files cannot
collide. A disconnected or cancelled request drops a cleanup guard immediately;
the worker owns the same guard after upload. Server and desktop startup also
remove the entire upload directory, covering files left by a process killed
before destructors could run.

Reloading the page does not make a running tree available. The home page reads
active jobs from `GET /trees`, blocks the corresponding card with an “Import in
progress” overlay — “Cancelling import…” while `import_cancelling` says the
job is unwinding a cancellation — and follows that job by the same long poll
until it has completed, failed or been cancelled ([Homepage](ui-home.md)). A
page reload during the upload itself aborts that upload and invokes
partial-file cleanup; only a fully received upload creates a server job.

### 6.1 Performance trace

Starting an import creates a client `ui.import` span with only the stable
`import.format` attribute. File imports separate `ui.import.upload` from
`ui.import.poll`; polling spans the whole wait for the job, server-side waits
and the occasional one-second pause included, so the trace shows elapsed user
time while each individual status request remains visible as an HTTP child.

The Geneanet workflow additionally exposes local read and inspection, archive
indexing, login-window collection, preview and planning, media collection,
session encoding or decoding, upload, and polling as distinct `ui.import.*`
phases. No selected filename, archive path, account, collection, URL, cookie,
or imported content is recorded.

The server and worker continue the distributed trace through `traceparent` and
the context stored with the background job. Their format-specific import root
contains parsing, persistence, and projection phases, a GEDZIP's media
stored within persistence. Geneanet media further distinguishes
perceptual-index construction and parallel page preparation, beside its own
media phase. SeaORM
operation spans are descendants of the active phase and omit SQL statements
and parameters.

---

## 7. Keyboard & accessibility

| Key | Behavior |
|---|---|
| `Escape` | Close the modal — inert while an import is running; in the cancel confirmation, dismiss it and let the import continue |
| `Enter` | Activate the focused control |
| `Tab` | Move between controls |

The Geneanet tab uses collapsed steps as buttons, moves focus into the expanded
step, and announces progress stage changes through a live region.

---

## 8. Responsive

- The modal is `min(820px, 94vw)` wide; its body is the only thing that scrolls
- Below 600 px, the import modal is centered in the viewport area below the
	persistent application bar, with a 12 px outer margin. It grows to the
	available height instead of inheriting the generic bottom-sheet alignment;
	its header and tabs remain fixed while the wizard body scrolls
- Stat rows wrap 4 → 2 → 1 at 900 px and 560 px
- The drop zone is always full width

## What a GEDZIP round trip does to the portrait

GEDCOM has no primary-photo flag, so the choice cannot be *stated* — but it can
be implied, because order survives. A person's `OBJE` links are written portrait
first — the first `OBJE` under an `INDI` being the primary one by long
convention — and the import reads it back into `person.portrait_media_id`, so
the choice arrives *stored* rather than merely drawn. Link order is recorded
explicitly on import (`media_link.sort_order` follows the file) rather than left
to insertion order.

Storing it matters beyond the avatar: the gallery's star marks the stored
choice, so a portrait that was only implied came back looking right and with no
star — and nothing for "remove as profile photo" to remove. An existing choice
in the file is never overwritten.

A portrait that is a **crop** travels as well. It is written as a standard crop
(`CROP`, GEDCOM 7.0) beneath the person's first picture link, the position a
portrait holds, so the import reads it back as the portrait again. A crop of
another program is read the same way: the first picture of a person, whole or
cropped, is their portrait, and each further crop is an identification of the
person on the photograph.

## What a GEDZIP round trip does to a multi-page document

GEDCOM has no notion of a document assembled from page images, so on export
the container **dissolves**: each page is written as an ordinary standalone
`OBJE`, and everything that was linked to the document is linked to every one
of its pages, in reading order. Other software sees *n* pictures, each
attached to the people the document was.

The document row itself is not written as a record. It holds no bytes — its
`file_path` is its title — so writing it produced a `FILE` naming something no
archive could contain. Instead, each page carries OxidGene's `_OXIDGENE_DOC`
extension: a token shared by the pages of one document, the page's index and
the page count, and, on page one, what the document says about itself — its
title, description, date, category, privacy, tags, place and notes
([API Contract §4](api.md#_oxidgene_doc)).

An OxidGene import reads it back: the pages of one token are regrouped, in
their order, under one document holding that metadata, and the links each page
received are one link to the document again. A dossier of thirty-eight scans
comes back as one document of thirty-eight pages, from a `.gdz` as from a
`.ged` — with the scans' bytes from a `.gdz`. Software that does not know the
extension keeps the pages as separate pictures.

---

## 9. From Geneanet tab

Geneanet provides genealogy and media information separately. The `.gw` file
contains the GeneWeb key required to distinguish same-named people, while the
person-to-media links are available only through an authenticated Geneanet
session. This tab is both an instructional guide and an import form.

Every user-visible instruction, state, warning, error, tooltip, screenshot
description, and accessibility label uses the i18n mechanism with English and
French key parity.

### 9.1 Step structure

Exactly one step is expanded at a time. Which steps there are depends on the
media answer given in the first (§9.3.1) and on the build (§9.2):

| # | Desktop, Geneanet renditions (default) | Desktop, original uploads | Web |
|---|---|---|---|
| 1 | GeneWeb tree file and media answer | GeneWeb tree file and media answer | GeneWeb tree file and media answer |
| 2 | Saved connection | Saved connection | Saved connection |
| 3 | Connect to Geneanet | Geneanet data archives | Review |
| 4 | Review and gather | Connect to Geneanet | Write the import |
| 5 | Write the import | Review and gather | — |
| 6 | — | Write the import | — |

A step that is not shown is not numbered: the steps after it are numbered as
the journey they then form. No user-visible string refers to a step by its
number but the mismatch's way back to the first.

A completed step collapses to a one-line receipt with a status icon, aggregate
counts, and an **Edit** action. Reopening it collapses the current step.
Unreachable steps remain visible but disabled. A step a loaded connection
covers (§9.4) shows as completed with that receipt.

### 9.2 Platform capabilities

| Step | Web | Desktop | Reason |
|---|---|---|---|
| GeneWeb file and media answer | Yes | Yes | Small file read through the shared file API. |
| Load a saved connection | Yes | Yes | The web build reads the file, keeping nothing, and sends it again with the import; the desktop stages its media by path. |
| Data archives | No | Yes | Multi-gigabyte ZIPs are indexed by path without loading their contents. |
| Geneanet login | No | Yes | Collection runs in a second authenticated WebView. |
| Save the connection | No | Yes | The file is rebuilt from media staged on the desktop; on the web the user already holds it. |
| Preview | Yes | Yes | It names no path unless archives were added, which only the desktop can. |
| Gathering | No | Yes | Fetching media needs the login window. |
| Import | With a loaded file's media | Yes | The web build sends the `.gw` and the loaded file in one multipart request. |

The web build shows neither the archives nor the login step. Its saved
connection step is its one way to the media: a connection saved in the
desktop application, its media with it — the originals its data archives
hold included ([Geneanet media import §8](geneanet-media-import.md)) —
imports the tree and those media here, and media the file lacks are skipped,
the step saying how many before the import does. Without one, the step
points to the **A file** tab, which imports the same `.gw` genealogy without
the media.

The web build exchanges no path with the server. Loading a file posts it to
`POST /trees/{tree_id}/geneanet/session/read`, which checks it and answers
its collection and the addresses of its media, keeping nothing; the browser
holds on to the file. Starting the import posts the `.gw` and that file to
`POST /trees/{tree_id}/geneanet/session-import`, whose upload shows as a
progress bar. A change of the media answer keeps the loaded file: its import
takes from it what the answer needs.

### 9.3 GeneWeb tree

The UI explains how to export GeneWeb (`.gw`) from Geneanet and why GEDCOM is
insufficient for media recovery. The file is parsed immediately, before any
network operation.

- A valid file collapses to a sanitized filename, person count, and the media
	answer of §9.3.1.
- A GEDCOM file explains that the GeneWeb export is required.
- A file containing no people is rejected.
- Recoverable skipped blocks are reported as warnings.

#### 9.3.1 Which media to keep

The same step asks which bytes to store for each medium. Both answers import
the identical genealogy, the identical person-to-media links, and the identical
identification boxes; they differ only in the bytes behind each medium.

**Geneanet renditions** (the default) stores the largest per-page copy Geneanet
serves. It is provenance-unknown and often a re-encoding, and a PDF page
arrives as a JPEG. It requires nothing of the user beyond signing in: there is
no archive step, no byte-length pass, and nothing to match. It is the default
because it is the only answer available to a user who has never requested their
Geneanet data export.

**Original uploads** stores the uploaded files. It requires the data archives of
§9.5 and the byte-length pass of §9.6, and downloads a deposit only where
neither identifies it — or a saved connection holding them (§9.4).

Changing the answer discards the decisions that depended on it: the computed
preview, the media already gathered — except a loaded connection's, which
serve either answer — and, when switching to originals from a collection
taken without byte lengths, the collection itself, because keeping it would
silently match no archive entry and download everything; a loaded file goes
with it. Selecting renditions clears any archives already chosen.

Instructions stand on their own. Optional screenshots may illustrate external
steps, but they use an anonymized account, tightly crop unrelated data, include
localized alt text, and are never required to complete the flow.

### 9.4 Saved connection

A connection saved by an earlier run (§9.6, [Geneanet media import
§8](geneanet-media-import.md)) holds what the login collects and, when the
archives were added before saving, the originals they hold, so it can stand
in for both. The step comes right after the GeneWeb file so that neither is
asked for before the file is.

- **Desktop**: the lead says what the file replaces, and **Continue without
	a file** — the primary action — goes on to the archives or the login as
	before; **Load a saved file…** sits beside it.
- **Web**: **Load a saved file…** is the step's only action, and the lead
	points to the **A file** tab for a tree imported without its media.

Once a file is loaded, the step works out what it covers: the plan of
§9.7 with no archive, under the current media answer, less the media the file
holds. It says that the file holds every medium the import needs, or how many
it lacks — which the desktop's next steps still look for, and the web build
skips. When the renditions answer leaves media out that the originals answer
would find in the file — a file saved with the archives — the step offers
**Import the original files**, which switches the answer. **Continue** then
opens the archives when the originals answer leaves originals the file lacks
(desktop), else the review: the file settles the login step, whose receipt
says the media list came from it. **Remove this file** lets it go, with the
media it staged.

The receipt names the file and how many media it carries, or that none was
chosen. Loading another file replaces the first and releases what it staged.

### 9.5 Data archives

This step exists only under the original-uploads answer. It accepts multiple
Geneanet data-export ZIP files.
The user is told not to extract them. Each archive's central directory is
indexed without reading media bytes.

- Selected archives can be removed individually.
- Duplicate archives are ignored.
- A corrupt archive affects only that archive.
- An archive with no supported images is accepted with a warning.
- Skipping the step means unmatched media will be downloaded at the review.
- A loaded connection that holds every original the import needs settles the
	step, its receipt saying so.

### 9.6 Authenticated collection

The desktop app opens an incognito Geneanet WebView at the media manager. The
user authenticates directly in that window, including any captcha or
Cloudflare challenge. OxidGene never receives or stores the password.

- Requests execute inside the WebView session; the server and
	`oxidgene-geneanet` crate perform no direct Geneanet HTTP requests.
- The remember-me control may be preselected but remains visible and editable.
- The incognito context is destroyed when the window closes. A hidden
	synchronisation window, kept with its session between two links or
	syncs ([Geneanet Synchronisation §11.2](geneanet-sync.md)), is closed
	first: the import signs in its own.
- After authentication, the window becomes a visible status panel. The import
	modal owns progress so two counters cannot disagree.
- Closing the window cancels collection and resets the step.
- Session expiry permits reauthentication without discarding completed work.
- Saved collection payloads are sensitive and must never be committed.

Collection first reads media links. It then asks Geneanet each single-page
deposit's byte length — one `HEAD` per deposit, several hundred on a real
account — **only under the original-uploads answer**, because that length is
matched against the archive indexes and nothing else reads it. Under the
renditions answer the pass is skipped outright and the reported deposit lengths
are empty. Once gathering reaches 100%, the login window is hidden while its
in-memory session retains the staged files. The session is destroyed after the
backend has copied those files into durable job storage, or if the modal closes.
The photos a loaded session file brings are staged by the backend instead; the
wizard releases them (`POST /trees/{tree_id}/geneanet/session/release`) when
the modal closes, when another session file replaces them, and when changing
the media answer discards them, and the backend deletes any never released a
day later.
Optional enrichment payloads with unsupported shapes do not invalidate
otherwise usable media links. If the essential collection shape is unreadable,
the step stops with a localized collection error instead of advancing to a
generic preview failure.

Once settled — by signing in or by a loaded connection — the step and the
review offer to save the connection for later: **Save what has been
collected…**, or **Save everything, ready to import offline…** once the media
have been gathered. With archives added, the file also carries the originals
they hold, for a later run or the web build to load at §9.4.

### 9.7 Preview and gathering

This step writes nothing. It shows aggregate counts for people, media, people
with media, and links, plus expandable mismatch summaries. It then asks the
login WebView for bytes that archives cannot supply.

If fewer than 10 percent of keyed references match people in the `.gw`, the
account and export are likely unrelated. The flow blocks by default and offers
actions to replace the file or explicitly continue.

Under the renditions answer, resolution has one rule: every page of every
attached deposit is fetched as its largest rendition, which is also what is
stored. The archives, the byte lengths, and the perceptual index take no part,
and the preview reports every page as a download rather than claiming local
hits or content matches it will not attempt.

Under the original-uploads answer, media resolution uses, in order:

1. exact archive size matches for single-page media;
2. perceptual matches against gathered renditions when size is unavailable;
3. gathered bytes when no archive match exists.

All direct Geneanet access ends before the final write.

### 9.8 Local write

Nothing on this step reaches the network. Everything Geneanet had to supply
was gathered in §9.7 and the login window is closed as the write is queued, so
the step states that the media are already on the machine rather than
announcing a download still to come. Media that were expected and never
gathered — a build with no login window, or a gathering that could not run —
are reported here as media that will be skipped, before the write rather than
in the receipt.

The progress label never names the archive-matching phase under the renditions
answer: that phase is entered, finds no archive to index and leaves, so naming
it would claim work against archives the run never opened.

The genealogy uses the shared GeneWeb persistence path. Media use the ordinary
storage path, preserving validation, deduplication, type detection, thumbnails,
and projection refresh.

The final media bar advances as each medium is stored, including skipped
media, and the UI refreshes often enough to expose those individual
completions. Media are read and decoded through a sliding window as wide as
the decoding cap below: the next one is read as soon as one is written, and a
multi-page document is never read whole before its pages are stored. Results
are written in deposit and page order whatever order their decodes finish in,
so this granular progress never changes page order. Media metadata is included in
the initial row insert, and each multi-page document is attached as one ordered
repository batch. Projection rebuilding is then shown as the indeterminate
finalisation phase rather than leaving the completed media bar visible.

CPU-intensive import work uses at most 75% of the available logical processors,
rounded down, and keeps at least one processor available on multi-processor
machines. Concurrent image decoding — media ingestion and the archive's
perceptual index alike — is additionally capped at eight images to bound peak
memory usage.

The genealogy phase uses its own determined progress total. It advances after
each successfully inserted database batch, while the media phase advances per
processed medium. Phases without a measurable unit remain indeterminate rather
than contributing invented weights to a global percentage.

The background worker publishes progress at least once per second during active
processing, independently of the job lease duration. On desktop SQLite, active
progress is process-local so the long import transaction and status polling do
not contend for the single database connection. REST and GraphQL consult that
live state before the durable job row. PostgreSQL workers persist the same
progress while renewing the job lease. Completion, failure, and cancellation
are durable on both databases.

Geneanet media bytes enter through the desktop filesystem. The login WebView
writes each gathered medium to a temporary directory shared with the embedded
backend. The final REST or GraphQL call carries only the `source URL -> local
path` map and import metadata; it never uploads, embeds, or base64-encodes those
media bytes. Before answering, the backend copies the `.gw`, selected archives,
and gathered files to durable job-owned `MediaStore` keys and commits the job.
It then returns a job id (`202` over REST), so the UI closes the login WebView
and polls the same import-job status used by ordinary file imports. The worker
performs the write, rebuilds projections, publishes the Geneanet receipt, and
removes the staged job inputs on completion, failure or cancellation.

The whole import — genealogy, media records and projections — is one database
transaction, so an import is all or nothing. Cancelling it (§2), or a failure
of the import itself, rolls back everything it wrote, people and media alike,
and the tree is exactly as it was; an interrupted import likewise leaves
nothing behind and is simply run again. This workflow remains desktop-only
because the initial path handoff requires the UI and embedded backend to share
a filesystem.

The step's progress view carries the same **Cancel import** as the file tab
(§2) once the job is queued. After a cancellation it reads **Import
cancelled. The tree is unchanged.** and offers the start button again, as
after a failure.

- Shared media are stored once and linked many times.
- A medium that cannot be fetched or decoded is reported and skipped; it does
	not fail the import.
- Archive matches are never downloaded again.
- Archives are neither staged into job storage nor read under the renditions
	answer, whatever paths the request carries.
- A multi-page deposit imports as one document plus ordered page media.
- Missing pages are reported by page number.
- Each person of the `.gw` keeps their GeneWeb key, and each document, page,
	identification box and link to a person or a couple the deposit, view and
	reference it comes from, as its Geneanet identity
	([Geneanet Media Import §9](geneanet-media-import.md)); nothing of it is
	shown.

The receipt replaces the import step in the modal, scrolled back to its top. It is the
import receipt of the file tab (§3) — a check mark, **Import complete** and the
counts — with the media links written (**attachments**) beside its counts.
Below them come, in this order: the findings, one line each when it applies
(the tree linked to the Geneanet tree it came from, which the import does
when the export bears Geneanet's name, [Geneanet Synchronisation
§5](geneanet-sync.md#5-linking-a-tree), saying that Settings › Geneanet
synchronises it from the changes made on Geneanet since the export; the
people created for someone identified on a photo but not in the tree, and the
identification boxes kept, when not zero); the homonym review below; the media that could not
be imported, collapsed behind a disclosure with their count (the first 200
listed); and the warnings. It offers no button of its own: the modal stays open
on it, the [Homepage](ui-home.md) re-reads the tree list behind it, and the
modal's ✕ closes it. It never displays an account name.

When the import created people for identifications outside the tree
([Geneanet Media Import §9](geneanet-media-import.md)), the receipt reads each
one's homonyms and lists those that have any under **Same names in your
tree**. Geneanet's owner said the person on the photograph is not the tree's
person of that name, which is why the import never merges them itself; only
the user can overrule that. Each row shows the created person's name and the
homonym drop-down of the [Person Edit Modal](ui-person-edit-modal.md) §13,
whose first choice is **A new person**, selected by default, followed by the
homonyms as quick-search rows. **Keep as a new person** records that they
differ from those homonyms; choosing a homonym and **Merge** merges the
created person into that pre-existing one. The row then states what was
decided. Nothing is asked when no created person has a homonym.

### 9.8 Known limitations

- The renditions answer stores what Geneanet serves. Those bytes are not
	guaranteed to be the uploaded file, and a PDF page becomes an image.
- Unlinked media are counted but not imported.
- Event links are created only when type, date, and optional normalized place
	identify exactly one event; ambiguous references remain person-media links.
- Re-import is not incremental and does not merge existing data.
- The flow never writes to Geneanet or automates password entry.
- Only one Geneanet login window may run at a time.

### 9.9 Privacy and accessibility

- Import content, archive indexes, sessions, logs, screenshots, and error
	reports are sensitive.
- Diagnostics expose aggregate counts and sanitized filenames, not account or
	person identifiers.
- Tests, fixtures, screenshots, and documentation use fictitious people,
	accounts, trees, places, and archive references.
- Collapsed steps are buttons; `Enter` and `Space` reopen them.
- The first control receives focus when a step expands.
- Progress bars expose their values and announce stage changes, not every tick.
- The login WebView manages its own focus while open.
