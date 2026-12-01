+++
title = "Photos et documents"
description = "Ajouter photos, numérisations et documents de plusieurs pages, choisir les portraits, identifier des personnes sur une image et parcourir toute la médiathèque."
weight = 70
+++

OxidGene conserve les photos, les numérisations d’actes, les PDF et les vidéos à côté des personnes, des couples et des événements qu’ils concernent. Cette page explique comment les ajouter, comment choisir un portrait et identifier quelqu’un sur une image, comment se servir de la visionneuse et comment parcourir tous les documents d’un arbre dans la médiathèque.

## Une seule notion : un document et ses pages

Une simple photographie et un acte notarié de quarante pages sont, pour OxidGene, la même chose : un **document** qui le décrit (titre, date, lieu, type de document…) et une ou plusieurs **pages** qui portent les fichiers. Une page est soit un fichier que vous déposez, soit l’adresse d’un fichier hébergé ailleurs. Chaque page peut avoir sa propre transcription.

## Ajouter un document

Vous pouvez ajouter un document depuis plusieurs endroits ; tous ouvrent le même formulaire :

- sur la fiche d’une personne ou d’un couple, le **+** à côté de **Médias** (ou de **Médias du couple**) ;
- dans le formulaire de la personne ou du couple, la case **Ajouter un document** de la section **Médias** (la personne doit avoir été enregistrée une première fois) ;
- dans le panneau d’un événement enregistré, sous **Preuves**, pour ajouter les documents qui prouvent cet événement.

Ensuite :

1. Renseignez ce qui décrit le document : **Titre**, **Description**, **Type de document**, **Support physique**, **Confidentialité**, **Date**, **Lieu** et **Note**. Tout est facultatif. Choisir un type de document (par exemple **État civil**, **Registre paroissial**, **Recensement**, **Portrait** ou **Photo de groupe**) renseigne aussi le support physique, sauf si vous l’avez choisi vous-même.
2. Sous **Documente ces événements**, cochez les événements que le document prouve.
3. Sous **Pages**, ajoutez les fichiers : cliquez sur **Sélectionner des fichiers** ou déposez des fichiers sur la case, une image par page dans l’ordre de lecture. Pour utiliser un fichier hébergé sur un autre site, cliquez sur **Lier une adresse** et collez son URL : OxidGene enregistre l’adresse et ne télécharge jamais le fichier.
4. Réordonnez les pages avec **Déplacer avant** et **Déplacer après**, ou retirez-en une avec **Retirer de ce document**.
5. Cliquez sur **Enregistrer**.

Rien n’est écrit avant l’enregistrement, et annuler ne laisse aucune trace. Un document doit avoir au moins une page ou un lien : « Ajoutez au moins une page ou un lien avant d’enregistrer. »

Un document ajouté depuis le formulaire de la personne ou du couple est écrit quand vous enregistrez le formulaire du document, indépendamment de l’autre : annuler ensuite le formulaire de la personne ou du couple ne le retire pas.

Une page que vous téléversez peut être une image JPEG, PNG, GIF, BMP, TIFF, WebP, JPEG XL ou ICO, ou un PDF, de 128 Mo au plus. OxidGene reconnaît un fichier à son contenu, non à son nom. JPEG XL conserve un scan dans une fraction de la place du même JPEG, et OxidGene garde le fichier exactement tel que vous l’avez ajouté. Là où votre navigateur ou la fenêtre de l’application ne sait pas afficher le JPEG XL (Microsoft Edge, l’application de bureau sous Windows, et sous Linux quand le moteur web du système ne le prend pas en charge), la visionneuse reçoit la même image en JPEG, en taille réelle : vous pouvez l’agrandir, en recadrer une zone et y identifier des personnes comme sur toute image. **Télécharger le fichier** et chaque export donnent toujours le JPEG XL d’origine.

## Organiser les documents d’une personne ou d’un couple

Dans la section **Médias** du formulaire de la personne ou du couple, chaque vignette porte un bouton **⋮** en bas à droite de son image. Son menu, qui s’ouvre aussi par un clic droit, propose ces actions :

