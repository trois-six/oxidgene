---
type: "UI Specification"
title: "Visual & Functional Specifications — Homepage"
description: "Tree dashboard with tree cards listing recently modified persons, search and sort, and the create and delete modals."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-12-02T16:24:30Z }
---


# Visual & Functional Specifications — Homepage

> Part of the [OxidGene Specifications](index.md).
> See also: [Tree View](ui-genealogy-tree.md) · [Settings](ui-settings.md) · [App Settings](ui-app-settings.md) · [Data Model](data-model.md) (Tree entity, change history) · [API Contract](api.md) (Trees and Persons endpoints)

---

## 1. Overview

The homepage is the user's personal workspace. It lists all their genealogy trees and provides access to tree-level actions. There is no marketing or onboarding content — it is a productivity-focused interface.

---

## 2. Layout

```
+----------------------------------------------------------------------+
|                           NAVBAR                                      |
+----------------------------------------------------------------------+
|                                                                       |
|   Page title                                          [Gear icon]    |
|   Subtitle                                                            |
|                                                                       |
|   [Search ____________]   [Sort v]   [Grid] [List]   [+ New tree]   |
|                                                                       |
|   +------------+  +------------+  +-------------------+              |
|   | Tree card  |  | Tree card  |  | + Create a new    |              |
|   |            |  |            |  |   tree             |              |
|   +------------+  +------------+  +-------------------+              |
|                                                                       |
+----------------------------------------------------------------------+
```

Content area: `max-width: 1200px`, centered horizontally, responsive padding.

---

## 3. Navbar

Minimal shared navbar, always visible at the top. See [Common UI](ui-common.md).

