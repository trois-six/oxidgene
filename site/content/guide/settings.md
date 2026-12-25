+++
title = "Settings"
description = "Tree settings (roots, privacy, anomaly thresholds, history, export) and application settings (themes, language, pedigree, names, date display, entry options, API and AI assistant)."
weight = 150
+++

OxidGene has two kinds of settings. **Tree settings** belong to one tree and apply to everyone who uses it. **Application settings** are your own preferences on this device: the look of the application, its language, how pedigrees are drawn, how names are sorted, how dates are written and how forms help you type. This page goes through both.

Every setting is saved as soon as you change it; there is no save button to remember, except for the tree name, the submitter and the anomaly thresholds.

## Open the settings

- **Tree settings**: on the home page, open the tree card's three-dot menu and choose **Settings**, or click the gear icon in the left sidebar of any page of the tree.
- **Application settings**: click the gear icon at the top right of the home page. In the web version, once signed in, click your avatar at the top right and choose **Settings**: the page then also holds your account (see [Accounts and profile](@/guide/accounts.md#your-account)).

{{ <screenshot name="tree-settings" alt="Settings page of a tree, with its left menu" lang={lang} /> }}

The tree settings' left menu has four groups: **Settings** (**Tree & Roots**, **Privacy**, **Anomaly thresholds**), **Tools** (**History**), **Export** (**Export Tree**), and **Global Preferences**, which repeats the application settings so you can reach them from a tree. Once signed in to the web version, the tree settings leave this group out: your avatar's menu leads to the application settings from every page.

On the web version, the owner of a tree also finds **Members** and **Sharing** in the first group, to share the tree (see [Share a tree](@/guide/sharing.md)). A member who is not its owner finds **Leave this tree** at the bottom of **Tree & Roots**.

## Tree & Roots

- **Tree name**: type the new name and click the disk icon beside it.
- **Root Person (SOSA 1)** and **Who am I?**: the persons the tree's numbering starts from and who represents you. See [Trees](@/guide/trees.md#set-the-sosa-root) for what each does.
- **Default privacy**: the same control as in the Privacy section below.

## Privacy

**Default privacy** says what “follows the tree” means for every person, couple and document of the tree: **Public** or **Private**. Each person, couple or document can still choose otherwise in its own form; the tree answers only for those that have not.

A new tree starts as Public: a record nobody classified is public, while living persons stay protected by the contemporary-person rule, which hides them from visitors whatever their own privacy. Choose Private to limit visitors to what you publish explicitly.

### Contemporary persons

The **Contemporary persons** card decides who counts as living, and how a person left out appears:

- **Hide contemporary persons**, on by default. A person is contemporary when no death, burial or cremation is recorded for them and neither their own dates nor their relatives' show them born at least the threshold ago: a person with no date of their own whose grandchild was baptized in 1890, for example, was born by 1860 at the latest and is not contemporary. Turning the rule off asks you to confirm.
- **Age threshold (years)**, from 50 to 150, 100 by default.
- **Display of hidden persons**: **Private placeholder** keeps the shape of the tree with a person without a name or dates, **Initials** adds their initials, **Hidden** leaves them out altogether.

These settings are what the export option **Leave out contemporary and private persons** applies (see [Import and export](@/guide/import-export.md#export-options)). A web server shared with other people also applies them to its visitors, and adds **Allow navigation through hidden persons**, **Show photos of contemporary persons** and **Guests may export**.

### Exclusions from sharing

On a web server shared with other people, you can keep persons and whole branches to yourself: open a person's menu in the tree, choose **Exclude from sharing**, then **Exclude this person**, **Exclude their ancestors** or **Exclude their descendants**, and confirm. Nobody but you will see them, whatever you share. The **Exclusions from sharing** card of the Privacy settings lists them, with the number of persons each covers, and **Remove** takes one away. A child you add later under an excluded branch is excluded too. The desktop application, used by you alone, has no exclusions.

### Pictures held by other sites

A picture kept on another website is shown only when you ask for it, because showing it tells that site that you are looking at it; see [Photos and documents](@/guide/media.md). The **Pictures held by other sites** card lists the sites whose pictures the tree shows without asking, to everyone who views it. The × of a row stops trusting that site. To add one, type its name, or paste the address of one of its pictures, and click **Trust a host**. Sites are also added when you choose **Always** on a picture, and when you link an address yourself.

## Anomaly thresholds

{{ <screenshot name="tree-settings-anomalies" alt="Anomaly thresholds section of the tree settings, its thresholds in four cards: dates, filiation, unions and places" lang={lang} /> }}

**Anomaly thresholds** sets the limits the [anomaly rules](@/guide/tools.md#find-anomalies) of the Tools page apply to this tree: an age, a gap or a distance is reported only beyond them. The defaults suit most trees; change them to fit a population or a period, such as a tree of long-lived ancestors or of marriages made very young.

The thresholds are grouped in four cards, as the anomalies are: **Dates** (longest life, longest life before a given year, that year, oldest person without a death, recorded age tolerance, approximate date slack), **Filiation** (youngest parent, oldest father and mother, birth after the father's death, twins, siblings too close or too far apart), **Unions** (youngest and oldest spouse at the union, spouses' birth gap) and **Places** (farthest places of one day, in km).

1. Type the new values. A value out of its range says so under its field ("Between 80 and 150."), and two values that must agree say so above the buttons; **Save** stays disabled until they are fixed.
2. Click **Save**. The Tools page then applies the new thresholds, and its rules quote them in their titles and sentences.

**Restore the defaults** fills every field with its default value; click **Save** to keep them. Each change is recorded in the tree's [History](#history), threshold by threshold.

## History

**History**, in the **Tools** group, is the tree's log: every change, newest first, including settings, media, imports, exports and restores. Filter it with **All**, **Data**, **Settings**, **Media**, **Imports**, **Exports** and **Restores**, and click **Load more** to go further back. **Show the change** compares a record before and after, and **Restore the previous version** undoes that change for that record. See [History](@/guide/history.md).

The other tools of a tree (anomalies, places not located, duplicates, date converter…) are on the Tools page, reached from the wrench icon of the tree's sidebar. See [Tools](@/guide/tools.md).

## Export Tree

Download the tree as GEDCOM, GEDZIP or GeneWeb, choose the destination program and the options, and set the submitter. See [Import and export](@/guide/import-export.md#export-a-tree).

## Geneanet (desktop)

**Geneanet**, in the **Export** group of the desktop application, keeps the tree in step with your own tree on Geneanet. Everything happens in a Geneanet window where you sign in yourself; OxidGene never sees your password, and nothing is written on either side before you confirm. The web version shows neither the item nor the section.

### Link the tree

A tree [imported from Geneanet with its photos](@/workflows/geneanet-with-photos.md) is already linked: the import links it to your Geneanet tree, and the import's receipt says so. All it takes is that the export bears the name Geneanet gives it, `<your tree>_<date>.gw`. Click **Synchronise** straight away. The steps below are for a tree imported otherwise, from a GEDCOM or GeneWeb file, or whose export was renamed.

1. Download the GeneWeb export (`.gw`) of your tree from Geneanet, as for an [import](@/guide/import-export.md).
2. Click **Link to my Geneanet tree** and choose the `.gw` file.
3. Sign in to Geneanet in the window that opens. Once it reaches a page of your tree, it reads the tree's name and turns into a small status panel; if it stays on Geneanet, open your tree in it.
4. OxidGene matches the persons of the export with those of your tree — by the identity an earlier Geneanet or GeneWeb import recorded, then by name, years and parents, then by their place in the families — and shows the counts. Two unknown spouses (`? ?`) of one family are found by their children. Persons found on Geneanet only are created in the tree unless you **Match to a person** by hand (an unknown `? ?` can only be created); persons found in your tree only wait to be sent to Geneanet, unless you tick **Keep … in OxidGene only**, or **Keep all of them in OxidGene only** above the list. Persons identified on photographs outside your Geneanet tree, which a Geneanet import with its media created, are not Geneanet persons: they are only counted, and stay in OxidGene.
5. Click **Link**.

A Geneanet account holds a single tree, so it can be linked to one tree of OxidGene at a time: linking a second tree to the same account stops at the sign-in, until the first is unlinked.

A Geneanet or GeneWeb import records each person and family as imported, so the first synchronisation after the link tells the two sides apart. It reads your Geneanet tree's history again from the day of the export, which Geneanet writes in the file's name: an export a little old will do, as long as it was not renamed. Otherwise, link with an export of the day, as what you changed on Geneanet between the export and the link would not be seen. What you changed on Geneanet since the import comes under **To OxidGene**, what you changed in OxidGene under **To Geneanet**, and a field changed differently on both sides under **Conflicts**. A tree imported before OxidGene recorded this, or created otherwise, has no such record: the first synchronisation then lists every difference under **To Geneanet**, and **Keep Geneanet for all** in that filter takes Geneanet's values.

**Unlink** forgets what OxidGene keeps to synchronise, after a confirmation; nothing is deleted in the tree or on Geneanet. What an import recorded of each person and photo on Geneanet stays, and so does the last state both sides agreed on, so that linking again finds them at once and tells the two sides' changes apart.

### Synchronise

Click **Synchronise**. Sign in in the window the first time; it then stays signed in, even after you quit OxidGene, and asks again only if Geneanet ended the session, after a change of password for instance. Your sign-in is kept in a folder of your own user account; **Sign out of Geneanet** and **Unlink** delete it. It reads what changed on Geneanet since the last time — the tree's history, then each record it names, then the media — with a line saying how far it is; you can close the window to stop. The **Review** first says what it read on Geneanet: since which date, how many history entries, persons and families. If Geneanet did not find a person the history names, they are named just below: they were not read, will be read again at the next synchronisation, and replacing the Geneanet tree waits until then. Nothing is synchronised unless you choose it: whatever you leave alone stays as it is on both sides, and comes back at the next synchronisation. The search field finds a person or a medium in every list. The review lists the persons and families that changed, under three filters:

- **Conflicts**: records changed differently on both sides. A direction settles the whole record; **Keep OxidGene** and **Keep Geneanet** settle one line.
- **To OxidGene**: what changed on Geneanet.
- **To Geneanet**: what you changed in OxidGene. With **Write each change on Geneanet** on (below), those you choose are written on Geneanet as you apply; otherwise they wait until you turn it on or [replace your Geneanet tree](#replace-your-geneanet-tree).

Filters show one kind at a time, or **All** of them. Each says how many records it lists, a person or a family each; **With media** also says how many media they have.

Under each record, choose its direction: **Nothing**, the default, **To OxidGene** or **To Geneanet**. To send a single record, give a direction to that one and apply. What the other side alone changed in the record is kept: a direction only settles the conflicts.

Each line says what changed — for a field of an event, which event and its date, as in *Birth (14 July 1810) — Notes* — and shows the value before, in OxidGene and on Geneanet: **Deleted** where a side deleted the value, a dash where it never had one. An event whose type changed, a death that became a burial, shows as two lines: the old one deleted, the new one added. Above the list, **Whole list** gives **Nothing**, **To OxidGene** or **To Geneanet** to every record of the filter and the search that can take it, and **With the media** ticks all their media. Then change one record or medium apart: the rest stays, and the row says **Custom**. **Clear all choices**, beside the search, drops everything, media included. **Apply** writes what you chose into the tree and ends on a receipt. A source or a place these changes leave unused goes with them: the old title of a source corrected on Geneanet, the place and source of an event deleted there. A source or a place you entered without using it stays. If you changed the tree while the review was open, nothing is applied and the review shows the records concerned again.

Every change a synchronisation writes is recorded in the tree's [History](#history) as an import, so that a person's history shows what came from Geneanet and a restore can undo it.

**Write each change on Geneanet**, on the card, is off by default, and off again after each link. Article 4 of Geneanet's terms of use forbids "any automatic access tool", which the card recalls: turning it on is your decision. Turned on, **Apply** writes on Geneanet, in the window and one at a time, under your account, what you chose to send: a line says how far it is. **Send the waiting changes** does the same from the card. Each person or family is read on Geneanet just before its write: one you changed on Geneanet in the meantime is not overwritten, but left for the next synchronisation, which shows both sides. What Geneanet refuses stays waiting, listed on the card with Geneanet's reason. Each pass of writes appears in the tree's [History](#history) as an export to Geneanet. The persons and families you created in OxidGene are created on Geneanet through a relative it already holds — a parent, a spouse or a child —, then written whole; a person related to nobody on Geneanet, or a family of one spouse, waits, and the card says so. 
**Import the persons outside the tree**, on the card, is off by default. On Geneanet, a photo can identify somebody who is not in your tree: turned on, a synchronisation creates these persons in OxidGene, without a family; off, it leaves them out, and the photos showing only them.

**The media are listed with the person or the family they are about**, under the record's lines: a birth act under the person, a marriage act under the couple, with the event and its date. Nothing is ticked at first. Tick a medium, or **Tick all** for that person: the direction you give a person does not send their media. A medium of several persons appears under each, and is sent once. The **With media** filter shows only the persons and families with media, and lets you tick all those listed. For each medium, OxidGene says what ticking it does:

- **to send to Geneanet**: Geneanet does not have it. A picture in a format Geneanet does not take, such as JPEG XL, is sent as a JPEG, and a title over 70 characters loses its middle; yours do not change. It is sent as a **private** document, which you can make public on Geneanet, once **Write each change on Geneanet** is on. Check that you may share it: some archives forbid it.
- **to update on Geneanet**: its persons, identification boxes or transcripts changed in OxidGene.
- **to take from Geneanet**: it changed there.

What you leave out is listed again next time. The review ends with the media **deleted in OxidGene, still on Geneanet**: tick those to delete there too. That deletion is final.

### Replace your Geneanet tree

To send your OxidGene changes all at once, you can replace your Geneanet tree with this one. It is an exceptional step: it replaces your account's only tree. Geneanet keeps the links of your photos and documents, except those of the persons renamed since, which it lists for you to link again. Anything Geneanet holds that a GeneWeb file cannot may be lost, and only a Premium account can restore the previous tree: download a GeneWeb export of it first. The file holds no pictures: new photos and documents are sent one by one, with **Write each change on Geneanet** on.

1. Click **Synchronise** and **Apply** what changed on Geneanet: the replacement would lose it. **Replace my Geneanet tree** appears after **Apply** once nothing that changed on Geneanet is left aside, and in a review that lists nothing for OxidGene. The file holds your whole tree, whatever you chose in the review.
2. Click **Replace my Geneanet tree**, read the warning and confirm. Save the file OxidGene writes (`<your tree>.gw`); the card lists what the file could not hold.
3. In the Geneanet window, which opens on your tree's operations, choose « Remplacer l'arbre » and send the file. If the window is not on that page, open it from your tree. Check the number of persons Geneanet shows at the end; if it says some documents could not be linked, follow its button to choose their persons.
4. Once Geneanet has rebuilt your tree, download a fresh GeneWeb export of it and click **Link again after the replacement**. OxidGene finds every person again by their key and starts afresh from the export: the next synchronisation lists, under **To Geneanet**, only what Geneanet changed when it read the file.

Until you link again, the tree does not synchronise. If you did not send the file, click **Cancel the replacement**.

## Application settings

The application settings have seven sections: **Appearance**, **Language**, **Pedigree**, **Names**, **Date Display**, **Entry Options** and **API**. All but API also appear under **Global Preferences** in every tree's settings, unless you are signed in to the web version; it is the same preference in both places, not a setting of that tree, and it applies to every tree you open on this device.

These preferences are kept on this device. On another computer, or in another browser, you choose them again.

In the web version with accounts, a signed-in user also finds a **My account** group below them, described in [Accounts and profile](@/guide/accounts.md#your-account), and an administrator of the instance an **Instance** group with a **Users** section, described [there too](@/guide/accounts.md#manage-the-instance-s-users).

{{ <screenshot name="app-settings-dark" alt="Theme picker of the application settings, in the dark theme" lang={lang} /> }}

### Appearance

The **Theme** card shows every theme as a small preview tile: its colours, typefaces, corners and spacing. **Light** and **Dark** are among them. Click a tile and the whole application changes at once.

OxidGene does not switch between light and dark on its own: it keeps the theme you chose.

#### Your own themes (desktop)

In the desktop application, you can add your own themes as JSON files. The Appearance section shows the folder to put them in (`~/.config/oxidgene/themes/` on Linux). Drop a file there and open the section again: the theme appears with a **Custom** tag. A file that cannot be read is listed under the picker with the reason.

A theme only needs to list what differs from a built-in theme:

```json
{
  "id": "sepia",
  "name": "Sepia",
  "base": "light",
  "colors": { "orange": "#8a5a2b", "bg-deep": "#f6f0e4" },
  "style": { "heading_font": "serif", "corners": "round" }
}
```

- `id`: lowercase letters, digits and `-`, different from the built-in themes.
- `name`: the name shown under the tile.
- `base`: the built-in theme to start from.
- `colors`: the colours to change, as hexadecimal values only.
- `style`: optional presets for the typefaces (`body_font`, `heading_font`), the `corners`, the `elevation` and the `density`.

The full list of colour names and presets is in the [common UI specification](@/tech/ui-common.md).

### Language

Click a language to switch the interface at once: English, Français, Deutsch, Español, Italiano, Nederlands, Polski or Português. Your genealogy itself (names, notes, sources) is never translated.

In the web version, signed in, the language you choose is also your account's: OxidGene's emails to you are written in it, and any device where no language has been chosen opens in it.

#### Your own languages (desktop)

In the desktop application, you can add a language as a JSON file named after its code, such as `ca.json`. The Language section shows the folder to put it in (`~/.config/oxidgene/languages/` on Linux). Drop the file there and open the section again to see it in the list. Start from one of the application's language files in its source repository (`assets/i18n/`): a text your file leaves out is shown in English, and a file that cannot be read is listed with an error.

### Pedigree

**Pedigree type** chooses how the tree view draws the pedigree on this device:

- **Chart**: **Tree**, **Ancestor wheel**, **Fan chart**, **Descendant wheel**, **Descendant fan**, **Lineage**, **Descendant lineage**, **Hourglass** or **Bowtie**. Each tile describes the chart in one line.
- **Pedigree theme**: **Classic** (plain cards and curved connectors) or **Medieval** (heraldic cards and ruled lines).

**Pedigree depth** sets how many generations a tree shows when you first open it: **Ancestor generations** (4 by default) and **Descendant generations** (3 by default), each from 0 to 10. A tree whose view you have already adjusted keeps its own depths.

See [The pedigree](@/guide/pedigree.md) for what each chart shows.

### Names

**Surname sorting** decides where a surname with a particle is filed in lists and in the dictionary:

- **Particle included** (the default): “de la Cruz” files under D.
- **Particle ignored**: “de la Cruz” files under C.

The name is always displayed in full; only its place in alphabetical order changes.

### Date Display

How the pages write dates, in every tree you open on this device. Your dates themselves are never changed, only the way they are shown. A **Preview** below the controls shows a sample of dates as the pages will write them.

- **Date format**: `12 Mar 1842` (the default), `12/03/1842`, `Mar 1842` or `1842`. A date's precision, such as “before” or “about”, is always written, whatever the format.
- **Event symbols**: with **Yes**, lifespans are written `* 1842 + 1907` instead of `1842-1907`.
- **“Circa” for approximate dates**: with **Yes**, an approximate date reads *c. 1842* rather than *about 1842*.
- **Display calendar**: **Gregorian** (the default), **Julian**, **Republican** or **Hebrew**. A date recorded in another calendar is followed by its equivalent in this one, in parentheses. Years shown alone, as on pedigree cards, stay Gregorian.

### Entry Options

How the forms help you when you type, in every tree you open on this device.

- **Entry suggestions** (Yes by default): place, surname, given name, occupation and source fields suggest what the tree already holds and the built-in dictionaries as you type. You can always type something else.
- **Automatic uppercase for surnames** (Yes by default): surnames are written in capitals as you type them. With **No**, a surname is kept as typed.
- **Suggest existing persons** (Yes by default): when you add a parent, partner, child or sibling from the tree view, the persons already in the tree are offered before a new one is created. With **No**, only a new person is offered.
- **Input date format**: the order of the day, month and year fields of every date field: `DD/MM/YYYY` (the default), `DD-MM-YYYY`, `YYYY-MM-DD`, or `DD Mar YYYY` with the month picked by name.
- **Default calendar for input**: the calendar an empty date field starts in. Each date field can still be switched to another one.

Place suggestions come from a place dictionary built into the application, covering twelve countries. It needs no download and no network access.

### API

This section is for connecting other programs to OxidGene; you do not need it for everyday genealogy.

- **OpenAPI specification** opens the description of the REST API.
- **Connect a client** gives the address of the API and an example command to copy.
- In the desktop application, it also shows an **Access token**. Anyone holding this token can read and change every tree while the application is running, so give it only to tools you trust. The address and the token change each time the application starts.
- In the web version, the GraphQL address and an example are shown as well.

The **AI assistant (MCP)** card, in the desktop application, gives the command that lets an AI assistant read your trees, and says how to let it change them too. See [AI assistant](@/guide/assistant.md).

Learn more: [tree settings specification](@/tech/ui-settings.md), [application settings specification](@/tech/ui-app-settings.md).