- **Utiliser comme photo de profil** (★) : fait de l’image le portrait de la personne, affiché sur sa carte dans l’arbre, sur sa fiche et dans le panneau des événements. Un PDF ne peut pas servir de portrait, même quand sa vignette montre la numérisation qu’il contient.
- **Découper une zone** (✂) : tracez un rectangle sur l’image pour n’en garder qu’une partie, comme un visage sur une photo de groupe ou un acte sur une page de registre, puis cliquez sur **Enregistrer la zone**. Vous pouvez indiquer l’événement que la zone documente.
- **Modifier** : change le titre, la description, la date, le lieu et les autres informations du document.
- **Retirer de cette fiche** (🗑) : détache le document de cette personne ou de ce couple après confirmation. Le document lui-même reste dans l’arbre.

Sur la fiche de la personne, la galerie est en lecture seule, mais le **⋮** d’une vignette (ou un clic droit dessus) propose **Lier un événement** pour indiquer quel événement elle documente, ou **Délier un événement**. Sous le titre de la vignette, chaque événement lié affiche sa date et son type.

## Identifier quelqu’un sur une photo

Une photo de famille ou une page de registre montre souvent plusieurs personnes. Plutôt que de copier l’image, vous y délimitez une zone pour chacune. Cette zone, appelée **détail d’une photo**, apparaît ensuite dans la galerie de la personne sous la forme du détail découpé, et peut lui servir de portrait.

1. Ouvrez la photo dans la visionneuse.
2. Cliquez sur l’icône de cible à côté des boutons de zoom et choisissez **Identifier une personne**.
3. Faites glisser sur l’image pour délimiter la zone (« Faites glisser sur l’image pour sélectionner une zone. »).
4. Choisissez la personne, puis enregistrez la zone.

De retour dans la visionneuse, survolez une zone, ou sa ligne dans la colonne d’informations, pour voir son cadre et le nom de la personne.

## La visionneuse

Cliquez sur n’importe quelle vignette pour ouvrir le document dans la visionneuse. Elle occupe toute la fenêtre et présente la page à côté d’une colonne d’informations.

{{ <screenshot name="media-viewer" alt="Visionneuse montrant une photographie de mariage, rattachée au couple, avec les mariés identifiés dessus" lang={lang} /> }}

- **Agrandir**, **Réduire** et **Ajuster** règlent la taille de l’image ; faites-la glisser quand elle déborde. Sur un écran tactile, un doigt fait glisser l’image et un pincement à deux doigts la zoome autour du milieu des doigts.
- Un PDF s’ouvre comme un document à lire : ses pages se suivent quand vous faites défiler, et vous pouvez sélectionner et copier son texte et suivre ses liens. Tapez un mot dans **Rechercher** pour le trouver : Entrée, ou les flèches à côté du champ, passent d’une occurrence à l’autre, et le compteur indique laquelle est affichée. **Agrandir**, **Réduire** et **Ajuster** (la largeur de la page) redessinent les pages avec netteté. Comme pour un document de plusieurs pages, la page que vous lisez est indiquée à côté du titre, la pagination en bas mène à n’importe quelle page, et l’icône en forme de cible rattache le PDF à une personne ou à un couple ; seule l’identification de quelqu’un n’y est pas proposée. Un PDF qui ne peut pas être ouvert propose à la place de le télécharger. Dans une galerie, la vignette d’un PDF montre sa première page.
- Un document de plusieurs pages dispose d’un sélecteur de pages. Dans une fenêtre étroite, il montre moins de numéros, en gardant toujours la première, la dernière et la page en cours. Chaque page peut avoir sa propre transcription, affichée avec son numéro.
- **Rattachements / identifications** liste toutes les personnes et tous les couples auxquels le document est rattaché, et les personnes identifiées sur la page affichée, cinq par cinq. La croix au bout d’une ligne ne supprime que ce lien. Une ligne dont le média ne peut pas être affiché en image, comme un PDF de texte, montre le portrait de la personne, ou une silhouette à défaut ; un couple montre une silhouette.
- **Modifier** change les informations du document et la transcription de la page. **Supprimer** supprime définitivement le document et ses fichiers, après confirmation.
- L’icône de cible ouvre un menu : **Identifier une personne**, **Rattacher à une personne** et **Rattacher à un couple**. Pour un document de plusieurs pages, il propose de rattacher le document entier ou seulement la page affichée, à une personne ou à un couple. Pour un couple, recherchez l’un des conjoints, puis choisissez le couple. Un rattachement existant n’est jamais créé en double.
- **Gérer les pages** (documents de plusieurs pages) : **Ajouter des pages**, déplacer des pages, ou supprimer une page avec sa transcription et ses liens.
- **Télécharger le fichier** enregistre le fichier ; pour un document de plusieurs pages, **Télécharger la page** enregistre la page affichée et **Toutes les pages (ZIP)** le document entier. Une page hébergée ailleurs propose à la place **Ouvrir le lien d’origine**.

