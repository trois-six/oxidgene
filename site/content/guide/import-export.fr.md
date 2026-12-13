+++
title = "Import et export"
description = "Faire entrer dans OxidGene des arbres GEDCOM, GEDZIP, GeneWeb et Geneanet, et exporter vos arbres pour d’autres logiciels ou pour les mettre à l’abri."
weight = 30
+++

OxidGene lit les fichiers produits par les autres logiciels et sites de généalogie, et écrit des fichiers qu’ils savent lire. Cette page traite de l’import d’un fichier GEDCOM, GEDZIP ou GeneWeb, de l’import d’un arbre Geneanet avec ses photos, et de l’export d’un arbre.

## Quel format choisir

| Format | Extension | Contenu |
|---|---|---|
| GEDCOM | `.ged` | La généalogie, sous forme de texte. Les photos et documents n’y figurent que par le chemin de leur fichier ; les fichiers eux-mêmes n’y sont pas. |
| GEDZIP | `.gdz` | Un fichier GEDCOM 7.0 et les fichiers de médias auxquels il renvoie, réunis dans une seule archive. |
| GeneWeb | `.gw` | La généalogie telle que l’exportent et l’importent GeneWeb et Geneanet, sans photos ni documents. |

Si le logiciel que vous quittez sait écrire un GEDZIP, choisissez-le : c’est le seul format de fichier qui apporte vos photos et documents avec la généalogie.

## Importer un fichier

Un import se fait toujours dans un arbre existant. Créez d’abord l’arbre (voir [Les arbres](@/guide/trees.fr.md)) ; importer dans un arbre neuf et vide tient les données importées à l’écart de ce que vous avez déjà.

{{ <screenshot name="import" alt="Fenêtre d’import d’un arbre, avec ses deux onglets" lang={lang} /> }}

1. Sur la page d’accueil, ouvrez le menu à trois points de la carte de l’arbre et choisissez **Importer**.
2. La fenêtre **Importer dans « … »** s’ouvre sur l’onglet **Un fichier**.
3. Déposez votre fichier sur **Déposez un fichier ici, ou cliquez pour parcourir**, ou cliquez dessus pour le choisir. Elle accepte les fichiers `.ged` et `.gw` jusqu’à 350 Mio, et les archives `.gdz` de toute taille sur l’application de bureau ; sur un serveur web, jusqu’à ce que le stockage des médias de l’arbre permet (10 Gio par défaut).
4. Cliquez sur **Importer**.
5. Patientez pendant que la barre de progression passe par ses étapes : **Envoi du fichier**, **Lecture de la généalogie…**, **Enregistrement des médias** pour un GEDZIP, **Écriture de la généalogie…** puis **Préparation de l’arbre…**. La fenêtre ne peut pas être fermée tant que l’import est en cours, mais l’import peut être annulé (voir plus bas).
6. Quand **Import terminé** s’affiche, lisez le bilan : personnes, familles, événements, sources, lieux, images et documents.

Si l’import a produit des avertissements, une ligne comme **3 avertissements** apparaît sous le bilan ; cliquez dessus pour les lire. Ils signalent ce que l’import n’a pas pu lire ou relier : un âge qui n’est pas écrit comme un âge, une note qui ne renvoie à rien, un fichier qu’un GEDZIP mentionne sans le contenir. Le reste du fichier est importé normalement.

Si l’import échoue, la fenêtre en donne la raison et garde votre fichier sélectionné, pour que vous puissiez réessayer. Un import qui échoue ne laisse rien derrière lui : l’arbre est tel qu’il était avant.

Pendant l’import, la carte de l’arbre sur la page d’accueil affiche **Import en cours** et ne peut pas être ouverte. Vous pouvez recharger la page ou revenir plus tard : la carte redevient disponible une fois l’import terminé.

### Annuler un import

Un import se fait en entier ou pas du tout. Une fois le fichier envoyé, un bouton **Annuler l’import** apparaît à côté de la barre de progression :

