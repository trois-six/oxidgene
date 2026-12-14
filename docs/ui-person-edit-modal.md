---
type: "UI Specification"
title: "Visual & Functional Specifications — Person Edit Modal"
description: "Modal to create and edit a person in every context, edit a couple, manage media, and delete."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-12-14T20:34:15Z }
---


# Visual & Functional Specifications — Person Edit Modal

> Part of the [OxidGene Specifications](index.md).
> See also: [Tree View](ui-genealogy-tree.md) (action picker opens this modal) · [Settings](ui-settings.md) (privacy rules, date display, entry options) · [Data Model](data-model.md) (Person, PersonName, Event, Family, Media) · [API Contract](api.md) (Persons, Events, Media endpoints)

---

## 1. Overview

A single modal is used for both **creating** and **editing** a person. The form content is identical — the only differences are in the header, footer actions, and optional pre-filled fields.

| Aspect | Create mode | Edit mode |
|---|---|---|
| **Header title** | Varies by context (see §3) | Person's full name |
| **Header subtitle** | "New person" | "Edit individual" |
| **Footer actions** | Cancel · **Create** | Delete · Cancel · **Save** |
| **Pre-filled fields** | Depends on context (see §3) | Current person data |

The modal opens in **edit mode** when the user selects "Edit individual" from the action picker. It opens in **create mode** when the user triggers any "Add person" action (see §3).

**Adding to a person being created.** An occupation, a piece of
information, a note, an event or a medium hangs off the person's id, which a
person being created does not have yet. Create mode shows those sections as
edit mode does, and their add buttons first create the person from what the
form holds — after the same checks as **Create** (§13), with the link of the
context (§3) — then the form becomes the edit form of that person, with the
part that was asked for open. The person exists from then on: cancelling the
form keeps them, and the homonym check runs at the next **Save**.

---

## 2. Modal Structure

### Container

- **Type**: centered overlay modal, not a drawer
- **Size**: fixed width ~720px, max-height 90vh, internally scrollable
- **Backdrop**: dark semi-transparent blur overlay; click outside closes without saving
- **Scroll**: the modal body scrolls independently; the header and footer remain fixed

```
┌─────────────────────────────────────────────────┐  ← fixed header
│  <person A>                      [×]            │
│  Edit individual / New person                   │
├─────────────────────────────────────────────────┤
│                                                 │  ← scrollable body
│  ── Civil Status ───────────────────────────    │
│  ...fields...                                   │
│                                                 │
│  ── Birth ──────────────────────────────────    │
│  ...fields...                                   │
│                                                 │
│  ── Death ──────────────────────────────────    │
│  ...fields...                                   │
│                                                 │
│  ── Privacy ────────────────────────────────    │
│  ...                                            │
│                                                 │
│  ── Additional fields ──────────────────────    │
│  [+ Show supplementary fields]                  │
│                                                 │
│  ── Other events ───────────────────────────    │
│  [+ Add an event]                               │
│                                                 │
│  ── Delete ─────────────────────────────────    │  ← edit mode only
│  [Delete this person]                           │
│                                                 │
├─────────────────────────────────────────────────┤  ← fixed footer
│  [Cancel]                       [Create / Save] │
└─────────────────────────────────────────────────┘
```

### Fixed Header

- **Title**: person's current full name (edit mode) or context-specific title (create mode, see §3)
- **Subtitle**: "Edit individual" (edit mode) or "New person" (create mode)
- Close button `×` top-right — closes without saving, prompts confirmation if there are unsaved changes

### Fixed Footer

- **Cancel** button (ghost style) — closes without saving
- **Create** button (orange gradient, create mode) or **Save** button (orange gradient, edit mode)

### Button Hierarchy

The modal holds a lot of controls — one "add" per list, two or three actions per
list row — so their styling is a fixed three-tier rule rather than a per-case
choice. Without it every control reads as equally urgent and the one that
matters, the footer save, is lost among them.

