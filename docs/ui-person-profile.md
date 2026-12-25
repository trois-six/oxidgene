---
type: "UI Specification"
title: "Visual & Functional Specifications — Person Profile"
description: "Full person detail view with identity, timeline, family connections, media, and notes."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-12-25T19:00:00Z }
---


# Visual & Functional Specifications — Person Profile

> Part of the [OxidGene Specifications](index.md).
> See also: [Tree View](ui-genealogy-tree.md) (profile button in left sidebar) · [Person Edit Modal](ui-person-edit-modal.md) · [Data Model](data-model.md) (Person, PersonName, Event, Family, Media) · [API Contract](api.md) (Persons, Events endpoints)

---

## 1. Overview

The person profile is a full-page detailed view of a single individual. It is accessed via the **profile icon** (person silhouette) in the [Tree View](ui-genealogy-tree.md) left sidebar, by clicking an event in the tree's events panel, or by a search result when the search was started from a person or couple page ([Search Results §8](ui-search-results.md#8-result-interactions)). It displays the currently selected person's complete information: identity, notes, media gallery, family connections, events timeline with their sources, and ancestors.

The core profile read is bounded to the selected person's relevant family
neighborhood. It includes direct parents, partners, children, full siblings,
and parents' other unions and children needed for half-siblings. Places,
citations, sources, event notes, and event media are fetched only when referenced by this
neighborhood; the page does not list and filter the corresponding tree-wide
collections. All compact event galleries reuse the page-level event-media and
gallery bundle instead of issuing requests per event. The person's own
notes use their entity-filtered endpoint, and the two-generation pedigree its own request,
both alongside the bundle.

The page draws its text as soon as the bundle answers. The bundle carries the
pictures' addresses, not the pictures: the gallery's thumbnails and crops and
the person's own portrait (shown in the header and the mini pedigree) are
resolved together in one further request, and appear when it answers. The
bundle also says which of its persons are the tree's SOSA root or one of its
ancestors, for the family narrative's marks, so the page never loads the
tree's ancestry. Occupation and given-name sheets are asked for the first time
the pointer enters those fields, not when the page opens.

---

## 2. Layout

Uses the standard `sub-page` layout pattern (see [General](general.md) section 8), with the shared left icon sidebar (see [Common UI](ui-common.md)). The sidebar's couple button opens the [Couple Profile](ui-couple-profile.md) on this person's earliest couple, and is absent when the person has no known spouse.

The sections below are shared with the [Couple Profile](ui-couple-profile.md), which lays out two people's sections side by side.

```
+----------------------------------------------------------------------+
| NAVBAR                                                                |
+----------------------------------------------------------------------+
| [logo] <tree name> / <person A>                                      |  <- td-topbar
+----------------------------------------------------------------------+
|                                                                       |
|   +-------------------------------------------------------------+    |
|   |  IDENTITY HEADER                                            |    |
|   |  [avatar]  Name - Dates - Gender                            |    |
|   |                [Delete] [Edit] [Merge with…] [History]      |    |
|   +-------------------------------------------------------------+    |
|   +-------------------------------------------------------------+    |
|   |  NOTES (only when the person has any)                       |    |
|   +-------------------------------------------------------------+    |
|   +-------------------------------------------------------------+    |
|   |  MEDIA                                                      |    |
|   +-------------------------------------------------------------+    |
|   +-------------------------------------------------------------+    |
|   |  FAMILY CONNECTIONS                                         |    |
|   +-------------------------------------------------------------+    |
|   +-------------------------------------------------------------+    |
|   |  EVENTS (timeline, each event with its sources)             |    |
|   +-------------------------------------------------------------+    |
|   +-------------------------------------------------------------+    |
|   |  ANCESTORS (mini pedigree, two generations)                 |    |
|   +-------------------------------------------------------------+    |
|                                                                       |
+----------------------------------------------------------------------+
```

The sections are full-width cards stacked in a single column, in this order.
Content: `max-width: 1200px`, centered, scrollable.

---

## 3. Topbar

Uses the shared `td-topbar` + `td-bc` breadcrumb component:

```
[logo] <tree name> / <person A>
```

- Logo icon links to the homepage
- Tree name (`.td-bc-link`) links to the tree view
- `/` separator (`.td-bc-sep`)
- Person name (`.td-bc-current`) — not clickable

