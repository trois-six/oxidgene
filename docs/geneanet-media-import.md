---
type: "Integration Specification"
title: "Geneanet Media Import — recovering the person↔photo links"
description: "Recovering the person↔photo links a Geneanet export drops, through the media API, the GeneWeb join key, and size matching."
tags: [oxidgene, specification, geneanet, media, import]
generated: { by: human:maintainer, at: 2026-12-25T22:00:00Z }
---

# Geneanet Media Import — recovering the person↔photo links

![OxidGene](../assets/brand/OxidGene.png)

How to get a Geneanet tree **with its photos** into OxidGene, when neither
Geneanet export carries the link between the two.

This document is the **technical** half: the API, the join, the matching. The
user-facing flow it feeds is specified in
[Import](ui-import.md).

Related: [Architecture](architecture.md) · [Data Model](data-model.md) ·
[Import](ui-import.md) ·
[Import](ui-import.md) · [General](general.md) ·
[Geneanet Upload API](geneanet-upload-api.md) (the *other* Geneanet API —
the upload app's — reverse-engineered 2026-08-16; Cloudflare/client findings
live there too)

> **Destination: a tree, not a file.** An earlier draft of this pipeline
> emitted a `.gdz`. That was backwards — OxidGene can already *export* a tree to
> `.gdz`, so producing one only to re-import it is a detour. The photos are
> imported straight into a tree as `Media` + `MediaLink` rows, and anyone who
> wants a `.gdz` exports one afterwards.
>
> Files are stored on the filesystem, content-addressed and scoped per tree,
> behind `MediaStore`. During Geneanet import, the login WebView first writes
> gathered media to a staging directory. The embedded backend copies those
> files into durable, job-owned `MediaStore` keys before returning the job id;
> media bytes do not pass through REST or GraphQL. A shared photo is stored once
> and linked many times, while multi-page documents preserve their page
> structure.