1. Cliquez sur **Annuler l’import**.
2. La confirmation explique ce qui est défait : tout ce que l’import a ajouté jusqu’ici — personnes, familles, événements, sources et médias — est supprimé, et l’arbre redevient exactement tel qu’il était avant l’import. Cliquez sur **Annuler l’import** pour confirmer, ou sur **Poursuivre l’import** pour le laisser continuer.
3. Pendant que l’import supprime ce qu’il a ajouté, la barre de progression affiche **Annulation : suppression de ce que l’import a ajouté…**, et la carte de l’arbre sur la page d’accueil affiche **Annulation de l’import…**.
4. Quand **Import annulé. L’arbre est inchangé.** s’affiche, vous pouvez fermer la fenêtre, ou importer le fichier de nouveau.

Si l’import se termine avant que votre annulation ne lui parvienne, il s’achève normalement et affiche son bilan.

### Ce qui est importé

OxidGene lit les versions 5.5.1, 7.0 et 7.1 de GEDCOM, dans n’importe quel jeu de caractères, et reconnaît la version tout seul. Il importe les personnes et leurs noms, les familles avec leurs conjoints et leurs enfants (enfants adoptés et placés compris), les événements et attributs avec leurs dates, lieux, âges, causes et autorités, les sources et citations avec leur qualité, les dépôts d’archives, les notes, les témoins et associations, ainsi que les médias.

Ce qu’OxidGene ne sait pas représenter — une balise propre à un logiciel, une religion notée dans un événement plutôt que sur la personne, le temple d’une ordonnance LDS — n’est pas affiché, mais reste conservé avec la fiche à laquelle il appartient et réécrit à chaque export : un fichier importé puis exporté de nouveau ne perd rien d’autre que son en-tête.

Un fichier GeneWeb `.gw` est converti de la même façon. Un bloc abîmé est ignoré et signalé par un avertissement, et le reste du fichier est tout de même importé.

### Photos et documents

- Depuis un **GEDZIP**, les photos et documents arrivent avec la généalogie, prêts à être affichés, recadrés et reliés, comme si vous les aviez ajoutés vous-même.
- Depuis un fichier **GEDCOM** ou **GeneWeb**, chaque média devient une fiche qui retient le nom de son fichier, mais sans l’image. Vous pourrez y joindre le fichier plus tard (voir [Médias](@/guide/media.fr.md)).

La première image reliée à une personne dans le fichier devient son portrait, et les documents de plusieurs pages exportés par OxidGene reviennent sous la forme d’un seul document, pages dans l’ordre.

## Importer un arbre Geneanet avec ses photos

Les exports de Geneanet n’indiquent pas quelle photo appartient à quelle personne. L’onglet **Depuis Geneanet** de la même fenêtre reconstitue ces liens en se connectant à Geneanet depuis l’application de bureau, en quelques étapes guidées.