## Images hébergées par d’autres sites

Une page peut être l’adresse d’une image conservée sur un autre site : une adresse que vous avez liée vous-même, ou qu’un fichier GEDCOM importé mentionne. Afficher une telle image, c’est la demander à ce site, qui apprend ainsi que vous la consultez, et quand. Un fichier reçu de quelqu’un d’autre pourrait s’en servir pour suivre qui consulte votre arbre. OxidGene ne charge donc pas ces images de lui-même.

À leur place, une vignette affiche le nom du site, avec deux boutons :

- **Charger** affiche les images de ce site, pour vous, jusqu’à la fermeture ou au rechargement de l’application.
- **Toujours** ajoute le site aux hôtes de confiance de l’arbre : ses images sont alors affichées sans demande, pour toutes les personnes qui consultent l’arbre. Ce bouton est proposé à ceux qui peuvent modifier l’arbre.

La visionneuse propose le même choix à la place de l’image. Un portrait conservé sur un site non chargé est remplacé par la silhouette. **Ouvrir le lien d’origine** ouvre toujours l’adresse dans votre navigateur, quel que soit votre choix.

Certaines images sont affichées sans demande :

- celles d’une page dont vous avez saisi l’adresse ou que vous avez jointe vous-même depuis un portail d’archives : l’enregistrer fait confiance à son site pour l’arbre ;
- celles des portails d’archives qu’OxidGene connaît.

D’autres ne sont jamais affichées : les adresses de votre propre ordinateur ou de votre réseau domestique, qu’un fichier n’a aucune raison de mentionner. Les images sont demandées par une connexion sécurisée (`https`) ; un site qui n’en propose pas ne peut pas être affiché ici, et son lien s’ouvre toujours.

Pour voir ou modifier les sites de confiance d’un arbre, ouvrez ses paramètres ; voir [Paramètres](@/guide/settings.fr.md).

## La médiathèque

{{ <screenshot name="media-library" alt="Médiathèque de l’arbre Landrevel avec son nuage d’étiquettes" lang={lang} /> }}

Pour parcourir tous les documents d’un arbre, ouvrez le **Dictionnaire** depuis la barre latérale gauche et choisissez l’onglet **Médias**. Un document de plusieurs pages n’occupe qu’une vignette.

- **Nuage d’étiquettes.** Toutes les étiquettes utilisées, avec le nombre de documents qui les portent ; plus une étiquette est utilisée, plus elle est grande. Cliquez sur des étiquettes pour ne garder que les documents qui les portent toutes ; cliquez à nouveau sur une étiquette sélectionnée pour la retirer, ou sur **Tout** pour tout désélectionner.
- **Filtre par nom.** « Filtrer par titre ou nom de fichier… » cherche dans le titre du document ou le nom de fichier de l’une de ses pages.
- **Par page.** Affichez 25, 50 ou 100 documents par page. Le nombre affiché à côté est celui des documents qui répondent à tous les filtres. Les boutons de page sous la grille mènent à la première, la précédente, la suivante ou la dernière page, ou directement à une page par son numéro, comme dans toutes les listes.
- **Filtres.** Ouvrez le panneau pour affiner la liste par **Type de fichier** (image, PDF, vidéo, audio, autre), **Catégorie**, **Personne liée** (rattachée au document, à l’un de ses couples ou à l’un de ses événements, ou identifiée sur le document), **Événement lié entre** deux années et **Ajouté entre** deux jours.

Chaque filtre actif apparaît sous forme de pastille : cliquez dessus pour le retirer, ou sur **Effacer tous les filtres**. Sous chaque vignette, la légende donne le type de document et son usage, « Lié à 3 fiches » ou « Non lié ».

Cliquez sur une vignette pour ouvrir la visionneuse, où vous pouvez modifier les informations du document. Ses étiquettes se choisissent avec **Étiquettes…**, depuis le menu de la visionneuse ou celui de la vignette ; voir [Étiquettes](@/guide/tags.fr.md). Depuis la médiathèque, un document ne peut être supprimé que si plus rien ne le référence.

La page [Dictionnaire](@/guide/dictionary.fr.md) décrit les autres onglets.

Pour aller plus loin : spécifications des [composants communs](@/tech/ui-common.md) et du [dictionnaire](@/tech/ui-dictionary.md) (en anglais).
