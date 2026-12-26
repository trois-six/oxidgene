---
type: "UI Specification"
title: "Visual & Functional Specifications — Tree Settings Page"
description: "Tree settings page for roots, privacy, the thresholds of the anomaly rules, the change history, export, the Geneanet synchronisation of the desktop, and, without an account, the global preferences it shares with App Settings."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-12-25T23:58:00Z }
---


# Visual & Functional Specifications — Tree Settings Page

> Part of the [OxidGene Specifications](index.md).
> See also: [Homepage](ui-home.md) (settings button on cards) · [Tree View](ui-genealogy-tree.md) · [Person Edit Modal](ui-person-edit-modal.md) (privacy per person) · [Dictionary](ui-dictionary.md) (family names / sources / places / occupations index, moved out of this page) · [Data Model](data-model.md) · [API Contract](api.md) (GEDCOM export)

---

## 1. Overview

The settings page (`/trees/{id}/settings`) is a dedicated full-page interface for configuring a single genealogy tree. It covers tree identity, privacy rules, the thresholds of the anomaly rules, the change history, and export, and, where there is no account, repeats the device's global preferences (§11). The tools that check a tree or work on it are on the [Tools](ui-tools.md) page. It is accessed via the **gear icon** in the [Tree View](ui-genealogy-tree.md) left sidebar or via tree card menus on the [Homepage](ui-home.md).

---

## 2. Layout

Uses the standard `sub-page` layout pattern (see [General](general.md) section 8).

```
+----------------------------------------------------------------------+
| NAVBAR                                                                |
+----------------------------------------------------------------------+
| [logo] tree_name / Settings                                          |  <- td-topbar
+----------------------------------------------------------------------+
|                                                                       |
|   +------------------+---------------------------------------------+ |
|   |                  |                                              | |
|   | LEFT NAVIGATION  |   CONTENT AREA                              | |
|   | (200px)          |                                              | |
|   |                  |   Section title                              | |
|   | Settings         |   Form fields / toggles / tools              | |
|   | - Tree & Roots   |                                              | |
|   | - Privacy        |                                              | |
|   | - Anomaly thr.   |                                              | |
|   |                  |                                              | |
|   | Tools            |                                              | |
|   | - History        |                                              | |
|   |                  |                                              | |
|   | Export           |                                              | |
|   | - Export tree    |                                              | |
|   |                  |                                              | |
|   | Global prefs     |                                              | |
|   | - Appearance …   |                                              | |
|   +------------------+---------------------------------------------+ |
|                                                                       |
+----------------------------------------------------------------------+
```

Content is constrained by `sub-page-content` (`max-width: 1200px`, centered, scrollable). The left navigation + content area use a flex row layout (`.settings-layout`).

Below `768px`, the navigation becomes a compact, horizontally scrollable row
above the content. Group labels and section buttons remain on one line so the
settings content begins in the first viewport rather than below a tall menu.

---

## 3. Topbar

Uses the shared `td-topbar` + `td-bc` breadcrumb component:

```
[logo] tree_name / Settings
```

- Logo icon links to the homepage
- Tree name (`.td-bc-link`) links to the tree view
- `/` separator (`.td-bc-sep`)
- "Settings" (`.td-bc-current`) — not clickable

---

## 4. Left Navigation

Fixed width: 200px. Divided into four labeled groups.