- Logo (`OxidGene.svg`) on the left, acts as a link to the homepage
- No navigation links in MVP
- **Web build, `oidc` mode only**: **Sign in**, or the user's avatar opening the account menu, whose **Settings** leads to [App Settings](ui-app-settings.md) and its account sections, in the navbar right zone ([Authentication §10](authentication.md#10-user-interface)). Until someone is signed in, the page shows *Sign in to continue* and **Sign in** in place of the header, toolbar and cards. The desktop and the web build's `none` mode keep this page as it is
- **Web build, `oidc` mode only (sharing)**: the cards' role badges, the *My trees* and *Shared with me* filter and the pending invitations of [Authorization §11](authorization.md#11-user-interface) (§5, §6, §6b below). `/invitations`, the address an invitation's link names, opens this page
- **Web build, `oidc` mode only (notifications)**: the bell before the avatar, with the unread count ([Messaging and Notifications §2.2](messaging.md#22-delivery-in-the-application), [Common UI §2.1](ui-common.md#21-navbar))
- **Planned, web build only (EPIC G)**: the messages icon ([Messaging and Notifications §12](messaging.md#12-user-interface)) in the navbar right zone

---

## 4. Page Header

Displayed below the navbar, above the toolbar.

- Page title: "My **Genealogy Trees**" (Cinzel font, large). The accent word is styled in orange
- Subtitle: "Explore, enrich and share the history of your family lines."
- **Gear icon button** (top-right of header): links to [App Settings](ui-app-settings.md) (`/settings`). A signed-in user of the web build has none: the account menu's **Settings** replaces it ([App Settings §1](ui-app-settings.md#1-overview))

---

## 5. Toolbar

Single row below the page header. Contains from left to right:

**Search box** — single input with a magnifying glass icon, placeholder "Search a tree...". Filters the grid in real time as the user types. Matches on tree name and description.

**Sort selector** — dropdown with options:
- Recently modified (default)
- Name A -> Z
- Name Z -> A

Both name orders ignore case.

**View toggle** — the shared [ViewToggle](ui-common.md#416-viewtoggle): a list button, then a grid button, the grid pressed by default. In list view the cards stack one per row (`grid-template-columns` collapses to a single column); the choice lasts while the page is open.

**Ownership filter** — web build with the sharing surfaces only, after the sort selector: **All trees** (default), **My trees** (the viewer owns them) or **Shared with me** (any other role).

**"+ New tree" button** — rightmost element. Visually prominent: orange gradient background, Cinzel font, white text, subtle shadow. Opens the new tree modal on click. It spares a scroll down to the [create-a-tree card](#create-a-tree-card), so it is hidden while the page already shows a way to create a tree in full before any scroll: the card, or the empty state's **New tree** button. It shows whenever that way is below the fold (more trees than the first screen holds, a short window) or absent (no tree matches the search). The page measures this again when its size or content changes — a resized window, the list loaded, filtered or switched between grid and list — never on scroll, so the button does not come and go while scrolling. A signed-in user lacking the instance's tree creation right is offered none of the three: neither the button, the add card nor the empty state's button is shown.

---

## 6. Tree Card

Cards are displayed in a responsive grid (`minmax(300px, 1fr)`), a single column below 640px or in list view. The last card in the grid is always the "+ Create a new tree" placeholder card.

### Anatomy (top to bottom)

The card opens straight on its padded body; there is no illustration above it.

1. **Header row** — tree name (Cinzel, bold, uppercase) on the left; three-dot menu button (vertical dots) on the right. It is the top of the card.
2. **Description** — one line, truncated, when the tree has one.
3. **Recently modified people** — a small uppercase muted label, then the five persons of the tree modified most recently, newest first, each drawn by the shared quick-search row on a single line: a small portrait (or the sex silhouette), the name, truncated when too long, and the dates with their precision. The relatives and birth place the [search results](ui-search-results.md) add are left out, so the five persons fit the card. The rows are static: no hover wash — the card is what reacts to hover — only the hovered row's name turns orange. A tree with nobody to list shows the label and "No person modified yet"; nothing is shown while the list loads or when it cannot be read.
4. **Footer row** — in the web build with the sharing surfaces, the viewer's role on the tree as a badge (*Owner*, *Editor*, *Guest*, *Visitor*); "Modified X ago" date on the left, followed by an optional "Recent" badge (shown for trees modified within the last 24 hours); the Open link on the right. The list above grows, so the footer sits at the bottom of a card stretched to a taller neighbour's height.

"Modified" for a person is what the [change history](data-model.md#5-change-history) records: a write about them — a change to their record, names, events, notes, citations or unions, a merge, a restore. Imports are about the tree and are left out, so a tree nobody has edited since its import lists nobody. Deleted persons are left out. Every card's list comes from one `GET /trees/recent-persons?tree_ids=…&limit=5` for the whole page, or one per hundred trees, the most one request reads, when the viewer has more, all sent together; its rows carry their portraits' sources, so each card then asks for its pictures in one request (see [API Contract](api.md#trees)).

### Card interactions

| Action | Behavior |
|---|---|
| Click anywhere on card | Navigates to the tree view (`/trees/{id}`) |
| Click the Open link | Same destination; it is the keyboard-reachable control for it |
| Click a recently modified person | Navigates to the tree view centred on that person (`/trees/{id}?person={person_id}`); the click does not reach the card |
| Click three-dot menu | Opens the card menu (see below), does not propagate |
| Click a menu entry or outside an open menu | Runs that entry, or dismisses the menu; never also opens the tree |

An importing card takes no clicks at all.

### Card states

| State | Visual |
|---|---|
| Default | Neutral border, subtle shadow |
| Hover | Orange border, lifted shadow, raised 4px — by its `top`, never a `transform`, which would make the card the containing block of its fixed action menu and open the menu offset by the card's position |
| New (< 24h) | Green "Recent" badge in footer |
| Importing | Full-card translucent overlay, activity indicator, and localized “Import in progress” status |
| Cancelling an import | The same overlay, with the localized “Cancelling import…” status |

An importing card is inert: it renders neither the Open link, nor the three-dot
menu, nor the recently modified persons, including for keyboard navigation; the
persons are read once the import is over. The state comes from the backend's
active job registry through `GET /trees`, so reloading the page cannot expose a
tree between database persistence and projection completion. A cancelled
import ([Import §2](ui-import.md)) keeps the card covered while it unwinds:
`import_cancelling` turns the status into “Cancelling import…”, and the card
comes back only once everything the import wrote has been rolled back.

An importing card follows its own job, named by `import_job_id`, by the long
poll of [Import §6](ui-import.md): nothing else on the page is read again
while the import runs — not the tree list, not the recently modified persons
of the other cards. The overlay turns to “Cancelling import…” as soon as the
job reports `cancelling`. Once the job is terminal — completed, failed or
cancelled — the card asks for the tree list once, and the list uncovers it;
should the list still report the import, it is read again a second later
until it no longer does. A list naming no job falls back to that one-second
reading.

### Create-a-tree card

The last card in the grid. Dashed border, centered `+` icon in a green circle, "Create a new tree" label, and a subtitle. Clicking it opens the new tree modal (same as the "+ New tree" button, which it replaces while it is in full view before any scroll).

---

### 6b. Pending invitations (web build)

With the sharing surfaces and a signed-in user, the invitations addressed to their verified address (`GET /me/invitations`) are listed above the cards under **Invitations**, one row each: *{inviter} invites you to {tree} as {role}*, whether it covers part of the tree, and the day it must be answered by; **Decline** and **Accept**. Accepting reads the tree list again, the tree now among the cards. Nothing is shown when there is none.

## 7. Three-Dot Menu (vertical dots)

Appears in the top-right of each card. Opens a dropdown with the entries the viewer's `viewer_access` allows — **Rename** needs `settings_manage`, **Duplicate** `tree_duplicate`, **Import** `import` and **Delete** `tree_delete`; the local owner has them all:

- **Open** — navigates to the tree view
- **Rename** — inline rename or modal
- **Duplicate** — creates a copy of the tree
- **Import** — opens the GEDCOM import flow for this tree
- **Settings** — navigates to tree settings (`/trees/{id}/settings`)
- **Delete** — destructive action, always shown in red with a tinted hover,
  requires confirmation

The dropdown closes on outside click or Escape.

Creating, renaming, duplicating and deleting a tree are each confirmed by a
toast ([Common UI §4.21](ui-common.md#421-toasts)). A duplication that fails says so in a toast too: the card
has no place for an error of its own. The other failures stay in their
dialog.

---

## 8. New Tree Modal

Triggered by the "+ New tree" button or the create-a-tree card. Centered overlay with blur backdrop.

**Fields:**
- Tree name (required) — text input, auto-focused on open
- Description (optional) — text input, placeholder "Origins, region, period..."

**Actions:**
- Cancel — closes modal, clears fields
- Create — validates name, adds tree to the list, closes modal

Keyboard: Escape closes the modal.

---

## 9. Empty State

When the search filter yields no results:

- Centered within the grid area
- Tree icon in a rounded container
- Title: "No tree found"
- Subtitle: "Try a different search term."

When the user has no trees at all (first login), a different empty state encourages creating the first tree, with a "Create your first tree" button under a line illustration: a tree whose crown, in the green accent, holds a family's nodes on an orange trunk, drawn with the theme's colours like the page's other pictures (no emoji).

---

## 10. Responsive

- Content max-width: 1200px, padding: `3rem 24px 5rem`
- The toolbar wraps rather than clip: a selector is never narrower than its
    longest option, and an item that no longer fits goes to the next row,
    where the row's selectors share the width
- Below 640px: padding reduces to `2rem 1rem 4rem`; the search field takes the
    first toolbar row, and the new-tree action becomes a compact icon-only
    button
- A card's footer wraps the same way: its badges and date flow onto a second
    line, and the Open link stays whole on the right
- Below 640px: cards use one shrinkable column and never exceed the available width; a person row truncates its name and relatives rather than widening the card
- Topbar navigation collapses (future, post-MVP)

---

## 11. Design Tokens (reference)

See [Common UI §3](ui-common.md) for the full token list. Key tokens used on this page:

| Token | Purpose |
|---|---|
| `--bg-deep` | Page background |
| `--bg-card` | Card background |
| `--bg-card-hover` | Card hover background |
| `--border` | Card borders |
| `--orange` | Primary accent (buttons, hover borders, title accent) |
| `--green` | "Recent" badge, birth dates |
| `--text-primary` | Card titles, body text |
| `--text-secondary` | Metadata, subtitles |
| `--text-muted` | Dates, placeholders |

Typography: **Cinzel** for titles and branded elements. **Lato** for body text.