Dans la version web, l’onglet ne peut pas se connecter à Geneanet : il faut pour cela l’application de bureau. Collectez-y vos photos, avec vos archives si vous les avez, et enregistrez la connexion (voir [Terminer plus tard, ou sur un autre ordinateur](@/workflows/geneanet-with-photos.fr.md#terminer-plus-tard-ou-sur-un-autre-ordinateur)), puis, dans la version web, choisissez votre fichier `.gw` et **Charger un fichier enregistré…** à la deuxième étape, **Connexion enregistrée** : votre arbre est importé avec ces photos. Sans fichier enregistré, importez la généalogie de votre fichier `.gw` depuis l’onglet **Un fichier** ; elle arrive sans les photos.

La démarche complète est décrite pas à pas dans [Récupérer un arbre Geneanet avec ses photos](@/workflows/geneanet-with-photos.fr.md).

## Exporter un arbre

L’export se trouve dans les paramètres de l’arbre.

1. Ouvrez les **Paramètres** de l’arbre, puis **Exporter l’arbre** dans le menu de gauche.
2. Choisissez le format : **GEDCOM (.ged)**, **GEDZIP (.gdz)** ou **GeneWeb (.gw)**.
3. Pour un GEDCOM, choisissez le **Logiciel de destination** (voir plus bas).
4. Réglez les options.
5. Cliquez sur **Télécharger .ged**, **Télécharger .gdz** ou **Télécharger .gw**, puis choisissez où enregistrer le fichier.

Le message **Export terminé avec succès.** confirme l’export, et chaque export est consigné dans l’historique de l’arbre.

Le fichier est écrit sur le serveur pendant que la page attend, ce qui peut prendre un moment pour un grand arbre ou un GEDZIP plein d’images. Pendant ce temps, un bouton **Annuler l’export** se trouve à côté du bouton de téléchargement : cliquez dessus, puis sur **Annuler l’export** pour confirmer (**Poursuivre l’export** le laisse continuer). L’export s’arrête et aucun fichier n’est produit ; rien ne change dans l’arbre. Le message **Export annulé. Aucune archive n’a été produite.** le confirme, et vous pouvez exporter de nouveau.

### Choisir le logiciel de destination

Un fichier GEDCOM est écrit pour le logiciel ou le site qui le lira. La liste **Logiciel de destination** propose :

- **GEDCOM 5.5.1 standard**, par défaut : la version que lisent tous les logiciels et sites de généalogie, sans aucun remaniement ;
- **GEDCOM 7.0 standard** : la dernière version, pour les logiciels qui la lisent ;
- un logiciel ou un site désigné par son nom, comme Geneanet, Ancestry, Heredis ou Gramps : le fichier est mis en forme comme ce logiciel sait le lire. Une ligne sous la liste précise ce qui change. Certains logiciels sont accompagnés d’un avertissement : leur profil reste à vérifier sur leur dernière version.

Après un export destiné à un logiciel nommé, OxidGene indique ce qui s’est perdu en route : soit « Écrit pour … sans rien perdre. », soit une ou deux listes à déplier, comme **3 limites de … dépassées** et **12 modifications ont perdu de l’information pour …**, qui citent chaque fiche concernée.

Le choix de la destination ne vaut que pour cet export ; il n’est pas conservé. Un GEDZIP n’a pas de destination : il contient toujours du GEDCOM 7.0 standard. Un fichier GeneWeb non plus (voir plus bas).

### Options d’export

- **Inclure les notes et les sources**, activée par défaut. Désactivée, le fichier ne contient ni notes, ni sources avec leurs citations, ni dépôts d’archives.
- **Inclure les médias**, pour le GEDZIP seulement, activée par défaut. Désactivée, l’archive ne contient que la généalogie, sans aucune référence aux photos ou documents.
- **Écarter les personnes contemporaines et privées**, désactivée par défaut. Activée, les personnes que cachent les réglages de confidentialité de l’arbre — les personnes vivantes, par la règle des contemporains, et celles marquées privées — sont écrites comme le dit l’**Affichage des personnes cachées** des réglages de Confidentialité : un emplacement qui garde la forme de l’arbre, sans nom, dates, événements, notes, sources ni médias, marqué comme retenu pour confidentialité ; le même avec les initiales ; ou pas du tout. Leurs photos et les couples dont elles font partie perdent aussi leurs détails. Voir [Paramètres](@/guide/settings.fr.md#personnes-contemporaines).
- **Écarter les personnes exclues**, sur un serveur web partagé avec d’autres personnes seulement : les personnes que vous avez exclues du partage sont écrites comme de simples emplacements, ou pas du tout. L’export d’un éditeur ou d’un invité les écarte toujours.
- **Appliquer les règles de confidentialité des visiteurs**, sur un serveur web partagé avec d’autres personnes seulement, pour le propriétaire et les éditeurs : l’arbre est écrit tel qu’un visiteur le verrait — les personnes contemporaines, privées et exclues sont écartées comme le dit l’**Affichage des personnes cachées**, seule la partie de l’arbre que voient les visiteurs est écrite quand vous l’avez limitée dans les réglages de partage, et les notes confidentielles ne sont pas écrites. Un invité ne peut exporter que si les réglages de confidentialité de l’arbre le permettent aux invités, et n’écrit jamais de note confidentielle.

Ces options ne valent que pour l’export suivant, et reprennent leur valeur par défaut quand vous rechargez la page.

### Étendue de l’export

Le sélecteur **Étendue** limite l’export à une partie de l’arbre :

- **Tout l’arbre**, par défaut.
- **Une branche** : choisissez la personne racine, puis si vous prenez ses descendants, ses ascendants, ou les deux. Indiquez le nombre de générations (vide pour toutes) et si vous incluez la personne racine et, pour les descendants, leurs conjoints. Le fichier garde ces personnes, les familles auxquelles elles appartiennent, et les sources, lieux, notes et médias qu’elles atteignent.
- **Personnes portant une étiquette** : choisissez une étiquette. Le fichier garde les personnes qui la portent, avec leurs familles et les fiches qu’elles atteignent.

Une branche ou une étiquette doit être choisie avant de lancer l’export. L’étendue ne vaut que pour l’export suivant, comme les autres options.

### L’émetteur

La carte **Émetteur** indique de qui proviennent les fichiers exportés : **Nom**, **Courriel** et **Adresse**, enregistrés par **Enregistrer**. Sans nom, le fichier désigne la personne choisie comme **Qui suis-je ?** (voir [Les arbres](@/guide/trees.fr.md)), et à défaut « Not Provided ». Lors d’un import, les champs encore vides sont remplis à partir de l’émetteur du fichier.

### Télécharger à nouveau un export

Un fichier exporté, quel que soit son format, est conservé une heure après sa création. Pendant cette heure, la section d’export indique son format, sa taille et jusqu’à quand il reste disponible, avec un bouton **Télécharger à nouveau** : servez-vous-en si l’enregistrement a échoué ou s’il vous faut une seconde copie, sans exporter de nouveau l’arbre. Passé ce délai, exportez de nouveau l’arbre. Sur un arbre partagé, un fichier n’est proposé qu’au membre qui l’a créé : il contient ce qu’il voit.

### Un fichier GeneWeb

Un fichier GeneWeb (`.gw`) est ce qu’importe GeneWeb, et ce que prend Geneanet pour remplacer votre arbre. Il contient les personnes, leurs noms et surnoms, titres, professions, les événements avec leurs dates, lieux, causes, sources, notes et témoins, les familles avec leurs enfants, les parents adoptifs et nourriciers, les parrains et marraines, les notes et les sources — mais ni photos ni documents.

GeneWeb distingue les personnes par leur nom, leur prénom et un numéro pour les homonymes. Une personne importée de Geneanet ou d’un fichier GeneWeb garde le numéro qu’elle y avait, tant que son nom n’a pas changé depuis, pour que GeneWeb et Geneanet la reconnaissent et que Geneanet retrouve les photos qui lui sont liées. Toute autre personne prend son nom avec le premier numéro qu’aucune autre personne du fichier n’a.

Ce qu’un fichier GeneWeb ne peut pas contenir est listé dans les avertissements de l’export, chaque sorte une fois avec son nombre : types de noms (nom marié, nom religieux…), titres et suffixes des noms, enfants d’un autre lit, âges aux événements, descriptions des événements.

### Ce que voient les autres logiciels

- Un fichier GEDCOM ne contient pas les photos elles-mêmes, seulement leur chemin. Utilisez un GEDZIP pour déplacer ou sauvegarder un arbre avec ses médias.
- Un document de plusieurs pages est écrit sous forme d’images séparées, chacune reliée aux mêmes personnes. OxidGene les rassemble de nouveau quand il réimporte le fichier ; les autres logiciels les gardent séparées.
- Un portrait, ou une identification, découpé dans une photographie voyage sous la forme d’un découpage standard (`CROP`, GEDCOM 7). Les logiciels qui lisent les découpages les affichent comme une partie de la photographie, et les découpages écrits par d’autres logiciels sont importés comme des identifications.

En savoir plus : [spécification de l’import](@/tech/ui-import.md) (en anglais).
