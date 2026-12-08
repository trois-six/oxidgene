---
okf_version: "0.2"
---

# Foundation

* [General](general.md) - Product vision, target users, feature scope, and MVP boundaries for OxidGene.
* [Features](features.md) - The complete list of what OxidGene does today, grouped by area, each feature in one line linked to the specification that defines it, with screenshots of the fictitious demonstration tree.
* [Quickstart](quickstart.md) - Requirements and procedures for running OxidGene as a downloaded desktop application, a source build, a Compose stack, or a Kubernetes deployment.
* [Architecture](architecture.md) - Technical architecture, crate boundaries, stack choices, and deployment model for OxidGene.
* [Development](development.md) - Local development, secure coding practices, verification workflows, and just command reference for OxidGene.
* [Data Model](data-model.md) - Canonical domain entities, enums, and relationship model used by OxidGene services and UI.
* [API Contract](api.md) - REST and GraphQL contract for OxidGene, including endpoints, pagination, and payload conventions.
* [Assistant Access (MCP)](mcp.md) - Model Context Protocol server built into the desktop binary: tools that each name their tree, read-only by default and writing only when the launch command opts in, stdio transport, consent, history, and its relation to REST and GraphQL.
* [AI Features (Bring Your Own LLM)](ai.md) - Planned AI features on media — transcript, record and photo analysis, enhancement, colorization — run with LLM providers and keys each user brings, never the host's: provider presets and protocols, where keys live, the backend relay, privacy and consent, API contract, and delivery phases.
* [DNA Kits](dna.md) - Planned import of consumer DNA raw data attached to persons, processed locally only: supported kit formats, haplogroups, matching between the kits of one tree cross-checked with its kinship paths, continental ancestry estimates, storage and encryption, consent and deletion, reference data and licences, API, and delivery phases.
* [Tags](tags.md) - Principles of tags shared by every kind of record, and where their uses beyond finding (statistics, anomalies and export limited to a tag) are specified.
* [Research](research.md) - Planned research items of a tree — a question, its status and the log of the steps taken to answer it, whatever the lead: asking a relative, examining a photograph, a repository, a visit, a website or a letter — kept off the pages until asked for, and the records still to find shown by the ancestry completeness without a request to any archive: principles, model, the research button and its panel, the Tools tab, privacy, history, API outline, GEDCOM and delivery phases.
* [Roadmap](roadmap.md) - Current delivery status, active priorities, and future milestones for OxidGene.
* [Geneanet Media Import](geneanet-media-import.md) - Recovering the person↔photo links a Geneanet export drops, through the media API, the GeneWeb join key, and size matching.
* [Place Dictionary](place-dictionary.md) - The place dictionary of France, the United Kingdom, Germany, Italy, Spain, Switzerland, Poland, the United States, Portugal, Belgium, Luxembourg and the Netherlands: its Geneanet-compatible CSV layout, the open-data sources and licences it is generated from, and the rules that file each place under every name it has borne.
* [Geneanet Upload API](geneanet-upload-api.md) - Reverse-engineered reference for the Geneanet Upload app's api.geneanet.org surface, Cloudflare behavior per HTTP client, originals versus renditions, login, and the online editing API and histories of gw.geneanet.org.
* [Geneanet Synchronisation](geneanet-sync.md) - Planned two-way synchronisation of a desktop tree with the user's own Geneanet tree: the Geneanet surfaces it uses, the identity and base snapshot it keeps, the projection onto the GeneWeb model, the three-way merge and its conflicts, record-by-record writes guarded by digests, the full push, media, privacy, tests and delivery phases.
* [Archive Portals](archives.md) - The oxidgene-archives crate, which resolves a cited source to the archive portal page showing its image: the per-country catalogue of national, regional, departmental, cantonal and municipal archives, one adapter per portal platform shared by every archive running it, citation recognition in any convention — the normalized form, the words of the source and citation read with vocabularies kept as data per language, repository records, the cited event and portal addresses — for acts, tables and other series (censuses, military registers, conscription lists, succession tables), the cited person's surname sent only to an index of persons searched by name and compared, unsent, with a decennial table's ranges of surnames, the "Find in the archives" dialog completing a partial citation, the resolution contract, display in the portal's own viewer for every archive — a desktop archive window or a web tab —, attaching cited views over IIIF as a remote multi-page document that can be cropped, built but not offered until the archives can be browsed freely, caching, access etiquette, testing, delivery phases, and a survey of the platforms behind French departmental portals.

# Security and Privacy