On the web build, each section is listed only for a viewer who may use it
([Authorization §11](authorization.md#11-user-interface)): Tree & Roots,
Privacy and Anomaly thresholds for whom manages the tree's settings
(`settings_manage`) — Tree & Roots also for a member who may leave the tree,
showing only **Leave this tree** (§8e) — History for whom reads it
(`history_read`), Export for whom may export. A group left without a section
is not shown, and the page opens on the first section offered.

The Global Preferences group is shown where there is no account: on the
desktop, on a web server run without authentication, and to an anonymous
visitor. A signed-in user reaches the same preferences at all times from the
avatar's menu ([App Settings](ui-app-settings.md)), so the tree's settings do
not repeat them. A signed-in Visitor of a public tree is then offered no
section: the sidebar shows no gear, and the page opened by its address is the
forbidden page. Until the account and the tree's access are known the page
draws nothing.

Each group has an uppercase orange label. Each item is a text button. The active item has an orange text color, bold weight, and a subtle background (`var(--bg-card)`).

### Group 1 — Settings
| Item | Section ID |
|---|---|
| Tree & Roots | `tree-roots` |
| Privacy | `privacy` |
| Anomaly thresholds | `anomalies` |

The web build adds, for the tree's owner (`members_manage`), **Members**
(`members`) and **Sharing** (`sharing`) after these, specified in §8c and
§8d; **API clients** and **Access log** follow with their phases
([Authorization §11](authorization.md#11-user-interface)). The desktop and a
web server run without authentication show none of them.

### Group 2 — Tools
| Item | Section ID |
|---|---|
| History | `history` |

Anomalies, ancestry completeness, potential duplicates and date conversion
are tabs of the [Tools](ui-tools.md) page, reached from the sidebar's wrench
icon, not sections of this page.

### Group 3 — Export
| Item | Section ID |
|---|---|
| Export tree | `export` |
| Geneanet (desktop only) | `geneanet` |

### Group 4 — Global Preferences

Without an account only (see above).
| Item | Section ID |
|---|---|
| Appearance | `appearance` |
| Language | `language` |
| Pedigree | `pedigree` |
| Names | `names` |
| Date Display | `date-display` |
| Entry Options | `entry-options` |

---

## 5. Content Area

The content area renders one section at a time based on the active nav item. Scrollable independently from the left nav.

Each section begins with:
- Small eyebrow label (group name, uppercase, orange)
- Section title (Cinzel font)
- Short descriptive subtitle

---

## 6. Save Behavior

Settings changes are **auto-saved** on interaction. For example, selecting a SOSA root person saves immediately upon selection from the person picker. A toast confirms the save ([Common UI §4.21](ui-common.md#421-toasts)) — the tree's name, a root person, the thresholds, the submitter — and a failure is said in the card, under the control. An export keeps its own result in its card: where the file was saved and what the format lost are not transient.

The tree cache is invalidated after each save so that navigating back to the tree view reflects the changes immediately.

---

## 7. Section: Tree & Roots

### Tree name

The section starts with an editable **Tree name** field, pre-filled with the
current name. Saving validates that the name is not empty, updates the tree
immediately, and refreshes the breadcrumb and tree metadata without leaving
the settings page. The save action is a compact disk icon beside the input,
with an accessible label and tooltip, so the name retains the available width.
This is the same rename operation available from a tree card's overflow menu
on the homepage.

### SOSA 1 (Root person)

The shared [person picker](ui-common.md#42-personpicker), enclosed in a card, displays the currently
selected person with the same summary as a person-search result: profile photo
or sex-specific placeholder portrait, surname and given names, birth and death
years, and birth place when known. Two buttons appear on the right. On narrow
screens, the complete identity uses the card width and can wrap, while the
actions move to a separate row below it:

The settings page requests portraits only for the currently selected root and
self persons. Search results shown by either picker load portraits only for
their bounded result set; opening this section never loads the tree-wide
portrait inventory.

- **Change** — opens a person search modal to select a different root person
- **Clear** — removes the SOSA root assignment

When no root person is selected, a muted message is shown: "No root person selected".

Help text explains the Sosa-Stradonitz numbering system: "The root person is the starting point of the Sosa-Stradonitz numbering system. All ancestors are numbered relative to this person."

When a SOSA root is set, all direct ancestors visible in the tree view display a **SOSA badge** on their avatar circle (see [Tree View](ui-genealogy-tree.md) section 3).

### Who am I?

Second person picker to designate the current user's own person in the tree. Used to display relationship labels in profile views. Displayed as a separate card below the SOSA card, with the same picker UI and responsive identity/action layout.

The picker saves immediately, can be changed or cleared, and has no effect on
the genealogy data or SOSA numbering. It is stored on the tree
(`tree.self_person_id`), so everyone using the tree sees the same person: the
selected person receives the blue badge in the pedigree view, is offered as a
shortcut of the [kinship](ui-kinship.md) search, and names the GEDCOM
submitter when none is set (§10). Changing or clearing it invalidates the tree
metadata so the badge updates immediately, and is a *Settings* entry of the
history. In the web build with accounts, each member will mark their own
person instead ([Authorization §5](authorization.md#5-memberships-and-ownership)).

---

### Default privacy

A card controls the tree-wide default described in [§8](#8-section-privacy).

---

## 8. Section: Privacy

Privacy is enforced as [Privacy](privacy.md) specifies: the web build hides
private records from a tree's Visitors, and both builds apply it to the
exports that leave out private persons ([Privacy §8](privacy.md#8-exports)).

### Default privacy

Two buttons, Public and Private, saying what "follows the tree" means for every
person, couple and document in it. Each of those can still say otherwise — the
tree answers only for the records that have not chosen.

Public leads, and is the default for a new tree: a record nobody classified is
public, while the contemporary rule hides living persons from visitors and an
explicit Private or an exclusion hides more
([Privacy §3.1](privacy.md#31-precedence)). Private limits visitors to what
was published explicitly.

Saving is immediate — one click, one write — with a local override so the control
answers the click rather than the refetch.

Stored as `tree.default_privacy`; see [Data Model](data-model.md) (Privacy) for
why it is not a `Privacy` value itself.

### Contemporary persons

A **Contemporary persons** card under the default privacy holds the tree's
privacy settings of [Privacy §9](privacy.md#9-tree-settings), each saved as
soon as it changes, with a local override like the default privacy:

| Control | Setting |
|---|---|
| **Hide contemporary persons**, a checkbox on by default, with the rule in one line beneath it; turning it off asks for confirmation (below) | `contemporary_rule` |
| **Age threshold (years)**, a number from 50 to 150, 100 by default: a person with no recorded death who cannot be shown born at least that long ago is contemporary ([Privacy §4](privacy.md#4-contemporary-persons)). A value out of range says so under the field ("Between 50 and 150.") and is not saved | `contemporary_years` |
| **Display of hidden persons**: three buttons, *Private placeholder* (default), *Initials*, *Hidden* ([Privacy §5](privacy.md#5-what-a-redacted-viewer-sees)), with one line saying what each does | `hidden_display` |

Turning the rule off opens the shared confirmation dialog, **Show contemporary
persons?**, whose confirm button reads **Show them**; cancelling leaves the
rule on.

On the desktop, and on a web server run without authentication, these
settings apply to the export option of §10 only, the one privacy rule both
builds share: the card says so, and the confirmation says that exports
leaving out contemporary and private persons will write living people in
full. A web build that authenticates its viewers
([Authentication §2](authentication.md#2-deployment-modes)) applies them to
visitors as well, says so, and its confirmation says that living people
become visible to whoever the tree is visible to. It adds, for the owner,
three more checkboxes in the same card, each with a line beneath it:

| Control | Setting |
|---|---|
| **Allow navigation through hidden persons** | `hidden_navigation` |
| **Show photos of contemporary persons** | `contemporary_photos` |
| **Guests may export** | `guests_may_export` |

These web-only controls appear when the server signs users in, once
`/auth/session` answers `mode: "oidc"`; the desktop, and a web server whose
authentication mode is `none`, show the first three controls only. A saved change is
versioned with the tree's other settings and shown in the
[History](#9-section-history), each setting that changed with its former and
its new value.

### Exclusions (web only)

A web build that authenticates its viewers adds an **Exclusions from
sharing** card, the owner's list of exclusions ([Privacy §6](privacy.md#6-exclusions-from-sharing)):
one row per exclusion, oldest first, with the root's name, then in one line
what it covers (*This person*, *Their ancestors*, *Their descendants*), its
depth in generations when it has one, the number of persons it covers now,
and *Deleted person: covers nobody until restored* for a deleted root; and a
**Remove** button, which removes it at once. An empty list says *Nothing is
excluded from sharing.* Exclusions are created from the person menu
([Genealogy Tree](ui-genealogy-tree.md), action picker). The list is read
fresh whenever the section opens, since the persons an exclusion covers
follow the family links. Absent from the desktop and from a web server run
without authentication.

### Pictures held by other sites

A **Pictures held by other sites** card, in both builds, lists the tree's
trusted media hosts
([Cross-cutting §7.2](cross-cutting.md#72-remote-media)): one row per host
with a button that stops trusting it, or *No host is trusted yet.* Under
the list, a field takes a host name or the address of a picture, and
**Trust a host** adds its host; an entry that names no public host says so
under the field and is not sent. Each change is saved at once and
versioned with the tree's other settings.

### Visibility, members and sharing (web only)

Visibility, members, invitations and share links are the owner's
**Members** and **Sharing** sections (§8c, §8d). The tree's API clients and
its access log follow with their phases
([Authorization §11](authorization.md#11-user-interface)). They are absent
from the desktop.

## 8c. Section: Members (web only, owner)

Read fresh whenever the section opens.

- **Share the tree** card: **Email address or username** (an address when
  it holds `@`), or **Or someone you already share with** — a select of the
  share candidates, which disables the text field once one is chosen;
  **Role** (*Guest*, *Editor*) with a sentence saying what it lets the member
  do; **What is shared**, the scope editor (below); **Ends on**, an optional
  day (the end of that day); **Share**. A membership appears in the list; an
  address without an account becomes an invitation, and the card says so —
  with, when the server mails nothing, the sentence that the owner sends the
  link themselves and the **Invitation link** in the shared copy field.
- **Members of the tree**: one row per member — the name (*Former member*
  for an erased one), then in a line the scope (*Whole tree*, or *{name} and
  their descendants* with its generations, spouses, siblings and *Deleted
  person: shares nobody until restored*) and the end of the share. The
  owner's row carries an *Owner* badge; another's a role select saving at
  once, **Make owner** and **Remove**, each confirmed in the shared
  confirmation dialog.
- **Pending invitations**: one row per invitation — the address, its role,
  scope and the day it waits until, the link in a copy field when the server
  mails nothing — with **Resend** and **Revoke**; *No invitation is waiting
  for an answer.* otherwise.

**The scope editor** is the one control of a share's scope: a choice between
**Whole tree** and **A branch**; for a branch, the shared person picker for
its root, the side (*Descendants*, *Ancestors*, *Ancestors and
descendants*), **Generations** (1 to 30, empty for all), **Include the root
person**, **Include the spouses of the persons reached** and **Include their
siblings and the siblings' spouses**. Under it, the number of persons the
scope reaches — the whole tree for **Whole tree** — how many Visitors see
and how many are excluded, from the preview operation as the draft changes;
a branch without a root, or generations out of range, says so instead.

## 8d. Section: Sharing (web only, owner)

- **Visibility** card: *Private*, *Visible to the site's users*, *Public on
  the web* as a segmented choice, with a sentence on who visits the tree —
  reached by its address, listed nowhere. Unless private, **What visitors
  see** with the scope editor, the stored visitor scope filled in, and the
  sentence that Visitors see every record nobody marked private but living
  and excluded persons. **Save** writes the visibility and the visitor scope
  together, once the owner has seen the count. The card waits for the tree's
  stored visibility, and **Save** for the stored visitor scope: a read that
  failed is said, and nothing is saved over a scope nobody read. The scope is
  sent only when the owner changed it.
- **Share links** card: one row per link not revoked — its label (*Link
  without a label*), its scope, its end, *Opened: N* and *expired* — with
  **Revoke**; *No share link.* otherwise. A list that could not be read —
  members, invitations, share links, exclusions — says so rather than
  passing for an empty one. **New link**: **Label**, the scope
  editor, **Ends on** and **Create the link**, after which the link's
  address appears once in a copy field, with the sentence that it is shown
  this once.

## 8e. Leaving a tree (web only)

A member who is not the owner (`leave`) finds a **Leave this tree** card at
the end of **Tree & Roots**: **Leave**, confirmed, ends the membership and
opens the homepage.

---

## 8b. Section: Anomaly thresholds

The limits the anomaly rules of the [Tools](ui-tools.md#33-catalogue) page apply
to this tree, stored on the tree (`tree.anomaly_thresholds`,
[Data Model](data-model.md)) and set through the tree update of the
[API](api.md); an age, a gap or a distance is reported only beyond them.

- One card per category of rules, titled as the Tools page names it, with a
  number field per threshold and its unit in the label:

  | Card | Threshold | Default | Range |
  |---|---|---|---|
  | Dates | Longest life | 105 years | 80–150 |
  | Dates | Longest life before the year below | 100 years | 80–150, not above the longest life |
  | Dates | Year before which lives were shorter | 1900 | 1000–2100 |
  | Dates | Oldest person without a death | 110 years | 80–150 |
  | Dates | Recorded age tolerance, each way | 2 years | 0–20 |
  | Dates | Approximate date slack, each way | 2 years | 0–20 |
  | Filiation | Youngest parent | 11 years | 1–20 |
  | Filiation | Oldest father | 70 years | 30–120 |
  | Filiation | Oldest mother | 55 years | 30–80 |
  | Filiation | Birth after the father's death | 300 days | 180–400 |
  | Filiation | Twins born within | 11 days | 1–60, below the next |
  | Filiation | Siblings too close within | 213 days | 2–365 |
  | Filiation | Siblings too far apart | 50 years | 10–80 |
  | Unions | Youngest spouse at the union | 12 years | 1–25 |
  | Unions | Oldest spouse at the union | 100 years | 50–150 |
  | Unions | Spouses' birth gap | 50 years | 5–100 |
  | Places | Farthest places of one day | 100 km | 1–20,000 |

- A field out of its range says so under it ("Between 80 and 150."); two
  thresholds that must agree say so above the buttons. Either keeps
  **Save** disabled; the server refuses the same values.
- Unlike the other settings, the thresholds are saved together, by the
  **Save** button, as the submitter is (§10): they are checked against each
  other. **Restore the defaults** fills the fields with the defaults, which
  are saved like any other values.
- A saved change is versioned with the tree's other settings and shown in
  the [History](#9-section-history): the thresholds a change set, each with
  its former and its new value.
- The Tools page quotes the tree's thresholds in the titles and sentences of
  its rules ("Died over 105 years"), from the anomalies response.

---

## 9. Section: History

The tree's audit log: every write to the tree, newest first — data, settings,
media, imports and exports. What is recorded, and what each entry carries, is
defined in [Data Model §5.1](data-model.md#51-audit-log-audit_entry).

**Filters.** A row of toggle buttons above the list — *All*, *Data*,
*Settings*, *Media*, *Imports*, *Exports*, *Restores* — keeps one category.
*All* is selected on arrival; the selected button carries the orange border and
`aria-pressed`.

**Entries.** One card per write, loaded 100 at a time with **Load more**:

- when it happened, in the reader's language and local time;
- a category badge;
- what it did: *Changed — event (Birth)*, *Added — name*, *Import*, *Export*;
- its subject's label as it read at the time. A person's links to their
  [history](ui-person-history.md) and a union's to its
  [couple view](ui-couple-profile.md); other subjects are plain text;
- its details when it has any: format, file name and person count of an import
  or export, *version 3 restored*, *merged with <name>*.

There is no author until authentication exists.

**Changes.** An entry that stored versions offers **Show the change** (or
*Show the N changes*). Opening it lists each record the write changed, titled
by record kind and name — *Person — <name>*, *Place — <name>* — each comparing
the state the write replaced with the version that follows it — the record's
current state when nothing changed it since — through
[VersionDiff](ui-common.md#410-versiondiff), changes only. A large write, such
as a family-name rename, loads its changes 100 at a time. Creations, imports,
exports and media writes replace no state and offer nothing to show.

Each change whose previous version is not a deleted state offers **Restore the
previous version**, confirmed through a `ConfirmDialog`: the record is put back
as that version had it, which undoes this write for that record. A person's
change also links to their full history. After a restore the log reloads, the
restore at its top.

---

## 10. Section: Export

A card with the format's name and description, a format select and the
download button. Three formats:

| Format | Extension | Writes | Description |
|---|---|---|---|
| GEDCOM | `.ged` | GEDCOM text written for the chosen destination program, its media referenced by their producers' paths | Genealogy exchange format, written for the program that will import it. |
| GEDCOM 7.0 (GEDZIP) | `.gdz` | A ZIP archive: a standard GEDCOM 7.0 `gedcom.ged`, as GEDZIP requires, and the media files OxidGene holds | Recent exchange format bundling the media into one archive, read by software supporting GEDCOM 7.0. Ideal for full backups or sharing with attachments. A medium OxidGene holds no file for, which only a path outside the archive names, cannot be a GEDCOM `OBJE` there: the archive keeps it, with its path and links, as an OxidGene extension that other software ignores and an OxidGene import restores ([API Contract §4](api.md#gedzip)). It takes no destination. |
| GeneWeb | `.gw` | A GeneWeb file, UTF-8, in GeneWeb's extended syntax (`gwplus`), without the media: each person under their GeneWeb key, every event in a `pevt` or `fevt` block with its date, place, cause, source, note and witnesses | GeneWeb file that GeneWeb and Geneanet import. A person keeps the key an import recorded for them (a Geneanet or `.gw` import) while their primary name still folds to it; any other person takes their name with the lowest occurrence no other person of the file holds. The export's warnings count what a `.gw` cannot hold (name types, prefixes and suffixes, step children, ages, event descriptions but an occupation's and a title's, places, sources and witnesses of titles). It takes no destination. |

### Destination program (GEDCOM only)

Under the format row, set off by a rule, a **Destination program** select
chooses what the `.ged` is written for. Its options are the [export
destinations](api.md#export-destinations) the server lists (`GET
/gedcom/export-destinations`), in its order:

| Destination | Option label | Writes |
|---|---|---|
| Standard GEDCOM 5.5.1 (default) | Translated ("Standard GEDCOM 5.5.1") | GEDCOM 5.5.1 as OxidGene builds it, nothing reshaped: the version every program and site reads |
| Standard GEDCOM 7.0 | Translated ("Standard GEDCOM 7.0") | The same records as GEDCOM 7.0, nothing reshaped |
| A program (Geneanet, Ancestry, Heredis, Gramps, …) | The program's name, never translated | The version, layout and structures that program reads, as `oxidged`'s export profile for it writes them; what it cannot read is folded into what it reads, and the folds that lose something are reported after the export |

Beneath the select, one translated line describes what writing for the
chosen destination does (`export_destination.desc.<id>`); a program whose
profile is still to be verified against its latest version
(`to_be_verified`) adds a warning hint saying so. Until the list has loaded,
or if it cannot be read, the select offers the default alone. The choice
applies to the next export only and is not stored; a GEDZIP and a GeneWeb
file have no destination and the select is not shown for them.

After a `.ged` export to a program is saved, the section reports what
writing for it lost, under the success message:

- nothing lost: "Written for Geneanet without losing anything.";
- otherwise, a disclosure per kind, each with its translated count as its
  summary — "3 limits of Geneanet exceeded", then "1,204 changes lost
  information for Geneanet" — listing the items: a change as its translated
  kind (Merged, Moved, Relabelled, Added, Written as text, Left out,
  Reordered, Rewritten, Changed), the record's cross-reference and
  `oxidged`'s technical description, in English, as import warnings are
  shown (the first 500 listed); a limit as its record and description.

A standard destination reshapes nothing and reports nothing. The report
goes away when another export starts.

### Export options (toggles)

Checkboxes under the destination (under the format row for a GEDZIP or a
GeneWeb file). Each
applies to the next export only: none is stored, on the tree or elsewhere,
and a reload restores the defaults. The section shows only the options of
the chosen format.

| Toggle | Description |
|---|---|
| Include notes and sources | On by default. When disabled, the export leaves out every note (of a person, a family, an event, a source, a repository or a medium), every source with its citations, and every repository, which only sources reach. Nothing written points at a record left out, so the file still imports cleanly. A medium's own description stays: it describes the medium, it is not a note |
| Include media (GEDZIP only) | On by default: the archive carries the photos and documents. When disabled, the archive holds `gedcom.ged` alone, and that GEDCOM has no `OBJE` record, no link to one and no identification (vignette) — not even a `FILE` reference to a file left behind, which an import would keep as a medium without its bytes. A plain GEDCOM never carries file bytes and always writes its media's references, so the option is not shown for it |
| Leave out contemporary and private persons | Off by default; both builds, every format. When enabled, the persons hidden by the default privacy, their own privacy and the contemporary-person rule of §8 are written as the display of hidden persons says ([Privacy §8](privacy.md#8-exports)): placeholders without names, dates, events, notes, sources or media, with initials, or not at all |
| Leave out excluded persons | Web build that authenticates its viewers only, off by default: the persons excluded from sharing (§8, Exclusions) are written as plain placeholders, or not at all when hidden persons are hidden. An export by anyone but the owner always leaves them out, ticked or not |
| Apply visitors' privacy rules | Web build that authenticates its viewers only, shown to a viewer whose `viewer_access` holds `export`, off by default: the tree is written as a visitor would see it — contemporary, private and excluded persons left out as the display of hidden persons says, and no confidential note ([Privacy §8](privacy.md#8-exports)) |

### Scope

Under the options, a **Scope** select limits the export to part of the tree
([API Contract, Export scope](api.md#export-scope)). Its options:

| Scope | Option label | Keeps |
|---|---|---|
| Whole tree (default) | Translated ("Whole tree") | Every record |
| A branch | Translated ("A branch") | A **root person** (a person picker, required), the **side** of the branch (descendants by default, ancestors, or ancestors and descendants), the **generations** (a number from 1 to 30; empty for all of them), an **Include the root person** checkbox (on by default) and, for descendants, an **Include the spouses of the descendants** checkbox |
| Persons carrying a tag | Translated ("Persons carrying a tag") | The persons carrying the chosen tag, from a select of the tree's tags whose labels are shown as they were written |

A branch or a tag is required before the export starts: until one is chosen,
the export shows a message saying so and makes no request. The generations
field shows what was typed; a value that is neither empty nor a whole number
from 1 to 30 shows a message beside the field and blocks the export the same
way until it is corrected. The scope applies to
the next export only and is not stored, as the other options; a reload restores
the whole tree. The export's audit entry records its format and, when it is
limited, its scope.

Export is triggered by the download button beside the format select
("Download .ged", "Download .gdz" or "Download .gw").

### Submitter

A card under the export options says who the exported files are from —
GEDCOM's submitter (`SUBM`), which GEDCOM 5.5.1 requires and both exports
write: **Name**, **Email**
and **Address** (several lines), saved together by their own **Save** and
stored on the tree (`submitter_name`, `submitter_email`,
`submitter_address`). A blank name falls back to the person set as **Who am
I?** (§7), else to `Not Provided`; the email and address are written only when
set. An import fills those that are empty from the file's submitter, never
overwriting one.

Every export, a `.ged`, a GEDZIP or a `.gw`, is written by a server job
(`POST /export-jobs?format=gedcom|gedzip|geneweb`, [API Contract](api.md)) and uses
the shared download transport described in [Common UI](ui-common.md). On
browsers with a file-system save picker, the destination is requested
immediately on click, before starting the export job; cancelling starts
neither a job nor a file transfer. Once the job completes, its artifact is
streamed to that destination. Browsers without that capability use a native
Blob fallback without moving file contents through WASM or JSON. Desktop
artifact downloads stream to a temporary file and only replace the selected
destination on success. What writing a `.ged` for its destination lost comes
with the job's completed status (`report`).

The section follows the export job by the long poll an import uses ([Import
§6](ui-import.md)): it learns of each change as the server makes it, without
asking on a timer.

While the export job runs, a **Cancel export** button sits beside the
download button. It opens the shared confirmation dialog — the export stops
and no archive is produced; nothing in the tree changes — whose buttons are
**Continue exporting** and **Cancel the export**. Confirming sends `POST
/export-jobs/{job_id}/cancel` ([API Contract](api.md)) and the poll goes on:
while the job reports `cancelling` the download button reads “Cancelling…”
and the Cancel button is gone; at `cancelled` the section says **Export
cancelled. No archive was produced.**, no file is saved (the browser's save
picker session is released), and the download button is usable again. A
cancellation that arrives once the job has completed changes nothing: the
archive is saved as usual.

The server keeps a completed export for one hour, however often it is
downloaded ([API Contract](api.md)). For that hour the section describes the
file — its format, its size, and when it stops being available ("GEDZIP
file of 2.4 MB, available until …", "GEDCOM file of …" for a `.ged`,
"GeneWeb file of …" for a `.gw`) — beside
a **Download again** button, which saves the same file again, under the
extension of its format — through a new save picker or dialog — without
writing another export; a lost or failed save needs no new job. The
offer outlives the page: whenever the export section opens, it asks the
server for the tree's latest export still kept (`GET
/export-jobs/downloadable`), so a reload, another tab or the desktop
application offers the same archive. The file name proposed is the tree's,
as for a new export. At the expiry the button goes away, also on a page left
open, and a click that comes too late says the export has expired and must
be run again. An archive recorded before sizes were (an export from before
an upgrade) is described without its size.

---

## 10b. Section: Geneanet (desktop only)

> Specified with the synchronisation it drives,
> [Geneanet Synchronisation](geneanet-sync.md). Phases 1 and 2 deliver the
> sections below; phase 3 delivers the switch of **Write each change on
> Geneanet** and the writes of the changes, deletions and creations of
> persons and families; the media writes are being delivered, and wait
> meanwhile, or are sent by replacing the Geneanet tree.

The desktop lists **Geneanet** (`geneanet`) in the Export group, after
Export tree, to whom may import into the tree. The web build shows neither
the item nor the section: it has no Geneanet window.

### Not linked

A tree imported from Geneanet arrives linked when its export bore Geneanet's
name ([Geneanet Synchronisation §5](geneanet-sync.md#5-linking-a-tree)), and
shows the linked card at once. A card says what the synchronisation does, that it runs in a Geneanet
window where the user signs in themselves, and that nothing is written on
either side before they confirm. **Link to my Geneanet tree** starts the
link of [Geneanet Synchronisation §5](geneanet-sync.md):

1. the GeneWeb export of the Geneanet tree, chosen as in the import
   ([Import §9.3](ui-import.md));
2. the Geneanet window, where the user signs in; an account holds one
   tree, so the link ends there, saying so, when that tree is linked to
   another tree of OxidGene, which must be unlinked first;
3. the matching: the count of the export's persons, of those matched by an
   import's identity, by key, years and parents, and by structure, then the
   unmatched lists. A line counts the persons identified on media outside
   the Geneanet tree, kept in OxidGene only, when there are any. A person
   only on Geneanet is created in OxidGene, unless matched by hand with the
   person picker, which a person GeneWeb names by no key (`? ?`) does not
   offer; a person only in OxidGene waits to be created on Geneanet
   (**Create on Geneanet**, phase 3), unless ticked **Keep … in OxidGene
   only**, which **Keep all of them in OxidGene only**, above the list,
   ticks or unticks for every person of it. **Link** records the link,
   with a spinner while it writes; the card then shows the linked tree at
   once, from the status the link answers. **Apply** shows the same
   spinner.

### Linked

The card names the Geneanet tree, says when the last synchronisation ended
and how many changes chosen for Geneanet wait to be sent, those of media
apart, and offers:

- **Synchronise**: opens the window, then the review below; **Open the
  review** shows again a review held since the last **Synchronise**. The
  window a link or a sync used is hidden with its session, not closed, and
  the next one takes it, shown only to sign in again: the user signs in once
  per run of OxidGene ([Geneanet Synchronisation §11.2](geneanet-sync.md)).
  From the click to the end of the link or the sync, the window's opening
  and the sign-in included, the button shows a spinner and every button of
  the card is disabled, so that a second click starts nothing.
- **Write each change on Geneanet**, Yes or No: the record-writes switch
  (the status's `record_writes`), off by default and off again after a
  link, with Geneanet's article 4 quoted beside it in the user's language
  ("any automatic access tool"), and that turning it on is the user's
  decision. Off, the changes for Geneanet wait, or go by **Replace my
  Geneanet tree**. On, **Apply** of a review writes what was chosen for
  Geneanet at once, with the window and the progress line of a sync
  ("Writing on Geneanet: N of M"), and **Send the waiting changes** does
  so from the card while chosen changes wait. The records a pass left waiting are
  listed under "Left waiting by the last writes", each with why: Geneanet's
  reason in its own words, or a person not yet on Geneanet (nothing
  Geneanet holds is related to them), a change of spouses that only the
  replacement sends, families to delete first, a family of one spouse.
- **Import the persons outside the tree**, Yes or No (the status's
  `outside_tree`), off by default: whether a sync creates the persons
  Geneanet's photographs identify outside the tree, or leaves them out with
  the media showing only them ([Geneanet Synchronisation
  §10.2](geneanet-sync.md)).
- **Replace my Geneanet tree**, an outline danger button shown while the
  record writes are off: the replacement of [Geneanet Synchronisation
  §9.2](geneanet-sync.md), without a review to apply first. The progress
  line says each step: the backup, the confirmation, the sending, Geneanet
  rebuilding the tree, the check of every person. The confirmation, the only
  question asked, gives the number of persons of both trees, says that the
  whole tree is sent, what may be lost, and the folder of the backup.
- **Sign out of Geneanet**, on every state of the card: deletes the sign-in
  the window keeps, which the next opening asks for again ([Geneanet
  Synchronisation §11.2](geneanet-sync.md)).
- **Unlink**, behind a confirmation that says nothing is deleted on either
  side and that the sign-in to Geneanet is forgotten.

### Being replaced

After a replacement interrupted once the file was sent, the card says since
when, that the tree does not synchronise meanwhile, and the folder of the
files kept. It offers **Finish the replacement**, **Link again with an
export…** (the link of **Not linked**), **Open the Geneanet page**, **Cancel
the replacement** and **Unlink**.

### Review

While the window reads, a progress line says what it reads (the histories,
then N records of M). The review opens on nothing chosen, and says so:
nothing is synchronised unless the reader chooses it, and the rest stays as
it is on both sides and comes back at the next sync ([Geneanet
Synchronisation §6.5](geneanet-sync.md#65-applying-the-review)). What an
earlier review chose to send and is not sent yet opens chosen.

A line says what the sync read on Geneanet: since when its edit history was
read (the whole history when it had no cursor), and how many new entries,
persons and families; below it, when there are any, the persons the history
names that Geneanet did not find by their key, each by first name, surname
and occurrence, read again at the next sync ([Geneanet Synchronisation
§6.2](geneanet-sync.md#62-reading-the-remote-changes)).

Then a search field narrows every list below to the persons and media whose
name, title or persons hold all its words, accents and case aside; beside
it, how many records and media are chosen, and **Clear all
choices**, which drops them, of the media too. Every list is shown a page at a time ([shared
pager](ui-common.md)).

The review lists the persons and families that changed or whose media
differ, one card each, conflicts first, then the other changed records, then
those of whom the media alone differ, by name. Five filters say how many
records they list, a person or a family each, and the last how many media
those have, one of several records counted once: **All**, **Conflicts**, **To OxidGene**, **To Geneanet** — the
records with such a line — and **With media**. It opens on the conflicts when
there are some, else on all.

- Each record shows its name and dates, and one line per changed field or
  list element: its value in the base, in OxidGene and on Geneanet, the
  side that changed it marked, and a note rendered with its line breaks
  and characters as the person page shows it. A field of an event is named
  after the event and its date: « Birth (14 July 1810) — Notes ». A side
  without a value the base had says **Deleted**; a dash marks a value that
  never was there, such as an event added on the other side. The record says
  the editor and date of its newest entry in Geneanet's history, and is
  marked when OxidGene changed it again while the review was open.
- Below its lines, the record's direction: **Nothing**, the default, **To
  OxidGene** or **To Geneanet**, those it has something to send in. A
  deletion, a merge or a created person takes one as any record does.
- A conflict line has two choices, **Keep OxidGene** and **Keep Geneanet**,
  which replace the record's direction on that line, or do without one once
  every conflict of the record has its own.
- Above the list, after the filters, which only show records, **Whole
  list** has the same choice — **Nothing**, **To OxidGene**, **To
  Geneanet** — and gives it to every record of the filter and the search
  that can take it, on every page. **With the media**, a checkbox beside it,
  ticks or unticks all their media; **Nothing** unticks them too. A record or
  a medium changed afterwards alone keeps its own choice and leaves the
  others as they are: the row then shows no direction or no tick, and
  **Custom**. The conflict lines of a record show the side its direction
  keeps.

- Under its lines and its direction, the record's **media**, each a checkbox
  not ticked at the start, whose tick is apart from the direction, with
  **Tick all** and, once all are, **Untick all**. A medium shows its title,
  the event of the record it is linked to with its date, and what ticking it
  does: take from Geneanet what changed there (new medium, new or removed
  link, box moved, transcript changed), send to Geneanet a medium it does not
  have, with its number of pages, or update there one whose links, boxes or
  transcripts changed in OxidGene, with how many changes. A medium of a
  family's event is under the family; one of several records is under each,
  and ticking it under one ticks it under all
  ([Geneanet Synchronisation §10.3](geneanet-sync.md)).
- When Geneanet lacks some media, a line above the cards recalls that
  they are sent as private documents and that some may not be shared.

What no card can hold follows, in lists of checkboxes, none ticked at the
start, each shown when it has something, with **Tick all**, which ticks what
the search finds on every page, and **Untick all**:

- the media deleted in OxidGene and still on Geneanet, to delete there too,
  with the word that it is final;
- the media changed on Geneanet that are about nobody of the tree, with whom
  Geneanet names, to take to OxidGene;
- the media on Geneanet that show nobody any more in OxidGene, to update
  there.

Then the count of links to Geneanet's indexed records, which stay there, and,
when something is chosen for Geneanet while the record-writes switch is off,
how it will leave. **Apply** is enabled unless a record settled
line by line lacks a choice, which a line says; **Later** leaves the review.
While that switch is off and something changed in OxidGene, Apply becomes **Apply and replace my Geneanet tree**, which goes on
to the replacement, beside **Apply in OxidGene only**; a line says that the
whole tree is sent, the records left on Nothing included. As long as the
choices leave something of what changed on Geneanet, which the replacement
would lose, that button is disabled and the line says how many records and
media are left, with **Take all that is left from Geneanet, except the
conflicts**, which chooses them without applying; persons Geneanet did not
find are counted apart, and block it too. The replacement
ends on a receipt: the persons found again on Geneanet, the documents whose
person Geneanet lost with a button to its page, and what the file could not
hold. Apply writes what was
chosen for OxidGene into the tree and ends on a receipt: what changed in
OxidGene, what waits for Geneanet, how much was left alone, and what could
not be applied. While the record-writes switch is off, the receipt offers
**Replace my Geneanet tree**, or says that what changed on Geneanet has to be
applied first when some of it was left. When the tree changed while the review was open, nothing is
applied and the review, read again, marks the records concerned. Leaving the
page keeps the review until the next **Synchronise**; the changes it reads
again are marked.

Each screen of the section (the card, the matching, the review, the
receipt) opens at its top, wherever the one before was scrolled to, and the
page goes back to its top when a failure is said there. A screen that
shortens, as when another filter lists fewer records, never leaves the page
scrolled past its end.

Every string goes through the i18n tables; the window's own pages are
Geneanet's.

---

## 11. Section: Global Preferences

Appearance, language, pedigree, name-display, date display and entry
options preferences are application-level settings shared with
[App Settings](ui-app-settings.md), kept on the device. This group is shown
without an account only (§4). Changing them from the
tree settings page immediately updates the same global preference, for every
tree opened on this device; they are not stored on the current tree, and are
not entries of its history.

Date Display and Entry Options are the sections
[App Settings §8](ui-app-settings.md#8-section-date-display) and
[§9](ui-app-settings.md#9-section-entry-options) describe: the date format
with its live preview, event symbols, « circa » and the display calendar; entry
suggestions, surnames in capitals, suggested persons, the input date format and
the default input calendar.

The shared Language section includes the same localized personal-JSON hint,
folder path and stacked spacing as App Settings. There is no separate global
preferences implementation of these controls.

The Pedigree section is the one [App Settings](ui-app-settings.md#7-section-pedigree)
shows: the chart the tree view draws (tree, ancestor or descendant wheel, ancestor or descendant fan, lineage or descendant lineage, hourglass or bowtie), the
pedigree theme, and the shared ancestor and descendant depth controls. The
type choices (chart and theme) and generation counters occupy separate blocks,
titled *Pedigree type* and *Pedigree depth*, with the same heading treatment
and spacing on both settings pages. The
chart is a per-device display preference like the theme, never a tree
setting, so nothing about it reaches the server.

The depth defaults are 4 ascending generations and 3 descending generations,
bounded independently from 0 through 10. A tree with saved view depths keeps
those depths; the global values initialize trees without a saved view.

---

## 12. Design Consistency

The settings page uses the shared `sub-page` layout and interaction states from
[Common UI](ui-common.md). The selected theme applies globally.

Every sidebar section switch resets the scrollable content container to offset
zero after the displayed section is updated,
including switches between global preferences and tree-specific settings. Short
sections do not inherit a long section's scroll position. Preference changes
within a section leave its scroll position intact. The section-dependent scroll
hook is shared with App Settings and does not depend on remounting content.
