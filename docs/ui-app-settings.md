---
type: "UI Specification"
title: "Visual & Functional Specifications — App Settings"
description: "The settings page: application-level preferences for appearance, language, pedigree, names, date display, entry options, API connection details and the AI assistant connection, and in the web build the signed-in user's account sections and the administrator's Instance section."
tags: [oxidgene, specification, ui, ux]
generated: { by: human:maintainer, at: 2026-11-28T12:02:12Z }
---


# Visual & Functional Specifications — App Settings

> Part of the [OxidGene Specifications](index.md).
> See also: [Homepage](ui-home.md) · [Common UI](ui-common.md)

---

## 1. Overview

The app settings page (`/settings`) is a dedicated full-page interface for configuring **application-level** preferences that are not tied to any specific tree. It is accessed via the gear icon in the [Homepage](ui-home.md) page header. `/settings/<section>` opens it on one section (§4).

This page is distinct from [Tree Settings](ui-settings.md), which configure per-tree options. Every
preference of this page except API is kept on the device (`localStorage`) and
also appears under **Global preferences** in Tree Settings.

In the web build's `oidc` mode, the page is also the signed-in user's account:
a **My account** group of sections follows the preferences (§11), and an
administrator's **Instance** group follows it (§12). There the avatar's
account menu leads to the page, with **Settings**, and the home page shows no
gear: the menu is the one way to it once signed in. The desktop and the web
build's `none` mode have neither group, nor an account menu: the page is the
same as without accounts.

---

## 2. Layout

Uses the standard `sub-page` layout pattern (see [General](general.md) section 8).

Switching sidebar sections resets the scrollable content container to offset
zero after the displayed section is updated. A short section must not inherit
the scroll position of a long
section. Editing a preference within the current section does not reset its
scroll position. App Settings and Tree Settings use the same section-dependent
scroll hook, regardless of whether content elements are remounted.

```
+----------------------------------------------------------------------+
| NAVBAR                                                                |
+----------------------------------------------------------------------+
| Home / Settings                                                      |  <- td-topbar
+----------------------------------------------------------------------+
|                                                                       |
|   +------------------+---------------------------------------------+ |
|   |                  |                                              | |
|   | LEFT NAVIGATION  |   CONTENT AREA                              | |
|   | (200px)          |                                              | |
|   |                  |   Section eyebrow                            | |
|   | Preferences      |   Section title                              | |
|   | - Appearance     |   Content (cards, toggles, options)          | |
|   | - Language       |                                              | |
|   | - Pedigree       |                                              | |
|   | - Names          |                                              | |
|   | - Date Display   |                                              | |
|   | - Entry Options  |                                              | |
|   | - API            |                                              | |
|   |                  |                                              | |
|   | My account       |   (web build, signed in; §11)                | |
|   | - Profile        |                                              | |
|   | - Notifications  |                                              | |
|   | - Sessions       |                                              | |
|   | - Account        |                                              | |
|   |                  |                                              | |
|   +------------------+---------------------------------------------+ |
|                                                                       |
+----------------------------------------------------------------------+
```