* [Authentication](authentication.md) - Authentication of the web deployment against any OpenID Connect provider, OxidGene never holding a password: the Backend-for-Frontend sign-in with server-side tokens and a session cookie, bearer access tokens validated on every request, the client application named on every request and job, users provisioned from claims, how the web-only code stays out of the unchanged desktop, the Helm chart's external and Rauthy modes with the setup Rauthy is bootstrapped with, the development identity provider, security baselines, threat model, and tests.
* [Authorization and Sharing](authorization.md) - Authorization of the web deployment, owned by OxidGene rather than the identity provider: the Owner, Editor, Guest and Visitor roles and their permission matrix, tree visibility, the ViewerContext resolved once per request and passed to every service, the 401, 403 and 404 contract shared by REST and GraphQL, sharing with users of the instance, email invitations, share links, subtree scopes and how exclusions override them, API clients over the client credentials grant, MCP over Streamable HTTP, authors in the change history, the access log, and tests.
* [Privacy](privacy.md) - Enforcement of privacy for the viewers of a shared tree, in the web build: how a record's privacy resolves, the precise contemporary-person rule with its inference from relatives, what a Visitor sees of a hidden person in each display mode, the owner's exclusions of persons and subtrees from every share, the server-side redaction points from projections and search to statistics, exports, MCP and messaging, the tree's privacy settings, GDPR context and prior art, and tests.
* [Messaging and Notifications](messaging.md) - Communication between the users of a web deployment: in-app notifications and their preferences and email sent through the operator's SMTP relay from a worker-processed outbox, with translated templates, daily digests and one-click unsubscribe, implemented; and, planned, end-to-end encrypted one-to-one and group conversations over Messaging Layer Security with per-device browser keys, a public key directory, passphrase-protected key backup and key verification, delivered by long poll, with blocking, reporting, moderation, rate limits, retention, erasure, API, interface outline, dependencies and tests.

# Cross-cutting

* [Cross-cutting Rules](cross-cutting.md) - Rules shared by all OxidGene frontends, backends, APIs, tests, and documentation.
* [Common UI](ui-common.md) - Shared layout, navigation, design tokens, components, accessibility, and responsive behavior.

# UI Pages

* [Homepage](ui-home.md) - Tree dashboard with tree cards listing recently modified persons, search and sort, and the create and delete modals.
* [Genealogy Tree](ui-genealogy-tree.md) - Pedigree canvas with person cards, connectors, navigation, the events sidebar, and the other charts it can draw.
* [Person Profile](ui-person-profile.md) - Full person detail view with identity, timeline, family connections, media, and notes.
* [Couple Profile](ui-couple-profile.md) - Side-by-side view of both spouses of a couple, with the union, its events, media, and notes shared across the two.
* [Person History](ui-person-history.md) - Every state the history kept of a person, and their current one, compared field by field side by side, with the restore of an earlier one.
* [Search Results](ui-search-results.md) - Filterable person search results page.
* [Kinship](ui-kinship.md) - Every way two persons of a tree are related, each path drawn generation by generation from the ancestors they share, or through unions when they share none.
* [Dictionary](ui-dictionary.md) - Index of family names, sources, places, and occupations with usage counts, and the bulk editors: family names (rename, merge, particle), occupations (rename, merge), places and repositories (edit, merge field by field).
* [Statistics](ui-statistics.md) - Tree statistics page in tabs: an overview with completeness and averages, a heat map of places with births by country, region and subdivision, names, demographic charts per period under a year ruler, event and family distributions, the tree's records, notable lists, and the number of persons the tree held over the days it was worked on.
* [Tools](ui-tools.md) - Tree tools page in tabs, one tool each: the anomalies of dates, filiations, unions, witnesses, records and places with their catalogue, the places the statistics cannot locate, the completeness of the ancestry from the SOSA root, the potential duplicates to merge or keep apart, a converter of dates between calendars, and dates written out in every language and in Latin and read back.
* [Tree Settings](ui-settings.md) - Tree settings page for roots, privacy, the thresholds of the anomaly rules, the change history, export, the planned Geneanet synchronisation of the desktop, and, without an account, the global preferences it shares with App Settings.
* [App Settings](ui-app-settings.md) - The settings page: application-level preferences for appearance, language, pedigree, names, date display, entry options, API connection details and the AI assistant connection, and in the web build the signed-in user's account sections and the administrator's Instance section.

# UI Modals and Flows

* [Person Edit Modal](ui-person-edit-modal.md) - Modal to create and edit a person in every context, edit a couple, manage media, and delete.
* [Person Merge](ui-merge.md) - Three-step wizard to find the other record of a person, compare the two, choose the record kept and the events and media taken from the other, and confirm the merge.
* [Import](ui-import.md) - The import modal for GEDCOM, GEDZIP, GeneWeb, and Geneanet trees with media.
