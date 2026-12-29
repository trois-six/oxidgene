---
type: "UI Specification"
title: "Visual & Functional Specifications — Common UI"
description: "Shared layout, navigation, design tokens, components, accessibility, and responsive behavior."
tags: [oxidgene, specification, ui, ux, design-system]
generated: { by: human:maintainer, at: 2026-12-29T09:16:41Z }
---

# Visual & Functional Specifications — Common UI

> Part of the [OxidGene Specifications](index.md).
> See also: [Cross-cutting Rules](cross-cutting.md) ·
> [Homepage](ui-home.md) · [Tree View](ui-genealogy-tree.md)

---

## 1. Scope and rules

This is the only cross-page UI specification. Page and modal specifications
reference these rules instead of redefining them.

- Shared interactions have one canonical component and one style definition.
- Every user-visible string, including tooltips, placeholders, validation,
  empty states, accessibility labels, and backend-originated messages, is an
  i18n key present in every language's table.
- Documentation, screenshots, tests, fixtures, and examples use fictitious,
  anonymized people, trees, accounts, places, and archive references.
- Colours, typefaces, corner radii, shadows and density come from the active
  theme (§3.1), never from literals in a stylesheet. The scales derived from
  them, the component dimensions, and every style shared by more than one
  page are defined in `crates/oxidgene-ui/styles/` (§3.5). Pages keep only
  their own layout and reach sizes,
  spacing, radii, shadows and families through the tokens of §3.3 and §3.4.
  Hairline offsets (`1px`, odd pixel nudges) and the geometry of the chart
  canvases and of print, which Rust computes or paper fixes, stay literal.
- Removing a component or state also removes its CSS selectors, translations,
  tests, and obsolete API calls.