On the desktop, while the check of the database file run at start found
rows naming records that do not exist
([Architecture §8.4](architecture.md#84-desktop-database-safety)), the
content area opens, whatever the section, on a `warning-msg` notice saying
how many (`database.dangling`): the application still saves and copies the
file, and its log names the rows. It stays until the application is
restarted on a file without them; the same sentence is the toast raised
once, when the check has run. The web build has no such check and shows
nothing.

The outer content uses the standard centered `max-width: 1200px` page layout.
Inside it, the settings content is capped at `860px` and uses the same compact
navigation, typography, spacing, and selection treatment as Tree Settings.
Left navigation + content area use a flex row layout (`.settings-layout`).

---

## 3. Topbar

Uses the shared `td-topbar` + `td-bc` breadcrumb component:

```
Home / Settings
```

- "Home" (`.td-bc-link`) links to the homepage (`/`)
- `/` separator (`.td-bc-sep`)
- "Settings" (`.td-bc-current`) — not clickable

---

## 4. Left Navigation

Fixed width: 200px. One group labeled "Preferences" (uppercase, orange).

Items:
| Item | Section |
|---|---|
| Appearance | Theme picker |
| Language | Language selection |
| Pedigree | Chart, pedigree theme, initial ancestor and descendant depths |
| Names | Surname-particle sorting |
| Date Display | Date format with a live preview, event symbols, « circa », display calendar |
| Entry Options | Entry suggestions, surnames in capitals, suggested persons, input date format, default input calendar |
| API | REST endpoints with how to connect a client, and GraphQL in the web build; AI assistant (MCP) connection in the desktop build |

Active item: primary text, bold weight, and the neutral selection background
(`var(--sel-bg)`), matching Tree Settings.

The section on screen is part of the address: `/settings/<section>`, where
`<section>` is `appearance`, `language`, `pedigree`, `names`, `date-display`,
`entry-options`, `api`, `profile`, `notifications`, `sessions`, `account` or
`users`. Choosing an item replaces the address rather than adding one to the
history, so going back leaves the page. `/settings` and a section the user
does not have (an account's without one, the instance's for anyone but its
administrators, an unknown name) open Appearance. An anonymous visitor
opening an account or instance section is invited to sign in, as on any page
needing an account ([Authentication §10](authentication.md#10-user-interface)).

In the web build's `oidc` mode, a signed-in user also finds a second group,
"My account", below Preferences (§11), and an instance administrator a third,
"Instance", with **Users** (§12). Neither the desktop nor the web build's
`none` mode has them.

---

## 5. Section: Appearance

### Header

- Eyebrow: "Appearance" (uppercase, orange)
- Title: "Appearance" (Cinzel font)
- Subtitle: "Customise the look and feel of the application."

### Theme picker

A stacked option in a card (`.app-settings-card`), listing every available
theme as a tile:

```
+-----------------------------------------------------------+
|  Theme                                                     |
|  How the whole application looks: its colours, typefaces,  |
|  corners and spacing.                                      |
|                                                            |
|  [ swatch ] [ swatch ] [ swatch ] [ swatch ] [ swatch ]    |
|    Light      Dark      ...          ...         ...       |
|                                                            |
|  [ swatch ]                                                |
|    Sepia                                                   |
|    CUSTOM                                                  |
|                                                            |
|  Themes are JSON files. Drop one into this folder and      |
|  open this page again to see it here.                      |
|  `/home/<user>/.config/oxidgene/themes`                    |
+-----------------------------------------------------------+
```

- Built-in themes come first, in the order they ship; themes read from the
  user's folder follow, sorted by file name.
- The grid is the shared theme picker, also used by the pedigree theme choice
  (§7). Tracks are laid out with `auto-fill` rather than `auto-fit`, so a tile
  is the same size whether the picker holds two entries or twelve.
- Each tile shows a miniature of that theme — page background, navigation
  bar, a card with a heading-typeface specimen, two text rules and an
  accent, with the theme's corners and shadow. The tile declares the theme's
  custom properties on itself, so its `var(--token)` rules preview that
  theme instead of the active one.
- "Light" and "Dark" are translated; every other name — shipped or not —
  shows the `name` from its file verbatim. A user theme also carries a
  "Custom" tag.
- The active tile carries an orange border and the selection background.

Choosing a theme applies immediately, with no save step, and is persisted in
`localStorage('oxidgene-theme')` as the theme's id.

There is no automatic light/dark selection. The application starts on
`myheritage` (MyHeritage) and stays there until a theme is chosen, and a
reader's stored choice is kept: with a theme list anyone can extend,
"follow the system" has no well-defined member, and a palette that changed on
its own under a window left open all day was not wanted.

A selected id that no longer resolves — a user theme whose file was renamed or
removed — resets the selection and stored preference to `myheritage`. Restoring
the file makes it available again but does not select it automatically.

### Custom themes

Custom themes are read from `<config directory>/themes/*.json` —
`~/.config/oxidgene/themes/` on Linux ([Architecture §8.3](architecture.md#83-local-files)) — and are a desktop
capability: the browser build has no folder to read and shows a note saying so
instead of a path. The folder is created on launch so that the path shown is
one the user can open.

The folder is re-read every time the Appearance section is opened, so a theme
added or edited while the application is running appears without a restart and
without a control to press. There is no manual reload: the only screen where
the list is visible is the one that refreshes it.

Files that fail to load are listed under the picker by file name with the
reason, rather than being silently skipped — the person who wrote the file is
the one who can repair it.

See [Common UI](ui-common.md#3-design-tokens) for the file format, the style
presets and the full token list.

---

## 6. Section: Language

### Header

- Eyebrow: "Language" (uppercase, orange)
- Title: "Language" (Cinzel font)
- Subtitle: "Choose your preferred language."

### Language Options

Displayed in a card:

```
+-----------------------------------------------------------+
|  [flag] English                                    [check] |
|  [flag] Français                                          |
|  [flag] Deutsch                                           |
|  [flag] Español                                           |
|  [flag] Italiano                                          |
|  [flag] Nederlands                                        |
|  [flag] Polski                                            |
|  [flag] Português                                         |
+-----------------------------------------------------------+
```

- Each language is a full-width button with: flag emoji, the language's own name, optional checkmark for active
- Active language: orange border, subtle orange tint background
- Clicking a language immediately switches the UI language (no save step)
- The preference is persisted in `localStorage('oxidgene-lang')`
- In the web build, signed in, the choice is saved for the account too, as
  its language ([Authentication §10](authentication.md#10-user-interface)):
  OxidGene's emails to the user are written in it, and a device where no
  language was chosen opens in it. A hint under the list says so, and a
  refused save says so in an alert, the device keeping the choice. A personal
  language file, which only the desktop reads, is no account's language.

The list comes from locale JSON documents, not a fixed Rust language list.
Names and flags are document metadata. Embedded files are ordered by filename;
valid personal files follow, also ordered by filename.

On desktop the Language section scans `<config directory>/languages/*.json`
every time it is opened, and shows a localized hint above the folder explaining
that a JSON file can be added and the page reopened to offer its language.
The list, hint and folder use the same stacked spacing as the theme picker.
On Linux this
is `~/.config/oxidgene/languages/`, respecting `XDG_CONFIG_HOME`. The folder is
created at launch, but startup does not scan its contents: it reads only the
selected `<code>.json`, if the stored preference names a personal language.
The browser has no personal filesystem catalogue.

Adding or editing a file requires no restart or reload button. Invalid files
are listed by filename with a localized error. A missing or invalid selected
file resets the choice and persisted preference to English, including when
discovered on returning to this section. See
[Cross-cutting Rules §3.5](cross-cutting.md#35-adding-a-language) for the common
embedded/custom schema, including plural and date rules.

---

## 7. Section: Pedigree

The Pedigree section contains two separate blocks with equally prominent
headings. *Pedigree type* contains the chart and theme choices. *Pedigree depth*
has its own block below, containing only the two generation counters. A shared
section gap separates the blocks; depth is not a subsection inside the type
card. Both App Settings and Tree Settings > Global preferences render the
same component and spacing.

### Chart

A stacked option listing every way the tree view can draw the pedigree — the
tree, the ancestor wheel and fan chart, the descendant wheel and fan, the lineage and the descendant lineage, the hourglass, the bowtie — as tiles of the same picker as the
themes: a miniature, a name and a one-line description. The miniatures of the
wheels and the fans are drawn from the chart's own rings and segments three
generations deep, and the horizontal charts' from their own boxes and elbow lines, in the
current pedigree theme's colours; the tree's is a
schematic of parents above the root and children below it.

Choosing a view applies immediately, with no save step, to the tree view on
this device. It is persisted in `localStorage('oxidgene-pedigree-view')` as
the view's own name (`tree`, `wheel`, `fan`, `descendant-wheel`, `descendant-fan`, `lineage`, `descendant-lineage`, `hourglass`, `bowtie`); the tree is the default and an
unknown name falls back to it. It is a display preference like the theme, not
a property of any tree, so it is not stored on the server. See
[Views](ui-genealogy-tree.md#10-views) for what each one draws and which
depth controls it offers.

### Theme

A stacked option listing every pedigree theme as a tile: a swatch, its name and
a one-line description. It uses the same picker control as the application
theme (§5) — one grid, one tile, one active state — because the two are the
same choice over different things.

The swatch is drawn from the theme's own metrics, frame and link style — two
cards and the connector between them, without names or portraits — so it cannot
drift from what the theme actually draws. Each swatch paints its own ground,
so a theme with its own canvas is compared against that rather than against the
settings panel.

Choosing a theme applies immediately, with no save step, to every pedigree on
the device. It is persisted in `localStorage('oxidgene-pedigree-theme')` as the
theme's own name, so inserting a theme never repaints an existing choice; an
unknown name falls back to the default. See
[Themes](ui-genealogy-tree.md#9-themes) for what each one changes.

### Depth

The initial depth used when opening a tree that does not yet have a saved
pedigree view:

- **Ancestor generations**: 0–10, default 4.
- **Descendant generations**: 0–10, default 3. Unused while a chart that draws
  ancestors only is chosen, but kept for the tree.

Each value uses a bounded minus/value/plus stepper and is persisted immediately
in `localStorage('oxidgene-pedigree-defaults')`. The same shared controls appear
under **Global preferences > Pedigree** in [Tree Settings](ui-settings.md), and
both surfaces update the same application-level preference. An existing saved
view keeps its per-tree depths and therefore takes precedence over these
defaults.

---

## 8. Section: Date Display

How every page writes dates: event lists, the person, couple and history
pages, the pedigree and its events panel, search results, the dictionary and
tool lists, statistics, and their printed forms. The stored dates never
change; every page writes them through the one shared formatter
([Common UI §4.3](ui-common.md#43-dateinput)), which reads this preference.
The same section appears under **Global preferences > Date Display** in
[Tree Settings](ui-settings.md#11-section-global-preferences): both surfaces
render the same component and change the same preference.

It is a preference of the device, like the theme, not a property of any tree:
it applies to every tree opened on this device, is persisted in
`localStorage('oxidgene-date-style')` as a JSON object
(`{"format": "day_month_year", "symbols": false, "circa": false, "calendar": "gregorian"}`),
and nothing about it reaches the server or the tree's history. Each control
applies on the click, with no save step, and every date on screen follows at
once. A member that is missing, unknown or unreadable falls back to its own
default without resetting the others, and storage that is unavailable leaves
the defaults for the visit.

Dates the application itself records — when an audit entry was written, when a
page was printed — keep the default form, as does the date editor's preview,
which reads the entry back in full, and the [date converter](ui-tools.md).

### Header

- Eyebrow and title: "Date Display"
- Subtitle: how the pages write dates, for every tree opened on this device;
  the dates themselves are not changed.

### Date format

A stacked option in the section's card (`.app-settings-card`): a dropdown whose
four options are the same day written each way:

| Option | Stored as | A day | A month | Qualified |
|---|---|---|---|---|
| `12 Mar 1842` (default) | `day_month_year` | 12 Mar 1842 | Mar 1842 | before 12 Mar 1842 |
| `12/03/1842` | `numeric` | 12/03/1842 | 03/1842 | before 12/03/1842 |
| `Mar 1842` | `month_year` | Mar 1842 | Mar 1842 | before Mar 1842 |
| `1842` | `year` | 1842 | 1842 | before 1842 |

The month's name is the reader's language's. A date's qualifier is always
written, whatever the format. The numeric format writes a Gregorian or Julian
month as its number; a Republican or Hebrew month keeps its name, its number
telling nobody which month it is. A sentence reporting a date written without
its day joins it as a period (« en 1842 »).

A **live preview** below the dropdown shows a fictitious person's dates as the
pages will write them with every setting of the section: a birth recorded in
the Republican calendar, a marriage, a death known only roughly, and the
lifespan a pedigree card draws. It follows each change at once.

### Event symbols

Yes / No (default No), the shared two-button toggle of the settings pages.
With Yes, a lifespan — on pedigree cards, the wheels, fans and lineages, the
events panel, the person narrative, the dictionary and tool lists — writes
each year behind its event's symbol, `*` for the birth and `+` for the death
(`* 1842 + 1907`, `* 1842`, `+ 1907`), instead of joining them with a dash
(`1842-1907`, `1842-`, `-1907`). As without symbols, the birth year may come
from a baptism and the death year from a burial; the symbol names the end of
the life, not the record. Search results and pickers already mark both years
with their own glyphs.

### « Circa » for approximate dates

Yes / No (default No). With Yes, a date entered as approximate reads with the
short « c. » of the reader's language — *c. 1842*, *v. 1842* in French — rather
than its qualifier's word (*about 1842*). Calculated and estimated dates keep
their words. Year-only surfaces keep their GeneWeb marks (`ca 1842`) either way.

### Display calendar

Dropdown: Gregorian (default) / Julian / Republican / Hebrew. A date recorded
in another calendar is followed by its equivalent in this one, in
parentheses: the day, or for a year or a month alone the span it covers, which
reads as one value when both ends write the same (a year-only format). A date
recorded in this calendar, a range, a free-text phrase, and a date this
calendar cannot express (anything before the Republic in the Republican
calendar) are written as recorded, alone. Every calendar the application
records has a converter. Years shown alone — lifespans — stay Gregorian.

---

## 9. Section: Entry Options

How the forms help with entry, in every tree opened on this device. Like the
date display, it is a device preference shared with **Global preferences >
Entry Options** in [Tree Settings](ui-settings.md#11-section-global-preferences),
persisted in `localStorage('oxidgene-entry-options')` as a JSON object
(`{"suggestions": true, "surname_uppercase": true, "suggest_persons": true, "date_format": "slashes", "calendar": "gregorian"}`)
with the same per-member fallback, and never sent to the server or recorded in
a tree's history. Each control applies on the click; a form opened afterwards
follows it, and an entry field already open follows it as soon as it next
asks for suggestions.

### Header

- Eyebrow and title: "Entry Options"
- Subtitle: how the forms help you enter data, in every tree opened on this
  device.

### Data entry assistance

Three Yes / No options:

| Toggle | Description |
|---|---|
| Entry suggestions | Yes (default) / No. Place, surname, given-name, occupation and source fields, the search filters' included, suggest what the open tree holds and the built-in dictionaries. See [Common UI §4.4](ui-common.md) |
| Automatic uppercase for surnames | Yes (default) / No. The surname entry fields — the person form's birth name and its other names, the dictionary's family-name rename — write what is typed in capitals and suggest surnames in capitals. With No, a surname is stored as typed. Search filters never change case |
| Suggest existing persons | Yes (default) / No. When a parent, partner, child or sibling is added from the [tree view](ui-genealogy-tree.md)'s action picker, the panel searches the tree's persons before offering to create one; the person form creating a parent from an empty slot lists the persons matching the name being typed, to link instead ([Person Edit §12](ui-person-edit-modal.md)). With No, only a new person is offered |

### Input date format

A dropdown, each option named with the reader's own placeholders:

| Option | Stored as | Fields |
|---|---|---|
| `DD/MM/YYYY` (default) | `slashes` | day `/` month `/` year, the month typed as a number |
| `DD-MM-YYYY` | `dashes` | day `-` month `-` year |
| `YYYY-MM-DD` (ISO 8601) | `iso` | year `-` month `-` day |
| `DD Mar YYYY` | `month_name` | day, month picked by name, year |

It lays out every [DateInput](ui-common.md#43-dateinput). A Republican or
Hebrew date always picks its month by name, without separators, whatever the
format.

### Default calendar for input

Same options as the display calendar (§8). An empty date field starts in it;
the field's own calendar selector still changes it, and a date already entered
keeps its calendar.

### Place dictionary

The [place dictionary](place-dictionary.md) (France, the United Kingdom,
Germany, Italy, Spain, Switzerland, Poland, the United States, Portugal,
Belgium, Luxembourg and the Netherlands) is built into the application and
needs neither a download nor network access. There is nothing to manage here.

---

## 10. Section: API

Both builds serve REST; only the web build serves GraphQL, the desktop
compiling the API crate without its optional `graphql` feature. The section
presents what the current build serves. Every URL is absolute and derived from the frontend client's own API base
URL: in the web build, the address the deployment gives the frontend; on
desktop, the embedded server's `http://127.0.0.1:<port>`, whose port the
operating system picks at each launch.

```
+-----------------------------------------------------+
|  OpenAPI specification                          [↗] |
|  http://127.0.0.1:8080/api/v1/openapi.json          |
|-----------------------------------------------------|
|  GraphQL explorer (GraphiQL)                    [↗] |   (web only)
|  http://127.0.0.1:8080/graphql                      |
+-----------------------------------------------------+
+-----------------------------------------------------+
|  Connect a client                                   |
|  (!) Anyone holding this token …      (desktop only)|
|  Access token        [ 3f9c…                ] [Copy]|
|  Send it as Authorization: Bearer <token> …         |
|  REST base URL       [ …/api/v1             ] [Copy]|
|  Example (GET)       [ curl '…/openapi.json'] [Copy]|
|  GraphQL endpoint    [ …/graphql            ] [Copy]|  (web only)
|  Example (POST)      [ curl -X POST … \      ] [Copy]|  (web only)
+-----------------------------------------------------+
```

- The endpoint list opens each entry in the system browser:
  `GET /api/v1/openapi.json`, the generated OpenAPI 3.1 document, and, in the
  web build, `GET /graphql`, GraphiQL, which answers only where the deployment
  enables it and nobody signs in (`OXIDGENE_GRAPHIQL` with
  `OXIDGENE_AUTH_MODE=none`; `just dev-web` does, production defaults do
  not).
- The **Connect a client** card states, as read-only fields with a copy button,
  the REST base URL (`/api/v1`, every HTTP method the contract uses), a `curl`
  `GET` of the OpenAPI document and, in the web build, the GraphQL endpoint
  (`POST` with a JSON body) and a `curl` `POST` of a minimal query against the
  executable schema: `{ trees(first: 1) { edges { node { id name } } } }`. The examples use POSIX
  shell quoting.
- **Desktop.** The embedded server listens on loopback only and answers only
  requests carrying the bearer token generated at launch
  ([Cross-cutting Rules §7.1](cross-cutting.md#71-backend-exposure-before-authentication)).
  The card shows that token above the fields, behind an always-visible warning
  that whoever holds it can read and change every tree while the application
  runs. A hint says the token goes, as `Authorization: Bearer`, with every
  request except the OpenAPI document, and that the address and the token
  change at every launch. Nothing is saved:
  handing the token to another program is the consent, and quitting the
  application revokes it.
- **Web.** The frontend's client carries no token, so neither the warning nor
  the token appears, and the examples have no `Authorization` header. Browser
  pages on another origin cannot write through the standalone server
  (Cross-cutting Rules §7.1); `curl` and scripts send no `Origin` and are not
  affected. GraphiQL posts every operation from the API's own origin, so it
  runs them only where the frontend and the API share one origin, as behind a
  same-origin gateway; elsewhere the standalone server refuses them
  (`403 forbidden`). With EPIC G, the web build's card says that programs use
  an API client, and links the *API clients* section of the user's account
  (§11), where the user creates, rotates and revokes their own ([Authorization §7](authorization.md#7-api-clients)); the
  desktop's card stays as it is.
- Labels, hints, the warning, and the copy feedback go through i18n in every
  interface language. URLs, the token, header names, and the example commands
  are protocol values and are not translated.

### AI assistant (MCP)

Shows how to let an
MCP client, such as Claude Desktop or Claude Code, read the application's
trees, and how to let it change them as well. The server and its contract are
specified in [Assistant Access](mcp.md).

```
+-----------------------------------------------------+
|  AI assistant (MCP)                                 |
|                                                     |
|  (!) An assistant configured with this command can  |
|      read every tree in this application, living    |
|      people, notes and sources included, and sends  |
|      what it reads to the model provider it uses.   |
|                                                     |
|  Command                                            |
|  [ /…/oxidgene-desktop mcp               ] [Copy]   |
|                                                     |
|  Client configuration (JSON)                        |
|  [ { "mcpServers": { … } }               ] [Copy]   |
|                                                     |
|  Read-only. To let the assistant add, change and    |
|  delete records too, add --allow-writes after mcp…  |
+-----------------------------------------------------+
```

- The warning is always visible above the command, not behind a disclosure.
- The command contains the absolute path of the running executable. The JSON
  block is the same command in `mcpServers` form. Both are read-only fields
  with a copy button.
- The command and the JSON are read-only, and each request names the tree it
  reads. Privacy values are not applied, as [Assistant Access §7](mcp.md)
  explains.
- A hint under the JSON says that the access is read-only, that adding
  `--allow-writes` after `mcp` lets the assistant add, change and delete
  records, and that its changes go into each tree's history. Writes are a
  second consent the user gives by editing the client configuration
  ([Assistant Access §7.1](mcp.md)); the page offers no ready-made writing
  command to copy.
- The desktop binary injects the executable path through a UI capability,
  following the Geneanet collector pattern
  ([Architecture §9.2](architecture.md)). The browser build finds none and
  shows a note that the assistant is available in the desktop application.
- Nothing is saved: copying the command changes no setting. Configuring the
  client is the consent; removing the entry from the client revokes it.
- Every label, the warning, the hint, the note, and the copy feedback go
  through i18n, in every interface language. The command, the JSON and the
  flag are not translated.

## 11. Group: My account (web only)

The signed-in user's account, in the web build's `oidc` mode
([Authentication §10](authentication.md#10-user-interface)). Its sections are
`pages/account_settings.rs`:

| Item | Section |
|---|---|
| Profile | The avatar with **Upload** and **Remove**, the display name, the email as the provider gives it |
| Notifications | Which notifications also arrive by email ([Messaging §2.3](messaging.md#23-preferences)) |
| Sessions | The account's sessions, each with **End**, and **Sign out everywhere** |
| Account | The provider's account page, **Download my account data**, **Delete my account** |

The account's language is the Language section's (§6). *API clients*,
*Messaging security* and *Blocked users* join the group with their phases.
Unsubscribing from an email ([Messaging §2.3](messaging.md#23-preferences))
links to `/settings/notifications`.

## 12. Section: Instance (web only)

The instance's administrators manage its users here
([Authorization §2](authorization.md#2-principals-and-instance-roles),
[Authentication §10](authentication.md#10-user-interface)). The section is
`InstanceUsersSection` (`pages/instance_users.rs`).

- **List.** Every user, a page of 50 at a time by cursor with *Load more*:
  the avatar ([Common UI §4.19](ui-common.md#419-useravatar)), the display
  name with badges for *Administrator*, *Creates trees* and *Deactivated*,
  the username and email, and the last sign-in. An erased user reads
  *Former member*, initials `?`, and has no menu.
- **Menu.** Each other user's row ends in the shared ⋮
  ([Common UI §4.8](ui-common.md#48-contextmenu)): *Make administrator* or
  *Remove the administrator role*, *Allow creating trees* or *Stop allowing
  tree creation*, *Deactivate* or *Reactivate*, *Change identity…* — a dialog
  with the issuer and subject, pre-filled — and *Erase*, behind a
  confirmation naming the user. The administrator's own row has no menu.
- **Refusals.** A change the identity provider's roles claim decides, a
  missing value, a user erased meanwhile or an identity another user holds
  is refused by the server, and the section says which in a translated
  message above the list. A change that succeeds reloads the list.

The trees, the access log and the messaging reports join the group with the
phases that store them.

## 13. Responsive

- Outer content max-width: 1200px, responsive padding; settings content max-width: 860px
- At or below **768px**: the left navigation stacks above the content area as one
	compact, non-wrapping row. It scrolls horizontally when necessary instead of
	growing into a tall menu, so settings content remains in the first viewport.
- Theme, language, pedigree, date display and entry options controls remain full-width cards
- At or below **640px**, an option's label and hint stack above its control
- Theme swatches use two equal, compact columns down to a 320px viewport and
  remain centred by filling the available card width. Below 300px, they may
  reflow to a single column.

---

## 14. Future Sections

Additional sections may be added in future EPICs.

| Section | Description |
|---|---|
| AI | Providers and keys each user brings for the AI features on media — see [AI Features](ai.md) §4 |
| Instance | Web only, administrators: the trees, the access log and the reports join *Users* (§12) — see [Authorization §11](authorization.md#11-user-interface) |