The staging directory is created lazily in the application's working
directory (`~/.cache/oxidgene/staging/`, [Architecture §8.3](architecture.md#83-local-files)),
never the operating system's temporary directory, and belongs to the desktop
login-window session. The session remains
alive, with its window hidden after gathering, only until the embedded backend
has durably copied every staged path and accepted the job. The UI then destroys
the session and removes its staging directory while the worker runs
independently. When archives cover every required medium, no gathered-media
directory is needed.

---

## 1. The problem

Geneanet offers two exports, and neither one carries the photos.

**The tree export** (`gw.geneanet.org/my-tree/operations/export`, `.ged` or
`.gw`, with "Liens web vers les photos principales des individus" and "Images de
la chronique familiale" ticked) emits **at most one medium per individual** —
the default portrait — as a URL:

```gedcom
0 @I136@ INDI
1 NAME GIVEN_A /SURNAME_A/
1 OBJE
2 FILE http://gw.geneanet.org/public/img/media/deposits/private/<path>/medium.jpg
```

That URL is a *downsized rendition*, and if the medium is marked private it
`403`s for anyone not logged in. Everything beyond the portrait is gone: the
other photos on the person's page, every group photo, every scanned document.

**The data export** (`www.geneanet.org/my-data/dashboard`) gives you a ZIP of
every original file — but named after the *upload*, with no deposit id and no
person attached. You end up with two halves that cannot be put back together:

| | Tree export | Data export |
|---|---|---|
| person ↔ medium link | one portrait each | none |
| file contents | rendition URL, often `403` | originals |

Authorized validation confirmed that tree exports expose only a minority of
the available links, cannot express group-photo associations, and omit the
structure of multi-page deposits. Most tested views were private, which makes
anonymous download routes unsuitable.

## 2. The key insight

Geneanet's media manager (`www.geneanet.org/media/manager`) is backed by a JSON
API that still holds the mapping, and it hands each link back keyed by the
**GeneWeb key** — `lastname|firstname|occurrence`:

```json
[{ "firstname": "GIVEN_A", "lastname": "SURNAME_A",
   "reference_extra_geneweb": { "ref": "surname_a|given_a|" } }]
```

That is exactly what a `.gw` export encodes (`SURNAME_A GIVEN_A`,
`SURNAME_B GIVEN_B.1`), because GeneWeb has no surrogate id: a person *is*
that triple.

> **This is why the pipeline needs the `.gw` and not the `.ged`.**
> A GEDCOM's `@I136@` xrefs are opaque, assigned at export time and carrying no
> identity. The `.gw` is the only export that speaks the same language as the
> media API.

## 3. The three inputs

| Input | Where from | Why |
|-------|-----------|-----|
| `.gw` export | `gw.geneanet.org/my-tree/operations/export` | the tree, and the join key |
| a logged-in Geneanet session | the app's own login window, or a cookie for the CLI | media are private; every endpoint `403`s without it |
| data archive *(optional)* | `www.geneanet.org/my-data/dashboard`, **as downloaded** | the originals, so they need not be downloaded again |

**The archive is optional; the login is not.** This is the point users get
wrong, and the wizard says it plainly: the ZIPs contain no link to any person.
Which photo belongs to whom exists *only* on Geneanet, behind the session.
Without the archive the import still works — it downloads the originals
instead, which is slower but complete.

**Do not unzip the archive.** Geneanet splits it into several ZIPs when it is
large, and they are consumed in place: a ZIP's central directory records the
uncompressed size of every entry, which is exactly what the size matching in §5
needs. Reading a few kilobytes per archive is enough — no extraction, no
temporary space, and the split is handled by iterating over the files.

> **`.gw`, never `.ged`.** The `.gw` is the only export that carries the
> occurrence number, and the occurrence is part of the join key. See §2.

### 3.1 What the cookie actually needs

Measured by bisection against the live API. **Exactly one** of these
authenticates; nothing else in a browser cookie is read by this API:

| Cookie | Alone | What it is |
|--------|-------|------------|
| `gntsess5` | **200** | the session id — *use this one* |
| `REMEMBERME` | **200** | Symfony remember-me token; mints a fresh session on its own |
| `cf_clearance` | 403 | Cloudflare, authenticates nothing |
| nothing | 403 | — |

Everything else a browser sends — `__cf_bm`, `autolang`, `at_check`, `mbox`,
`mboxEdgeCluster`, `ismobile`, `tarteaucitron`, `geneweb_base`, the
`gntforum_phpbb_*` family, `dtjs` — is irrelevant.

```bash
export GENEANET_COOKIE='gntsess5=<value>'
```

> **Prefer `gntsess5` over `REMEMBERME`.** The remember-me token is valid for
> *months* and can mint new sessions on demand, so leaking it is far worse than
> leaking a session id, which dies when you log out. Pasting the whole browser
> cookie works, but hands around far more than the job needs.

The CLI refuses a cookie carrying neither name before making a single request,
rather than emitting hundreds of identical `403`s.

### 3.3 Getting a session: password login is dead (verified 2026-08-16)

Do not design anything around automating the login form — both password paths
are closed:

- **The legacy endpoint** (`POST /connexion/verify.php?ctype=id`, the old
  Android-app login) answers `-1` even with **valid** credentials. Trap: it
  still *sets* a `gntsess5` cookie — an anonymous placeholder, random per
  attempt, that authenticates nothing (`/media/api/references` → app-level
  `403`, 34-byte body, same as no cookie). A `Set-Cookie` is not proof of
  authentication; validate against an authenticated endpoint.
- **The modern form** (`/connexion/login_check`, Symfony) enforces **reCAPTCHA
  v2 server-side on every attempt** (flash: *"We couldn't confirm that you are
  not a robot…"*). Not scriptable without a captcha solver.

What remains:

- **The desktop app's login window** — a real webview, a human solves whatever
  challenge appears. This is the only automatable login, and §6 of the wizard
  spec is built on it. The app pre-ticks and hides the form's `_remember_me`
  checkbox so the (now hidden) collection window's session survives `gntsess5`
  expiry; it still only *extracts* `gntsess5`.
- **Cookie import for the CLI** (yt-dlp `--cookies` pattern): the user copies
  `gntsess5` out of devtools once. `REMEMBERME` alone also authenticates
  (§3.1) and lives ~1 year — which is exactly why we ask for `gntsess5`
  instead.
- One programmatic login does survive, on the *other* API: the Geneanet Upload
  app's OAuth2 password grant on `api.geneanet.org` issues tokens with no
  captcha. Useless here — that surface has no originals, no bulk references
  and no `is_default` (§4b) — but worth knowing it exists.

### 3.2 One header is mandatory

Every endpoint — including the image renditions on `gw.geneanet.org` — requires:

```http
X-Requested-With: XMLHttpRequest
```

Without it Geneanet answers `403` with an HTML page, *even with a valid
cookie*. The client sets it as a default header on every request.

## 4. The API

All three calls need the session cookie.

### `GET /media/api/deposits?page=N&per_page=100`

Every deposit the account holds. Total in the `x-gnt-media-total` header.

```json
{ "id": 0, "title": "<media title>", "type": "portraits", "private": true,
  "date_create": "<ISO 8601 timestamp>",
  "views": [{ "id": 0, "page": 1,
              "files": { "normal": "…/normal.jpg", "medium": "…/medium.jpg",
                         "screen": "…/screen.jpg", "thumbnail": "…/thumbnail.jpg" } }] }
```

A **deposit** is one upload; a **view** is one page of it. Links attach to
views, not deposits. There is no `original` rendition — only `/media/download`
serves that.

#### Media classification

The deposit's `type` is retained on import; it is not inferred from the image
format or the number of pages. OxidGene records the two questions separately:

| Geneanet `type` | `source_media_type` (GEDCOM) | `document_category` (OxidGene) |
|---|---|---|
| A GEDCOM medium such as `photo`, `film` or `video` | That exact GEDCOM medium | none |
| `portraits` | `photo` | `portrait` |
| `photo_groupe` | `photo` | `group_photo` |
| `archive_familiale` | `manuscript` | `family_document` |
| `etat_civil` | `manuscript` | `civil_record` |
| `doc_notarial`, `doc_militaire`, `recensement` | `manuscript` | the matching record category |
| `blasons` | `other` | `coat_of_arms` |
| `tombes` | `tombstone` | `grave` |
| `autres`, absent, or an unrecognised value | `other` | `other` |

These are the values of the media manager's own list (read 2026-12-25); its
French labels are accepted too. Geneanet has no type for parish registers.

The category labels are translated by the UI's i18n catalogs after import. A
French value such as `Archive notariée` therefore appears as *Notarial record*
in an English interface, while its GEDCOM export remains `MANUSCRIPT`.

`private` is likewise retained rather than treated as the tree default:
`true` writes `Media.privacy = private`, and `false` writes `public`. It applies
to the parent and every page of a multi-page deposit, and the media viewer shows
the resulting visibility with the normal i18n label.

`date_create` is the creation timestamp of the Geneanet deposit. It writes
`Media.created_at` (converted from RFC 3339 to UTC) for a single medium, a
multi-page document and every page beneath it. A missing or malformed source
timestamp falls back to the import time, so it cannot stop an import. Media
created directly in OxidGene continue to use their local creation time. This is
separate from the historical `Media.date_value`, which describes when the image
was taken or the record was made.

### `GET /media/api/deposits/{depositId}`

After the bulk references are known, OxidGene requests this detail endpoint for
each distinct **linked** deposit, with at most four requests in flight. A failed
detail request leaves the media importable; it only omits the optional
enrichment. The response supplies the historical `date` and `location` that the
paginated payload does not, plus the latest transcript associated with each
view when Geneanet still exposes one.

`date` is not retained as a source string. It is converted to the same four
fields as every Event and Media date: `calendar`, `date_qualifier`,
`date_value`, `date_value2`, plus the server-derived Gregorian `date_sort`.
Geneanet's ISO-like partial dates are normalised first: `1924-00-00` becomes
the Gregorian GEDCOM year `1924`; `1946-09-00` becomes `SEP 1946`; and
`1946-09-03` becomes `3 SEP 1946`. The ordinary calendar-aware media editor can
then edit it without a Geneanet-specific path.

`location` is resolved against the tree's existing `Place` rows by trimmed,
case-insensitive name. A missing name creates one normal `Place`, and the
resulting id is written to `Media.place_id`. The document and every one of its
pages receive the same date and place metadata.

`views[].last_transcript` is page-specific. Geneanet may return both its
numeric `id` and string `content`, or retain only the `id` after the content has
been cleared. OxidGene preserves either source shape in the collected manifest,
but imports only non-empty content. It becomes a normal `Note` whose `media_id`
is the exact page `Media.id`, never the multi-page document parent. Empty,
absent, or malformed optional transcript data is ignored, and a note-write
failure is reported without aborting the media import.

#### Source provenance for future multi-user servers

Geneanet exposes `username_sender`, the account that submitted a deposit. The
future provenance/audit model must preserve this source value alongside an
imported medium. It is **not** an OxidGene actor id: the Geneanet login,
`username`, and `username_sender` must never be matched to, or used to create,
an OxidGene user during import. Account attribution belongs to the later
multi-user server design, where it can retain both the external source identity
and the OxidGene actor that performed the import.

### `GET /media/api/references?page=N&per_page=100`

**The endpoint the whole pipeline exists for, and the one to use.** Every
person↔media link on the account, each carrying its **whole deposit inline**:

```json
{ "id": 0,
  "deposit": { "id": 0, "title": "<media title>", "views": [ … ] },
  "firstname": "GIVEN_A GIVEN_B", "lastname": "SURNAME_A",
  "reference_extra_geneweb": { "ref": "surname_a|given_a given_b|" } }
```

`per_page` is capped at 100. References without a GeneWeb key remain explicit
and unresolved.

Its one blind spot: for a multi-page deposit it lists *every* page, so it does
not say which one the link sits on.

### `GET /media/api/deposits/{depositId}/views/{viewId}/references`

The per-page version, and the fix for that blind spot. Used only for deposits
with several pages, probing pages until every link the bulk pass reported for
that deposit is accounted for — links cluster on page 1, so this costs about
one request per multi-page deposit.

Authorized validation produced a manifest identical to a complete per-view
walk while using paginated bulk requests plus probes only for multi-page
deposits. Lower request volume reduces Cloudflare challenges, so this is a
correctness property as much as a performance one.

Face-box coordinates in these references are JSON numbers expressed as
percentages of the image. OxidGene converts them to pixels only after the
stored rendition's dimensions are known.

References and identifications remain separate concepts on import. Each
distinct person or resolved event creates one `MediaLink` to the single image
or, for a multi-page deposit, to the document parent.

**Geneanet has no couple media.** Its media manager attaches a media only to
people, so a wedding photograph arrives as one reference on each spouse, each
carrying the marriage. A reference whose event resolves to a family event of a
couple the person is a spouse of belongs to that couple. The media is linked
to the family once, and that spouse gets no person link. This applies to every
event the import stores on the family rather than on a person, whatever its
type: marriage, banns, contract, engagement, divorce, and the rest of the
family vocabulary.

A spouse keeps their person link in two cases:
- another reference of theirs on the same deposit carries no event, or an
  individual event;
- the `.gw` names that view as their portrait.

A face box still creates the spouse's identification either way. The
[Couple Profile](ui-couple-profile.md) then shows the media once, among the
couple's media, rather than in each spouse's column. A reference whose event
does not resolve keeps its person link.

A reference carrying a
`face.position` additionally creates a `Vignette` on the page media resolved
from that reference's `viewId`. The same person can therefore have one
document link and several page identifications. The viewer suppresses the
whole-media person row whenever an identification for that person is visible,
so this richer representation does not produce a duplicate relation in the UI.

### `GET /media/download/?deposits[]={id}`

The original, byte for byte, verified identical to its data-archive copy.

- one deposit, one page → the raw file, with a `Content-Length`
- one deposit, several pages → a ZIP of its pages, **streamed without a
  `Content-Length`**
- several `deposits[]` → a ZIP, entries named after the original uploads

The manifest materialises this as an `original` field **on each deposit** —
derivable from the id, but written out so a consumer never has to know how to
build it. Deposit-level on purpose: it is one image when `views` holds a single
entry and a ZIP of every page when it holds several, and `views[].files` carries
only per-page CDN variants. Putting it under `files` alongside `normal`/`medium`
would hand a consumer a whole archive under a key that reads like a per-page
image; `views.len()` is what says which of the two will arrive.

The trailing slash is not decoration: `/media/download` without it answers `301`
to the same path *with* one, so omitting it doubles the request count of the
whole download phase.

### `normal` is not an original-file contract — verified 2026-08-30

`views[].files.{normal,medium,screen,thumbnail}` are CDN variants. Their names
describe a size ladder, not provenance, and no API field says whether their
bytes differ from the uploaded file. Authorized comparisons established:

- **PDF pages are rewritten** from archive `.pdf` entries to CDN
  `normal.jpg` renditions. Tested image formats retained their extension. PDF
  pages therefore require rendering before perceptual comparison.
- `normal` > `medium` > `screen` > `thumbnail` is a four-size ladder; even a
  220-px-wide original gets a `normal.jpg` — "normal" means "the largest
  per-page variant", not a guarantee that it is the file uploaded.
- For an authenticated two-page JPEG deposit, the direct deposit ZIP contained
  two entries byte-for-byte identical to the corresponding `normal` variants.
  Importers must therefore treat `normal` as provenance-unknown: it can be a
  generated rendition or the same bytes Geneanet returns from the deposit
  download.
- No API object carries a byte size or content hash, and the hexadecimal CDN
  path component is not the original SHA-1. Size or hash matching is therefore
  impossible from API data alone; §5 uses a `HEAD` per deposit.

### Public vs private renditions

- **Public** CDN rendition URLs can be fetched **anonymously** — but only with
  a TLS-fingerprint-impersonating client (`curl_cffi`/`wreq`, see §8); plain
  curl gets Cloudflare's `403`.
- **Private** rendition URLs answer `404` *even past the Cloudflare layer* —
  Geneanet hides the asset itself; the session cookie is mandatory, and the
  `api.geneanet.org` OAuth bearer is not accepted on `gw.geneanet.org`.

### 4b. The other two API surfaces (and why they change nothing)

**`api.geneanet.org` — the Geneanet Upload app's API** (full spec:
[Geneanet Upload API](geneanet-upload-api.md)). A real third surface, with the
one remaining programmatic login (embedded OAuth2 client, `password` grant, no
captcha) — and nothing this pipeline needs:

| | `api.geneanet.org` (upload app) | `www.geneanet.org/media/api` (this doc) |
|---|---|---|
| Auth | OAuth2 `Bearer`, password grant works | `gntsess5`/`REMEMBERME` cookie |
| Deposits | `GET /media/deposits.json` — 10/page, `204` past end | 100/page |
| References | one request per view | bulk pagination with `is_default`, which is absent from the app-API object |
| Originals | none — 8 candidate routes `404` | `/media/download/`, byte-identical |
| Sizes / hashes | none anywhere | `HEAD` → `Content-Length` |
| Tree | **write-only** (upload; no export route) | — |

**`geneweb-plugin-api` on `gw.geneanet.org`** — Geneanet's own open-source
GeneWeb plugin. Invocation: `/<base>?m=<MODE>&data=<piqi payload>&input=json|pb|xml&output=json|pb|xml`
(`output` mandatory; proto2 schemas in the repo's `src/assets/*.proto`). Its
~50 modes include `API_ALL_PERSONS`/`API_ALL_FAMILIES` (paginated) — a full
tree-data export channel, should the `.gw` export endpoint ever break. It
still cannot help with media: one image string per person (§12), and
`gw.geneanet.org` sits behind the same Cloudflare fingerprinting as www.

## 5. Matching originals you already have

This whole section is one of two answers the wizard offers. The other keeps
Geneanet's own `normal` rendition of every page and is the default: it needs no
data archive, issues no `HEAD` pass, builds no perceptual index, and matches
nothing. What it gives up is stated in §4 — `normal` is provenance-unknown, and
a PDF page arrives as a JPEG. What it keeps is everything §1 says no export can
carry: the person↔photo mapping and the identification boxes both come from the
collection, not from the archives, so they are identical under either answer.
Everything below therefore describes the *originals* answer alone.

The data archive's filenames cannot be matched to deposits by name: they are
upload names, unrelated to the deposit title
(`<media title>` → `<original filename>`), and a large deposit's pages can use
unrelated sequential filenames.

So we match on **exact byte size**, which both sides can state without
transferring anything:

- **Geneanet's side** — `HEAD /media/download/?deposits[]={id}` returns
  `Content-Length` with no body.
- **The archive's side** — every ZIP records each entry's uncompressed size in
  its central directory. Reading that costs a few kilobytes per archive and
  requires no extraction, so the archives are indexed **in place, still
  zipped**, across however many files Geneanet split them into.

Then, per deposit:

1. `HEAD` → the original's exact length
2. archive entries of exactly that length are the candidates
3. **0 candidates** → download the original
4. **1 candidate** → use it
5. **several candidates** → use one only if their contents are identical (a
   duplicate upload); otherwise **download**, never guess

Authorized validation produced mostly unique sizes. Every observed collision
was the same file uploaded more than once.

Two properties worth keeping when this is reimplemented: an entry is never
attached on a *probable* match, and a size clash is **detected** rather than
silently resolved.

### Site-free pre-matching by upload timestamp (verified 2026-08-16)

The archive can be pre-linked without a session, which shrinks the `HEAD` pass
to entries that still need verification. Authorized validation found a
bijection between archive entries and views:

- **Join key**: the ZIP entry's DOS datetime equals the deposit's
  `date_create` **to the minute** for most entries. Exceptions retain an
  original file modification time.
  The archive's global order tracks the deposit list in **reverse**, and a
  multi-page deposit's pages are **consecutive entries in page order**.
- **Method**: group entries and views by minute; equal-count groups pair by
  order; leftovers pair by elimination. Each pair gets an `exact` flag:
  singleton minutes and single-deposit groups are exact. Multi-deposit
  same-minute batches are order-only where a swap cannot be excluded locally;
  those entries are flagged and never silently trusted.
- **Rejected**: filename↔title similarity as a join — it correlates on this
  validation data but is not robust and would misattribute silently in the general
  case (same rule as above: detect clashes, never resolve them on probability).
- **Use**: exact pairs need no `HEAD` at all; only the order-only remainder
  does — or a pHash validation (below). On an account with no same-minute
  batches the whole matching phase becomes session-free.

> **pHash as a validator, not a matcher.** `imagehash.phash` of a downloaded
> `normal.jpg` vs its archive original gives Hamming distance **0** — it
> tolerates resize/re-encode/format change (render PDF pages first, e.g.
> `pdftoppm`). But it stays a *validation* of pairs proposed by something
> exact. Near-white administrative scans can collide perceptually, which is
> the same reason §5 rejects pHash as a primary matcher.

### Why not one bulk download instead of one `HEAD` per deposit

Tempting — `/media/download/` accepts any number of `deposits[]`, and its ZIP
entries come out in request order, so a single request looks like it could
replace hundreds. Measured, it cannot:

- **`Range` is ignored.** `Range: bytes=-2000` returns `200` with the entire
  body, and the response carries neither `Accept-Ranges` nor `Content-Length` —
  the archive is assembled on the fly and streamed.
- **Local file headers carry no sizes.** The streaming bit (flag `0x08`) is set
  and both size fields are `0xFFFFFFFF`, so reading the stream as it arrives
  yields filenames and nothing else.
- **Sizes live only in the central directory, which is at the end.** Reaching it
  means having received everything before it.

The comparison is one body-free `HEAD` per deposit against downloading the
entire archive. Once that archive is downloaded, it already contains every
original, which makes matching against a local copy pointless; that path is
the existing `fetch` workflow.

Entry order does track request order, but no entry carries a deposit id, so any
mapping would be positional and would drift on multi-page deposits, which
contribute one entry per page.

The manager UI also paginates, so its "select all" covers only the visible
page and a manual bulk download may produce several archives.

> **Why not a perceptual hash?**
> A pHash answers a harder question — matching *re-encoded* images — and answers
> it with a distance and a threshold. Here both sides are the same original, so
> byte equality is available and exact. Administrative pages from the same
> scanner can look perceptually alike, allowing pHash to misattribute silently.
> A size clash, by contrast, is detected and falls back to downloading.

### Multi-page deposits

Media rows are created with their Geneanet classification, privacy, date and
place metadata in the initial insert. Pages of one document are attached in
source order as one repository operation: existing state is validated once,
page indexes are assigned in order, and the parent `page_count` is updated once
after the batch. This preserves the same final model without rescanning the
growing page list for every imported page.

Their archive has no `Content-Length`, so pages cannot be size-matched. The
default fetches each linked page's `medium` rendition as the lightweight pHash
sample and its `normal` rendition as the readable stored fallback. The pHash
therefore decodes the smaller image, while a failed archive match does not
degrade the imported page to thumbnail-like dimensions. Duplicate URLs are
requested only once when one variant is absent and both choices converge.

The stored fallback has CDN-rendition provenance. This remains true even when
a direct deposit ZIP happens to contain identical bytes, because the API does
not expose that equivalence before download.

Before perceptual hashing, OxidGene reads the intrinsic dimensions of the
downloaded renditions and archive candidates without decoding their pixels.
Only archive images whose aspect ratio is within 2% of at least one required
page, in either intrinsic orientation, are decoded for the pHash comparison.
Candidates whose dimensions cannot be read remain eligible, so this
optimization cannot make a medium unavailable.

A required rendition whose dimensions cannot be read is not a required page for
this purpose. Reading dimensions and perceptual hashing open the same decoder,
so such a rendition can never be hashed and therefore never matched; it is
excluded from the target set rather than admitted as a page of unknown size.
Admitting it would widen the filter to the whole candidate set, so a single
scanned document among the pages would cost a full-resolution decode of every
candidate in the archive. When no required rendition is hashable, no index is
built at all, because nothing would ever query it.

An archive candidate is decompressed only as far as its header until its
dimensions have been read. A candidate the aspect ratio rejects is therefore
never inflated in full, and one whose header needs more bytes than the probe
falls through to the complete read and is decided there.

The index has two tiers. A coarse tier hashes every candidate through the JPEG
decoder's reduced inverse transform, at roughly a fifth of the cost of a full
decode, and claims the pages it can resolve. Only the entries it left over are
decoded at full resolution, for the pages it declined. The partition is fixed
when the index is built, never as pages arrive: a page resolved late by the
coarse tier must not be able to claim an entry the fine tier has already
offered to another page.

This is sound because the coarse hash never resolves a page to a *different*
entry than a full decode would — it only declines more often. It is therefore
not a cheaper matcher in its own right and must never be used as one: on its
own it resolves materially fewer pages at every reduction it can be asked for.

The fine tier judges ambiguity against the candidates the coarse tier left
rather than against the whole pool, so its margin test is weaker than a single
index's. A page both tiers could reach may therefore resolve where one index
would have declined it as ambiguous. That is the cost of the arrangement and is
accepted deliberately: the alternative is a full-resolution decode of every
candidate, and the coarse tier's claims are the evidence that the entries it
removed were not the ambiguous ones.

Perceptual hashing is dominated by image decoding and downscaling, not by the
hash itself, so the crates performing them are compiled for speed in both
profiles. `image::imageops::resize` is generic and is therefore monomorphised
into its caller, where a development build would otherwise leave it
unoptimised; the release profile optimises for size everywhere else, which
costs the decoder about four times its speed. Neither exception changes a hash
value: the matching is identical, only its cost differs.

Perceptual hashing and media decoding use at most 75% of the machine's logical
processors, rounded down. A machine with several processors always keeps at
least one available for the desktop UI and the operating system. Both are
also capped at eight concurrent images, whatever the machine, to bound peak
memory: each worker holds a decoded image, a scanned page is 30 MiB and more,
and past eight workers more of them buy memory rather than time.

An explicit multi-page original-fetch mode would have to pull each deposit
archive and extract pages by position because archive entries retain page
order. It must not assume that this is higher quality: observed deposit ZIPs
can contain the same bytes as `normal`. The default therefore keeps the
per-page `normal` requests, which avoid downloading and unpacking a whole ZIP.

## 6. Folding the key

Geneanet folds names before writing a reference: lowercase, accents stripped,
and `_`, `-` and `'` all become spaces. The occurrence is left empty when zero.

| `.gw` | Geneanet ref |
|-------|--------------|
| `SURNAME_A Renée` | `surname_a\|renee\|` |
| `LE SURNAME Given_C_Given_D` | `le surname\|given_c given_d\|` |
| `<token-a>-<token-b>` | `<token a> <token b>` |
| `D'SURNAME_C` | `d surname c` |
| `SURNAME_B Charles.1` | `surname_b\|charles\|1` |

The hyphen and the apostrophe were each found by a failing join, not by
guessing — see `crates/oxidgene-geneanet/src/key.rs`, where both have a
regression test naming the case.

The letters are folded as everywhere in the application
([Cross-cutting Rules §3.6](cross-cutting.md)) — including those with a stroke
(`ł`, `ø`, `đ`, `ß`, `æ`, `œ`, `þ`), which have no canonical decomposition and
would otherwise make the join silently miss. Only the separators are
Geneanet's: `_`, `-`, `'` and `’` break words, and any other punctuation stays
in the key as written.

## 7. Attaching to the right person

`GwDatabase::persons[i]` becomes `GedcomData::individuals[i]` with xref
`@I{i+1}@` — a positional correspondence the conversion guarantees, and which
the builder asserts before writing anything.

A key matching **several** persons is never attached: it is reported as
ambiguous, because putting the photo on one of them would be a coin toss.

The same correspondence gives each imported person their Geneanet identity
([Geneanet Synchronisation §4](geneanet-sync.md)): the key of `persons[i]`,
folded as above, is recorded for the person created from `@I{i+1}@`. A
person whose surname or first name is `?` gets none: GeneWeb tells such
persons apart by their index alone, which a `.gw` does not carry.

## 7b. Where this lives

The pipeline is `crates/oxidgene-geneanet`, shared so the CLI and the app
cannot drift apart on the join, the key folding or the size matching:

| Module | What it holds |
|---|---|
| `model.rs` | The manifest and the live wire shapes, with a test pinning them |
| `key.rs` | Folding a `.gw` name into a Geneanet reference (§6) |
| `join.rs` | Attaching references to persons by position (§7) |
| `client.rs` | The HTTP client, for the headless path |
| `archive.rs` | Indexing data archives in place, by entry length (§5) |
| `media.rs` | Choosing between a local original and a download |
| `script.rs` | The scripts a *browser* runs — console (CLI) and IPC (app) |

`crates/oxidgene-service/src/service/geneanet.rs` keeps the write step, and
`apps/oxidgene-desktop/src/geneanet.rs` the login window. Nothing in this crate
speaks HTTP any more — see §8.

**The app takes the browser path, not the cookie path.** §8's `--cookie` flow
is the headless one. The desktop wizard opens a real login window and evaluates
`script.rs`'s IPC variants inside it, so the ~19 metadata requests and the
`HEAD` sizing pass — where one runs — are issued by a browser on the user's own
session — which is
what §8's Cloudflare note says the honest answer is. The session never
leaves that window's web profile: the application reads no cookie out of it, and the
downloads of §5 the archives do not cover are fetched by the window itself,
which writes each one to the working directory and hands over its path.

## 8. Running it

There is one way to run this, and it is the wizard: tree card `⋮` → Import →
**From Geneanet**. See [Import](ui-import.md) for its steps — four under the
default renditions answer, five when the original uploads are asked for.

> There is no command-line route: fetching needs direct HTTP, which Geneanet
> refuses (below), and the rest — collecting, building the manifest and
> reporting the join — is what the window does. `oxidgene-geneanet` performs
> no HTTP, and the server links no HTTP client.

### Collect once, import many times

The login is the only part that touches Geneanet, and under the originals
answer the expensive half of it is one `HEAD` per deposit — several hundred on
a real account. So its output is **saveable**: the login step and the review
offer to save the connection, and the wizard's second step, *Saved
connection*, loads it back ([Import §9.4](ui-import.md)). That means

- iterating on an import without asking Geneanet anything again,
- collecting on the machine with the browser and importing on the machine with
  the archives,
- and keeping the mapping, which is the one part §1 says no export can carry.

**One file, however far you got.** Saved at the login it carries the
collection and the deposit sizes, and a later import still opens the window at
the review to gather media. Saved after the review it carries the gathered
media as well, and importing it needs **no Geneanet connection at all** — which is what
makes a genuinely air-gapped import possible: collect on the machine that can
reach Geneanet, import on the one that holds the archives, or holds nothing.
The wizard reads what it was given and asks only for what is missing, so there
is one *Load* button and no format for the user to choose between. It asks for
the file first, right after the `.gw`: once loaded, the plan with no archive,
less what the file holds, says what it covers, and the archives and the login
are asked for only when it leaves something to them.

**The archives' originals travel in it too.** The login window never fetches
the original of a single-page deposit that the data archives hold: the import
reads it from the archive entry of its exact byte length. A file holding only
what the window fetched would leave exactly those out, and the web build,
which takes no archive, would import every medium but the photographs. So a
save made with archives writes, for each single-page deposit whose size names
one of their entries and whose original the file does not hold already, that
entry under the original's URL, as if the window had fetched it; read back,
the import finds it among the fetched media. A document's pages stay out: the
import never reads them from an archive by length, and the window fetches
their renditions. A file saved before this rule, without them, has to be
saved again from the desktop with the archives.

**The container is a ZIP**, holding `session.json` and the media beside it as
binary files, without base64 expansion.

Media entries use the ZIP `Stored` method because JPEG, PNG, PDF, and similar
formats are already compressed. The reader rejects compressed media entries
and bounds their total decoded bytes by the archive's own byte length, which
prevents decompression amplification: a session is taken up to 10 GiB, the
bound Geneanet puts on an account's media, and expands to no more. The
deflated JSON manifest is read through a separate bounded path.

Loading a session in the desktop streams its bytes to a private backend
file in the working directory's `staging/`. Media are extracted sequentially
to staging files there, not held as an in-memory base64 album. A session
of more than 10 GiB is refused (`413 payload_too_large`); the working
directory's disk must cover both the archive and extracted media. At most
four session uploads/extractions run concurrently, one per signed-in user.
The collection and entry metadata
remain in memory; media memory does not grow with album size. Invalid archives
discard all files staged by that attempt.

**The web build imports a saved session too**, the one way it has to bring
Geneanet media: it cannot open the login window, and the server it talks to
may be shared, so it exchanges no path with it. Loading the file posts it to
`POST /trees/{tree_id}/geneanet/session/read`, which checks it as the
desktop's reader does and answers its collection and the addresses of its
media, keeping nothing; the browser holds on to the file. Like every step of
the wizard it names the tree the import goes into and takes the `import`
permission on it, so a shared server reads a session only for someone who
may import it. The import posts the `.gw` and the same file
in one multipart request, `POST /trees/{tree_id}/geneanet/session-import`,
whose handler extracts the media to private files, copies them into job
storage with the `.gw`, and queues the job before answering, so the worker —
another process, or another machine — reads only job storage. A file saved
at the login imports the genealogy and its links, with the archives'
originals when they were added; one saved after the review brings them all. The file crosses the network twice, once to be
read and once with the import: holding it on the server between the two
would need a shared store, an owner and an expiry of its own, which a
deployment of several backend replicas could not keep in memory.

`session.json` *is* the collection JSON with the deposit sizes, the media names
and a format version added beside it.
[`BrowserCollection`](../crates/oxidgene-geneanet/src/model.rs) ignores
fields it does not know, so unzipping a session gives you a file the manifest
builder reads unchanged — the mapping stays inspectable, which matters for the
one thing no export can carry.

A raw JSON collection from a browser console script also loads. File types
are detected by content rather than extension. Saved-session media references
must resolve to ZIP entries; missing entries and inline base64 media are
rejected rather than treated as usable files.

### Pace

Requests go out one at a time. Parallelism provides little benefit and makes
traffic more likely to trigger automated-client detection.

While the import waits on the login window, it wakes every 200 ms, as the
synchronisation does ([Geneanet Synchronisation §6.1](geneanet-sync.md#61-steps)):
the window's messages reach the application on its event loop, which an
idle application runs only on the user's next event, so a message could
otherwise wait minutes.

The heavier pass is one `HEAD` per deposit for size matching. It is irreducible
because no endpoint reports deposit byte lengths in bulk, which is why the
result is persisted — and why it is not issued at all under the renditions
answer, whose only reader would have been the archive matching it does not do.

Whether scripted access fits Geneanet's terms of service is the operator's
call: the data is the account owner's own, fetched through the account's own
session, but that is not the same as a licence to automate.

### Cloudflare

geneanet.org sits behind Cloudflare, which can decide a non-browser client
deserves an interactive challenge. It answers `403` with `cf-mitigated:
challenge`, `server: cloudflare` and a "Just a moment…" HTML page.

**This looks exactly like an expired cookie and is not one.** The client
detects it and says so, because the obvious reaction — go fetch a fresh
cookie — fixes nothing. Observed directly: with the *same* cookie and the
*same* user agent, `curl` gets `200` while a Rust client is challenged. The cookie is irrelevant (full browser cookie and bare
`gntsess5` are challenged alike), and so is the user agent. What differs is the
TLS/HTTP2 fingerprint of the stack — rustls + hyper against curl's OpenSSL.

The challenge is adaptive: the same binary completed a full manifest earlier
the same day, then began to be challenged after sustained requests from the
same address.

**What the client does about it.** No direct download succeeds: every
request from an HTTP client is challenged, whatever cookie it presents and
whatever the stack.

A browser-impersonating transport (`wreq` + `wreq-util`, pinned to a
current-Chrome profile) is not used, although it can pass. It passes only
while the pinned profile stays current (a Chrome 131 profile was already
challenged), a treadmill with a silent failure mode; and it brings a
BoringSSL toolchain, a `bindgen` build and a patched, vendored copy of
`tungstenite` into the whole workspace to resolve a linker clash of its own.

**Every request goes through the login window**, media as well as metadata.
That is not an optimisation and not a preference — it is the only place the
bytes can come from. A real browser engine, on the user's own session, against
their own data, is what the check is asking for rather than a way around it.
See [Import §9.6](ui-import.md).

This is why there is no headless path left at all, and why the CLI was
removed rather than kept as a fallback: a fallback that cannot fetch a single
byte is not one.

The metadata phase is cheap enough to be largely out of reach of this — 19
requests, issued inside the webview anyway — and the resulting manifest is
reusable indefinitely, so it need only succeed once.

## 9. Output

**A tree.** The `.gw` goes through the existing `import_geneweb` →
`persist_import_result_in` path, and the manifest then produces `Media` rows plus
one `MediaLink` per person the photo is attached to.

REST and GraphQL are control planes for this desktop workflow: their import
inputs contain collection metadata, archive paths, and a map from each source
URL to its staged local path. They never contain the gathered media bytes. The
request handler reads those paths locally, copies the `.gw`, archives, and
gathered media to durable job-owned keys, commits a background job, and returns
its id. The worker reconstructs disposable local inputs from `MediaStore`, runs
the import, rebuilds projections, stores the receipt in the job, and deletes all
job inputs on completion, failure or cancellation.

The import is all or nothing ([Architecture §6](architecture.md#6-asynchronous-processing)):
the people, the media rows and links, the projections, the history entry and
the job's completion are one database transaction, and the files the media
phase stored are deleted unless it commits. A photo that cannot be fetched or
decoded is still skipped and reported; a database error, a cancellation — read
at each medium, each staged input and each batch of persons — or a stop of the
process leaves the tree as it was, and an interrupted job runs again from the
start. The media keep streaming through the bounded window the
[Import](ui-import.md#98-local-write) specification describes: the
transaction holds no bytes, and under SQLite its pages spill to the
write-ahead log rather than to memory.

The receipt counts what the import stored, and is the receipt of every
import ([Import §3](ui-import.md)) with the Geneanet counts beside it. Its
persons are the `.gw`'s, with those created for identifications outside the
tree counted apart as isolated people; its places include those a deposit's
location created; its media are counted as every import's are: each deposit
stored is one record, an **image** when it holds one page, a **document**
otherwise, whose pages are counted beside it — so images plus document pages
are the pictures stored. A `.gw` medium left in the tree (a non-portrait
`#image`) counts the same way. Its links are every media link written, to
people, couples and events alike.

A photo shared by several people is **stored once** with several `MediaLink`
rows — precisely what the original export could not express, and what
`MediaLink`'s shape was already built for. `person.portrait_media_id` carries Geneanet's
`is_default` flag, so the portrait stays the portrait.

> **Correction (2026-08-18): there is no `is_default`.** Walking a real
> `/media/api/references` payload, a reference carries `event`, `face`,
> `firstname`, `id`, `lastname`, `reference_extra_geneweb` and `thumb` —
> nothing that marks a portrait. The portrait is knowable from the *other*
> side: a `.gw` records it as `#image <url>`, and that URL is one of the
> renditions the collection lists, so matching the path (minus its `?t=` cache
> buster) says exactly which view a person's portrait is.
>
> That match does double duty. The `#image` URL would otherwise be imported as
> a *remote* medium — a dead link, since it 403s for anyone not signed in —
> sitting beside the stored copy of the same photo. The import drops the
> remote row and points the person's portrait at the stored one instead, so a portrait
> appears once and shows up as the person's avatar.
>
> One `OBJE` is two rows: the page that names the URL, and the document that
> describes it and carries the person's link. The match is made on the page,
> which is where the URL lives; the removal takes the document with it, but only
> when every one of that document's pages is being replaced. Notes on the
> removed document go with it, and the person link is read from the document —
> reading it from the page would find nobody, leaving every imported portrait
> unchosen.

A portrait is the **box** when the person is boxed on the view the `#image` URL
names, and the whole picture only when they are not. Geneanet shows a
face-position crop wherever one exists, so a portrait cut from a group
photograph must import as `Portrait::Vignette` pointing at the `Vignette` built
from that reference's `face.position`; importing it as `Portrait::Media` would
silently promote the group photograph to the person's avatar. The rule is per
view: a box drawn on some *other* page never becomes a portrait, and a portrait
view carrying no box stays `Portrait::Media`. Identification boxes are therefore
created before person links are written, so the portrait can name one.

Exporting that tree to `.gdz` afterwards is a separate, already-supported
operation.

**Identities.** The import records, in its transaction, what each record it
creates is on Geneanet (`geneanet_identity`, [Data Model](data-model.md#geneanet-synchronisation)),
so that a later synchronisation finds them again
([Geneanet Synchronisation §4](geneanet-sync.md)):

| Record | Identity |
|---|---|
| Person of the `.gw` | Their GeneWeb key (§7); no index, which a `.gw` does not carry |
| Document | Its deposit |
| Page | Its deposit and view |
| Identification box | Its deposit, view and reference |
| Link to a person or a couple | The deposit, view and reference of each reference it stands for: a couple's link holds its spouses' references, a person's every reference naming them on the deposit |

A reference's own `id`, which names it on its view, is read from both
reference endpoints (§4) and kept in the manifest beside its key. A person
created for an identification outside the tree, a link to an event and a
transcript have no identity: Geneanet names the first by no key, and links
media to persons only. Nothing else stores these ids.

References without a GeneWeb key identify people outside the imported tree —
Geneanet's media manager labels them "hors de l'arbre". The owner has stated
that the person on the medium is *not* the same-named person of the tree, so
the join never matches them by name. They are not dropped either: each distinct
folded name carrying both a surname and a given name becomes an isolated
`Person` (unknown sex, one primary birth name, no events, no family links), and
every identification of that name links its medium — and its box, when Geneanet
drew one — to that person. Identifications of the same name on several media
therefore share one person. They never become a portrait, because the `.gw`
names no portrait for somebody it does not contain. The receipt lists these
people (`isolated_people`), and offers each one bearing the name of somebody
already in the tree to be kept or merged into that person
([Import §9.8](ui-import.md)) — a decision the owner's statement leaves to
the user rather than to the join.

A deposit is imported when it names somebody the import can link it to: a
person of the tree or a person identified outside it. A photograph whose only
identifications are outside the tree is imported for them exactly like any
other. A reference carrying only half a name, or a key that matches nobody in
the `.gw`, links to nobody and imports nothing.

## 10. Limits

- **"Unlinked" commonly means "an interior page", not "a forgotten photo".**
  Authorized validation found unlinked views inside scanned dossiers whose
  cover page was linked. The wizard therefore imports the whole multi-page
  deposit when any view is linked, using `media.is_document`,
  `parent_media_id`, and `page_index`.
- **Multi-page pages are downsized by default.** See §5.
- **No API exposes original filenames, byte sizes, or content hashes** — not
  the website API, not the upload app's API (§4b). Sizes come from a `HEAD`
  per deposit; names exist only in the data archive. Matching is therefore
  positional/temporal (site-free) or byte-size (session) — never nominal.
- **Password login cannot be automated** (§3.3): reCAPTCHA on the modern form,
  the legacy endpoint dead. The login window and cookie import are the only
  session sources.
- **No incremental re-import.** Nothing here reconciles a second Geneanet
  export against a tree already imported. That is
  [Person Merge](ui-merge.md) territory.
- **The API is undocumented.** `crates/oxidgene-geneanet/src/model.rs` holds a
  test pinning the live wire shape; it is the first thing to fail if Geneanet
  reshapes the payloads.
- **Fallback if the deposits API disappears.** Each `?type=fiche` page embeds
  the same data as a `gntGeneweb.media` JSON blob in a `<script>` — but that is
  one fetch per person instead of a small number of paginated API calls.

## 11. Prior art, and why it does not help

Two Gramps addons look adjacent enough to be worth ruling out, from
[`grocanar/glopglop-addons-sources`](https://github.com/grocanar/glopglop-addons-sources).

### `ImportGenewebPlus` — a richer `.gw` importer for Gramps

Nothing to take. Tag coverage, counted across both parsers:

| | `.gw` tags handled |
|---|---|
| the `geneweb` crate we use | **110** |
| `ImportGenewebPlus` | 83 |
| present in the reference export | 50 |

A strict superset: no tag it handles that the crate does not, and no tag in a
real export left unhandled. Its treatment of images is, in full:

```python
elif field == '#image' and idx < len(fields):
    LOG.debug("Image: %s" % fields[idx])
    idx += 1
```

It logs the image and skips it. On the problem this document exists to solve,
it does not reach as far as the export already does.

### `GedcomforGeneanet` — a Geneanet-friendly GEDCOM *exporter*

The opposite direction: Gramps → Geneanet. Its media handling amounts to
"create a zip of the relevant media", which is the GEDZIP idea, and it says
nothing about reconstructing person↔media links — because in that direction
they were never lost.

### What this confirms

Nothing is lost by working from a `.gw` rather than a `.ged`. The `.gw` is the
*richer* input here: it is the only export carrying the occurrence number, and
the occurrence is part of the join key.

## 12. Why Geneanet's own GeneWeb API cannot replace this

[`geneweb-plugin-api`](https://github.com/geneanet/geneweb-plugin-api) is
Geneanet's own plugin, and it does expose images — `API_IMAGE_ALL` returns
every person's picture in one call, keyed by `reference_person` (`n`, `p`,
`oc`), which is the same GeneWeb key this pipeline joins on. Tempting, and a
structurally nicer source than parsing the export.

It cannot help, for a reason that is not going to change: it reads
`Image.get_portrait`, and GeneWeb's person record holds **a single `image`
string**. `API_UPDT_IMAGE` writes it the same way —
`{gen_person with image = Gwdb.insert_string base img}`. One person, one image.

That is the whole GeneWeb image model, and it is exactly the ceiling the GEDCOM
export hits. The extra photos on a person's page, the group photos shared by
several people, the scanned dossiers — none of it exists in the GeneWeb base.
It lives in Geneanet's own media layer, bolted alongside, which is why
`/media/api` is the only surface that knows about it.

The plugin's other seven endpoints (`API_SOSA`, `API_MAX_ANCESTORS`,
`API_LAST_MODIFIED_PERSONS`…) are about traversal and bookkeeping, not media.
