---
type: "UI Specification"
title: "Visual & Functional Specifications — Search Results"
description: "Filterable person search results page."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-11-27T21:52:01Z }
---


# Visual & Functional Specifications — Search Results

> Part of the [OxidGene Specifications](index.md).
> See also: [Tree View](ui-genealogy-tree.md) (search fields in topbar) · [Person Profile](ui-person-profile.md) · [Data Model](data-model.md) (Person, PersonName, Event) · [API Contract](api.md) (Persons endpoint with search)

---

## 1. Overview

The search results page (`/trees/{id}/search`) is a dedicated full-page view for browsing persons matching a search query. It is reached by pressing **Enter** in the topbar search fields, clicking their magnifying glass button, or the suggestion panel's footer, on the [Tree View](ui-genealogy-tree.md#search), a [Person Profile](ui-person-profile.md) or a [Couple Profile](ui-couple-profile.md). It provides a filterable, sortable list of matching persons, and a result leads back to the kind of view the search was started from (§8).

This page uses the standard tree `sub-page` layout pattern (see [General](general.md) section 8), including the same left icon sidebar as the person profile.

### 1.1 The address of a search

A search is its address: the names searched, every filter, the sort order,
the view and the page are in the query string of the route
(`/trees/{id}/search?last=Doe&sex=f&born=1800..1850&sort=birth&page=2`), so a
reload, the history's Back and Forward, a bookmark and a link pasted into
another window open the same results ([Common UI §2.4](ui-common.md#24-back-and-forward)).
`ui/src/pages/search_query.rs` is the one place that writes and reads it:

| Key | Value | Omitted when |
|---|---|---|
| `last`, `first` | The surname and given names searched | Empty |
| `origin` | The view the search started from (`person`, §8) | Empty |
| `sex` | `m`, `f` or `u` | Any sex |
| `born`, `died`, `when` | A range of years, `1800..1850`, `1800..` or `..1850`; `when` is the event's | No year given |
| `job`, `place` | The occupation, the place | Empty |
| `event` | The event type (`birth`, `marriage`…) | Any event |
| `spouse_last`, `spouse_first`, `father_last`, `father_first`, `mother_last`, `mother_first` | The relative's names | Empty |
| `media` | `1` | Off |
| `tags` | The tag ids, comma-separated | None chosen |
| `sort` | `relevance`, `name-desc`, `birth` or `birth-desc` | Name A → Z |
| `view` | `cards` | The list |
| `page` | The page, from 2 | The first page |

Keys come in this order, and a default is never written, so one search has
one address. Values are percent-encoded, text as typed, years and pages as
numbers. What the page does not know — an unknown key, a malformed number or
range, an order or view of another release, a tag id that is not a UUID — is
left aside, never an error page, and a pasted address with only `last` and
`first` (what links and the topbar built before) opens the search for those
names. A tag chip reads its label from the tree's tags once the Tags filter
shows them; one that no longer exists leaves the filter.

The page keeps the address in step with what it shows, **replacing** the
history entry rather than adding one: typing in a filter, choosing a sort or a
view, turning the page or clearing a filter rewrites the entry's address, so
Back from a result returns to the search as it was left, and Back does not
walk through every filter the reader tried. A text filter writes its address
once the typing has paused, as it searches. **Searching for other names**
(Enter in the topbar, or in a name field of the filters) is a new search and
**adds** an entry, so Back returns to the search before it. Opening the page
from an address searches once, however many keys it carries. Moving through
the history to an entry of this page with another address — Back, Forward, a
pasted address — sets every field to that address, and searches once.

---

## 2. Layout

```
+------------------------------------------------------------------------+
| NAVBAR                                                                 |
+------------------------------------------------------------------------+
| [logo] tree_name / Search         [Last name] [First name] [Q] [fit] |  <- td-topbar
+----+-------------------------------------------------------------------+
| P  |                                                                   |
| T  |  Search results for "<surname>" "<given name>"                   |
| D  |  42 persons found                                                 |
| S  |                                                                   |
|    |  [Filters v]                                                      |
|    |  Sort: [Name A -> Z v]                          [list] [grid]    |
|    |  +-------------------------------------------------------------+  |
|    |  | [avatar] <person A>             * 1842  + 1918              |  |
|    |  |          married to <person B> - 3 children                 |  |
|    |  +-------------------------------------------------------------+  |
|    |  | [avatar] <person C>             * 1790  + 1855              |  |
|    |  |          son of <person D> and <person E>                   |  |
|    |  +-------------------------------------------------------------+  |
|    |  ...                                                              |
+----+-------------------------------------------------------------------+
```

Content: `max-width: 1200px`, centered and scrollable beside the fixed left icon sidebar.

The sidebar exposes the navigation icons from the person profile in the same order:

- Profile and pedigree tree, targeting the person last shown in this tree,
  else the tree's SOSA root
- Dictionary, Statistics, Tools, Print and Settings

The add-person action and the middle separator are hidden on search results.
Search is not itself a profile or pedigree view, so neither of the first two icons is marked active.

---

## 3. Topbar

Uses the shared `td-topbar` + `td-bc` breadcrumb component. The search fields are **pre-filled** with the query that triggered the navigation. Modifying the fields and pressing Enter again updates the results in place.

```
[logo] tree_name / Search       [Last name] [First name] [Q] [fit]
```

- Logo icon links to the homepage
- Tree name (`.td-bc-link`) links to the tree view
- `/` separator (`.td-bc-sep`)
- "Search" (`.td-bc-current`)
- Search fields + magnifying glass button right-aligned
- Fit-to-screen button returns to the tree view

---

## 4. Results Toolbar

The toolbar reports the exact total returned by the server, exposes the sort
selector, and switches between list and pedigree-grid views. Its **Tag the
results…** button opens the bulk tag picker on every person the current search
and filters return, not only the page shown ([Common UI §4.18](ui-common.md#418-tags-picker-and-badges)).
It is disabled when there is no result. The picker's changes refresh the results,
so their tag badges follow.

---

## 5. Filters

A collapsible filter panel below the page header, toggled by a "Filters" button with a dropdown arrow. Filters refine the result set in real time. Typed filters wait 200 ms after the last keystroke; opening the page, changing page or sort, and every choice or checkbox search at once.

The expanded panel reuses the person form's visual and interaction patterns:

- Person, event, and relation criteria are `FormSection` blocks with the same orange heading, trailing rule, chevron, spacing, and keyboard-accessible collapse behavior. All three open by default.
- Text fields, selects, labels, focus states, and heights match `.pf-embedded` person-form controls.
- Sex uses the person form's segmented choice buttons rather than a select.
- Spouse, father, and mother criteria use compact bordered sub-form blocks with paired surname and given-name fields.
- Desktop grids use four columns for person criteria and three columns for event and relation criteria. They collapse to two columns on medium widths and one column on mobile; year ranges retain two usable inputs at every width.
- Clear filters is a tertiary monochrome row action, consistent with secondary actions in the person form.

| Filter | Type | Options / Format |
|---|---|---|
| **Surname / given names** | Text inputs suggesting the tree's values ([Common UI §4.4](ui-common.md)) | Case- and accent-insensitive: every word typed begins a word of the name, in any order (`cruz` finds "de la Cruz", `dup` finds "Dupont") |
| **Gender** | Segmented buttons | All (default) / Male / Female / Unknown |
| **Occupation** | Text input suggesting the tree's occupations | Matches occupation-event descriptions |
| **Born between** | Two year inputs | Inclusive start and end years |
| **Died between** | Two year inputs | Inclusive start and end years |
| **Place** | Text input | Matches any individual or family event place |
| **Event type** | Dropdown | All (default) / Birth / Death / Baptism / Burial / Marriage / Residence / Occupation / Census |
| **Event between** | Two year inputs | Inclusive start and end years for matching events |
| **Spouse** | Surname and given-name inputs, suggesting like the person's | Matches a spouse's names, word by word as above |
| **Father / mother** | Surname and given-name inputs, suggesting like the person's | Matches the corresponding parent's names, word by word as above |
| **Has media** | Toggle | When enabled, only shows persons with at least one attached media |
| **Tags** | Field suggesting the tree's person tags; each choice is added as a removable chip | Persons carrying every chosen tag ([API Contract](api.md)) |

A **"Clear filters"** link resets all filters to their default state.

Active filters are shown as removable chips above the results list.

---

## 6. Sort

A sort selector in the toolbar row above the results:

| Option | Description |
|---|---|
| Relevance | Server-side ranking: a surname beginning with what was typed first, then given names beginning with it, then a match on a later word of the name. See [API](api.md). |
| Name A -> Z (default) | Alphabetical by surname, then first name |
| Name Z -> A | Reverse alphabetical |
| Birth date (oldest first) | Oldest first |
| Birth date (newest first) | Most recent first |

---

## 7. View Modes

Two view mode buttons in the toolbar row (list icon and grid icon), the shared
[ViewToggle](ui-common.md#416-viewtoggle):

### List View (default)

Each result is a horizontal row:

```
+--------------------------------------------------------------+
| [avatar]  <person A>              * 12/03/1842    + 07/11/1918|
|           married to <person B> - 3 children                   |
+--------------------------------------------------------------+
```

Each row shows:
- **Portrait** (circular, ~40px) — profile photo when available, otherwise the same sex-specific placeholder used by the pedigree
- **Full name** (surname uppercase + given names)
- **Birth / death years** with green/blue symbols, each with its precision mark as on a pedigree card (`ca 1849`, `< 1917`, `1691..1693`), spelled out on hover; birth falls back to baptism and death to burial when the primary event has no date
- **Relation line** — who the person is, not just what they are called
- **Birth place** when known
- **Sex indicator**: colored left border (blue/pink/grey)

The relation line names the spouses when there are any, otherwise the parents,
and appends the number of children when that is not zero. A spouse identifies
someone better than their parents do, which is why it wins; the parents are
what tell the children of one family apart. Wording follows the person's sex
(*son of* / *daughter of*, with a neutral form when the sex is unknown), and a
person with only one parent recorded is described by that parent alone rather
than by a blank second slot. Nothing recorded means the line is absent, not
empty. The relatives arrive on the search result itself, so drawing this line
costs no additional request.

The typeahead person picker and selected-person rows reuse this same summary
renderer so these fields and their fallback behavior remain identical.
The result page requests portraits only for the persons on the current server-
paginated page. A typeahead picker likewise requests portraits only for its
bounded result set. Neither surface loads the tree-wide portrait inventory.

### Card View (pedigree grid)

Results displayed as a responsive grid of cards
(`minmax(min(340px, 100%), 1fr)`). The minimum card width is bounded by the
available content width so cards and their mini-pedigrees never extend beyond
the viewport. Each card contains:

- **Header** (clickable, same navigation target as a list row, §8): full name (surname + first name) and birth/death years
- **Mini-pedigree**: a small static pedigree fragment (self + parents + grandparents, `GET /cache/pedigree/{id}?ancestor_depth=2`) rendered with the same `MiniPedigree` component as the person profile's Ancestors section. Its preferred maximum scale is 0.5 and is reduced as needed so all available generations fit in the grid cell in every theme. Clicking any person card inside the fragment opens that person by the same rule (§8). Its cards draw the same date precision marks as the main canvas (`ca 1849-< 1917`) — same renderer, so they cannot drift apart; see [Tree View](ui-genealogy-tree.md)
- **Sex indicator**: colored top border (blue/pink)

Pedigrees are assembled lazily per card from family links and durable person
projections; loading cells show a placeholder message.

---

## 8. Result Interactions

| Action | Behavior |
|---|---|
| **Click a result** | Opens that person in the kind of view the search was started from (below) |
| **Hover** | Subtle highlight, pointer cursor |
| **Click a tag badge** | Opens the Dictionary's Tags tab on that tag ([Dictionary §20](ui-dictionary.md#20-tags-tab)). The badges sit beside the row's link, not inside it, and each has the tag's full label as its accessible name |

A result leads back to the kind of view the search was started from. The
results page records it in the `origin` query parameter of its address
(`/trees/{id}/search?last=…&first=…&origin=…`), which the topbar search sets
when it navigates here:

| Search started from | `origin` | A result opens |
|---|---|---|
| The pedigree view | empty | The pedigree view centred on that person (`/trees/{id}?person=…`) |
| A [Person Profile](ui-person-profile.md) | `person` | That person's profile |
| A [Couple Profile](ui-couple-profile.md) | `person` | That person's profile — a result is one person, not a couple |

Any other value, or none — an address typed or bookmarked without it — counts
as the pedigree view. The rule is the same for a list row, a card's header, a
person of a card's mini-pedigree, and a person picked in the suggestion panel
of this page's own topbar search, which keeps the origin. Searching again from
this page searches in place, so the origin stays the one the page was opened
with.

The topbar's suggestion panel applies the same rule on every page that carries
it, without going through this page: a person picked in it — or a bare SOSA
number submitted with **Enter** or the magnifying glass, which jumps straight
to that person when the tree has one at that number — opens the pedigree on
them from the pedigree view, and their profile from a person or couple page
([Tree View — Search](ui-genealogy-tree.md#search)).

---

## 9. Pagination

Results are paginated with 25 results per page in list view (matching the API default) and 20 per page in card view — each card embeds a mini-pedigree, so a larger page would overload the layout and fire as many pedigree fetches. Switching view mode resets to page 1.

Pagination controls at the bottom of the results are the shared pager
([Common UI §4.12](ui-common.md#412-pager)):
- First / Previous and Next / Last buttons
- Page number buttons (first, last, current +/- 2, fewer in a narrow column),
  the current page marked

The server computes the exact total and applies sorting before `limit` and
`offset`; the UI never truncates to a fixed client-side result set.

**Printing** ([Common UI §7](ui-common.md#7-printing)) prints the page of
results on screen, in the current view mode and order — at most 25 rows or 20
cards — and never loads the other pages, so a printout of a broad search stays
bounded. The sheet is titled *Search: <surname> <given names>*, since the
fields do not print. The result count and the active filter chips print; the
filters, sort and view controls and the pagination do not, and *Page n of m*
under the results says which page the sheet holds.

---

## 10. Empty States

### No results

```
+--------------------------------------+
|  (search icon)                       |
|  No person found                     |
|                                      |
|  Try adjusting your search terms     |
|  or clearing some filters.           |
|                                      |
|  [Clear filters]                     |
+--------------------------------------+
```

### No search query

If the user navigates to the search page directly without a query, both search fields are empty and focused. The content area shows:

```
+--------------------------------------+
|  Enter at least one search criterion.|
+--------------------------------------+
```

---

## 11. Responsive

- Content max-width: 1200px, responsive padding
- Below **760px**: relation fields use a single column and content padding is reduced
- Filters collapse behind a "Filters" toggle button (already the default)

---

## 12. Keyboard

| Key | Behavior |
|---|---|
| `Enter` in either topbar search field | Applies the surname and given-name criteria in place, a bare number included; with a row of the suggestion panel highlighted, completes the field with its name or opens its person (§8) |
| `Enter` on a focused result | Opens the result through its link |
| `Tab` | Moves focus between filter fields and results |