- A control that writes is drawn only for a viewer who may use it
  ([Authorization §11](authorization.md#11-user-interface), Read-only
  views). The layout reads what the viewer may do with the tree on screen
  once per page — the tree read's `viewer_access`, served from the cache
  the page shares — and provides it to every component
  (`permissions::use_tree_permissions`, `use_can`, `IfCan`); no component
  asks the server itself. A menu whose every entry is withheld loses its ⋮
  trigger and its shortcuts; a section or page offering nothing to the
  viewer leaves the navigation, and a page reserved to a permission
  answers its typed address with the forbidden page
  (`permissions::RequirePermission`). The desktop and the web build without
  authentication hold the local owner's permissions at once and draw what
  they always drew, and so does the web build until the server says it
  signs users in; then nothing editable is drawn until the viewer's access
  is known. The server checks every operation regardless.
- A person the server sends as a placeholder ([Privacy §5](privacy.md#5-what-a-redacted-viewer-sees),
  [Authorization §6.5](authorization.md#65-access-scopes)) is named and
  opened by one rule (`placeholder`), which every view asks from the data it
  loaded — pedigree nodes and members, page bundles, kinship rows: a
  relative outside the viewer's share (`not_shared`) reads *Not shared* and
  is never linked, chosen as a chart's focus or offered a menu; a person
  hidden by the privacy rules (`private`) reads its initials when the server
  sent them, else *Private*, and keeps the navigation the tree allows.

## 2. Shared page layout

The application has two top-level bars:

1. `app-nav`: the branding navbar, displayed on the homepage and the
   application settings.
2. `td-topbar`: the contextual breadcrumb and actions on every other page,
   and under the navbar on the application settings.

The first of them carries the back and forward buttons ([§2.4](#24-back-and-forward)).

Non-pedigree pages use `sub-page` with a scrollable `sub-page-content` area,
centered at `max-width: 1200px` with `24px` padding. The pedigree owns its
canvas layout and side panels. The homepage uses the same reading width without
the contextual topbar.

### 2.1 Navbar

- Compact, approximately 48px high, full width, in normal document flow.
- Background: `var(--nav-bg)` with `backdrop-filter: blur(12px)`.
- Bottom border: `1px solid var(--border)`.
- The back and forward buttons ([§2.4](#24-back-and-forward)), then the
  OxidGene logo linking to `/`, lead it.
- In the web build's `oidc` mode its right zone holds **Sign in** for a
  visitor, or the signed-in user's avatar ([§4.19](#419-useravatar)) opening
  the account menu: their name and email, **Settings** (the [App Settings](ui-app-settings.md)
  page, its account sections included), **Sign out**
  ([Authentication §10](authentication.md#10-user-interface)). The desktop and
  the web build's `none` mode render no right zone at all.
- Before the avatar, the signed-in user's notification bell
  (`components/notification_bell.rs`, [Messaging §2.2](messaging.md#22-delivery-in-the-application)):
  the shared menu trigger ([§4.8](#48-contextmenu)) drawing a bell with a red
  badge of the unread count (`99+` past 99), named *Notifications, unread: N*;
  its panel lists the latest ten notifications, newest first, the unread in
  bold, each with its time, opening what it is about — the tree, or the
  tree's settings for an accepted invitation and a member who left, the home
  page for a tree no longer shared — and marking it read; **Mark all as
  read** heads it while any is unread, and *No notifications yet.* stands for
  an empty list. The long poll keeps it current while the page is shown
  ([Messaging §6](messaging.md#6-delivery-without-polling)).
- Future global navigation controls, such as the messages icon, must not be
  documented as current behavior until implemented.

### 2.2 Contextual topbar

- Compact, approximately 40px high, full width, `10px 16px` padding.
- Transparent background and `1px solid var(--border)` bottom border.
- Left zone: the back and forward buttons on a page without the navbar
  ([§2.4](#24-back-and-forward)), home logo, linked tree name, separator,
  localized current page.
- Right zone: page-specific search or actions, then the print action
  ([§7](#7-printing)) on every page that prints.

| Page | Breadcrumb | Right zone |
|---|---|---|
| Tree | tree name / Tree | Person search |
| Settings | tree name / Settings | Empty |
| Dictionary | tree name / Dictionary | Page actions |
| Search | tree name / Search | Pre-filled person search and fit action |
| Person | tree name / person display name | Page actions |
| App settings | Home / Settings | Empty |
| Profile (web, `oidc`) | Home / Profile | Empty |

Breadcrumb links use `var(--text-secondary)`, switch to `var(--orange)` on
hover, and truncate from the oldest intermediate crumb on narrow screens.

### 2.3 Person search

Tree and search pages share two compact fields for family names and given
names, plus a search icon button. Either field may be used independently.
Submitting navigates to the search page and preserves both values. `/` focuses
the family-name field when focus is not already in an editable control.

### 2.4 Back and forward

The application keeps the reader's path through its pages as a browser does,
and offers it on every page: the desktop window has no browser around it.

- **Buttons.** A back and a forward button lead the page's first bar: the
  navbar where the page shows it, else the contextual topbar, before the
  logo. Each is an arrow icon button with a localized accessible name and a
  tooltip naming its shortcut and its list; one with nowhere to go is
  disabled. As a browser's, they have no ⋮ beside them: their list opens as
  below, and they are the one exception to the visible-trigger rule of
  [§4.8](#48-contextmenu). They do not print.
- **Several steps at once.** A long press (half a second) or a secondary
  click on either button, or **Down** while it has the focus, lists the pages
  that way, nearest first, on the shared contextual surface
  ([§4.8](#48-contextmenu)), which takes the focus on the nearest; choosing
  one goes there in one move, and **Escape** closes the list. Each page reads
  as its kind — its breadcrumb label, or *Home*, *Person*, *Couple* — then
  what it is about, as the page itself named it from the data it shows: the
  person a pedigree is drawn around or a profile shows, the couple, the person
  whose versions are compared, the dictionary tab and the entry whose usage is
  open, the search query, the tree on the pages about the tree as a whole.
  Nothing is fetched to name an entry: a page left before it loaded reads as
  its kind alone.
- **One history.** The reader's path is one model (`nav_history.rs`), kept in
  step with the router: a navigation adds a page and drops the pages ahead of
  the current one, a replacement rewrites the current page, and back, forward
  and a jump move within it. It holds the latest 50 pages, dropping the
  oldest. It stands in front of the history the router uses, the platform's,
  which still does the navigating.
- **Web.** The platform's history is the browser's, so the in-app buttons,
  the browser's buttons and history menu, Alt+Left and Alt+Right, and the
  mouse's back and forward buttons all move through the one browser stack.
  The application adds no shortcut of its own there — the browser's already
  moves, once — and its history follows the browser to the page it lands on,
  preferring the move it announced when the same page is found both ways. The
  browser tab keeps the titles and the place in them in its session storage,
  as it keeps its own history, so a reload finds them again. Signing out,
  or signing in again after a session ended, removes them.
- **Desktop.** The window's in-memory history does the navigating, and the
  application handles Alt+Left, Alt+Right and the mouse's back and forward
  buttons itself — except in a text field, list or editable area, where the
  keys keep their editing meaning.
- **What going back finds.** A history entry reopens its page as the reader
  left it, from two places. What the page is about, and the part of its view
  that makes it *this* page rather than another, is in its address: the
  pedigree names the person it is drawn around (`?person=`), and each person
  the reader makes its focus is a page of its own, so going back returns to
  the person before ([Tree View §1](ui-genealogy-tree.md#1-general-structure));
  a search names its criteria, order, view and page
  ([Search Results §1.1](ui-search-results.md#11-the-address-of-a-search));
  the Tools, Statistics and Dictionary pages name their tab, as a path
  segment (`/tools/duplicates`, `/statistics/places`, `/dictionary/sources`),
  so that a reload, a bookmark, a pasted link and Back and Forward restore
  them, on the desktop as on the web. A page rewrites its address as the
  reader changes what the address holds, **replacing** the entry for a
  refinement (a filter, an order, a page) and **adding** one for a new
  subject (another search, another tab), so that Back leaves a refinement
  with the page and steps back through subjects. What an address cannot hold
  without becoming unreadable — the open rows, the letter and quick filters
  of a list, the Dictionary's drill-down, where the page was scrolled — is
  kept with the page's history entry, as a browser keeps a page's state, and
  taken up again when the reader comes back to that entry, while a page opened
  anew starts from its defaults. A page that stays open while the history
  moves on, as the pedigree does from person to person, keeps its view in each
  entry it shows. The [Dictionary](ui-dictionary.md#4-tabs) keeps the rest of
  its view this way. That part is held in memory, and a reload of the web page
  forgets it.

## 3. Design tokens

### 3.1 Themes

A theme sets the colours and, through a few presets, the typefaces, the
corner radii, the elevation and the density. Component geometry — the
structure of each page, its columns and fixed dimensions — is the same under
every theme: a theme changes how the application looks, not how it is
organized. Switching to a theme of another density does reflow text and
spacing.

Themes are JSON documents. The shipped set is whatever
`assets/themes/` holds, listed in the order
`BUILTIN_SOURCES` declares; `light` comes first and is the only complete one,
and every other theme resolves from an earlier entry. The default theme is
`myheritage` (`DEFAULT_THEME_ID`), which need not be first. Adding or removing one
is a matter of a file and a line, and is not tracked here.

A theme whose name is an ordinary interface word — `Light`, `Dark` — is
translated through `app_settings.theme_<id>`. Any other name, shipped or
written by a user, is shown verbatim in every language: a theme named after a
place, a product or a site has no translation.

Users may add their own themes, which appear in the app-settings picker
alongside the shipped ones. The
selected theme is emitted as a `:root { … }` block ahead of the stylesheet, so
every `var(--token)` in the CSS resolves against it. There is no `:root.dark`
selector and no `prefers-color-scheme` branch: `myheritage` is the default and
the only way to change it is to choose another theme.

The choice is stored as the theme's id in `localStorage('oxidgene-theme')`.
A reader with no stored choice gets `myheritage`; a stored choice is kept. An
id that no longer resolves resets the selected and stored value to
`myheritage`.

#### File format

```json
{
  "id": "sepia",
  "name": "Sepia",
  "base": "light",
  "colors": { "orange": "#8a5a2b", "bg-deep": "#f6f0e4" },
  "style": { "heading_font": "serif", "corners": "round" }
}
```

| Field | Rule |
|---|---|
| `id` | Lowercase letters, digits and `-`. Must not be a built-in id. |
| `name` | Shown in the picker, verbatim unless a translation key exists. |
| `base` | Optional. Id of a built-in theme to inherit from. |
| `colors` | Token name (without `--`) to colour. Unknown names are rejected. |
| `style` | Optional. Any of the presets below; the others come from `base`, or the defaults without one. Unknown properties and values are rejected. |

| Style property | Presets (default first) | Sets |
|---|---|---|
| `body_font` | `lato`, `cinzel`, `system`, `serif`, `mono` | `--font-sans` |
| `heading_font` | `cinzel`, `lato`, `system`, `serif`, `mono` | `--font-heading` |
| `corners` | `soft` (3/4/8/12px), `square` (0/2/3/4px), `round` (6/10/14/20px) | `--radius-xs`, `--radius-sm`, `--radius`, `--radius-lg` |
| `elevation` | `soft`, `flat` (borders, overlays only), `raised` | `--shadow-sm`, `--shadow-md`, `--shadow-lg` |
| `density` | `regular` (2px unit, text ×1), `compact` (1.75px, ×0.95), `airy` (2.3px, ×1.05) | `--space-unit`, `--text-scale` |

`lato` and `cinzel` are the bundled faces; `system`, `serif` and `mono` name
the platform's own interface, book and monospace fonts, so no theme makes the
application fetch a font. The shipped themes each choose presets that suit
the site or palette they are named after; `light`, the base of the others,
keeps every default.

Without `base`, every token in §3.2 must be given. With it, only the
differences need listing — which is how `dark` is written, and what keeps an
existing theme working when a token is added.

The twelve tag colours (`tag-0` to `tag-11`) are the
exception to the first rule. A theme with a `base` takes its base's set. A
theme without one that gives none of them takes the default set, which reads
on a light card and page; a tag colour it does give replaces the default of
its own slot, and the other slots keep the default.

Colour values are hexadecimal only: `#rgb`, `#rgba`, `#rrggbb` or
`#rrggbbaa`, and style values are preset names only. A theme file is user
input that ends up inside a `<style>` element, so CSS functions, named
colours, free lengths and anything else are refused rather than passed
through.

Custom themes live in `<config directory>/themes/*.json` and are read by the
desktop application; see
[App Settings](ui-app-settings.md#custom-themes). A file that fails to load is
reported in settings by name with the reason.

#### Deriving rather than adding a token

Tints of a token — a hover wash, a focus halo, a shadow — belong in the
stylesheet as `color-mix(in srgb, var(--token) N%, transparent)`, not in the
theme. A theme that had to enumerate every alpha of every accent would be
unwritable by hand, and a custom theme that set only `--orange` would still
show the stock orange everywhere else.

### 3.2 Colors

`light` and `dark` are the reference palettes below. Every other shipped theme
overrides these same tokens from one of them; their values live in their own
files rather than being repeated here.

Every warning drawn by the interface takes `--warning` and `--warning-text`, never the primary
accent: the inline notice boxes (`.warning-msg`, the Geneanet import's, the
homonym and dictionary warnings), a form hint that something was not applied,
the import findings' marks and the anomalies' warning severity.

| Token | Light | Dark | Purpose |
|---|---|---|---|
| `--bg-deep` | `#ffffff` | `#0d0f14` | Page background |
| `--bg-panel` | `#ede9e2` | `#111318` | Panels and topbars |
| `--bg-card` | `#ffffff` | `#16191f` | Cards and inputs |
| `--bg-card-hover` | `#f5f3ef` | `#1c2030` | Hovered cards |
| `--nav-surface` | `#f4f2ee` | `#0a0b0d` | Opaque colour behind the navbar |
| `--sel-bg` | `#e8e0d4` | `#192038` | Selection |
| `--border` | `#d4ccc0` | `#252d3d` | Borders and dividers |
| `--text-primary` | `#1e1a14` | `#ddd8cc` | Primary text |
| `--text-secondary` | `#5c5447` | `#7a8da8` | Secondary text |
| `--text-muted` | `#8c847a` | `#5a6879` | Hints, placeholder and disabled text |
| `--on-accent` | `#ffffff` | `#ffffff` | Text drawn on an accent fill |
| `--orange` | `#e07820` | `#e07820` | Primary actions and focus |
| `--orange-light` | `#f5a03a` | `#f5a03a` | Primary hover |
| `--green` | `#4ea832` | `#4ea832` | Birth and success |
| `--green-light` | `#7ec45f` | `#7ec45f` | Text on a green wash |
| `--green-accent` | `#57a63a` | `#57a63a` | Green fills and washes |
| `--blue` | `#4a90d9` | `#4a90d9` | Death and information |
| `--pink` | `#c4587a` | `#c4587a` | Female indicator |
| `--red` | `#e05555` | `#e05555` | Destructive hover and emphasis |
| `--danger` | `#e05252` | `#e05252` | Destructive fills |
| `--danger-text` | `#ca2323` | `#f87171` | Destructive text |
| `--warning` | `#d49a1a` | `#d49a1a` | Warning borders and washes: the toast's edge, the notice boxes, the anomaly severity |
| `--warning-text` | `#8a5b00` | `#f2c14e` | Warning text and glyphs, at 4.5:1 on the page, panel and card surfaces |
| `--connector` | `#a0937f` | `#2e4a6a` | Pedigree connectors |
| `--shadow` | `#000000` | `#000000` | Base shadow colour |
| `--shadow-weak` | `#00000014` | `#00000059` | Resting elevation |
| `--shadow-strong` | `#0000001f` | `#0000008c` | Raised elevation |
| `--scrim` | `#000000` | `#000000` | Backdrops and overlays |
| `--page-glow-warm` | `#00000000` | `#e078200a` | Warm light leak on the page |
| `--page-glow-cool` | `#00000000` | `#5aab3c08` | Cool light leak on the page |
| `--media-bg` | `#0a0b0d` | `#0a0b0d` | Media viewer backdrop |
| `--media-panel` | `#060709` | `#060709` | Media viewer toolbars |
| `--media-frame` | `#e8dfc8` | `#e8dfc8` | Vignette frames and glyphs |
| `--media-caption` | `#e8e3d8` | `#e8e3d8` | Labels drawn over media |
| `--media-tint` | `#12161f` | `#12161f` | Wash inside a vignette frame |
| `--pn-bg` | `#efefef` | `#1e2330` | Pedigree card background |
| `--pn-root-bg` | `#006ac4` | `#006ac4` | Root card background |
| `--pn-spouse-bg` | `#ffffff` | `#252d3d` | Spouse card background |
| `--pn-border` | `#888888` | `#888888` | Pedigree card outline |
| `--pn-male-line` | `#00a6c0` | `#00a6c0` | Male gender rule |
| `--pn-female-line` | `#ff6699` | `#ff6699` | Female gender rule |
| `--pn-sosa` | `#95c417` | `#95c417` | Sosa badge |
| `--pn-sosa-root` | `#6da118` | `#6da118` | Sosa badge on the root card |
| `--pn-self` | `#006ac4` | `#006ac4` | Selected-person marker |
| `--pn-text` | `#111111` | `#e8dfc8` | Pedigree card text |
| `--pn-text-muted` | `#555555` | `#8596af` | Pedigree card dates |
| `--pn-hover-bg` | `#cfe3fa` | `#2b4364` | Hovered pedigree segment |

The pedigree chart themes ([Genealogy Tree](ui-genealogy-tree.md#9-themes))
are a separate choice that overrides `--pn-*` on the chart itself; they are
not part of the application theme.

Tokens derived in the stylesheet rather than set by a theme:

| Token | Derivation |
|---|---|
| `--nav-bg` | `--nav-surface` at 92% |
| `--shadow-sm` | `0 1px 3px var(--shadow-weak)` |
| `--shadow-md` | `0 4px 16px var(--shadow-strong)` |
| `--select-arrow` | Data URI of the select chevron, in `--text-secondary` |

The avatar colours are the one fixed palette of the stylesheet:
`--avatar-0-bg` to `--avatar-7-bg`, each with its text colour
`--avatar-N-fg`, declared in `styles/tokens/tokens.css` and the same under every theme,
so that a user's generated avatar ([§4.19](#419-useravatar)) has one colour
on every device and in every theme. Each pair keeps a contrast of at least
4.5:1, which a unit test of `components/user_avatar.rs` checks.

Two semantic aliases map generic component names to core tokens: `--white`
(`--on-accent`) and `--shadow-black` (`--shadow`). Every other rule reads the
core tokens directly; a page or component stylesheet never adds an alias of
its own, and no rule reads a token no theme or stylesheet defines.

### 3.3 Typography and sizing

| Token | Value | Usage |
|---|---|---|
| `--font-heading` | Theme preset, default Cinzel | Brand and headings |
| `--font-sans` | Theme preset, default Lato | Body, controls, and metadata |
| `--font-mono` | Platform monospace | Tokens, identifiers, code |
| `--text-N` | `N/100 rem × --text-scale` | Font sizes |
| `--space-N` | `N × --space-unit` (2px by default) | Padding, margins, gaps |
| `--radius-xs` … `--radius-lg` | Theme preset | Badges, controls, cards and modals, large panels |
| `--radius-pill` | `999px` | Pills and chips |
| `--sb` | `46px` | Tree icon sidebar |
| `--evw` | `275px`, then a ratio once resized | Tree events panel width |

Cinzel and Lato ship with the application: their Latin and Latin Extended
subsets live in `crates/oxidgene-ui/assets/fonts/` with their SIL Open Font
License texts, and `FONT_FACES` in `styles.rs` writes their
`@font-face` rules. The web build points them at the files, which `dx`
bundles under a name carrying their content hash (`/assets/{name}-dxh{hash}.woff2`,
kept a year, [Architecture §4.3](architecture.md#43-versioned-assets)), with
`font-display: swap`: text shows in the fallback face and takes the font when
it has arrived, and a page downloads a subset only when it uses a character in
its range. The desktop inlines the files as `data:` URLs, having no server to
ask. Neither build requests a font from a third party.

The type scale has fourteen steps, `--text-65` to `--text-300`: badge text
`--text-65`, small text `--text-70`, metadata `--text-80`, body `--text-85`,
card title `--text-95`, section heading `--text-110`, page title
`--text-130`, display sizes above. Spacing uses the even steps of the
2px unit — 4, 8, 12, 16, 20, 24, 32px at regular density — with
`--space-1` to `--space-32` named after their number of units. A theme's
density scales both together.

### 3.4 Elevation and interaction

- `--shadow-sm`: cards and dropdowns.
- `--shadow-md`: popovers, menus, and the navbar.
- `--shadow-lg`: modal dialogs and other overlays.
- Accent glows and focus rings mix the accent colour and are not elevation.
- Buttons use card background and border by default, orange focus/hover, solid
  accent for primary actions, and danger tokens for destructive actions.
- Text inputs, selects and textareas use card background and border, orange
  focus, red validation state, and `0.5` opacity while disabled.
- Every select is drawn by the page, never by the engine: one global rule
  drops its native appearance, gives it a text field's box and line, and paints
  the arrow in its right padding. Drawn natively, a select takes the
  engine's own metrics whatever its padding says, and the desktop's
  WebKitGTK made it markedly taller than the fields beside it. A rule
  restyling one select sets `background-color`, never the `background`
  shorthand that erases the arrow, and keeps the arrow's room on the right;
  the select guard checks both ([Development §2.8](development.md#28-guards)).
- Checkboxes and radios are excluded from that styling and are sized once,
  centrally, with the orange accent colour. They keep their native appearance:
  a control given a text field's full width, padding, border and background
  renders as a large empty box beside a squeezed label. A row that reserves a
  column for one sets only its own layout, never the control's size.
- Cards may lift by 2px on hover only where motion does not move adjacent
  controls or impair repeated use.
- Gender cannot be communicated by color alone. Male uses blue, female pink,
  and unknown muted gray only as secondary cues.

### 3.5 The stylesheet

The application's CSS is files, `crates/oxidgene-ui/styles/`, never a string
in Rust. Its organisation is the one rule for where a style goes:

| Layer (directory) | Holds |
|---|---|
| `tokens/` | The `:root` scales derived from the theme (spacing, type, component dimensions, avatar colours): no rule styles an element |
| `base/` | What every page assumes: the reset, `html` and `body`, the page shells, the scrollbar, reduced motion |
| `components/` | One file per component, named after the Rust module that draws it (`import_modal.css`); `shared/` holds the building blocks the others restyle — the text fields (`controls.css`), `buttons.css`, `forms.css`, `modal.css`, `context_menu.css`, `pager.css`, `search_person.css` — and comes first |
| `pages/` | One file per page; a page's sections, which are not routes, are in their page's file |
| `print/` | The paper |

`styles/layers.css` declares them, in this order, as `@layer tokens, base,
components, pages, print;`, and each file is one `@layer {directory} { … }`
block, which the build checks. A rule in a later layer beats one in an earlier
layer whatever their selectors' specificity, so a page restyles a component
without matching its specificity, and the paper restyles both; within a layer
the later rule wins at equal specificity, and the files are concatenated with
a layer's subdirectories first, then by name, so a rule meant to override
another of the same layer sits in a file that follows it or has the
specificity to win: a specialised component's rule over a building block's goes
in a file outside `shared/`. A rule written for one page that must lose to a
component's more specific rule (`.kin-person` under `.search-person-result.male`)
sits with that component, not in the page's layer. Classes are named
after the component or page that draws them (`dict-`, `stats-`, `pf-`).

The build script (`build.rs`) concatenates the files in that order into one
stylesheet. The browser build serves it as one hashed, immutable asset,
`/assets/oxidgene-dxh{hash}.css`
([Architecture §4.3](architecture.md#43-versioned-assets)), which `dx` links
from the page's head at build time, so the first paint is already styled. The
desktop embeds it in the binary and the application shell draws it as one
`<style>` the first time it renders. What cannot be a file stays small and
dynamic, and unlayered, so it outranks every layered rule: the theme's palette
(only custom properties, which no layer declares again), the print palette,
and the `@font-face` rules, whose addresses depend on the build
(`styles.rs`). The desktop's archive window embeds `spinner.css` on its own.

Four kinds of declaration stay `!important`: a reader's reduced motion
(`base/reduced_motion.css`), which must beat every duration whatever its
selector; the paper (`print/print.css`), which must beat the inline styles the
charts set and hides what a sheet does not print; three declarations of
`.btn-danger-outline`, which a more specific `.btn-outline:hover` would
otherwise repaint; and the pedigree's hover fill and the active sidebar
button, which override rules of their own layer. In a layer, `!important`
reverses the layers' order, so a new one is a decision, not a habit.

Two guards read the files: *Dead CSS* (every class a rule styles is a token
of a string literal of the UI's code, every `var(--x)` is defined) and
*Select styling* ([Development §2.8](development.md#28-guards)).

## 4. Shared components

All component text properties receive localized strings or translation keys.
Callers do not embed user-visible literals.

### 4.1 ConfirmDialog

A focused modal for destructive or irreversible actions. It contains a title,
explanation, cancel action, and explicit confirm action. Danger mode uses
`var(--danger)`. It is drawn in the shared `Modal` ([§4.13](#413-modal)):
`Escape` and backdrop press cancel unless an operation is already running.

### 4.2 PersonPicker

The one picker of a person (`components/person_picker.rs`), used by the
[settings](ui-settings.md)' SOSA root and *Who am I?* cards and by the two
ends of the [kinship](ui-kinship.md) page. It displays the selected person
with the same canonical summary as each person-search result: profile photo
or sex-specific placeholder portrait, surname and given names, birth and death
years, and birth place when known — the caller passes that row, a plain
summary or a link to the profile. The row and its buttons sit in one frame;
below 768px the buttons move under the row. **Change** opens the shared
person search in its place, and cancelling it keeps the current person;
**Clear** is offered only when the field is optional, and an optional field
with nobody chosen says so beside a choose button. A required field with
nobody chosen opens on the search. It receives `tree_id`, the selected row,
the labels, and an `EventHandler<Option<Uuid>>` (`None` on clear).

Portrait maps used by the pedigree, person profile, search results, person
picker, and settings load their display-ready images in one bounded API
operation. These surfaces must not issue one thumbnail or vignette request per
person. Sets larger than the API limit are split into as many bounded batches
as necessary. A person profile requests only the person it renders;
single-image endpoints are reserved for media workflows that display one
selected asset. A portrait drawn at most 66 pixels wide — a pedigree card,
the events panel, a result row, a picker, an attachment's square — is asked
for at card size ([API](api.md), Image sources); the person and couple
headers, larger, draw the thumbnail.

### 4.3 DateInput

Edits partial dates, calendar, qualifier, and an optional second bound. It
supports exact, about, calculated, estimated, perhaps, before, after, or,
between, and age-derived input. Changing calendars converts representable dates
rather than relabeling values. Invalid or unrepresentable input remains visible
with a localized inline error. The entry options
([App Settings §9](ui-app-settings.md#9-section-entry-options)) set the order of
the day, month and year fields, their separators, whether a Gregorian or
Julian month is typed or picked by name, and the calendar an empty field
starts in.

Display formatting uses the shared date formatter; year-only surfaces use
`qualified_year()` so precision is not discarded. The formatter writes in the
date style chosen on the device — its format, « circa », display calendar
and lifespan symbols ([App Settings §8](ui-app-settings.md#8-section-date-display))
— which the interface's translation helper carries beside the language, so no
page formats a date on its own. The formatter:

- reads a GEDCOM date as day, month, year, the year being its number of four
  digits or more, else its last number, so a short year after a month reads
  as a year (« BRUM 8 », « COMP 7 », a Julian « MAR 850 »);
- writes a Republican year in Roman numerals, as the calendar's own records
  do: « an VII », « 18 brumaire an VIII »;
- follows a date written in another calendar than the tree's display
  calendar (Gregorian by default) by its equivalent there, in parentheses:
  the day (« 15 mars 1582 (25 mars 1582) »), or, for a year or a month alone,
  the span it covers (« an VII (entre 22 sept. 1798 et 22 sept. 1799) »). A
  date already in that calendar, a range, a free-text phrase and a month the
  year lacks (Adar II in a common Hebrew year) carry none.

A sentence that reports a date joins it the way its precision allows: « le »
and the day for a full date (« Né le 8 déc. 1776 »), « en » for a year or a
month alone (« Marié en an VII »), and nothing but the date for a qualified
one, whose own word leads it (« Né vers 1776 », « entre 1800 et 1810 ») — in
each interface language its own way (`date.in`).

### 4.4 Fields with suggestions

Every free-text field that suggests values is drawn by the one shared
`SuggestInput` (`components/suggest_input.rs`). Suggestions are helpful,
never restrictive: free text is always accepted.

- **List.** The list opens under the field while it has the focus and there
  is something to suggest. Each row reads a name, then muted details. It
  scrolls past half the window's height. Arrow keys move through the list,
  keeping the highlighted row in view, Enter picks, Escape closes it.
- **Matching.** A value is suggested when one of its words starts with the
  typed text, ignoring case, accents and punctuation; ligatures and letters
  such as `ł` or `ß` read as their plain spelling (`l`, `ss`). The place field
  matches the tree's places in the interface and the dictionaries are
  matched on the server, both with the one folding of
  [Cross-cutting Rules §3.6](cross-cutting.md). The backend is asked
  after a 300 ms pause, and only about what the user typed: a form opening
  on a filled field asks for nothing.
- **Layout.** The list opens in place under the field, not as a
  context-menu layer: these fields live in dialogs, which sit above those
  layers.
- **Setting.** A tree whose [Entry suggestions](ui-settings.md) are off
  suggests nothing, and its fields ask the backend for nothing.

#### Place fields

Every place field is the shared `PlaceInput` (`components/place_input.rs`):
event places in the person and couple forms, and document and media places.

- **Suggestions.** One list, with no groups: the tree's places with a word
  starting with the text come first, most used first (the `places` value
  suggestions, asked of the server: no form reads the tree's whole place
  list); from three characters, the built-in
  [place dictionary](place-dictionary.md) follows, best match first. Every
  row reads alike: the place's name, then the rest of its label (code,
  département or county, region, country), and for the dictionary the year
  a former commune or name ended. Every filing of a place is offered, today's
  and former ones (a region before 2016, a former département name); a
  dictionary label the tree already holds is offered once, as the tree's
  place.
- **Picking.** Picking a tree place or a dictionary place fills in its name
  or label. A field opened on a record's place shows that place's name — the
  form reads the names of the places its record sits on, by id — and editing
  the text drops that link.
- **Saving.** Nothing is written while the form is open. On save, a linked
  place is used as is; text becomes the tree's place of the same name,
  trimmed and ignoring case, which the server finds (`GET /places?name=`),
  and that place is created when the tree has none. A place created from a
  dictionary label takes the dictionary's coordinates. A typed source title
  is resolved the same way (`GET /sources?title=`).

#### Name, occupation and source fields

The shared `ValueInput` suggests what a field holds across the tree, from
the [value suggestions](api.md) endpoint:

| Field | Suggests |
|---|---|
| Surnames: birth name, a name's surname, a surname information | The tree's surnames |
| Given names: birth given names, a name's given names, a given-name information | The tree's given names, then the given-name sheets' names |
| Occupations: a profession, an occupation event's description | The tree's occupations, then the occupation sheets' terms |
| Sources of the person, of an event, of a union event | The tree's source titles, up to 50: titles often share a long head, so the list shows as many as the API returns |

- **Rows.** A row reads the value, its count and the sheet badge, spaced
  apart, the badge at the right edge. The tree's values come first, those starting with the text, then
  the most used, each with the number of persons carrying it (citations for
  a source). The terms of the [reference sheets](api.md)
  follow, in any language's spelling, the interface language's first. A
  row a sheet explains, from the tree or not, carries an `info` badge.
- **Given names** are completed word by word: in `Jean Ma`, the list
  suggests for `Ma`, and picking replaces that word only.
- **Picking** fills in the value as the tree or the sheet writes it, never a
  sheet's label: an occupation is entered as the record names it. A surname
  field writing in capitals — while the automatic uppercase for
  surnames is on — capitalizes what it picks, and lists each spelling once.
- **Search filters.** The surname, given-name and occupation criteria of
  [Search Results](ui-search-results.md), the relatives' included, use the
  same field but list only the tree's values: a term no record carries
  would find nobody.
- **Topbar search.** The [tree view](ui-genealogy-tree.md) search fields
  list the same surnames and given names, the tree's only, as the first level
  of their suggestion panel, above the matching persons. Each counts only the
  persons the other field also finds, so a count is what the search would
  then find. The panel is a fixed overlay, since the topbar clips its
  overflow, but its name rows are drawn and picked as here.

Canonical display is comma-separated from the most specific to the least
specific unit, ending with the country, but the number of levels varies by
country. Documentation examples use placeholders rather than real addresses or
archive locations.

### 4.5 MediaInput, MediaGallery, and DocumentForm

The canonical upload cell accepts clicks and drag-and-drop and reports
per-file progress. Files are processed through the same upload API regardless
of entry point. It also has a deferred mode in which it uploads nothing and
hands the chosen `(file name, bytes)` pairs to its caller; that mode exists for
`DocumentForm`, which has no document to hang pages off until the user saves.
The canonical gallery owns tiles, viewer opening, edit actions, document
paging, portraits, and context menus. Pages do not implement alternate media
grids. A listing of documents that are nobody's gallery — the
[Dictionary](ui-dictionary.md)'s Media tab — uses the same module's library
grid: the same tiles, bundle and viewer, the tiles read-only, with tag badges
([§4.18](#418-tags-picker-and-badges)) and optional footnote lines under the caption. With no attachment to spare, the viewer's
delete there only ever removes a document nothing references.

The initial grid loads tile thumbnails, the first four document-page previews
— a generated thumbnail, or for a remote page its thumbnail address when its
server serves one (`thumbnail_url`) and its own image URL otherwise —
vignette crops, and
linked event ids through one bounded gallery bundle. It
must not mount one image, page-list, or reverse-link resource per tile. Larger
sets are split into as many batches of 1,024 identifiers as necessary. The
viewer, wherever it opens — a gallery, the library grid, a crop's tile or its
own address — reads everything it draws for the page shown from one viewer
bundle ([API Contract](api.md#media)): the document and its pages, the
document's note and the page's transcript, its place, the attachments of both
with the names, spouses, portraits and sexes they need, the regions on the
page and their pictures' sources. Its pictures — the page's thumbnail beside
each attachment, the regions' crops, and the portraits standing in for a page
that cannot be drawn — and the page's file are then drawn from their
versioned addresses. Turning the page asks for that page's bundle, which the client keeps
like any read until the tree is written to; while it loads, the document's
facts stay and the page's own appear with it, never the previous page's. An
editor panel may use an individual endpoint after the user opens one asset;
a document's page list in its editor draws every page's thumbnail from the
pages it lists.

Every held picture is drawn from its versioned address
([Architecture §4.3](architecture.md#43-versioned-assets)) — the API's on
the web, the shell's own origin on the desktop — which the engine fetches
once, keeps immutable and draws again without asking: a page visited again,
in the same session or after a reload, sends no request for a picture it
drew before. A picture that changes is a new address, drawn at once. The
client keeps no picture of its own.

A tile draws its document's page previews when there are any, its own
thumbnail when the tile is a stored page, and the address when it is a remote
image — its thumbnail address when it has one, here and in the page lists of
the editors, so a tile of an archive's view loads a few kilobytes rather than
the full view; only a tile with none of those falls back to a labelled file
icon. A
tile whose file is somebody else's — the document's page, or the tile itself —
carries the remote badge. Drawing a picture and being offered as a portrait
are two tests. A PDF draws the scan its first page paints when the server took
a thumbnail of it, like any page, but it is never a portrait: the gallery
bundle's `portrayable` says whether a document's pages are all PDFs, and a page
tile's own MIME type decides for it. A tile is offered as a portrait when it
draws a picture and is portrayable — a document with a photograph beside its
PDF is, and choosing it resolves to the photograph — and otherwise the action
is withheld rather than accepted and refused.

A tile with no other picture whose bundle names a `pdf_page` — a PDF we hold
that the server could not take a thumbnail of, typically one of text — draws
that PDF's first page itself with pdf.js (see the PDF viewer below), once the
tile comes within 200 pixels of the viewport, two at a time, for files up to
32 MiB. The labelled icon shows until it is drawn and stays when it cannot be.
The picture is a `blob:` image kept per page for the session: nothing is
uploaded or stored, and it is a display convenience only — it makes the tile
no more a portrait, and the square beside an attachment never uses it.

The square beside an attachment in the viewer follows the thumbnail test. A medium that
cannot be drawn is replaced there by the person's portrait when they have one,
else by the silhouette of their sex, and a couple by the unknown-sex silhouette;
the portrait is the one the person page shows. See
[Person Profile](ui-person-profile.md).

A remote page whose MIME type nobody could establish counts as a remote image
everywhere a picture is drawn: the tile, the document mosaic, the page list,
the square beside each attachment, and the viewer. Such a page has an address
with no extension — a CDN naming its file `AF2bZy…=s64-c-mo` — and since we
never fetch it there is no second guess to make: the browser is the only reader
able to identify the bytes, so it is given the chance. When it refuses, the
viewer replaces the picture with the fallback panel, saying that nothing
declares what the file is and that the browser could not display it, and
offering the same action the footer carries. Turning the page tries afresh: the
refusal is remembered per page, not for the document. A portrait drawn from a
remote address falls back to the silhouette on the same refusal, on every
surface that draws one — pedigree card, search result, person header — rather
than to a broken-image glyph, and shows it too while that address is not
loaded ([Remote pictures](#remote-pictures)).

A remote page is offered as a link to its own address, opened in a new tab,
never as a download button: the bytes are somebody else's, fetching them from
here would make us a proxy for their bandwidth, and whether the transfer is
even allowed is their CORS policy's decision rather than ours. The whole
document still downloads as one archive, where such a page travels as a `.url`
shortcut — see [API](api.md).

Every viewer action, identification included, is available over a page held only
as a remote URL. The server cannot cut a region out of such a page — cutting
means re-decoding our own copy — so it sends the whole picture with the
rectangle to take out of it and the client does the cutting, in one shared
component used by every portrait and crop: an `svg` whose `viewBox` is the
rectangle and whose `preserveAspectRatio` is `xMidYMid slice`, which frames the
region exactly as `object-fit: cover` frames an image. CSS that sizes a portrait
therefore has to reach both elements — `.thing img, .thing svg` — since which
one is drawn depends on where the pixels are.

Cutting needs the picture's pixel size, and nothing here has ever opened that
file: the cropper measures it in the browser and records it on the page the
first time somebody identifies a person there. Until then a region of that page
has no scale to be cut at, and the whole picture is shown, marked as a region by
the crop badge.

The viewer draws a picture on one shared stage (`components/media_stage.rs`):
fitted to the space, zoomed by the wheel and its controls, dragged when it
overflows — by one finger or the mouse — and pinched by two fingers about
their midpoint, which the picture also follows (the shared gesture of
[§6.5](#65-continuous-events); the stage owns its touches, `touch-action:
none`), with the caller's overlays — identified regions — over it in
percentages of the picture. Moving to another page starts it fitted again.
A JPEG XL page is drawn like any other: the engine is sent the original
where it decodes JPEG XL and the same picture re-encoded where it does not,
at the same address ([Architecture §4.4](architecture.md#44-jpeg-xl)); the
overlays and the cropper measure it in its stored size, so neither depends
on which it received.
Archive registers are shown by the archives' own portals
([Archive Portals §6](archives.md#6-display)), not here.

A stored PDF opens instead in the **PDF viewer** (`components/pdf_viewer.rs`),
built on the viewer components of Mozilla's pdf.js (`PDFViewer`, `EventBus`,
`PDFLinkService`, `PDFFindController`), never on its full viewer application.
Its pages scroll one under the other; their text can be selected, copied and
searched; a link within the document moves to its target and a link out of it
opens apart from the application (on the desktop, in the system's browser);
zooming redraws the pages rather than magnifying a bitmap. Its control row is
the stage's (`ZoomControls`, one component for both): **Zoom in**, **Fit** —
the page width, which it also opens at and keeps when the window is resized —
and **Zoom out**, from 25 % to 1000 % of the actual size in the stage's steps;
then the page most in view out of the page count, between the previous and
next page; then a search field, whose Enter and Shift+Enter and the two
buttons beside it step to the next and previous match, with the match shown
out of their count, or that there is none. Every label, and the name each page
gives assistive technology, goes through the interface's translations. The
library, its worker, its stylesheet and its JPEG 2000 and JBIG2 decoders load
on first use from `/pdfjs/{release}/` on the application's own origin — the web bundle's
static files, the desktop's own handler — never with the page and never from
the network. They run no script of the document, render no XFA form and
evaluate no code built from the file. The file reaches pdf.js as
[Cross-cutting §7.1](cross-cutting.md#71-backend-exposure-before-authentication)
requires: on the desktop as the shell's own path, fetched whole; on the web as
bytes fetched through the typed client and handed over in chunks. A PDF
pdf.js cannot open keeps the fallback panel, saying so and offering the
download; so do a PDF held only as somebody else's address, which is never
fetched, and every format neither the stage nor a player draws. Identification
and cropping are not offered on a PDF.

The viewer and the edit panel describe the **page** on screen, not the document
above it: its format, dimensions, size, and whether the file is stored, remote,
or held by nobody. A remote page whose address is loaded is rendered from
its URL exactly as a stored one is rendered from our copy, and the panel's
URL field edits that page's address. Only a row that names a file offers
the field; a document names none.

#### Remote pictures

A picture held only as an address is loaded when
[Cross-cutting §7.2](cross-cutting.md#72-remote-media) says so, and one
decision serves every surface. `components/remote_media.rs` holds the gate
(`RemoteGate::picture`), the placeholder (`RemotePlaceholder`) and the
plain picture that asks the gate (`GatedImage`); the shared portrait and
crop components (`components/cropped_image.rs`) ask it too; the viewer's
stage, its video and audio players and the cropper are handed the address
the gate let through. No other element of the interface draws an address.

Where the address is not loaded:

| Surface | What is drawn |
|---|---|
| A gallery or library tile: a remote page, a document whose previews include one, a region of one | In the picture's place, the host's name, **Load** and, for whom may edit the tree, **Always**. One placeholder for the tile, not one per page of its mosaic; in the compact grid of an event's evidence the mark alone, the whole tile loading |
| The viewer's stage and players, and the cropper | The same, larger, with a line saying that loading tells that site that the reader is looking at the picture, and when |
| A page of a document's page list, in the viewer and in `DocumentForm` | A small control that loads, named after the host |
| The square beside an attachment | A mark saying that a picture is not loaded, naming the host |
| A portrait: pedigree card, events panel, search result, person header, picker, kinship path, merge | The silhouette of the person's sex, as for a picture the browser refuses: a card has no room for a control |

**Load** loads every picture of that host in the tree, for this reader,
until the window closes or reloads. **Always** adds the host to the tree's
list, for every reader, and says so in a toast ([§4.21](#421-toasts)). A
click or a key on either stays in the placeholder and does not open the
tile. An address that is never loaded — a private or local one — shows the
mark and says why, with no control. The remote badge, the link to the
original address and every other action stay as they are: only the request
waits.

An address the reader gives themselves is loaded at once: the pages of a
`DocumentForm`, typed or prefilled from an archive's portal, and the
address typed in a page's edit panel, whose hosts the server trusts when
the write is saved. The home page judges each card's portraits by that
card's tree.

#### Adding a document

There is exactly one way to add media, because there is one kind of thing to
add. A single photograph and a forty-page notarial act are the same record: a
document row that describes it and page rows that hold the files. An editable
gallery therefore ends in one **Add a document** cell, never in a separate
quick-upload cell beside a multi-page one — the second would be the first with
its fields withheld, which is how a photograph ends up with no date, no place,
and no kind while the register beside it has all three.

That cell opens `DocumentForm`: the document's own fields — title, description,
kind of record, physical medium, privacy, date, place, note, and the
events it documents — followed by the page list, which sits last, immediately
above Save. The fields describe the document; the pages are the document, and
assembling them is the last thing done before committing.

A page is either a file or an address somebody else serves, and the two may be
mixed in one document. Both are added the same way, from two cells at the end of
the page grid: the shared upload cell, and a link cell drawn identically that
opens an address field when clicked. An address stays editable afterwards: a
remote page's row holds a `MenuButton` (§4.8) whose single entry, *Change this
address*, reopens that field, because a mistyped URL is found after it has been
added far more often than while it is being typed. Pages may be reordered and
removed before saving.

A caller that has already assembled a document opens the same form
prefilled rather than a form of its own: attaching an archive's cited views
— from the desktop's archive window or beside the cited source on the web,
an offer disabled for now
([Archive Portals §6.3–6.4](archives.md#64-attaching-and-cropping)) —
fills the title, description, kind of record, medium, the event checked, the
source the document is linked to, and one remote page per view, each with its
pixel size and thumbnail address. For such a register the page list also
offers the previous and the next view, each resolved on its click, and the
title and description follow the views until the reader writes them.

Nothing is written until the user saves. Cancelling issues no request, so
closing the form cannot leave an unnamed empty document attached to somebody.
Saving creates the document, writes its pages in list order, applies the
metadata, note, and event links, and attaches the document to its owner
last. A failure at any step after creation purges the document — which takes
its pages, notes, and links with it — so the gallery never shows a
half-written record. Save is refused while the page list is empty.

Every editable gallery is this same one. Person forms and couple forms both
render it as a **Media** section at the bottom of the form body, above the
delete action; a couple's papers are the same kind of thing as a person's, and
reaching them through a separate header button made them look like a different
feature. Person profiles, which have no form, open `DocumentForm` directly from
the compact `+` action beside **Media**. Event editors embed the gallery scoped
to the event rather than rendering controls of their own.

The shared viewer uses the app's sans-serif body typography throughout its
compact facts column, with readable secondary labels rather than monospace
metadata. Relation pagination uses one horizontal row below a bounded
five-item list, not tiny vertical scroll arrows: the shared `Pager`
([§4.12](#412-pager)), as every list has it. Short lists do not reserve five
empty rows.

One download control serves every media kind and document ZIPs. Media and GEDZIP
exports share a transfer implementation behind the typed client. On desktop,
response chunks are written to a temporary file alongside the chosen destination;
the destination is replaced only after a successful transfer. Failures and
cancellation discard temporary data and preserve any existing destination.

On the web, the save picker is opened during the initiating click, before any
network awaits. Browsers supporting `showSaveFilePicker` pipe the response stream
to the selected file with backpressure. Other browsers use `Response.blob()` and
a local blob URL; this fallback still buffers the complete download in the
browser and is not a bounded-memory path for large archives. Neither path
copies file contents into WASM or serializes them as numeric JSON arrays. The
typed client's browser transport uses Fetch internally; backend URLs never
become navigation targets. Picker cancellation does not fetch a file. Errors
are localized, and success is reported only after the transfer completes.

Download availability is independent of preview
success. File/page and all-pages ZIP labels are distinct, and the footer wraps
within narrow viewports. The detailed viewer contract is in
[Person Profile, Media Gallery](ui-person-profile.md#7-media-gallery).

### 4.6 EventIcon

One component (`components/event_icon.rs`) maps event types to an icon and a
semantic tone (birth, death, union, other — the `--green`, `--blue` and
`--orange` tints of `.ev-ic`). Framed in its tone's badge it decorates an
event whose name is written beside it, as in the pedigree's events panel, and
is hidden from assistive technology. Bare, it marks a date on its own — the
birth and death years of person-search rows, search results and the tools'
lists (`✦ 1842 ✝ 1907`) — and is then named by the event type's localized name
(`role="img"`, `aria-label`, tooltip). Either way the event type is never
conveyed by the glyph alone.

### 4.7 EmptyState

The one empty state (`components/empty_state.rs`, `.empty-state`), used only
for genuinely empty content — no tree, no event, no match for a filter — with
an optional icon, localized title, localized explanation, and one relevant
action (clearing the filter, creating the first tree, choosing a root).
Loading and error states never reuse the empty state: they are the skeleton
and the load error of [§4.20](#420-load-states). A page may give it a class
of its own for spacing, as the homepage does.

### 4.8 ContextMenu

One shared context menu implementation serves tree cards, person cards, media,
and vignettes. It supports keyboard navigation, focus restoration, viewport
collision handling, disabled actions, separators, and destructive styling.
Once drawn, the surface measures itself against the client area — scrollbar
left out — of the nearest box around it that scrolls vertically, such as a
page's content, whose scrollbar sits inside the window, or else against the
window's, and moves back inside it, 8 px from its edges: left or up by what
overflows, then right or down if that crossed the other edge.

Every element with secondary actions shows one trigger, `MenuButton`
(`components/context_menu.rs`): a "⋮" at its trailing edge, always visible, in
a light grey (the muted text colour mixed with the card's), darker while the
pointer or the focus is on its own element or on
the row, card or tile that holds it (the row rules next to the trigger's style
in `styles/components/shared/context_menu.css`). It is labelled "Actions for <name>" and carries
`aria-haspopup="menu"` and `aria-expanded`; `aria-controls` names the menu's
`role="menu"` element while the menu is open. A click, Enter, Space or
ArrowDown opens the shared menu right-aligned below it; its first entry takes
the focus. Escape or a click outside closes it and returns the focus to the
trigger. A trigger whose menu the page draws reads as expanded while that menu
is open: the page reports it through `expanded`. The menu's surface has
`role="menu"` and each entry `role="menuitem"`, so assistive technology
announces a menu that behaves as one. The trigger is hidden in print.

`MenuButton` is the trigger alone. Each element that opens this menu from a
right click, the context-menu key, Shift+F10 or a long press shares a
`MenuShortcut` (`use_menu_shortcut`) with it, passed as the trigger's
`shortcut`: the element's listeners call its `right_click`, `key` and
`press_start`/`press_end` (a touch held for half a second is `long_press_start`
and `long_press_end`, the same helpers a plain element uses), and the trigger
opens its own menu, the same one a click opens. So the trigger is never the only route. The Dictionary's tag rows
and family-name rows wire it this way; the record rows that hold a page menu
wire theirs to it (§4.18). Markup that opens a context menu from a right click,
the menu key (`shortcut.key`, `opens_menu`), a long press or a listener
(`oncontextmenu`) without a `MenuButton` in its element fails the `menu_buttons`
guard (`crates/oxidgene-guards/tests/menu_buttons.rs`). Two exceptions are
documented in their element by a comment: a chart canvas whose menu key clicks
the focus person's trigger (`menu-guard: delegates to`), and the history
arrows (§2.4), which list their pages on a long press or a secondary click as
a browser's do (`menu-guard: history arrows`).

A trigger may show something else than the "⋮" (`trigger`), with an
accessible name of its own (`label`), where the menu is the element itself
rather than its secondary actions: the navbar's avatar opening the account
menu ([§2.1](#21-navbar)) is the one such trigger.

A chart draws the trigger of its selected element in its own SVG,
`ChartMenuButton`, rather than a `MenuButton` in a `foreignObject`, which
WebKitGTK places without the transforms of the groups above it: a round "⋮"
outlined in white, under the selected card or on the selected segment, with
the same name and keys. A click opens the chart's action picker at the click,
as a right click does; Enter, Space or ArrowDown opens it beside the
trigger.

A trigger may instead hand its menu to the page (`on_request`) when the page
draws the menu for its shortcuts too. The page measures the trigger with
`trigger_point`, opens its menu beside it, and returns the focus to the trigger
with `focus_trigger` when the menu closes. Record rows (`RecordMenu`, §4.18)
and media tiles and vignettes use this form, so a right click, a long press
and the ⋮ open the same menu. A media tile's ⋮ lies on its picture, at the bottom right, close to its right edge, its dots smaller than a row's and a dimmed white with a soft shadow, no disc behind them, so that it stays discreet yet reads on any photograph — the one ⋮ outside a line, which leaves the caption the whole width of the tile, on two lines at most, cut with an ellipsis and always two lines tall so that tiles stay level —
and holds its secondary actions in this order: set or clear the profile image,
crop, Edit, Link an event, Unlink an event, Tags…, Detach (asked for in a
confirmation), Delete. Only opening the viewer stays a direct action.

Its surface (`ContextMenuSurface`) is also the one every anchored overlay uses,
the topbar search panel included. It closes on a click outside, on a context
click, and when the window is resized: it is placed at coordinates measured
when it opened, which a resize moves out from under it, so it closes as a
native menu does rather than float away from its anchor. Only the window's
own size decides: the page behind may re-render, grow or shrink while the
menu is open — a list refreshed, a section loaded — without closing it. The
surface and its backdrop are `position: fixed`, so no ancestor of a menu may
be a containing block of fixed boxes (a `transform`, a `filter`, a
`backdrop-filter`, layout containment), not even for the duration of an
entrance animation: it would draw the menu away from its trigger and shrink
the backdrop to that ancestor. An entrance on a box holding menus fades
rather than slides.

### 4.9 Theme picker

A grid of tiles used wherever a theme is chosen: the application palette and
the pedigree chart style both use it, and any later one must. Each tile holds a
swatch, a name, and optionally a hint line or a tag; the active tile carries an
orange border, the selection background and `aria-pressed`.

Only the swatch differs between uses — a miniature of the theme for the
application theme, an SVG card pair for a chart style — and both occupy the
same box so the pickers line up. The application swatch declares the custom
properties of the theme it shows on itself (`Theme::declarations`), so its
rules resolve `var(--…)` against that theme: it previews the theme's colours,
heading typeface, corners and shadow, not the active theme's. Tracks use `auto-fill`, so tile size does not depend on how many
themes happen to exist.

### 4.10 VersionDiff

The one comparison of two versions of a record, used by the
[Person History](ui-person-history.md) page and the audit log of
[Settings §9](ui-settings.md#9-section-history). It takes the version shown
and the one it is compared with — absent for a record's first version — and
lays them out as one table per section, the older version on the left and the
newer on the right. Column headings read *Version N*, with *(current)* for the
live record.

- **Sections** follow the record: for a person Identity, Names, Events, Notes,
  Sources, Parents and Unions; a place, a source, or the tree's settings is one
  section of its fields. Sections with nothing to show are omitted.
- **Groups** are the items of a section — one name, one event, one union and
  each of its events — paired across the two versions by identity, never by
  position, so a removed item keeps its place in the list. A group is badged
  *Added*, *Removed*, *Changed* or *Unchanged*.
- **Rows** are fields, each value worded as the rest of the UI words it:
  enumerations translated, dates through `format_date`, witnesses, notes and
  citations joined into one cell. A reference — a place, a source, a relative —
  reads through the labels its own version recorded, so each side shows the
  name as it was then. Whether such a row changed is decided on the records it
  names, not on their labels: a place or relative renamed in between is not a
  change of this record.
- A changed row tints the old value with the danger colour and the new one with
  green; a removed group strikes its old values through. Colour never carries
  the change alone: the badge and the two values say it too.
- **Changes only**, on by default, hides unchanged sections, groups and rows.
  With nothing left to show, the table reads *No difference between these two
  versions*.
- A deleted state opens with a banner saying so and has nothing to list.
  Compared against, it is empty: everything the newer version holds reads as
  *Added*.

Below `768px` the label column narrows and cells tighten; values wrap rather
than scroll.

### 4.11 Tree page frame

Every page of a tree but the pedigree, which owns its canvas layout, is drawn
in one frame, `ToolPageFrame`: the contextual topbar — breadcrumb ending in
the page's title, the page's own controls, and the heading it prints under
([§7.2](#72-printed-page)) — then the shared left icon sidebar
([§6.3](#63-shared-left-icon-sidebar)) beside the scrollable content. The tool
pages use the sidebar acting on their selected person; the person and couple
pages bring theirs, with their active view and their add-person action.

The tool pages load their tree through one hook, `use_tree_page`, which reads
it through the tree cache again after every write to the tree
([Architecture §5.1](architecture.md#51-client-response-cache)) or when the
route names another tree. While the tree loads, its cached copy names it, so
the breadcrumb never flashes empty. The person the sidebar acts on is the one
last shown in this tree during the session, else the tree's SOSA root.

### 4.12 Pager

One `Pager` moves through every paged list and document: search results, the
dictionary tabs, the media library, a document's pages in the media viewer and
the viewer's list of relations. It has one form, with no variant, so that
every place pages alike: buttons to the first and the previous page, the page
numbers, and buttons to the next and the last page. The numbers are both ends
and two pages either side of the current one, a gap standing for two pages or
more (a single skipped page is shown instead). A list that loads one page at a
time from the server, such as the media library, asks for a page by its
offset, so its pages can be jumped to like any other's.

Every button has a localized accessible name and tooltip (*Previous page*,
*Page 4*…); the current page is marked `aria-current="page"`; a single page
draws no pager.

A paged list draws the pager through `Pagination`, which adds the *Page n of
m* note a printed page carries ([§7](#7-printing)), and offers its page size
through `PageSizeSelect`: 25, 50 or 100 entries, and *All* unless the server
pages the list, which serves at most 100 at a time (the media library). Both
sit beside `Pager` in `components/pager.rs`; no page draws its own. The
document viewer and its list of relations use `Pager` alone: they are not
printed as lists.

A pager stays one row and fits the width its container gives it — a
list's column, the viewer's pane — rather than the window's (container
queries on the pager, [§6.2](#62-layout-invariants)). Its number strip holds
at most nine slots (numbers and gaps) at its widest, seven below `400px` and
five below `330px`; at each width it keeps the widest window that fits, two
pages either side of the current one, then one, then none, so a short
document keeps all its numbers however narrow. The first and last page and
the current one are always shown. Below `480px` the jump buttons give way,
the first and last numbers standing for them; the step buttons stay. The
strips are rendered for every width and the stylesheet shows the one that
fits, so no width is measured in code. Only narrower than the narrowest
strip do the numbers scroll sideways, never under the step buttons. A phone
keeps the numbers, narrowed to the width it has: a list's page, like a
register's, is reached by its number. Pagers do not print.

### 4.13 Modal

Every dialog — confirmations, the person and couple forms, the import, the
merge wizard, the homonym choice, the print choice, the family-name editor,
the homepage's tree forms, and the media overlays (the viewer, the croppers,
the document form) — is drawn in one `Modal` (`components/modal.rs`): a native
`dialog` element opened with `showModal()`, named by its title, holding the
card. The engine itself then keeps the focus inside the dialog, makes
everything behind it inert — to the pointer, the keyboard and assistive
technology alike — and draws it in its top layer, above every other overlay,
so that a confirmation raised from the media viewer is never stacked under
it. The `dialog` element is the full-window area around the card; the dimmed,
blurred scrim is its `::backdrop`, which the media overlays replace by their
own darker one. A menu, a picker or a nested dialog opened from a dialog is
drawn inside it, since nothing outside an open dialog can be reached.

The element's native side — opening, the refusal of the engine's own
closing, the focus — is `components/modal.js`, tested under Node
(`just ui-js`), as is every script the interface runs in the page
([Development §2.7](development.md#27-test-categories)). `showModal()` is supported by every engine the application
runs in: Chromium and Firefox on the web, WebKitGTK, WKWebView and WebView2
on the desktop.

- **Escape** and a **press on the backdrop** close it, through the same
  handler as its Cancel or close button, so a form with unsaved changes asks
  before discarding them. The backdrop reacts to the press, not the click: a
  selection started in the card and released outside does not close it.
- A dialog whose operation is running (`busy`) ignores both, and says so with
  `aria-busy`: an import or a merge cannot be abandoned half-way.
- A dialog whose question must be answered, or whose steps a stray press
  would throw away, ignores the backdrop and keeps Escape: the homonym choice
  (Escape is *Decide later*) and the merge wizard.
- The dialog takes the focus when it opens unless one of its fields already
  has it, so Escape works straight away; Escape inside an open list or picker
  closes that list first.
- Closing returns the focus to the element that had it when the dialog was
  asked for — the button, row or menu trigger that opened it — unless the
  closing action moved the focus somewhere of its own, or that element is
  gone. A dialog drawn in another's place (the viewer's loading frame giving
  way to its content) hands the first one's opener on.
- Rust alone closes a dialog. The engine's own close request (Escape, a
  back gesture) is refused and handled as the Escape key above, so a `busy`
  dialog stays open and an unsaved form still asks.

### 4.14 Tabs

One tab bar serves the Statistics and Tools pages, the Statistics records
lists and the Dictionary: a `tablist` of `tab` buttons, the selected one
marked `aria-selected` and highlighted. On the Statistics, Tools and
Dictionary pages the selected tab is in the page's address
([§2.4](#24-back-and-forward)): choosing one navigates to the address that
names it, adding a history entry, so Back returns to the tab before. An
address that names none (`/tools`) opens the tab the viewer left the page on,
kept in the browser, else the first, and then says it — the entry is
rewritten to the address of that tab — so no tab mounts, and asks for its
data, before the one shown. An address naming a tab the page does not know
opens the first. On narrow screens the bar scrolls sideways rather than
squeezing its labels.

### 4.15 Year range

One "between two years" filter serves the search filters (born, died, any
event) and the media library (event years): two year fields under one
label, each named *From* and *To* for assistive technology. What is typed is
kept as typed until it reads as a year, so a half-typed year is never
rejected mid-keystroke.

### 4.16 ViewToggle

One list / grid switch serves the [homepage](ui-home.md)'s trees and the
[search results](ui-search-results.md): two icon buttons, list then grid, the
one shown pressed (`aria-pressed`, the orange fill of an active choice). Each
page names its own grid, whose cards differ, in the buttons' accessible names
and tooltips. Pressing the shown view does nothing.

### 4.17 Spinner

One spinner, `.spinner` (`styles/components/shared/spinner.css`, the desktop's
`SPINNER_STYLES`), marks
work that blocks what is behind it: the homepage's duplication overlay, a tree
card while its import runs, and the progress overlay of a desktop archive
window ([Archive Portals §6.1](archives.md#61-desktop)), which draws it over
the portal's page with the active theme's custom properties. It is a ring of
the border colour turning its accent arc, `--spinner-size` scaling ring and
all (48 pixels by default, 28 on a tree card). A busy button keeps its own
inline ring in the button's text colour (`.btn-spinner`), which turns with
the same animation. For a reader who asks for reduced motion both turn three
times slower: they are the one motion kept ([§5](#5-accessibility)).

### 4.18 Tags: picker and badges

One set of components, in `components/tags.rs`, serves every kind of record
that carries tags ([Tags](tags.md)):

- **TagsButton** is the icon button among a record's header actions, titled
  and named *Tags…*. It opens the picker beside itself and tells its page to
  reload the record when a tag changes.
- **TagPicker** is an overlay anchored on the shared context-menu surface,
  opened by that button or by a menu entry. It holds a filter field over the
  tree's vocabulary (folded for case and accents), a `listbox` of checkable
  options with the record's own tags first, and a create line when no tag
  folds to the typed text. A checked or unchecked option is written at once,
  and the writes of one tag on one record go one after the other, in the
  order the reader made them: while one is unanswered, only the reader's
  latest choice for that tag is kept, and it is sent when the answer comes,
  unless the server then holds it already. The record's other tags are
  written independently. A refused write puts the option back as the server
  holds it, drops the choice kept behind it (nothing is sent again), and
  shows the translated reason under the field, or in an error toast once the
  picker is closed. The writes outlive the picker: a choice made just before
  it closes is still sent. A tag created from the picker is put on the record
  the same way. Arrows move,
  Space or Enter toggles, Escape closes and returns the focus to what opened
  the picker.
- **TagBadges** is the one way a record's tags are shown, in every list, every
  profile header and the tree's events side panel; the tree's cards draw none,
  the highlight mode marking them instead
  ([Genealogy tree §3](ui-genealogy-tree.md#3-person-card)). Each badge
  is a colour dot and the tag's label, truncated with an ellipsis at a fixed
  maximum width; its tooltip and accessible name carry the full label. Each
  badge is a link to the Dictionary's Tags tab on its tag
  ([Dictionary §20](ui-dictionary.md#20-tags-tab)).
  Nothing is drawn for a record without tags. Badges carry no remove control.
  - **List rows** show at most three badges on one line, the height of the row,
    flex-shrinking so that the row never wraps and never scrolls the page. Past
    three, a `+n` (not a link) whose tooltip and accessible name list the
    hidden labels. Below a narrow width of the row itself (a container query,
    not the window), the labels give way and only the dots and the `+n` remain.
  - **Profile headers** (person and couple) show the first two badges of the
    record, whatever the width of the header: the count is the rule, not the
    lines. The two badges wrap onto a second line when the header is narrow, and
    a badge is at most the width of the row, its label truncated. Beyond two, a
    *+n more* toggle below the row, a button with `aria-expanded`, shows the rest;
    *Show fewer tags* folds them back. The toggle sits outside the badge row, so
    no width clips it. The badges sit in the header's trailing column, right-aligned between the SOSA and *Me* badges and the
    action buttons, and the column keeps its own width while it holds tags, so
    the name's width does not depend on their number. Below 900 px the actions
    move to their own row, and the badges take the room between its SOSA badges
    and its buttons. The media viewer's facts show their tags the same way, on
    the row of its actions, before the buttons. Neither layout scrolls the page.
  - **Events side panel** (the tree's events sidebar,
    [Genealogy tree §6](ui-genealogy-tree.md#6-events-sidebar-right)) shows the
    selected person's badges under the name, and each tagged event's badges
    on its row, as list rows do: one line, at most three and then `+n`.
  - Dictionary rows place their badges on the value's line, so a tagged row is
    no taller than an untagged one.
  - A badge inside a clickable or long-press row (Dictionary rows, the
    repositories' rows) stops its own click and press from reaching the row:
    the click opens the tag, and neither toggles the row nor opens its menu.
  - The search page's *Tags* filter shows its chosen tags as removable chips
    (`.tag-chip`, with a `×` button). That chip is a separate control: it is a
    filter, not a record's tag, so it carries no link and no `+n`. Its dot and
    its label carry the badge markup (`.tag-dot`, `.tag-badge-label`), so the
    label truncates with an ellipsis; the chip's own `.tag-chip` family caps its
    width.
- **BulkTagPicker** is the picker in bulk mode, a dialog over a set of persons
  (the routes are in [API Contract](api.md#tags)). It lists each tag of the tree
  with how many of the persons carry it, read from the server
  (`POST /tags/target`), and two buttons per tag, *Add to all* and *Remove from
  all*, each disabled when it would change nothing. A change over more than 100
  persons asks for confirmation first, counting the persons the change writes
  (for *Add to all*, the persons without the tag; for *Remove from all*, the
  persons carrying it), and the confirmation states that number. Each change is written at once, then the
  counts are read again; a failed one shows its translated reason, and a failed
  count read shows its reason under the field, with no row drawn.
  - **Keyboard (reviewed exception).** The single picker is a listbox with arrow
    keys; the bulk picker deliberately is not. Each tag carries two independent
    actions, each with its own disabled state, and an ARIA `option` cannot hold
    two buttons (nesting interactive controls inside a `listbox` option is
    invalid ARIA). Each tag is therefore a `role="group"` row of two native
    buttons, reached with Tab and activated with Enter or Space. Arrow keys do
    not move between rows, and Escape closes the dialog as in every modal. The
    end-to-end suite drives this path (`e2e/tests/tags.spec.ts`).
- **TagBranchDialog** is the dialog behind *Tag a branch…* in a person's menu:
  the scope (ancestors, descendants, or both), the generations (empty for all,
  up to 30), and the two inclusions. Its *Continue* opens the bulk picker on the
  persons it names.
  A row that is itself a link places its badges beside the link, since links
  cannot nest; Enter on a focused badge follows its link and does not also
  activate the row holding it.
- **RecordMenu** is the shared context menu of a record row that has none of
  its own (the timeline's event rows and citation entries, the Notes cards of
  a person or a couple, and the Dictionary's Sources, Places and Repositories
  rows). The page holds one menu state for its list and renders one
  **RecordTagMenu** for it, a context-menu surface with a single *Tags…* entry
  that closes and opens the TagPicker beside it. The row opens it by a right
  click, by the context-menu key or Shift+F10 while the row or one of its
  controls holds the focus (placed beside the row), or by a touch held for half
  a second; a touch lifted earlier opens nothing. Each such row also shows a
  **MenuButton** ([§4.8](#48-contextmenu)) at its trailing edge, which opens
  the same menu beside it, so the menu is never reachable only by a shortcut.
  The menu's entries are *Edit*, when the page edits that kind of record
  (`RecordTagMenu`'s `edits`), then *Tags…*, in that order everywhere. The
  Dictionary's Sources and Repositories rows offer *Edit*; its Places rows
  offer *Tags…* alone, as no place is edited there. The Edit entry opens the
  record's editor, and the focus goes to that editor, not back to the row.
  A menu dismissed without a choice returns the focus to its ⋮ trigger, or to
  the row when a shortcut opened it; a closed picker returns it to the row.

Each colour is a theme token, `--tag-0` to `--tag-11`,
applied through the dot's inline style.

### 4.19 UserAvatar

One component, `UserAvatar` (`components/user_avatar.rs`), draws the avatar
of a user of the instance wherever one appears: the navbar's account menu,
the settings' Profile section, the administrator's list of users
([Authentication §6.7](authentication.md#67-profile-and-avatar)). It is a
circle, 32 px in a bar or a row, 96 px in the Profile section, named for
assistive technology by the user's name.

- **Uploaded.** The image the user uploaded, at the stored size nearest
  twice the drawn one (64 or 256 px), fetched through the API client with its
  version in the address and kept in memory for the session, so a navigation
  draws it at once.
- **Generated.** Without one, or while it loads, the initials — the first
  letter of each of the first two words of the display name, upper-cased,
  `?` without a name — on the avatar colour (§3.2) the first byte of the
  SHA-256 of the user's id, its sixteen bytes, picks among the eight. Nothing
  is requested.

The square of an uploaded avatar is chosen in `AvatarCropper`
(`components/avatar_cropper.rs`), a dialog in the shared `Modal`: the picture
fitted into a 320 px stage, and over it a square the size of its shorter
side, centred, with the round avatar's outline inside. The square is dragged
with the pointer — moves listened to during the drag only (§6.5) — or moved
with the arrow keys, and **Zoom** shrinks it to a quarter of that side around
its centre. It never leaves the picture. It is sent in pixels of the upright
picture. The vignette cropper (§4.5), which draws a free rectangle on a
stored media, is a different tool.

### 4.20 Load states

One module, `components/resource_view.rs`, draws what a load shows while it
runs and when it failed ([Cross-cutting Rules §6](cross-cutting.md#6-ui-feedback-states)).
No page writes a loading line or a failed-load message of its own.

- **`Skeleton`** — the loading state: grey bars in one of three shapes,
  `Lines` (a card's body, a sentence), `Rows` (a list) and `Cards` (a grid).
  It is a `status` named for assistive technology by a hidden label —
  *Loading…*, or what the page says is loading — and marked `aria-busy`. It
  holds its place at once and fades in after 150 ms; its bars pulse, and
  stand still for a reader who asks for reduced motion ([§5](#5-accessibility)).
  A fourth shape, `Message`, draws no bar: the label itself, centred and
  visible after 500 ms, for the tree's chart and the homepage's trees, whose
  shape bars cannot foretell.
- **`LoadError`** — the error state, an `alert`: *This could not be loaded.*,
  the translated reason, **Retry**, and on a page whose own load failed
  **Go Home**. It asks again by itself when the browser reports the network
  back.
- **`ResourceView`** — which of the two a load is in, or the caller's
  content once it has its value. A page names the skeleton's shape and
  whether the load is the page's (`ResourceView::page`) or a part's
  (`ResourceView::section`), then hands it a resource (`show`; `show_gated`
  for one that waits to know what to ask) or a state it holds otherwise
  (`state`, `loading`, `failed`). Retry clears the failure and starts the
  resource again (`retry_of`).

What stays outside it, on purpose: the error of a write, shown where the
write was asked (`.error-msg`, an `alert` beside the control or in the form's
footer); a refusal of the filters themselves, such as an impossible range of
years; the one-line status of a menu or a picker (the tag pickers, the chart's
highlight list), where a block with a button does not fit; the fixed-size
cards of the search results, which say *Loading…* or that their mini
pedigree failed in their own frame; and the progress of an operation the
reader started (an import's steps, a document being attached), which is
progress, not a load.

### 4.21 Toasts

A toast says the transient outcome of an operation
([Cross-cutting Rules §6.1](cross-cutting.md#61-errors)) in the bottom corner
of the window, at the end of the reading direction: a mark, one sentence and
a **Dismiss** button. It is a success (green), a failure (red) or a warning
(amber: `--warning` for its edge and `--warning-text` for its mark, a
triangle where a failure has an exclamation mark). A warning says something
that calls for attention without an operation having failed — the connection
lost, a database file found holding rows that name rows that do not exist —
whereas a failure says that what the reader asked for did not happen.
A success leaves by itself after 5 seconds, a failure
after 10; a warning stays as long as a failure. At most four are shown, the oldest leaving first; the same outcome
said again replaces its earlier toast instead of stacking under it.

The application has one queue (`components/toast.rs`), created by the shell.
A component raises a toast through the handle `use_toasts()` gives
(`success`, `warning`, `error`), an event handler or a task through the
functions of the same names (`success`, `error`); the text is already translated. The timer that removes a
toast belongs to the application, not to the component that raised it, which
is often a dialog closing as it does.

The shell has an outlet for the queue, and so has every open dialog
([§4.13](#413-modal)): everything outside an open dialog is inert and painted
under its backdrop, so a toast raised while a dialog is open — a person
saved while the homonym question is asked — would otherwise be neither seen
nor reachable. The queue is drawn in the outlet mounted last, which is the
dialog opened last, or the shell's when no dialog is open; when that dialog
closes, the toasts still due move to the outlet under it. Each outlet is a
polite live region (`status`) that stays mounted while empty, so a toast
added to it is announced, a warning included; a failure is an `alert` of
its own. The entrance
animation ends at once for a reader who asks for reduced motion. Toasts do
not print.

## 5. Accessibility

- All controls have programmatic labels; icon-only actions have localized
  accessible names and tooltips where needed.
- **Structure.** The document declares the interface language (`lang` on its
  root element, following a language switch). Every page has one top-level
  heading: the last crumb of the contextual topbar, which is the page's
  title, unless the page's content opens with a heading of its own, as a
  person's profile does with their name. Each navigation landmark — the
  navbar, the breadcrumb, the icon sidebar, the settings' section list, a
  pager — has a name of its own. A drawing that repeats what the text beside
  it says, such as a donut beside its legend, is hidden from assistive
  technology rather than named a second time.
- A field with suggestions ([§4.4](#44-fields-with-suggestions)) is a
  `combobox` that names its list while the list shows and points at the
  highlighted row; a select or a field without a visible label of its own —
  a sort order, the calendar and the precision of a date — is named by an
  `aria-label`.
- Keyboard order follows visual order. Focus is visible and restored after a
  modal ([§4.13](#413-modal)), menu ([§4.8](#48-contextmenu)), or picker
  closes.
- **Controls that are not native ones.** An element that answers a click
  without being a button, a link or a field — a chart's card, a media tile's
  picture, an event row leading to its person — carries a `role`, an
  accessible name, a place in the Tab order and the keys of the control it
  stands for: Enter and Space do what the click does
  (`utils::on_activation_key`). Where the same destination already has a
  native control beside it (a tree card's title link, the numbered list under
  the statistics map), the pointer-only shortcut is left alone.
- **Charts.** Every person drawn by a chart view — a card, a slim box, a
  fan or wheel segment, a spouse's band — is a `link` named as its tooltip
  names it, and an empty parent slot a `button` named *Add Parent*. The chart
  is one stop of the Tab order, the selected person's element; from it the
  arrow keys move the focus to the nearest element drawn in that direction,
  among those in view (`pedigree_chart/chart_keys.js`), and an arrow pressed
  on the canvas itself enters the chart at that stop. Enter or Space makes
  the focused person the chart's focus, and the keyboard stays in the chart,
  on their element, once the chart is drawn again. The focused element shows
  an orange halo following its shape. The context-menu key and Shift+F10
  open the focus person's menu, as before ([§4.8](#48-contextmenu)). A mini
  pedigree's cards are links, each a stop of its own.
- Errors are linked to their controls and announced without relying on color.
- Dynamic status uses polite live regions; rapid progress ticks are not each
  announced. A load is a `status` while it runs and an `alert` when it
  failed ([§4.20](#420-load-states)); a toast is announced by its outlet
  ([§4.21](#421-toasts)).
- **Motion** respects `prefers-reduced-motion` through one rule of the
  stylesheet: every transition and animation ends at once and nothing
  scrolls smoothly. The two spinners are the exception, turning three times
  slower ([§4.17](#417-spinner)): a ring that stopped would read as a frozen
  page. No component adds a reduced-motion rule of its own.
- **Contrast.** A unit test of `theme.rs` computes the WCAG 2 contrast ratio
  of the token pairs the stylesheet draws one on the other, for every shipped
  theme (`CONTRAST_PAIRS`). Text read at length reaches AA, 4.5:1: primary
  text on every surface, selection and hover included; secondary and
  destructive text on the page, panels and cards; a pedigree card's name and
  dates; captions over media. What is not read at length keeps 3:1, WCAG's
  floor for large or bold text and for the outline of a control: hints,
  placeholders and disabled text (`--text-muted`), the short bold label of a
  button on an accent fill (`--on-accent`), the accent as a focus ring or an
  active mark, and a card's dates while the pointer is on it. The second
  threshold is a recorded exception, not AA: the shipped themes follow the
  palettes they are named after, whose accents do not all carry small white
  text at 4.5:1. A custom theme is not checked.
- **Checked in a browser.** The end-to-end suite runs axe-core (WCAG 2.1 A
  and AA, best practices) over the main pages and an open dialog, and drives
  the dialog's focus trap and the chart's arrow keys
  (`e2e/tests/accessibility.spec.ts`). Its `color-contrast` rule is off,
  the unit test above deciding contrast per theme.

## 6. Responsive behavior

| Breakpoint | Behavior |
|---|---|
| `>= 1200px` | Full desktop layout and 1200px reading width. |
| `900–1199px` | Reduced desktop layout and narrower tree panels. |
| `600–899px` | Tablet stacking, reduced cards, collapsible side areas. |
| `< 600px` | Single-column layouts; forms usually become full-screen while workflow modals retain the safe inset their specification defines. |

At widths below 640px, page padding becomes `16px 12px` and topbar padding
becomes `10px 12px`. Fixed-format controls define stable dimensions so labels,
loading states, badges, and hover actions cannot resize their containers.

### 6.1 Performance observability

Every routed screen starts a root `ui.<page>.load` trace cycle. Resources owned
by nested shared components, including forms, search, reference tooltips,
media viewers, thumbnails, document pages, vignettes, and crop tools, join the
route's cycle instead of creating unrelated roots. A component mounted without
a route context uses `ui.component.load` as its fallback root.

Each Dioxus resource has its own `ui.resource.load` child and a stable resource
name. The trace therefore shows which requests and local tasks run in parallel,
which resource gates completion, how long response-body reading and JSON
deserialization take, and how much time remains in synchronous computation and
render stabilization. Deliberate debounce resources are named explicitly so
their wait is not mistaken for server latency.

The cycle ends only after all active resources have settled and two browser
animation frames have elapsed. A later resource refresh starts a new cycle.
Instrumentation must not include genealogy, search text, raw URLs, resource
identifiers, filenames, or rendered content.

### 6.2 Layout invariants

Responsive behavior is based on the space actually available to a component,
including space left after fixed sidebars, rather than on the viewport width
alone. Every page, card, grid track, form row, and toolbar remains bounded by
its containing block. Grid minimums are capped by the available width, flex and
grid children are allowed to shrink, and long user content wraps. A page-level
`scrollWidth` that matches the viewport is not sufficient if a child still
extends beyond its visible container.

Narrow layouts preserve information and direct access before preserving the
desktop arrangement:

- Complete names, places, lifespan years, relationship text, and other primary
  content wrap or move to a full-width row before being truncated or hidden.
- Identity markers stay grouped with the identity they qualify. Actions may
  move to a separate row so they do not separate a badge from its name.
- Familiar actions may become stable square icon buttons when their labels no
  longer fit. They retain the same behavior, localized accessible name, visible
  focus treatment, and a tooltip where the icon alone may be ambiguous.
- A small, finite set of choices remains directly visible and wraps when
  necessary. Horizontal scrolling is reserved for navigation strips whose
  items must stay on one compact line; it is not used to hide alphabetic or
  similarly bounded choices.
- Dynamic instructions, progress, validation, and measurements reserve a
  stable status area when they replace one another, so adjacent content does
  not move between states.

Modal content must never sit beneath a persistent application bar. Form modals
may use the documented full-screen mobile treatment. Longer workflow modals may
instead use a viewport-bounded inset surface: fixed header, tabs, and footer
remain reachable while only the body scrolls. The owning workflow specification
defines its safe offsets and margins.

### 6.3 Shared left icon sidebar

`TreeIconSidebar` has one responsive implementation shared by every page that
renders it, including the pedigree, person profile, couple profile, search
results, dictionary, statistics, tools, and settings pages. Pages must not override these dimensions independently.

| Viewport | Sidebar width | Icon buttons | Separators | Padding / gap |
|---|---:|---:|---:|---:|
| Above 400px | 46px (`--sb`) | 34x34px | 28px | 6px / 2px |
| 400px and below | 36px (`--sb`) | 30x32px | 24px | 4px / 1px |

The compact state keeps the same 16x16px icons, order, actions, accessible
names, active state, and tooltips. The sidebar remains visible and fixed-width;
only its horizontal footprint and vertical spacing change.

Its last group leads to the pages of the tree as a whole — Dictionary,
Statistics, Tools, then Print and Settings — on every page of a tree. The
sidebar finds the tree from the page's route, so no page wires these
buttons. A button is never hidden on its own page: it shows as current
(highlighted, `aria-current="page"`) and pressing it does nothing. The views
of a person — profile, couple, pedigree — follow the same rule through the
sidebar's `active_view`.

### 6.4 Pedigree events sidebar

Above 600px, the right events sidebar has these rules:

- Its default width is a fixed 275px, until the reader resizes it.
- Its left edge has an 8px pointer target with a 2px visible resize handle.
- Resizing is constrained to 220-640px, and never beyond 45% of the space
  remaining after the left icon sidebar.
- A resized panel is stored locally as a ratio of that remaining space and stays
  proportional when the application window is resized, still bounded by the
  220-640px range.
- The focused handle supports the left and right arrow keys in 16px steps.
- Releasing the handle invokes the pedigree's existing fit-to-viewport path;
  it does not introduce a separate graph or zoom calculation.
- The collapse toggle remains available. The user's manual open/closed state
  and selected width are remembered independently.

The responsive states are:

| Viewport | Events sidebar behavior |
|---|---|
| Above 600px | Uses the remembered open/closed state and stored ratio; the resize handle is available while open. |
| 401-600px | Automatically collapses on initial load or when crossing the 600px threshold; the resize handle is hidden, but the toggle can reopen the panel. |
| 400px and below | Hidden entirely, including its toggle and resize handle; the pedigree canvas reclaims the full available width. |

Automatic collapse does not overwrite the stored manual preference or stored
width. Hiding the sidebar below 400px likewise preserves both values for a
later wider viewport. Every real window-size transition continues through the
existing debounced pedigree resize handler so graph fitting and zoom behavior
remain consistent.

### 6.5 Continuous events

On the desktop, the renderer answers every bubbling event through a single
listener on the document and hands each one to Rust synchronously: the window
waits for the answer before it goes on. A listener for an event that fires
continuously — `mousemove`, `pointermove`, `wheel`, `mouseover`, `mouseout`,
`pointerover`, `pointerout`, `touchmove` — mounted anywhere would therefore
send every move or turn in the window across and hold the page up for each,
scrolling included, since the engine moves the pointer over the content it
scrolls. No element keeps one while nothing needs it:

- A drag (panning a chart or a map, drawing a crop) listens to moves and to
  the release — and, for a touch the browser cancels or a pointer that loses
  its capture, to that too — only from the press to the release
  (`listeners::while_active`),
  on a wrapper without a box of its own (`gesture-listeners`) around the
  element pressed. The renderer takes an element's identity away with any
  listener removed from it, so listeners spread on the pressed element itself
  would, once a drag ended, leave it deaf to presses on whatever inside it has
  no listener of its own: the chart's background between the cards, a
  picture.
- Panning and pinching share one implementation, `gesture.rs`: the pedigree
  chart's canvas, the statistics map and the media viewer's picture follow
  their pointers by identity — one pans, two pan and zoom about their
  midpoint, and a pointer that joins or leaves starts the gesture over from
  the view reached, so nothing jumps — and each converts its own view to the
  gesture's transform and back. A surface that uses it owns its touches
  (`touch-action: none`).
- A wheel that zooms is read by a listener of the page's own
  (`listeners.js`), which sends each turn on without waiting
  (`listeners::forward_wheel`).
- A hover card opens beside the point where the pointer entered its target and
  stays there; it does not follow the pointer.

Entering and leaving an element (`mouseenter`, `pointerleave`…) do not bubble,
are listened to on the element alone, and are free to use. A repository guard
(`continuous_listeners`) fails on a continuous listener written in the markup,
and on gesture listeners spread elsewhere than on their wrapper.

### 6.6 Typed text

The renderer's changes reach the page after the event that caused them. A
field bound to its text (`value`) is set again by every render whose text
changed, the user's keystrokes included, so when a render is slow — a field
listing suggestions as the user types, a long form — a later keystroke
already in the field is undone: typed quickly, `abc` becomes `ab`. Every
field the user types into is therefore the shared `TextInput` or `TextArea`
(`components/text_field.rs`): it takes its text when it is created
(`initial_value`) and records each keystroke, and the application's text is
written into it only when it is not what the user typed — a suggestion
picked, a surname put in capitals, a form reset — and only while the field
still reads what the user last typed; otherwise a newer keystroke is on its
way and wins. A repository guard (`typed_text`) fails on an `input` or a
`textarea` of the markup bound by `value` and listening to `oninput`.

## 7. Printing

Every page that shows the tree's content prints. The homepage, the tree
settings, the application settings and the not-found page do not: they are
controls, not content. The decision is `is_printable` in
`crates/oxidgene-ui/src/components/print.rs`, an exhaustive match on the
route, so a new route does not compile until it is made.

### 7.1 Print action

- One component, `PrintAction`, is a button of the shared icon sidebar (§6.3),
  just above Settings, so it sits in the same place on every page that
  prints: a printer icon, the localized accessible name *Print* and the
  tooltip *Print this page*. On a route that does not print — the settings
  page shares the sidebar — it renders nothing.
- Each printable page places a `PrintHeading` last in its contextual topbar
  (§2.2): the header its sheet prints under, invisible on screen.
- On the web it calls `window.print()`. On the desktop the shell installs a
  `PrintBridge` (the UI trait `PagePrinter`) that opens the platform's print
  dialog on the WebView itself — a WebKitGTK print operation on Linux, an
  `NSPrintOperation` on macOS, WebView2's dialog on Windows — because a
  WebView's `window.print()` cannot be relied on (WKWebView ignores it).
- Ctrl+P, or Cmd+P, presses the page's print button, so the shortcut and the
  button print the same thing. On a page without the button the key is left
  alone: a browser prints the page as it stands, the desktop does nothing.
- The browser's own Print command goes through the same stylesheet; nothing
  the action does before printing depends on the button having been pressed.

### 7.2 Printed page

- **Palette.** Paper uses the `light` theme whatever theme is on screen. Its
  colour block is emitted a second time for print media, after the active
  palette, so the stylesheet keeps reading theme variables and no colour is
  written for print. Backgrounds print exactly as designed, so badges, SOSA
  marks and chart fills stay legible on white; shadows and page glows do not
  print.
- **Header.** The topbar prints as the sheet's header: the page title as its
  breadcrumb names it (a person's or couple's name on their profiles, the
  query on search results, whose fields do not print), the
  tree name, and *Printed on* followed by the day in the reader's language,
  written as every calendar day of the interface is.
- **Hidden.** The navbar, the icon sidebar, the events panel, every topbar
  control, buttons, form fields, filter and sort toolbars, pagination
  controls, dialogs, context menus, tooltips and hover cards. Any other
  element that only serves the pointer — a chart's edit marker, say — carries
  the `no-print` class.
- **Flow.** Page-level scroll containers give way to the document flow, so a
  long page prints in full over as many sheets as it needs. Cards, table and
  list rows, figures and images are not split across sheets, headings stay
  with what follows them, and a table's header row repeats on each sheet.
- **Tabs.** A tab strip prints only its active tab, as the section heading.
- **Links** print as text. A link that leaves the application prints its
  address after it.
- **Pictures.** Portraits, thumbnails and galleries print as displayed.
- **Paginated lists** print the page on screen and never fetch the rest, so a
  printout is bounded by the page size. The pagination controls are replaced
  by *Page n of m*; printing another page means turning to it first.

### 7.3 Charts

A chart view draws only what its viewport reaches and pans and zooms with a
transform sized for the screen, so it cannot be reflowed onto paper. Instead,
just before printing — on the `beforeprint` event, and from the action before a
desktop dialog opens — the largest SVG in `.pedigree-viewport` is copied with
its `viewBox` narrowed to the area the reader sees (less any part the events
panel covers) and trimmed to what is drawn. Printing hides the live chart and
scales the copy to fit one landscape sheet of the chosen paper, as vectors.
What prints is what is on screen: zoom and pan first to choose it.

Any chart view drawn as one SVG in the pedigree viewport prints this way. The
copy is rendered outside that viewport, so a view's styles must not depend on
its container; custom properties set inline on its ancestors are carried
over. Identifiers inside the copy are renamed so its references do not point
into the hidden original. The copy is removed after printing.

**Over several sheets.** A chart all on screen prints on one sheet at once:
what the screen shows is then the whole chart. When part of it is off screen
and, at the zoom shown, it is larger than one sheet, the print action first
asks what to print: *What the screen shows* (one sheet, as above) or *The
whole chart at this zoom*, with the number of sheets it takes (*6 sheets
(3 × 2)*). Both are measured on what the chart draws, not on its canvas'
margins, with the chart drawn whole for the measure. The whole chart keeps on
paper the size it has on screen — 96 CSS pixels to the inch — cut into tiles
of 255 × 175 mm, row by row, each overlapping the next by 1 cm; when printing
it up to 15 % smaller takes fewer sheets, it is printed just that much smaller,
so that a chart a centimetre taller than a sheet does not leave a strip on a
second one. The tile size fits the printable
area of A4 and of US Letter in landscape within the sheet's 10 mm margins, so
nothing is lost in the 3–6 mm at the paper's edge that printers cannot reach.
On each sheet a dashed line, inside the printed area, marks where the next
sheet to the right and the next below start: the sheets are assembled by
cutting or aligning on it. Each sheet carries one caption line — the page, the
tree, *Sheet n of total · row r, column c* — in place of the printed header.
Beyond 50 sheets the option is offered disabled, with a note to zoom out. While
the sheets are prepared, every view draws its whole chart rather than only the
part near the viewport, so the copy holds all of it; the tiles are one hidden
copy shown through an SVG `use` per sheet, as vectors.