---

## 4. Identity Header

Full-width card at the top of the content area.

### Layout

```
+-------------------------------------------------------------+
|  +----------+                                                |
|  |          |  <surname A>                                   |
|  | avatar   |  <given names A>                               |
|  |          |  * 12/03/1842, <place A> - + 07/11/1918, <place B>|
|  |          |  Male - 76 years old                           |
|  +----------+                                                |
|                                                               |
|                [Delete] [Edit] [Merge with…] [History]       |
+-------------------------------------------------------------+
```

**Avatar**: 120x160px rectangle. If no profile image is set, a large initials circle placeholder is displayed with gendered background color.

**Name**: surname in uppercase (bold, Cinzel), first name(s) below. If the person has alternate names (married, maiden, alias), they are listed below the primary name in muted text.

**Dates**: birth and death with symbols (* / +), place names included. Calculated age displayed if both dates are known.

**Tags**: a **Tags…** icon button among the header's icon actions opens the
tag picker on the person ([Common UI §4.18](ui-common.md#418-tags-picker-and-badges)).
The person's tags are shown as badges in the header's trailing column, right-aligned
between the SOSA and **Me** badges and the action buttons, and only when the
person has some. Two badges show, wrapping onto a second line when the header is
narrow; beyond two, a **+n more** toggle expands the rest (**Show fewer tags**
folds them back). The column's width does not depend on how many tags there are. Each
badge opens the Dictionary's Tags tab on its tag
([Dictionary §20](ui-dictionary.md#20-tags-tab)).

The dates are written out in full through `format_date`, qualifier included — « vers 1796 », « entre 11 nov. 1691 et 20 août 1693 » — not reduced to a year. Birth falls back to **baptism** and death to **burial** when the primary event carries no date, matching the pedigree card and its side panel; see [Tree View](ui-genealogy-tree.md). The label follows the event actually displayed: a baptism reads « Baptisé(e) le » rather than « Né(e) le », and a burial reads « Inhumé(e) le » rather than « Décédé(e) le ».

**A clause that would say nothing is not rendered.** A birth event carrying
neither a date nor a place omits the clause entirely. A birth with a place but
no date reads `Born in <place A>`, following the same treatment as death.

**The participle agrees with the sex.** `Sex::Male` and `Sex::Female` use their
localized forms; the parenthesized form is reserved for `Sex::Unknown`.
English keeps the same three keys even where their values are identical. See
[Cross-cutting Rules §3.4](cross-cutting.md).

**Gender**: label + colored dot (blue male, pink female, grey unknown).

**Identity badges.** A person with a SOSA number carries the green SOSA badge.
When this profile is the person selected by Settings → Tree & Roots → Who am I?,
a second blue **Me** badge appears beside it. The badge links to Tree & Roots so
the user can change or clear that cosmetic identity preference directly from the
person it identifies.

**Action buttons** — compact icon-only buttons at the header's trailing edge,
at every width, each named by its tooltip and accessible label, in this order:
- **Delete** (danger style) — asks for confirmation in the shared dialog
  (**Delete Person**, naming the person); once the person is deleted, the page
  goes to the tree view. A failure is shown in the dialog, which stays open
- **Edit** — opens the [Person Edit Modal](ui-person-edit-modal.md)
- **Merge with…** — opens the [merge wizard](ui-merge.md) on its search for the
  other record of this person; after the merge the page shows the record kept
- **History** — opens the person's [history](ui-person-history.md): every
  recorded version, compared side by side, and the restore of an earlier one
- **Refresh** — web build only: reads the tree's data again from the server,
  what another tab or another user changed included: the client forgets what
  it kept of the tree, and every view of it reads again
  ([Architecture §5.1](architecture.md#51-client-response-cache)). The
  desktop reloads on its own and does not show it

---

## 5. Family Connections

Displayed as a card below the media gallery. A relative the viewer may not
see in full is listed by its label — *Not shared*, without a link, or
*Private* — rather than by name ([Common UI §1](ui-common.md#1-scope-and-rules));
a couple's page offers no link to the profile of a spouse who is not shared.

### Parents

```
+------------------------------+
|  PARENTS                     |
+------------------------------+
|  [avatar] <person B>         |
|           * 1810  + 1878     |
|                              |
|  [avatar] <person C>         |
|           * 1815  + 1890     |
+------------------------------+
```

Each parent is clickable — navigates to that person's profile. If a parent is unknown, a muted "Unknown father" / "Unknown mother" row is shown with a `+ Add` button.

### Spouses & Children

One sub-section per union, ordered by the union's earliest dated event, usually the marriage. Undated unions follow in their recorded order.

```
+--------------------------------------+
|  UNION WITH <person D>               |
|  (ring) 1865, <place A>              |
+--------------------------------------+
|  Children:                           |
|  [avatar] <person E>      * 1868     |
|  [avatar] <person F>      * 1871     |
|  [avatar] <person G>      * 1875     |
+--------------------------------------+
```

Spouse and children names are clickable links. An **"Edit union"** link in the sub-header opens the [couple edit modal](ui-person-edit-modal.md).

### Siblings

Listed below the parents section, grouped by shared parents.

```
+------------------------------+
|  SIBLINGS                    |
+------------------------------+
|  [avatar] <person H>         |
|           * 1838  + 1910     |
|  [avatar] <person I>         |
|           * 1845  + 1920     |
+------------------------------+
```

Each sibling is clickable. If no siblings are known, this section is hidden.

The years beside a parent, a spouse, a child or a sibling are their
lifespan as a pedigree card writes it: the birth year, or the baptism's
when no birth is dated, and the death year, or the burial's, each with its
qualifier (`1674-1683..1686`). They are therefore the years the anomaly
rules compare ([Tools §3.3](ui-tools.md)), whose rows name the events and
dates compared.

---

## 6. Timeline

Displayed as the **Events** card below the family connections. A vertical chronological list of the events associated with this person: their own events, the events of their unions and their children's life events, and the events of the family they were born into — their parents' deaths and burials, their siblings' life events.

### Structure

```
+-----------------------------------------+
|  TIMELINE                               |
+-----------------------------------------+
|                                         |
|  12 Mar 1842  [Birth] — <place A>      |
|               Individual                |
|               Sources: <source A> —     |
|                 <page A>; <source B>    |
|                                         |
|  1860  [Occupation] — <place B> —       |
|        <label A>                        |
|        Individual                       |
|                                         |
|  1865  [Marriage] — <place C>           |
|        Conjugal family (<person B>)     |
|                                         |
|  1918  [Death] — <place D>              |
|        Individual                       |
|                                         |
+-----------------------------------------+
```

Each event shows:
- **Date** on the left, written out through `format_date` with its qualifier;
  `--` when the event has none
- **Event type** as a badge, followed on the same line by the place, the
  description and the recorded age when known, each after a dash
- **Origin** — *Individual*, *Conjugal family*, *Child* or *Parental family* —
  with the spouse or relative concerned in parentheses when there is one
- **Responsible agency** on a light meta line, when recorded
- **Sources** — when citations are attached to the event, `Sources:` then
  one line per citation, `<title> — <page>`, the page omitted when the
  citation has none; each line ends with the citation's **⋮**, in the column
  of the event's own, so that a ⋮ never sits in the middle of a line. A citation that names a catalogued archive's
  register is a button that opens it (below); the others are plain text. The
  citation's confidence is not shown
- **Documents** — the event's attached media as compact thumbnails (below).
  A region cut from a page as evidence for this event (a vignette whose
  `event_id` is the event) stands in for the page it is cut from and for the
  document holding that page: a register page recording several acts shows
  the event's own act. The region's tile carries the crop badge and opens its
  page in the viewer; a medium with no region for the event keeps its whole
  tile, and the edit modal's event galleries keep showing whole media
- **Notes** — the notes about the event, such as the transcription of its
  record, at the right of the thumbnails, under them on a phone, and alone
  when the event has no document. A note of more than 300 characters or five
  line breaks shows its first lines and *Show more*, which draws it whole and
  becomes *Show less*. Each has its tags' badges and its **⋮**, as in the
  Notes card (§8), which keeps the notes about the person alone

The person's own events and those of their unions are marked as direct; the
others give family context.

**Tags.** An event's tags are badges after its label, nothing drawn for an
untagged event ([Common UI §4.18](ui-common.md#418-tags-picker-and-badges)).
Its row carries the shared record menu, opened by a **⋮** at the row's trailing
edge ([Common UI §4.8](ui-common.md#48-contextmenu)). A right click, the context-menu
key or Shift+F10 on the focused row or one of its controls, or a touch held for
half a second opens the same menu. Each citation entry of its **Sources** line
takes the same menu. The menu's *Tags…* opens the tag picker beside it. A citation's badges follow its text. The row takes the focus back when the
menu or picker closes, and the timeline reloads when a tag changes.

An event's recorded age — at a family event, this
person's own — follows its place and description in words — "aged 34 years", "aged under 1 year 6 months",
"infant", "stillborn" (every language with its own plural forms) — and its
responsible agency is a light meta line under the event's origin.

#### Opening a cited register

A cited source that names a register of a catalogued archive opens it on the
archive's portal, for every archive alike: in a dedicated archive window on
desktop, in a new browser tab on the web (below). OxidGene recognizes the citation however it is written
([Archive Portals §5.1](archives.md#51-citation-recognition)) — a
description from the archive down to the act, its short form, the
normalized form, or the register as the source with the archive as its
repository and the act on the cited event:

```text
AD44 - Exampleville - (aucun) - N - 1877 - 3E1/2 - acte 26 - vue 5d/13
AD44, état civil de Exampleville, naissances 1877, cote 3E1/2, acte 26, vue 5d/13
Registres paroissiaux et d'état civil — vue 5, acte 26   (held at Archives départementales de Loire-Atlantique, cited for a birth at Exampleville in 1877)
```

It reads the source's title and fields, the citation's page, the
repositories holding the source with their call numbers, the addresses of
the media linked to the source, and the cited event's kind, year and place,
from the person's page bundle ([API Contract](api.md#persons)); the words of
each language are data, one vocabulary per interface language shipped and
read together. A citation's page completes its
source: the page's views and act number win over the title's. A portal
address of the archive found among them opens as it is, without a lookup.

The catalogue and the recognizer belong to the `oxidgene-archives` crate,
which the interface uses on both clients. The source becomes a button only
when the citation names a catalogued archive with an adapter, says it cites
a register — a document kind, a register word, a view, a number, a call
number, or an event of a kind the archive's registers record — and does not
name a document kind none of the archive's collections holds. Its tooltip,
`person.source_open_archive`, names the archive. Every other citation stays
plain text, as does one the desktop window cannot open.

When the archive is recognized but the act or the locality is not, the
button opens the **Find in the archives** dialog prefilled with what was
recognized — archive, locality, kind of register, year, view — which the
reader completes and submits to open the register as above; nothing is
saved unless the reader ticks **Add these details to the citation**, which
appends them to the citation's page
([Archive Portals §6.5](archives.md#65-find-in-the-archives)).

The catalogue is one JSON document per archive in
`assets/archives/<country>/`, discovered at build time, so an archive on an
already supported platform is added without code; its fields are specified in
[Archive Portals §3.1](archives.md#31-catalogue). Each collection names the
portal platform that serves it, and one adapter per platform serves every
archive running it; the platforms supported are listed in
[Archive Portals §4](archives.md#4-platforms).

A click resolves the citation through the portal's own request interface,
inside the archive window
([Archive Portals §6.1](archives.md#61-desktop)): the window first loads a
light page of the portal, so that its checks pass; OxidGene then searches
the register from that page and selects it among the results, and the window
loads the register opened on the cited view. While it resolves, a progress
overlay in the application's theme covers the portal's pages with the
archive, the citation and the current step; its Cancel button stops the
lookup and leaves the reader on the collection's search page. The window
refuses a cookie banner's consent on the reader's behalf, never accepts one,
and acknowledges a listed notice that asks no consent. Once the target has
loaded, a banner over the portal page reports in the interface language
(`archive_viewer.*`) that no register or several registers match, over the
portal's filtered results instead of an arbitrary register, or that the
register's numbering changed since it was cited. A viewer that cannot open a
given view by its address is brought to the cited view by typing it in its
own page-number control; the banner names the view to go to only when that
fails. When the portal shows an anti-bot check that does not clear itself
within seconds, the banner asks the reader to answer it in the window, and
the search continues once they have. A register behind a reuse licence opens
on the licence, which the reader accepts on the portal's page; the window
then goes on to the register by itself. When the lookup fails, the window
opens the collection's filtered search results after an anti-bot measure, a
timeout or an unreachable portal, where the reader can continue, and the
archive's website otherwise, with a banner saying why. The reader then
browses the portal freely.

On the web, a click asks the backend for the target
(`POST …/sources/{source_id}/archive-target` with the clicked citation,
[API Contract](api.md#sources)) and opens it in a new tab that can neither
reach the application nor tell the portal where the reader came from
(`noopener`, `noreferrer`). The tab opens blank during the click, showing
`archive_viewer.searching`, because a browser opens a tab only during the
reader's gesture and the lookup may take seconds; it is sent to the target
once known ([Archive Portals §6.2](archives.md#62-web)). A portal that only a
browser reaches opens on its filtered search results. What the desktop's
banner would say appears beside the source instead, as a status notice: no
matching register or several over the filtered results, or, on a failure,
the message of its code (`archive_viewer.<code>`, `archive_viewer.failed`
otherwise) while the tab opens the archive's website, or its filtered search
results after an anti-bot check, a timeout or an unreachable portal. A
register behind a reuse licence opens on the licence, and the notice says
that the register is to be looked up on the portal once it is accepted
(`archive_viewer.licence_tab`). The next click clears it.

Every archive opens the same way, on its portal, and nothing beside the
source or over the portal offers to keep the cited views: attaching them as a
document is implemented but disabled for now, since viewing a cited source is
not where a reader collects documents; it is meant for a future free browsing
of the archives ([Archive Portals §6.3](archives.md#63-iiif-behind-the-scenes)).
With the offer on, for an archive whose catalogue entry is `display: "iiif"` —
one whose reuse terms let OxidGene use its images with their credit — the
reader may keep the cited views as a document: on
the desktop, the archive window's banner over the cited view offers **Attach
as a document**, which brings this page forward with the document form; on
the web, an **Attach as a document** button beside the source asks the
backend for the cited views and opens the form, or says beside the source why
there is none to attach. The form is prefilled with the cited views, attached
to the event and linked to the source, and lets the reader add the
register's previous and next views; nothing is written before Save
([§6.4](archives.md#64-attaching-and-cropping)). The event's documents
refresh once it is saved; the gallery's region tool keeps only the act.

The portal receives what its search needs: the locality, the document kind,
the year or period, the portal's own collection identifiers, the call number,
and a matricule for an index of persons searched by it
([Archive Portals §5.3](archives.md#53-api)). An index of persons searched by
name, such as a department's military registers, also receives the surname of
the event's principal, only where the other parts cannot single out the
person's row; a family event's citation carries no name, and the given names
are only compared with the portal's rows
([Archive Portals §4.5](archives.md#45-ligeo)). No other collection receives a
name, and no portal the citation text or the act number. Each
register opens as a top-level page, because archive portals disallow
embedding their pages in an OxidGene frame, in a web profile of its own that
keeps the portals' cookies, so a reuse licence or an anti-bot challenge is
passed once.

Events are ordered by `date_sort`; events without one come first, with no
separate heading. An event reached through several relations is listed once.

Attached event media appear inline as compact `44 x 44 px` thumbnails without
titles. Clicking a thumbnail opens the media viewer; its **⋮** at the tile's trailing edge,
or a right click on it, opens the media and event-link actions.

---

## 7. Media Gallery

Displayed as a full-width card below the notes, above the family connections.

```
+--------------------------------------------------------------+
|  MEDIA (4)                                            [+ Add] |
+--------------------------------------------------------------+
|  +----------+  +----------+  +----------+  +----------+      |
|  |  [img]  *|  |  [img]   |  |  [pdf]   |  |  [img]   |     |
|  |          |  |          |  |          |  |          |      |
|  +----------+  +----------+  +----------+  +----------+      |
|  Portrait      Wedding       Baptism cert.  Vineyard          |
|  (profile)     1865          1842           c. 1880           |
+--------------------------------------------------------------+
```

This uses the canonical `MediaGallery` rendered with `read_only: true`, not a
second grid that looks similar. The ★ badge marks the profile image; a tile's
↗ opens the file. Restructuring what is attached takes place in the person edit
modal's media section; describing and deleting a media takes place in the
viewer this gallery opens. The gallery combines media attached directly to the
person, media attached to any couple in which the person is a spouse, and
every vignette identifying that person. Direct and couple attachments are
de-duplicated by media id. An identification is rendered as its cropped
vignette rather than as the complete source image.
Clicking an attachment or identification that targets one page of an assembled
multi-page document opens the document viewer directly on that page, with the
document pager and the surrounding pages available. This applies equally to a
direct person attachment and to an attachment inherited from a conjugal family.
A document uses its first four page previews as its tile preview instead of a
generic document icon, in every gallery — read-only and editable alike. One page
fills the tile edge to edge, two split it vertically, three give the first page
one half and stack the other two, and four or more use a `2 x 2` mosaic. A page
whose bytes are held contributes its generated thumbnail; a page held only as a
remote image URL contributes that address, which the browser draws directly.
Only those four previews are loaded regardless of the document's total page
count; an empty document, a document whose pages are none of them drawable, or a
failed page-list request keeps the generic icon.
The profile gallery obtains these previews, ordinary thumbnails, vignette
crops, and event-link state from the shared gallery bundle rather than issuing
one request per tile. The person detail bundle preloads the direct and conjugal
media links, person vignettes, portrait assignment, and display-ready sources,
so mounting the read-only gallery issues no additional media-list, vignette,
person, or gallery-bundle request. Only media and vignettes rendered by that
gallery are included. The viewer resolves identification and attachment labels
from a bounded relation-label bundle containing only referenced people and
families; it never loads the tree snapshot. Read-only media facts fetch only
the media's referenced place. The complete place list is loaded only after
opening the edit form, where it supplies the place selector.

Right-clicking a media tile, or its ⋮ menu, opens **Link an event**, listing this person's own
events and the events of their conjugal families. A linked event is removable
from the same menu through **Unlink an event**. Under the media title, each
linked event shows its date (as `dd/mm/yyyy` for an exact Gregorian date) and
its event type. The title is centered; the event date and type are centered
below it, italicized, and use the same font size as the title. The event picker
shows at most five events; vertical previous and next controls scroll its
five-row window by one event when more are available.

The section remains visible when the person has no media. A compact `+` button
beside its title opens `DocumentForm` for this person, with the profile's own
individual and conjugal events offered as evidence targets. Restructuring what
is already attached — cropping, retitling, portrait selection, detaching —
belongs to the person edit modal's media section; deleting a media and editing
its description belong to the viewer, which the read-only gallery opens.

A tile opens the media viewer. The viewer fills the available viewport inside
its backdrop (edge-to-edge on narrow screens), and a fitted image may use the
full height of its media stage. While the viewer is open, the underlying page
does not scroll or expose its scrollbar. Once the image loads, the viewer
initializes its fitted dimensions and enables **Zoom in** and **Zoom out** immediately;
the user does not have to activate **Fit** first. While zooming, the image stays
centered on each axis until it actually overflows on that axis; only then does
the stage expose scrolling without making either edge unreachable. Its facts
column keeps **Edit** and **Delete** as content-width actions on the same row.
One compact target icon beside the zoom controls has the same square dimensions
as those controls and opens the shared contextual menu. For an ordinary image,
the menu offers **Identify a person**, **Attach to a person**, and **Attach to a
couple**. For a multi-page document, it offers exactly five actions:
**Identify a person**, **Attach the multi-page document to a person**, **Attach
the multi-page document to a couple**, **Attach the page to a person**, and
**Attach the page to a couple**. The two page actions target the page displayed
when the person or couple is finally selected. It remains immediately above
the image on narrow screens. Every action is available over a page held only as
a remote URL, identification included: the region, its attribution, and its box
over the image are ours, and none of them needs the bytes. Such a region is cut
by the browser rather than by the server, which has no copy to cut — its gallery
tile and any portrait made from it show the region, not the whole photograph.
Drawing the first region on that page also records the picture's pixel size,
measured in the browser, because a rectangle in pixels cannot be placed without
it; a region on a page recorded before that shows the whole picture until one is
drawn. **Identify a person** starts drawing an
identification region on the displayed page. Its instruction and source-pixel rectangle
readout use the same status-row typography and line box, so beginning a valid
selection does not move the image vertically. **Attach to a person** links the
selected whole document or displayed page without creating a vignette. **Attach to a couple** first
searches for one person, then requires an explicit choice among that person's
conjugal families before linking the whole image to the family. Both attachment
actions detect an existing link and do not create duplicates. The facts column persistently lists
whole-image attachments and cropped identifications together under
**Attachments / identifications**. The label occupies its own row and the
combined list spans the full width of the facts column below it. Up to five
relations appear without pagination or reserved empty rows. Longer lists use a
stable five-row viewport with a compact horizontal footer: a previous arrow,
localized visible range and total (for example, **6-10 of 14**), and a next
arrow. Each action moves by five relations; the final page never repeats rows
from the preceding page. Removing the final relation on a page clamps to the
last remaining page. The controls have localized accessible names, visible
focus, and a politely announced range. The two relation types keep
their distinct semantics: each attachment is a compact row with a `36 × 28 px` whole-image
thumbnail, an ellipsized person or couple label, a **Document** or **Page N**
scope badge on multi-page documents, and a trailing remove control that deletes
only that link. When the medium shown cannot be drawn as a picture (a PDF the
server took no thumbnail of, a file nobody holds, a remote page with no address), a person's thumbnail is their
portrait when they have one and otherwise the silhouette of their sex; a couple's
is the unknown-sex silhouette. The medium's own thumbnail is kept whenever it can
be drawn, which is the same test that decides a gallery tile's picture. An
identification always carries the **Page N** badge. When the displayed page has a person
identification and a whole-media attachment for the same person, the
identification replaces the attachment in this list; both rows are never shown
together. For a
multi-page document, the list combines document-level attachments with those
of the displayed page; **Identify a person** creates a region on that page. The facts column
keeps the document's general note separate from the current page's transcript.
It labels the latter with the displayed page number and reloads it when the
pager moves. **Edit** changes both fields in one form but writes them to their
respective media records: the document id for the general note and the page id
for the transcript. Paging is disabled while that form contains unsaved edits.
An empty transcript removes the page note.
For an assembled multi-page document, the facts action row also exposes
**Manage pages** independently from metadata editing. It opens a page strip in
the viewer's facts column. Files selected or dropped on **Add pages** are
appended in upload order; each existing page has move-up, move-down, and remove
controls. Removing requires confirmation and deletes the page, its transcript,
and its unshared stored bytes. Every
attachment, identification, and portrait reference targeting that page is
removed. Remaining pages close the numbering gap and `page_count` is
recomputed. Permanently deleting an ordinary single media applies the same
relation cleanup before deleting its record and unshared stored objects. Every
addition, move, or removal reloads the open viewer
immediately; if the current last page is removed, the viewer clamps to the new
last page.
The facts column uses the shared sans-serif body font for metadata, labels,
controls, and prose, never a monospace face. Dense key/value rows have no framed
value boxes; secondary-color labels, subtle section dividers, and consistent
spacing keep metadata and relations readable together. Long values wrap, while
compact relation names have full-text tooltips. The **Edit** and
**Delete** action group is centered in the facts column. Each identified person
is shown on one compact row with a `36 × 28 px` crop thumbnail, a single-line
ellipsized name, and a trailing remove control; the facts column omits this list
when it is empty.
The embedded edit form centers its **Cancel** and **Save** action group on the
same axis as the facts column's **Edit** and **Delete** actions. Closing either
the embedded edit form or **Manage pages** restores the facts column at its
top; it must not retain the scroll position of the longer form or page list and
appear empty.
Identification regions remain aligned over the fitted or zoomed image;
hovering either a region on the image or its identification row in the facts
column reveals its frame and person label.

A stored PDF opens in the PDF viewer in the image's place
([Common UI §4.5](ui-common.md#45-mediainput-mediagallery-and-documentform)):
its pages one under the other in continuous scroll, with selectable and
copyable text and working links. It reads as a document of several pages
does: the page in view out of the page count beside the title (on one line
however narrow the viewer, the title truncating instead), the same
pager below, which scrolls to the page chosen, and the same control row —
**Zoom in**, **Fit** (the page width), **Zoom out** and the target icon,
whose menu attaches the page or the document to a person or a couple. Only
identifying somebody is missing from that menu: a PDF page is no picture to
cut. The row adds a search field with previous and next match buttons and
the match count. While the file opens the viewer says so; a PDF that cannot
be opened gets the fallback panel with a message saying so and the
download. The facts column, its relations and the footer's downloads are the
same as for any page. A PDF that is one page of a document of several keeps
the document's pager and count, and opens at its first page fitted.

The viewer footer provides **Download file** for every stored file type,
including images, PDFs, audio, video, and unknown formats. Availability comes
from the displayed file's metadata, not a successfully loaded preview. For a
multi-page document it becomes **Download page N**, targeting the displayed
page, alongside **All pages (ZIP)** for the complete ordered document. An empty
document or a file reference without bytes or a remote URL has no individual
download action. ZIP is offered when the document has more than one page.
Remote file downloads remain subject to the remote host's availability and
browser CORS rules; failures are localized and retryable.

Web downloads of stored files use the attachment `/download` endpoint, while
ZIP uses `/archive`; inline previews continue to use `/file`. Downloads use the
shared streaming transfer and native-Blob browser fallback described in
[Common UI](ui-common.md#45-mediainput-mediagallery-and-documentform); API URLs are never navigation
targets. Desktop downloads open a native save dialog before fetching and report localized
download or write failures. Cancelling the dialog does not fetch the file.
Individual suggested filenames retain their type extension; the ZIP is named
after the document. Footer actions wrap on narrow screens without horizontal
overflow. Description remains in the facts column rather than being duplicated
in the footer.

---

## 8. Notes

The **Notes** card sits directly below the identity header, and only when the
person has notes; while they load, or when there are none, nothing is drawn.
A failed read shows the card with the load error and its **Retry**
([Common UI §4.20](ui-common.md#420-load-states)).

```
+--------------------------------------+
|  NOTES                               |
+--------------------------------------+
|  Personal notes, anecdotes...        |
|                                      |
|  Research notes on birth date...     |
+--------------------------------------+
```

Each note attached to the person is shown in full, with its formatting and
line breaks; the markup was sanitized when the note was written.

**Tags.** A note's tags are badges under its text, nothing drawn for an untagged
note ([Common UI §4.18](ui-common.md#418-tags-picker-and-badges)). A note
takes the same record menu as a timeline row: a **⋮** at its top right, level with
its first line, opens
it, as does a right click, the context-menu key or Shift+F10 with the note
focused, or a long touch. *Tags…* opens the tag picker beside the note. The menu closes back onto the note.

There is no separate sources card. Sources appear only in the events timeline,
as the **Sources** line of each event they are cited for (§6), without their
confidence.

---

## 9. Responsive

- Content max-width: 1200px, responsive padding
- Below **900px**: the identity header actions move to a separate horizontal
     row. The SOSA and **Me** badges stay at its leading edge, the icon-only
     buttons at its trailing edge, and the tag badges take the room between them,
     two lines at most with their toggle.
- Below **640px**: reduced padding. The primary name remains beside the compact
     avatar, while alternate names and the birth, death, age, place, and occupation
     summary use the full card width below them. Family narratives and person chips
     wrap within the family card; long names and lifespan years never extend beyond
     the viewport. The header's badges, tags and buttons wrap onto the lines they
     need instead of overflowing the card. In the timeline, an event's date sits on
     its own line above the event, and `Sources:` above its citations, each line
     keeping its ⋮ at the end.

---

## 10. Keyboard & Accessibility

The page defines no keyboard shortcuts of its own. Each icon-only header
button carries its tooltip as its accessible label. Returning to the tree is
done through the left icon sidebar's pedigree button or the breadcrumb's tree
name.

---

## 11. Navigation Flow

```
Tree View (canvas)
  |
  +- Click person card -> selected in tree (events sidebar updates)
  |
  +- Click profile icon (person silhouette) in left sidebar
       |
       +- Person Profile (this page)
            |
            +- Click family member -> navigates to their profile
            +- "Delete" button -> confirmation, then tree view
            +- "Edit" button -> opens Person Edit Modal
            +- "Merge with…" button -> Person Merge wizard
            +- "History" button -> Person History (versions, compare, restore)
            +- Pedigree button in left sidebar -> tree view, centered on person
```