| Tier | Role | Treatment | Class |
|---|---|---|---|
| 1 | The modal's action | Filled orange gradient + shadow. **Exactly one per modal** | `.btn.btn-primary` |
| 2 | Commit an open sub-form ("Create the occupation", an inline row editor's Save) | Orange border and text on a 10% orange tint. At most one sub-form is open at a time, so two never coexist | `.pf-confirm-btn` |
| 3 | Everything else — open a sub-form, edit or delete a row | Monochrome at rest, colour only on hover. Labels stay legible when idle: a control revealed only on hover is unreachable by touch | `.pf-add-btn`, `.pf-row-btn` |

- `.pf-add-btn` prefixes a `+` glyph, swapped for `×` via `.is-open` while its
  sub-form is showing.
- `.pf-row-btn.is-danger` is a row's own delete: muted like its neighbours,
  turning red **on hover only**.
- `.pf-row-btn.is-active` marks a row whose "Notes & source" panel is expanded.
- **Filled red (`.btn-danger`) is reserved for a destructive action already
  behind a confirmation** — the final button of the delete-person prompt (§9)
  and the discard-unsaved-changes dialog. A row-level delete never uses it.
- Section headings (`.pf-section-title`) keep the orange. Uppercase,
  letterspaced and 0.68rem, they cannot be mistaken for a control, and they are
  what makes the form's spine scannable — the rule above governs buttons only.
- An open sub-form (`.pf-subform`) sits on `--bg-card` with a border, not on
  `--bg-deep`: in the light palette the latter is a hair off the modal's own
  `--bg-panel`, leaving the box edgeless and its fields indistinguishable from
  the surrounding form.

---

## 3. Create Mode — Context Variants

In create mode, the modal adapts its title and pre-filled fields based on the trigger:

### Add Spouse

**Trigger**: "Add spouse" from the action picker on a selected person.

| Aspect | Behavior |
|---|---|
| Title | "Add spouse to <person A>" |
| Gender | Pre-selected to the opposite of the existing person (if Male → Female, and vice versa). Editable. |
| Relationship created on save | A new Family is created (or the existing one is used if the person has no union yet). The new person is added as a FamilySpouse. |
| Union section | A collapsed "Union details" section is available (date, place, note, source for the marriage). Same fields as the union block in the [couple edit modal](#16-couple-edit-modal). |

### Add Child

**Trigger**: "Add child" from the action picker.

| Aspect | Behavior |
|---|---|
| Title | "Add child to <person A> & <person B>" (if the person has a union) or "Add child to <person A>" (if no union) |
| Surname | Pre-filled with the selected person's surname. Editable. |
| Gender | Not pre-selected. |
| Union selector | If the selected person has **multiple unions**, a dropdown at the top of the modal asks which union this child belongs to. |
| Relationship created on save | The new person is added as a FamilyChild to the selected union. |

### Add Sibling

**Trigger**: "Add sibling" from the action picker.

| Aspect | Behavior |
|---|---|
| Title | "Add sibling of <person A>" |
| Surname | Pre-filled with the selected person's surname. Editable. |
| Gender | Not pre-selected. |
| Relationship created on save | The new person is added as a FamilyChild to the **same Family** as the selected person (i.e. the Family where the selected person is a child). If the selected person has no parent family, a new Family is created with the selected person's parents (if known). |

### Add Parent (from placeholder)

**Trigger**: clicking the `+` on an unknown parent placeholder card at the top of the tree.

| Aspect | Behavior |
|---|---|
| Title | "Add father of <person A>" or "Add mother of <person A>" (depending on the placeholder position) |
| Gender | Pre-selected (Male for father, Female for mother). Editable. |
| Surname | Pre-filled with the child's surname (for father) or empty (for mother). Editable. |
| Relationship created on save | The new person is added as a FamilySpouse to the child's parent Family (creating one if it doesn't exist). |

### Add Person (standalone)

**Trigger**: ＋👤 button in the left sidebar.

| Aspect | Behavior |
|---|---|
| Title | "Add a person" |
| Pre-filled fields | None. |
| Relationship created on save | None — the person is added to the tree without any family link. |

---

## 4. Section: Civil Status

Displayed as the first block in the scrollable body, with a section divider label "Civil Status".

The family name and the given names are required: both labels carry an
asterisk, and **Create** / **Save** refuses an empty one with "Birth name and
given names are required." (§13).

### Family Name

Single text input. Converted to uppercase on input unless the automatic
uppercase for surnames is off ([App Settings §9](ui-app-settings.md#9-section-entry-options)).
It suggests the tree's surnames ([Common UI §4.4](ui-common.md)).

### First Names

Dynamic list of first name entries. Each entry is a text input with a remove button (`×`). An **"+ Add a first name"** button appends a new entry at the bottom of the list. Order is significant (the first entry is the used first name). Entries can be reordered via drag handle.

The given-names field suggests, word by word, the tree's given names and then
the given-name sheets' names ([Common UI §4.4](ui-common.md)).

### Gender

Radio group with three options displayed as labeled buttons:

| Value | Label |
|---|---|
| `M` | Male |
| `F` | Female |
| `?` | Unknown |

### Occupations

Occupations are stored as **Occupation events** (EventType `Occupation`), each with a date and place — not as free-text fields. However, for convenience, the civil status section presents them as a simplified dynamic list:

- Each entry has a text input (occupation title), an optional date field, and an optional place field
- An **"+ Add an occupation"** button appends a new entry
- Under the hood, each entry creates an Event of type `Occupation` with the title in the `description` field
- The title suggests the tree's occupations and then the occupation sheets'
  terms ([Common UI §4.4](ui-common.md)), as does the description of an
  Occupation event added among the other events

This ensures GEDCOM round-trip fidelity (GEDCOM `OCCU` tag maps to `EventType::Occupation`).

### First Name Aliases

Dynamic list of text inputs. Represents known alternate first names (e.g. a common name vs. a registered name). Same add/remove pattern.

### Notes on this person

A list of notes rather than a single field: each row is a `Note` carrying `person_id`, added through **"+ Add a note"** (multi-line textarea), then editable in place (**Edit** expands the row into a textarea with Save / Cancel, writing through `PUT /notes/{id}`) or removable. Notes attached to an event are *not* listed here — they belong to that event's own panel (§5, §9).

Where the tree has other viewers — the web build with accounts
([Privacy](privacy.md)) — the add form and the edit form carry a
**Confidential** checkbox, described as read only by the owner and the
editors, and a confidential note's row carries a *Confidential* badge: the
note is withheld from Guests, Visitors and the exports made for them
([Privacy §3.2](privacy.md#32-records)). Editing the text keeps it. The
desktop and the web build without authentication, which have one viewer,
show neither.

The block sits at the end of Civil Status, after Additional Information. Its heading uses the same weight and colour as a field label such as "Gender", not a section title: these blocks are peers of the fields around them.

### Source

Free-text input, persisted as a `Citation` carrying `person_id`. Saved with the modal's footer button along with the rest of the section.

**Source fields are text, not pickers.** A source is typed the way it is read off the record — "AD44 — Vigneux-de-Bretagne — N — 1913 — 3E217/46" — and requiring the `Source` row to exist first would put a detour in the middle of entering an event. The typed title is reconciled against the tree's sources on save: a case-insensitive match on the trimmed title reuses that row, anything else creates one. Sources are only touched when the typed title actually changed, so an unrelated save never creates a `Source` row as a side effect, and changing the title repoints the existing citation (`PUT /citations/{id}` with `source_id`) rather than deleting and recreating it. The source it just let go is then collected — `DELETE /sources/{id}?only_if_unused=true` drops it only when no citation, note and media link still names it — so correcting a typo does not leave its `Source` behind, while a source still in use anywhere is kept.

The field suggests the tree's source titles as the user types ([Common UI §4.4](ui-common.md)), from a debounced query rather than a `<datalist>` of every source: re-diffing thousands of `<option>` nodes on each keystroke made the field unusable on an imported tree.

Notes and sources are stored separately on purpose — a `Citation` always needs a `source_id`, so it cannot hold sourceless notes, and folding the notes into `Citation.text` loses them the moment the source is cleared.

The notes editor reads only `Note` rows. It neither converts citation text into
notes nor clears citation text when changing a source; imported evidence text
remains part of the citation.

---

## 5. Section: Birth

Displayed as the second block with a section divider label "Birth".

### Date

A **date qualifier selector** + one or two date input fields, depending on the qualifier.

**Qualifier options** (dropdown or segmented control):

| Qualifier | Fields shown | Example |
|---|---|---|
| Exact | 1 date field | 12/03/1842 |
| Around (circa) | 1 date field | c. 1842 |
| Perhaps | 1 date field | ? 1842 |
| Before | 1 date field | before 1842 |
| After | 1 date field | after 1842 |
| Or | 2 date fields | 1841 or 1842 |
| Between | 2 date fields | between 1840 and 1845 |
| From age | 1 numeric field | age 35 (→ calculated year) |

**Date input field**: text input accepting `dd/mm/yyyy`, `mm/yyyy`, or `yyyy`. Partial dates are valid.

When **two fields** are shown (Or / Between), they are displayed side by side with a label between them ("or" / "and").

### Place

Single text input with **place autocomplete** (see
[Common UI §4.4](ui-common.md)). Its localized placeholder describes the
expected hierarchy without embedding a specific location.

### Description

Single-line text input, free text — the event's own `description` field. Named "Description" rather than "Note" so it is not confused with the Notes block below, which is backed by `Note` rows.

### Notes

Multi-line textarea, persisted as a `Note` carrying `event_id`.

### Source

Free-text input (see §4 — Source), persisted as a `Citation` carrying `event_id`. Both fields are saved with the modal's footer button; if no birth event exists yet, they are attached to the event that same save creates.

### Witnesses

The persons of the tree the record names beside the event's subject — the
witnesses, the godparents, an informant — each linked as an
[`EventWitness`](data-model.md#eventwitness) with the role the record gives
them, in free text ("Godmother", "Witness"). The list shows each one's name
and role with a `×` that unlinks them. **Add a witness** offers a role field
and the search of the tree's persons: choosing a person links them at once.
These are writes of their own, outside the footer button, so the event must
exist first: until it does, the block reads "Save this event first to add
witnesses."

---

## 6. Section: Death

Identical structure to the Birth section. Same date qualifier options, same place / description / notes / source fields, same witnesses.

Section divider label: "Death".

---

## 7. Section: Privacy

A single selector displayed below the Death section, in both modes, to
whom may change it (`privacy_edit`). It is enforced as
[Privacy §3](privacy.md#3-record-privacy) specifies; a person created with
another choice than `default` is created with it.

**Options** (radio group):

| Value | Label | Description |
|---|---|---|
| `default` | Default | Follows the tree's default privacy |
| `public` | Public | An explicit public override |
| `private` | Private | An explicit private override |

---

## 8. Section: Additional Fields

Collapsed by default. Revealed by clicking **"+ Show supplementary fields"**. Once expanded, this button becomes **"− Hide supplementary fields"**.

### Civil Status supplements

| Field | Type | Notes |
|---|---|---|
| Nickname | Text input | Informal name used in daily life |
| First name alias | Text input | Alternative registered first name |
| Family name alias | Text input | Maiden name, name before adoption, etc. |

### Birth supplements

**Calendar selector** — dropdown to specify the calendar system used for the birth date entry:

| Option |
|---|
| Gregorian (default) |
| Julian |
| Hebrew |
| French Republican |

The calendar governs how the rest of the date row behaves:

- **Month entry** — Gregorian and Julian months are typed as a number, since
  everyone reads those. Hebrew and Republican months are picked from a
  dropdown listing their own names (vendémiaire … fructidor, plus the jours
  complémentaires; Tishrei … Elul), because a bare "3" says nothing in a
  calendar nobody counts in. The list opens with a **blank entry**: a date
  known to the year alone — « an VI », no month in the record — is ordinary,
  and must stay enterable exactly as leaving MM empty allows in Gregorian.
  Adar II is offered only in a Hebrew leap year, the only kind that has one
  (a month already entered is always listed, so the control never shows blank
  over a month the date still carries).
- **Switching calendars converts the date.** The selector says which calendar
  a date was *recorded* in, so an existing entry is renumbered onto the new
  one rather than relabelled: 11 March 1796 becomes 21 ventôse an IV, not
  11 frimaire 1796 (a different day, three years later). Both ends of an
  `Or` / `Between` range move together. A date the target calendar cannot
  express — anything before 22 September 1792 for the Republican one — is
  left exactly as typed.
- **Validation follows the calendar** — month count and month length come from
  the calendar itself, so 6 complémentaires is a date only in a sextile year
  and Adar II only in a leap one. The plausible-year window is counted in each
  calendar's own era too (Hebrew 1–6800, Republican 1–1210, both framing the
  same span as the Gregorian −9999…2999): judged on the Gregorian numbers, a
  Hebrew year would be rejected as a typo for every date that calendar can
  express.

Conversion lives in `oxidgene_core::calendar` (every calendar mapped onto the
Julian Day Number), not in `oxidgene-gedcom`: the editor runs in WASM, where
`oxidged` — which the server uses to derive `date_sort` — cannot be reached.
Both are pinned to the same documented Republican dates so they agree.

The birth's witnesses are in the Birth section itself (§5).

### Death supplements

Same structure as Birth supplements: calendar selector.

---

## 9. Section: Other Events

Located at the bottom of the scrollable body, below the additional fields section.

An **"+ Add an event"** button opens a small inline picker listing available event types. Selecting a type appends a new event block at the bottom of this section.

### Available event types

Event types are organized by category. Types marked with **⟷** have a direct GEDCOM tag mapping (lossless round-trip via `oxidged`). Types without the marker have no GEDCOM tag and export as a generic `EVEN` whose `TYPE` names the type (see [Data Model](data-model.md) §2).

**Sacraments & religious**
- Baptism ⟷ `BAPM`
- Confirmation ⟷ `CONF`
- First communion ⟷ `FCOM`
- Bar/Bat Mitzvah ⟷ `BARM` (`BASM` for a woman)

**Civil & life**
- Census ⟷ `CENS`
- Residence ⟷ `RESI`
- Naturalization ⟷ `NATU`
- Emigration ⟷ `EMIG`
- Immigration ⟷ `IMMI`
- Graduation ⟷ `GRAD`
- Occupation ⟷ `OCCU` (also editable from civil status section)
- Retirement ⟷ `RETI`
- Military service

**Death-related**
- Burial ⟷ `BURI`
- Cremation ⟷ `CREM`
- Probate ⟷ `PROB`
- Will ⟷ `WILL`

**Family** (also available as union events in the [couple edit modal](#16-couple-edit-modal))
- Engagement ⟷ `ENGA`
- Divorce / Separation ⟷ `DIV`
- Adoption ⟷ `ADOP`

**Other**
- Custom event (free label) → exports as GEDCOM `EVEN` with the label as its `TYPE`

### Event block structure

Each added event appears as a collapsible block with:

- **Event type label** as block title (with remove button `×` top-right)
- **Date** — same date qualifier + field(s) as birth/death
- **Place** — text input with autocomplete
- **Description** — free text input, the event's own `description` field
- **Notes** — multi-line textarea, persisted as a `Note` carrying `event_id`
- **Source** — free-text input (see §4 — Source), persisted as a `Citation` carrying `event_id`
- **Cause** — single-line text input, free text. Relevant for death, burial, and other events where a cause is meaningful. Maps to GEDCOM `CAUS` tag. Editable when the event is created and, beside its place, in the saved event's expanded panel; clearing it removes the stored cause.
- **Age** — single-line text input beside the cause: the age the record gives (GEDCOM `AGE`), typed as GEDCOM writes it — `34` or `34y`, `1y 6m`, `< 1y`, `> 80y`, `CHILD`, `INFANT`, `STILLBORN` (`y` years, `m` months, `w` weeks, `d` days), with no example drawn inside the field. Checked as it is saved, with a localized message for a value that is not an age; stored in canonical form, cleared when emptied. A family event has no age of its own: there each spouse's age is entered.
- **More details** — a quiet disclosure link under the notes and source that reveals the rare fields, so the event block does not grow a field per GEDCOM tag. It holds the **Responsible agency** (GEDCOM `AGNC`) and, in a saved event's panel once a source is entered, the **Source reliability** of its citation: *Not assessed* (the default) or one of the five levels, *Unreliable* to *Certain*. It starts open when the event already has an agency or an assessed citation, so nothing stored is hidden.
- **Calendar** (supplementary, collapsed by default) — same calendar selector
- **Witnesses** — in a saved event's panel, linked as for the birth (§5). An occupation has none: it is a state, not an act anybody witnessed.

Blocks can be reordered via drag handle. They are collapsed by default after creation; a collapsed row reads its event's type, description, date and place (« @ place »), so an event known only by its place — a residence — says what it holds without being opened.

Once saved, an event's row carries a **"Notes & source"** toggle that expands a panel with those two fields and its own Save button — the surrounding lists have no footer of their own. Only one row is open at a time, and the panel is mounted only while open, so a long event list costs nothing until one is expanded. Saving folds the panel back into its row once the write has succeeded — the row then shows the saved values, which is the confirmation — and leaves it open with the error when it has not. The same toggle appears on each Occupation row in the Civil Status section, and the couple edit modal's union events behave the same way.

---

## 10. Media Management Boundary

The person form and the couple form each end in a **Media** section, above the
delete action, holding the shared gallery scoped to that person or family. Both
forms present it the same way: a couple's papers are the same kind of thing as
a person's.

In create mode the section reads "No media recorded." under an **Add Media**
button, which creates the person first (§1) and opens the edit form, whose
gallery then receives the media.

Media writes are not part of the form's Save. They land as they are made, which
the section states, and every host treats the form's `on_saved` callback as
"refresh" so a card behind the modal updates even when the user then cancels.
The person blocks embedded in the couple form render no media section of their
own — each spouse's documents belong to that spouse's own form, not to two
places at once. Event editors embed the gallery scoped to the event, which is
its evidence.

On the person profile, the compact `+` action beside **Media** opens the
document form directly, with the person's events offered as evidence targets.
Adding documents, metadata, portraits, crops, event links, detachments, and
deletions are described in
[Common UI](ui-common.md#45-mediainput-mediagallery-and-documentform).

---

## 11. Deleting a Person (edit mode only)

Not shown in create mode.

A **"Delete this person"** button is available at the bottom of the modal body, visually separated from the rest of the form by a divider. It uses a destructive style (red text, subtle red border).

### Confirmation flow

Clicking the button does not delete immediately. A confirmation prompt appears inline within the modal:

```
┌─────────────────────────────────────────────────┐
│  Delete <person A>?                             │
│                                                 │
│  This will permanently remove this person and   │
│  all their events and media. Their connections  │
│  to other persons (parents, children, spouses)  │
│  will also be removed.                          │
│                                                 │
│  [Cancel]              [Confirm deletion]       │
└─────────────────────────────────────────────────┘
```

On confirmation: the modal closes, the card is removed from the tree, and the layout is recalculated. If the deleted person was the current focus, the focus shifts to the nearest connected person.

---

## 12. Suggest Existing Persons (adding a parent)

When the *Suggest existing persons* entry option is on
([App Settings §9](ui-app-settings.md#9-section-entry-options)) and the modal creates
a parent — opened from an empty parent slot of the [tree view](ui-genealogy-tree.md)
— it offers to **link a person already in the tree** instead of creating one.
The other relatives are added through the tree view's linking panel, which
searches the tree's persons first under the same setting.

### Behavior

As the surname and given names are typed — or as soon as the modal opens, for
a father whose surname is pre-filled from the child — a panel above the
Civil Status section lists the matching persons:

```
┌─────────────────────────────────────────────────┐
│  Existing persons matching this name:        ✕  │
│  [photo] <person B>  ✦ 1845 ✝ 1920  [Link this person] │
│  [photo] <person C>  ✦ 1850         [Link this person] │
│  Or continue creating a new person below.       │
└─────────────────────────────────────────────────┘
```

- The search runs on the tree's search index after a 300 ms pause, at most
  five persons, each drawn as the shared person-search row.
- The child, the parents the family already has, and anyone of the other sex
  (a woman for a father, a man for a mother) are left out; a person of
  unknown sex may be either.
- **Link this person** makes that person the child's father or mother, in the
  child's parents' family or a new one, exactly as saving a new person would,
  then closes the modal: no person is created. A failure is shown in the
  panel.
- **✕** dismisses the panel; it never blocks the form, and nothing is shown
  when nobody matches.

---

## 13. Validation & Save Behavior

- The family name and the given names are required; every other field is optional. Dates must be valid (§5). A failed check shows its message above the footer and saves nothing
- The **Create** button is active at once. The **Save** button waits until
  every field it writes holds what is stored — the person's sex and privacy,
  the birth name, the birth and death with their notes and sources, the
  person's own source — and stays disabled, with the error above the footer,
  when one of those reads failed: it would write the fields' defaults over
  the person. Both are disabled while a save, and the homonym lookup after
  it, are on their way
- The birth and the death the form edits are the person's first of each; a
  second one (conflicting sources, often, in an imported tree) is listed in
  **Other Events**
- On save:
  1. The person is created (create mode) or updated (edit mode) via the API,
     then each record the footer holds is written. A save failing halfway
     keeps the form open with the records already written remembered: the
     next one updates them — the person created included — rather than
     creating them again
  2. In create mode: the relationship link is created (FamilySpouse, FamilyChild, etc.) if applicable; a family founded for it and left without the new parent is deleted
  3. The saved person's homonyms are read; when there are any, the homonym check below runs before the modal closes
  4. The modal closes
  5. The tree layout is recalculated
  6. In create mode: the new person becomes the selected focus in the tree
- On cancel or outside click with unsaved changes: a small confirmation prompt appears ("Discard changes?") with Confirm / Go back options

### Homonym check

Every save — create or edit, standalone or embedded in the couple modal —
asks the API for the saved person's homonyms: the other persons of the tree
whose primary surname and given names are the same once case and accents are
ignored, less those already confirmed to be someone else ([API
Contract](api.md) — Homonyms). When there are none, or the lookup fails, the
modal closes as before. Otherwise a dialog opens above it:

```
┌─ Same name found ───────────────────────────────────────┐
│  <name> bears the same name as 2 other people in this   │
│  tree. Is it one of them?                               │
│  ┌───────────────────────────────────────────────────┐  │
│  │ (+) A different person                          ▾ │  │
│  │     Keep both records; the question will not be   │  │
│  │     asked again for them.                         │  │
│  └───────────────────────────────────────────────────┘  │
│                        [Decide later]  [Keep separate]  │
└─────────────────────────────────────────────────────────┘
```

- The drop-down lists "A different person" first, selected by default, then
  each homonym drawn exactly like a quick-search suggestion of the tree
  topbar: portrait, surname and given names, birth and death years, the
  spouse or the parents, the children count, the birth place.
- **Keep separate** records that the saved person differs from every homonym
  listed, so the dialog does not return for those pairs.
- Choosing a homonym turns the button into a destructive **Merge** and shows
  a warning that the record is merged into the chosen person and removed.
  Merging keeps the chosen, pre-existing person and moves everything the saved
  one carried onto them, following [Data Model — Person
  merge](data-model.md#person-merge). A refused merge (spouses of one union,
  ancestor and descendant) shows a localized error and leaves the dialog open.
- **Decide later** closes without an answer; the dialog comes back on the
  next save.
- The backdrop does not dismiss the dialog: leaving without an answer is what
  **Decide later** is for, which Escape also stands for.
- After a merge from an edit opened on the person page, that page moves to the
  kept person; from the tree view, the chart is re-centred on them. A merge
  from a create modal leaves the view where it was.

---

## 14. Keyboard & Accessibility

| Key | Behavior |
|---|---|
| `Escape` | Close modal (with discard prompt if unsaved changes) |
| `Tab` | Move focus between fields in document order |
| `Enter` in a text input | Move to the next field (does not submit) |
| `Enter` in the footer | Triggers Create / Save |

---

## 15. Responsive

- Below **600px**: modal becomes full-screen drawer (slides up from bottom)
- Union details section (for "Add spouse" in create mode) is initially collapsed on mobile

---

## 16. Couple Edit Modal

### Overview

The couple edit modal opens when the user selects a union from the **"Edit union"** flow in the action picker. It allows editing both persons of a couple simultaneously, along with the union's own data, in a single save operation.

### Container

Same dimensions and behavior as the person edit modal: centered overlay, ~720px wide, max-height 90vh, internally scrollable, fixed header and footer.

### Fixed Header

- Title: both persons' names separated by ` & `, for example `<person A> & <person B>`
- Subtitle: "Edit union"
- Close button `×` — closes without saving, prompts confirmation if unsaved changes

The header carries no media action. The family's documents live in the body,
where a person's do.

### Body Structure

The scrollable body is divided into blocks:

```
┌─────────────────────────────────────────────────┐  ← fixed header
│  <person A> & <person B>                     [×] │
│  Edit union                                     │
├─────────────────────────────────────────────────┤
│                                                 │
│  ── Person 1: <person A> ────────────────────   │  ← person 1 block
│  (same fields as individual edit modal)         │
│                                                 │
│  ── Person 2: <person B> ────────────────────   │  ← person 2 block
│  (same fields as individual edit modal)         │
│                                                 │
│  ── Union ──────────────────────────────────    │  ← union block
│  Events / Date / Place / Note / Source          │
│                                                 │
│  ── Children ───────────────────────────────    │  ← children block
│  [child list with detach option]                │
│                                                 │
│  ── Privacy ────────────────────────────────    │  ← privacy block
│                                                 │
│  ── Media ──────────────────────────────────    │  ← media block
│  [document tiles]  [+ Add a document]           │
│                                                 │
├─────────────────────────────────────────────────┤  ← fixed footer
│  [Delete couple]          [Cancel]  [Save]      │
└─────────────────────────────────────────────────┘
```

### Union Block

Displayed after the two person blocks — which are collapsed by default, so the
union's own fields are the first thing open — and before the children block.

**Union events** — dynamic list of event blocks. Each event has the same structure as the "Other events" blocks in the individual edit modal (date qualifier + place + note + source + optional calendar); a saved union event's panel links its witnesses as the birth does (§5).

**Core union event types** (always available). Types marked with **⟷** have a direct GEDCOM tag mapping via `oxidged`:

- Marriage ⟷ `MARR`
- Divorce / Separation ⟷ `DIV`
- Annulment ⟷ `ANUL`
- Engagement ⟷ `ENGA`
- Marriage Bann ⟷ `MARB`
- Marriage Contract ⟷ `MARC`
- Marriage License ⟷ `MARL`
- Marriage Settlement ⟷ `MARS`

**Optional event types** (same pool as individual events, applicable to the couple context):

- Residence / Domicile ⟷ `RESI`
- Census ⟷ `CENS`
- Emigration / Immigration ⟷ `EMIG` / `IMMI`
- Will / Probate ⟷ `WILL` / `PROB`
- Custom event (free label)

Every union event, the marriage included, is a row that opens into the full
event editor of the individual modal: date, place, description, each
spouse's age, notes and source, its witnesses, and the rare fields under
**More details**. There is no separate, shorter marriage form, which would
hide the marriage's notes and source. The form opens with the couple's
first marriage-like event (marriage, civil union) already open; a union
without any event opens with the form adding one, set to a marriage. Both
happen once, when the events are first read, so that a row the user folds
stays folded.

An **"+ Add a union event"** button shows the form adding one: its type,
date, place, description, each spouse's age, notes and source.

**Age of {name}** — one field per spouse, the age the record gives for them
(GEDCOM `HUSB.AGE` / `WIFE.AGE`), typed and checked like an event's age,
in the form adding an event and in a saved event's editor; a union event has
no age of its own. An age field shows no example inside it, which read as a
value already entered: a value that is not an age is refused with the
message saying how one is written.

### Children Block

Displayed after the union block. Lists all children currently linked to this union.

Each child is shown as a single row:

```
[avatar] <person C>   ✦ 1868   ✝ 1942     [Detach]
[avatar] <person D>   ✦ 1871              [Detach]
[avatar] <person E>   ✦ 1875   ✝ 1875     [Detach]
```

**Detach button** — removes the parent→child link between this couple and that specific child, one at a time. The child person is not deleted — they remain in the tree but are no longer linked to this union. A confirmation prompt appears inline before detaching:

```
Detach <person C> from this union?
This will remove the parent link. <person C> will remain in the tree.
[Cancel]   [Confirm]
```

Detach operations are staged: they are not applied until the modal is saved.

If the union has no children, the block shows a muted "No children linked to this union." message.

### Person 1 & Person 2 Blocks

Each person block contains exactly the same fields as the individual edit modal
(civil status, birth, death, privacy, supplementary fields, and other events),
collapsed into a clearly labeled section divider showing the person's name.
It renders no media section of its own: a spouse's documents belong to that
spouse's own form, and the family's are the couple's block below.

Each block is **independently expandable/collapsible** via a toggle on the section divider. Collapsed by default; the union block and children block are always expanded.

### Media Block

Displayed last in the body, above the delete action, holding the shared gallery
scoped to this family with the union's events offered as evidence targets. Its
contents and the document form it opens are described in
[Common UI](ui-common.md#45-mediainput-mediagallery-and-documentform). Media
writes are not part of the footer's Save; they land as they are made.

### Footer

- **Delete couple** — destructive action on the far left, red style (see below)
- **Cancel** — closes without saving
- **Save** — saves all changes across the union block, children detachments, and both person blocks in a single operation

### Deleting a Couple

The **"Delete couple"** button in the footer removes the union relationship between the two persons. It does **not** delete either person from the tree — only the union link is removed.

Confirmation prompt appears inline:

```
┌─────────────────────────────────────────────────┐
│  Delete this union?                             │
│                                                 │
│  The union between <person A> and <person B>     │
│  will be permanently removed, along with all    │
│  its events. Both persons will remain in the    │
│  tree. Their children will no longer be linked  │
│  to this union.                                 │
│                                                 │
│  [Cancel]              [Confirm deletion]       │
└─────────────────────────────────────────────────┘
```

### Validation

No field of the union is required and save is always available; each person block follows the individual modal's rules (§13). On save, both person cards and all connectors in the tree update simultaneously.

---

## 17. Relationship to Other Flows

This spec covers **"Edit individual"**, **"Create person"** (all context variants), and **"Edit union"**. The other actions from the action picker are covered in their own specs:

- **Merge with…** → see [Person Merge](ui-merge.md). The homonym check of
  §13 merges directly, without that wizard's comparison step.
