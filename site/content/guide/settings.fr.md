+++
title = "Paramètres"
description = "Paramètres de l’arbre (racines, confidentialité, seuils des anomalies, historique, export) et de l’application (thèmes, langue, pedigree, noms, affichage des dates, options de saisie, API et assistant IA)."
weight = 150
+++

OxidGene distingue deux sortes de réglages. Les **paramètres de l’arbre** appartiennent à un arbre et valent pour tous ceux qui l’utilisent. Les **paramètres de l’application** sont vos préférences sur cet appareil : l’apparence de l’application, sa langue, le tracé des pedigrees, le classement des noms, l’écriture des dates et l’aide à la saisie. Cette page passe les deux en revue.

Chaque réglage est enregistré dès que vous le modifiez ; il n’y a pas de bouton d’enregistrement à ne pas oublier, sauf pour le nom de l’arbre, l’émetteur et les seuils des anomalies.

## Ouvrir les paramètres

- **Paramètres de l’arbre** : sur la page d’accueil, ouvrez le menu à trois points de la carte de l’arbre et choisissez **Paramètres**, ou cliquez sur l’icône en forme d’engrenage de la barre latérale gauche, sur n’importe quelle page de l’arbre.
- **Paramètres de l’application** : cliquez sur l’icône en forme d’engrenage en haut à droite de la page d’accueil. Dans la version web, une fois connecté, cliquez sur votre avatar en haut à droite et choisissez **Paramètres** : la page contient alors aussi votre compte (voir [Comptes et profil](@/guide/accounts.fr.md#votre-compte)).

{{ <screenshot name="tree-settings" alt="Page des paramètres d’un arbre, avec son menu de gauche" lang={lang} /> }}

Le menu de gauche des paramètres de l’arbre compte quatre groupes : **Paramètres** (**Arbre et racines**, **Confidentialité**, **Seuils des anomalies**), **Outils** (**Historique**), **Exporter** (**Exporter l’arbre**) et **Préférences globales**, qui reprend les paramètres de l’application pour que vous y accédiez depuis un arbre. Une fois connecté à la version web, les paramètres de l’arbre n’affichent pas ce groupe : le menu de votre avatar mène aux paramètres de l’application depuis toutes les pages.

Dans la version web, le propriétaire d’un arbre trouve aussi **Membres** et **Partage** dans le premier groupe, pour partager l’arbre (voir [Partager un arbre](@/guide/sharing.fr.md)). Un membre qui n’en est pas le propriétaire trouve **Quitter cet arbre** en bas de **Arbre et racines**.

## Arbre et racines

- **Nom de l’arbre** : saisissez le nouveau nom et cliquez sur l’icône de disquette à côté.
- **Personne racine (SOSA 1)** et **Qui suis-je ?** : la personne à partir de laquelle l’arbre est numéroté, et celle qui vous représente. Voir [Les arbres](@/guide/trees.fr.md) pour le rôle de chacune.
- **Confidentialité par défaut** : le même réglage que dans la section Confidentialité ci-dessous.

## Confidentialité

La **Confidentialité par défaut** dit ce que signifie « suit l’arbre » pour chaque personne, couple et document de l’arbre : **Public** ou **Privé**. Chaque personne, couple ou document peut toujours en décider autrement dans son propre formulaire ; l’arbre ne tranche que pour ceux qui n’ont rien choisi.

Un nouvel arbre est Public : un enregistrement que personne n’a classé est public, tandis que les personnes vivantes restent protégées par la règle des contemporains, qui les cache aux visiteurs quelle que soit leur propre confidentialité. Choisissez Privé pour limiter les visiteurs à ce que vous publiez explicitement.

### Personnes contemporaines

La carte **Personnes contemporaines** décide qui compte comme vivant, et comment apparaît une personne écartée :

- **Cacher les personnes contemporaines**, activé par défaut. Une personne est contemporaine quand aucun décès, inhumation ni crémation n’est enregistré pour elle et que ni ses propres dates ni celles de ses proches ne la montrent née il y a au moins le seuil : une personne sans date dont un petit-enfant a été baptisé en 1890, par exemple, est née au plus tard en 1860 et n’est pas contemporaine. Désactiver la règle demande une confirmation.
- **Seuil d’âge (années)**, de 50 à 150, 100 par défaut.
- **Affichage des personnes cachées** : **Emplacement privé** garde la forme de l’arbre avec une personne sans nom ni dates, **Initiales** y ajoute ses initiales, **Masquée** la retire entièrement.

Ces réglages sont ceux qu’applique l’option d’export **Écarter les personnes contemporaines et privées** (voir [Import et export](@/guide/import-export.fr.md#exporter-un-arbre)). Un serveur web partagé avec d’autres personnes les applique aussi à ses visiteurs, et ajoute **Permettre la navigation à travers les personnes cachées**, **Montrer les photos des personnes contemporaines** et **Les invités peuvent exporter**.

### Exclusions du partage

Sur un serveur web partagé avec d’autres personnes, vous pouvez garder pour vous des personnes et des branches entières : ouvrez le menu d’une personne dans l’arbre, choisissez **Exclure du partage**, puis **Exclure cette personne**, **Exclure ses ascendants** ou **Exclure ses descendants**, et confirmez. Personne d’autre que vous ne les verra, quoi que vous partagiez. La carte **Exclusions du partage** des réglages de Confidentialité les liste, avec le nombre de personnes que couvre chacune, et **Retirer** en retire une. Un enfant ajouté plus tard sous une branche exclue est exclu lui aussi. L’application de bureau, utilisée par vous seul, n’a pas d’exclusions.

### Images hébergées par d’autres sites

Une image conservée sur un autre site n’est affichée que sur demande, car l’afficher indique à ce site que vous la consultez ; voir [Photos et documents](@/guide/media.fr.md). La carte **Images hébergées par d’autres sites** liste les sites dont l’arbre affiche les images sans demande, pour toutes les personnes qui le consultent. Le × d’une ligne retire la confiance accordée à ce site. Pour en ajouter un, saisissez son nom, ou collez l’adresse d’une de ses images, puis cliquez sur **Faire confiance à un hôte**. Des sites sont aussi ajoutés quand vous choisissez **Toujours** sur une image, et quand vous liez vous-même une adresse.

## Seuils des anomalies

{{ <screenshot name="tree-settings-anomalies" alt="Section Seuils des anomalies des paramètres de l’arbre, ses seuils en quatre cartes : dates, filiation, unions et lieux" lang={lang} /> }}

**Seuils des anomalies** fixe les limites qu’appliquent à cet arbre les [règles d’anomalies](@/guide/tools.fr.md#reperer-les-anomalies) de la page Outils : un âge, un écart ou une distance n’est signalé qu’au-delà. Les valeurs par défaut conviennent à la plupart des arbres ; adaptez-les à une population ou à une époque, par exemple un arbre d’ancêtres très âgés ou de mariages très précoces.

Les seuils sont rangés en quatre cartes, comme les anomalies : **Dates** (vie la plus longue, vie la plus longue avant une année donnée, cette année, âge maximal sans décès, tolérance sur l’âge noté, marge des dates approximatives), **Filiation** (parent le plus jeune, père et mère les plus âgés, naissance après le décès du père, jumeaux, enfants trop rapprochés ou trop éloignés), **Unions** (conjoints le plus jeune et le plus âgé à l’union, écart de naissance des conjoints) et **Lieux** (lieux les plus éloignés d’un même jour, en km).

1. Saisissez les nouvelles valeurs. Une valeur hors de sa plage le signale sous son champ (« Entre 80 et 150. »), et deux valeurs qui doivent s’accorder le signalent au-dessus des boutons ; **Enregistrer** reste désactivé tant qu’elles ne sont pas corrigées.
2. Cliquez sur **Enregistrer**. La page Outils applique alors les nouveaux seuils, et ses règles les citent dans leurs titres et leurs phrases.

**Rétablir les valeurs par défaut** remplit chaque champ de sa valeur par défaut ; cliquez sur **Enregistrer** pour les garder. Chaque modification est consignée dans l’[Historique](#historique) de l’arbre, seuil par seuil.

## Historique

L’**Historique**, dans le groupe **Outils**, est le journal de l’arbre : chaque modification, de la plus récente à la plus ancienne, y compris les réglages, les médias, les imports, les exports et les restaurations. Filtrez-le avec **Tout**, **Données**, **Paramètres**, **Médias**, **Imports**, **Exports** et **Restaurations**, et cliquez sur **Afficher plus** pour remonter plus loin. **Voir la modification** compare une fiche avant et après, et **Restaurer la version précédente** annule cette modification pour cette fiche. Voir [Historique](@/guide/history.fr.md).

Les autres outils d’un arbre (anomalies, lieux non localisés, doublons, convertisseur de dates…) se trouvent sur la page Outils, accessible par l’icône en forme de clé de la barre latérale de l’arbre. Voir [Outils](@/guide/tools.fr.md).

## Exporter l’arbre

Téléchargez l’arbre en GEDCOM, en GEDZIP ou en GeneWeb, choisissez le logiciel de destination et les options, et renseignez l’émetteur. Voir [Import et export](@/guide/import-export.fr.md).

## Geneanet (bureau)

**Geneanet**, dans le groupe **Exporter** de l’application de bureau, garde l’arbre en phase avec votre propre arbre sur Geneanet. Tout se passe dans une fenêtre Geneanet où vous vous connectez vous-même ; OxidGene ne voit jamais votre mot de passe, et rien n’est écrit d’un côté ni de l’autre avant votre confirmation. La version web n’affiche ni l’entrée ni la section.

### Lier l’arbre

Un arbre [importé depuis Geneanet avec ses photos](@/workflows/geneanet-with-photos.fr.md) est déjà lié : l’import le lie à votre arbre Geneanet, et le bilan de l’import le dit. Il suffit pour cela que l’export porte le nom que lui donne Geneanet, `<votre arbre>_<date>.gw`. Cliquez directement sur **Synchroniser**. Les étapes ci-dessous servent pour un arbre importé autrement, depuis un fichier GEDCOM ou GeneWeb, ou dont l’export a été renommé.

1. Téléchargez l’export GeneWeb (`.gw`) de votre arbre sur Geneanet, comme pour un [import](@/guide/import-export.fr.md).
2. Cliquez sur **Lier à mon arbre Geneanet** et choisissez le fichier `.gw`.
3. Connectez-vous à Geneanet dans la fenêtre qui s’ouvre. Une fois sur une page de votre arbre, elle en lit le nom et devient un petit panneau d’état ; si elle reste sur Geneanet, ouvrez-y votre arbre.
4. OxidGene fait correspondre les personnes de l’export à celles de votre arbre — par l’identité qu’un import Geneanet ou GeneWeb précédent a enregistrée, puis par le nom, les années et les parents, puis par leur place dans les familles — et en affiche les comptes. Deux conjoints inconnus (`? ?`) d’une même famille sont retrouvés par leurs enfants. Les personnes trouvées sur Geneanet seulement sont créées dans l’arbre, sauf si vous choisissez **Faire correspondre à une personne** (un inconnu `? ?` ne peut qu’être créé) ; celles trouvées dans votre arbre seulement attendent d’être envoyées à Geneanet, sauf si vous cochez **Garder … dans OxidGene seulement**, ou **Tout garder dans OxidGene seulement** au-dessus de la liste. Les personnes identifiées sur des photos hors de votre arbre Geneanet, qu’un import Geneanet avec ses médias a créées, ne sont pas des personnes de Geneanet : elles sont seulement comptées et restent dans OxidGene.
5. Cliquez sur **Lier**.

Un compte Geneanet ne contient qu’un arbre : il ne peut être lié qu’à un arbre d’OxidGene à la fois. Lier un deuxième arbre au même compte s’arrête à la connexion, tant que le premier n’est pas délié.

Un import Geneanet ou GeneWeb enregistre chaque personne et chaque famille telles qu’importées : la première synchronisation après la liaison distingue donc les deux côtés. Elle relit l’historique de votre arbre Geneanet depuis le jour de l’export, que Geneanet inscrit dans le nom du fichier : un export un peu ancien suffit, tant qu’il n’a pas été renommé. Sinon, liez avec un export du jour, car ce que vous auriez modifié sur Geneanet entre l’export et la liaison ne serait pas vu. Ce que vous avez modifié sur Geneanet depuis l’import arrive sous **Vers OxidGene**, ce que vous avez modifié dans OxidGene sous **Vers Geneanet**, et un champ modifié différemment des deux côtés sous **Conflits**. Un arbre importé avant qu’OxidGene ne l’enregistre, ou créé autrement, n’a pas cet état : la première synchronisation liste alors toutes les différences sous **Vers Geneanet**, et **Garder Geneanet pour tout** dans ce filtre reprend les valeurs de Geneanet.

**Délier** oublie ce qu’OxidGene garde pour synchroniser, après confirmation ; rien n’est supprimé dans l’arbre ni sur Geneanet. Ce qu’un import a enregistré de chaque personne et de chaque photo sur Geneanet reste, ainsi que le dernier état sur lequel les deux côtés s’accordaient, pour qu’une nouvelle liaison les retrouve aussitôt et distingue les modifications de chaque côté.

### Synchroniser

Cliquez sur **Synchroniser**. Connectez-vous dans la fenêtre la première fois ; elle reste ensuite connectée, même après la fermeture d’OxidGene, et ne vous le redemande que si Geneanet a fermé la session, par exemple après un changement de mot de passe. Votre connexion est conservée dans un dossier de votre compte d’utilisateur ; **Se déconnecter de Geneanet** et **Délier** l’effacent. Elle lit ce qui a changé sur Geneanet depuis la dernière fois — l’historique de l’arbre, puis chaque fiche qu’il cite, puis les médias — avec une ligne indiquant où elle en est ; fermez la fenêtre pour arrêter. La **Revue** dit d’abord ce qui a été lu sur Geneanet : depuis quelle date, combien d’entrées de l’historique, de personnes et de familles. Si Geneanet n’a pas retrouvé une personne citée par l’historique, elle est nommée juste en dessous : elle n’a pas été lue, sera relue à la prochaine synchronisation, et le remplacement de l’arbre Geneanet attend jusque-là. Rien n’est synchronisé sans que vous l’ayez choisi : ce que vous laissez demeure tel quel des deux côtés et revient à la prochaine synchronisation. Le champ de recherche trouve une personne ou un média dans toutes les listes. La revue liste les personnes et familles modifiées, sous trois filtres :

- **Conflits** : les fiches modifiées différemment des deux côtés. Un sens règle toute la fiche ; **Garder OxidGene** et **Garder Geneanet** règlent une ligne.
- **Vers OxidGene** : ce qui a changé sur Geneanet.
- **Vers Geneanet** : ce que vous avez modifié dans OxidGene. Avec **Écrire chaque modification sur Geneanet** activé (plus bas), celles que vous choisissez sont écrites sur Geneanet quand vous appliquez ; sinon elles attendent que vous l’activiez ou que vous [remplaciez votre arbre Geneanet](#remplacer-votre-arbre-geneanet).

Des filtres montrent un genre à la fois, ou **Tout**. Chacun dit combien de fiches il liste, une par personne ou famille ; **Avec médias** dit aussi combien de médias elles ont.

Sous chaque fiche, choisissez son sens : **Rien**, par défaut, **Vers OxidGene** ou **Vers Geneanet**. Pour n’envoyer qu’une fiche, donnez un sens à celle-là et appliquez. Ce que l’autre côté est seul à avoir modifié dans la fiche est conservé : un sens ne règle que les conflits.

Chaque ligne dit ce qui a changé — pour un champ d’événement, l’événement et sa date, comme *Naissance (14 juillet 1810) — Notes* — et montre la valeur d’avant, celle d’OxidGene et celle de Geneanet : **Supprimé** là où un côté a supprimé la valeur, un tiret là où elle n’a jamais existé. Un événement dont le type a changé, un décès devenu inhumation, apparaît sur deux lignes : l’ancien supprimé, le nouveau ajouté. Au-dessus de la liste, **Toute la liste** donne **Rien**, **Vers OxidGene** ou **Vers Geneanet** à toutes les fiches du filtre et de la recherche qui le peuvent, et **Avec les médias** coche tous leurs médias. Changez ensuite une fiche ou un média à part : le reste ne bouge pas, et le réglage affiche **Personnalisé**. **Annuler tous les choix**, à côté de la recherche, efface tout, médias compris. **Appliquer** écrit dans l’arbre ce que vous avez choisi et se termine sur un récapitulatif. Une source ou un lieu que ces modifications laissent inutilisé disparaît avec elles : l’ancien titre d’une source corrigée sur Geneanet, le lieu et la source d’un événement supprimé là-bas. Une source ou un lieu que vous avez saisi sans l’utiliser reste. Si vous avez modifié l’arbre pendant que la revue était ouverte, rien n’est appliqué et la revue montre à nouveau les fiches concernées.

Chaque modification écrite par une synchronisation est consignée dans l’[Historique](#historique) de l’arbre comme un import : l’historique d’une personne montre ce qui vient de Geneanet, et une restauration peut l’annuler.

**Écrire chaque modification sur Geneanet**, sur la carte, est désactivé par défaut, et de nouveau après chaque liaison. L’article 4 des conditions d’utilisation de Geneanet interdit « tout outil d’accès automatique », ce que la carte rappelle : l’activer est votre décision. Activé, **Appliquer** écrit sur Geneanet, dans la fenêtre et une à une, sous votre compte, ce que vous avez choisi d’envoyer : une ligne indique l’avancement. **Envoyer les modifications en attente** fait de même depuis la carte. Chaque personne ou famille est relue sur Geneanet juste avant son écriture : celle que vous avez modifiée sur Geneanet entre-temps n’est pas écrasée, mais laissée à la synchronisation suivante, qui montre les deux côtés. Ce que Geneanet refuse reste en attente, listé sur la carte avec le motif donné par Geneanet. Chaque passage d’écriture apparaît dans l’[Historique](#historique) de l’arbre comme un export vers Geneanet. Les personnes et familles créées dans OxidGene sont créées sur Geneanet à partir d’un proche qui y est déjà — un parent, un conjoint ou un enfant —, puis écrites en entier ; une personne sans aucun proche sur Geneanet, ou une famille d’un seul conjoint, attend, et la carte le dit. 
**Importer les personnes hors de l’arbre**, sur la carte, est désactivé par défaut. Sur Geneanet, une photo peut identifier quelqu’un qui n’est pas dans votre arbre : activé, une synchronisation crée ces personnes dans OxidGene, sans famille ; désactivé, elle les laisse de côté, ainsi que les photos qui ne montrent qu’elles.

**Les médias sont listés avec la personne ou la famille qu’ils concernent**, sous les lignes de sa fiche : un acte de naissance sous la personne, un acte de mariage sous le couple, avec l’événement et sa date. Rien n’est coché au départ. Cochez un média, ou **Tout cocher** pour cette personne : le sens donné à une personne n’envoie pas ses médias. Un média de plusieurs personnes figure sous chacune, et n’est envoyé qu’une fois. Le filtre **Avec médias** ne montre que les personnes et familles qui en ont, et permet de cocher tous ceux listés. Pour chaque média, OxidGene dit ce que fait la case :

- **à envoyer sur Geneanet** : Geneanet ne l’a pas. Une image dans un format que Geneanet n’accepte pas, comme le JPEG XL, est envoyée en JPEG, et un titre de plus de 70 caractères perd son milieu ; les vôtres ne changent pas. Il est envoyé en document **privé**, que vous pouvez rendre public sur Geneanet, une fois **Écrire chaque modification sur Geneanet** activé. Vérifiez que vous avez le droit de le partager : certaines archives l’interdisent.
- **à mettre à jour sur Geneanet** : ses personnes, ses cadres d’identification ou ses transcriptions ont changé dans OxidGene.
- **à reprendre de Geneanet** : il a changé là-bas.

Ce que vous laissez est listé à nouveau la fois suivante. La revue se termine par les médias **supprimés dans OxidGene, encore sur Geneanet** : cochez ceux à supprimer là-bas aussi. Cette suppression est définitive.

### Remplacer votre arbre Geneanet

Pour envoyer d’un coup vos modifications faites dans OxidGene, vous pouvez remplacer votre arbre Geneanet par celui-ci. C’est une opération exceptionnelle : elle remplace l’unique arbre de votre compte. Geneanet garde les liens de vos photos et documents, sauf ceux des personnes renommées depuis, qu’il liste pour que vous les reliiez. Ce que Geneanet garde et qu’un fichier GeneWeb ne peut pas contenir peut être perdu, et seul un compte Premium peut restaurer l’arbre précédent : téléchargez-en d’abord un export GeneWeb. Le fichier ne contient pas d’images : les nouvelles photos et les nouveaux documents partent un par un, avec **Écrire chaque modification sur Geneanet** activé.

1. Cliquez sur **Synchroniser** et **Appliquez** ce qui a changé sur Geneanet : le remplacement le perdrait. **Remplacer mon arbre Geneanet** apparaît après **Appliquer** dès que rien de ce qui a changé sur Geneanet n’est laissé de côté, et dans une revue qui ne liste rien pour OxidGene. Le fichier contient tout votre arbre, quels que soient vos choix dans la revue.
2. Cliquez sur **Remplacer mon arbre Geneanet**, lisez l’avertissement et confirmez. Enregistrez le fichier qu’écrit OxidGene (`<votre arbre>.gw`) ; la carte liste ce que le fichier n’a pas pu contenir.
3. Dans la fenêtre Geneanet, qui s’ouvre sur les opérations de votre arbre, choisissez « Remplacer l’arbre » et envoyez le fichier. Si la fenêtre n’est pas sur cette page, ouvrez-la depuis votre arbre. Vérifiez le nombre d’individus que Geneanet affiche à la fin ; s’il signale des documents mal reliés, suivez son bouton pour choisir leurs personnes.
4. Quand Geneanet a reconstruit votre arbre, téléchargez-en un nouvel export GeneWeb et cliquez sur **Relier après le remplacement**. OxidGene retrouve chaque personne par sa clé et repart de l’export : la synchronisation suivante ne liste, sous **Vers Geneanet**, que ce que Geneanet a changé en lisant le fichier.

Tant que vous n’avez pas relié, l’arbre ne se synchronise pas. Si vous n’avez pas envoyé le fichier, cliquez sur **Annuler le remplacement**.

## Paramètres de l’application

Les paramètres de l’application comptent sept sections : **Apparence**, **Langue**, **Pedigree**, **Noms**, **Affichage des dates**, **Options de saisie** et **API**. Toutes sauf API figurent aussi sous **Préférences globales** dans les paramètres de chaque arbre, sauf si vous êtes connecté à la version web ; c’est la même préférence aux deux endroits, et non un réglage de l’arbre, et elle vaut pour tous les arbres que vous ouvrez sur cet appareil.

Ces préférences sont conservées sur cet appareil. Sur un autre ordinateur, ou dans un autre navigateur, vous les choisissez de nouveau.

Dans la version web avec comptes, un utilisateur connecté trouve aussi en dessous un groupe **Mon compte**, décrit dans [Comptes et profil](@/guide/accounts.fr.md#votre-compte), et un administrateur de l’instance un groupe **Instance** avec une section **Utilisateurs**, décrite [au même endroit](@/guide/accounts.fr.md#gerer-les-utilisateurs-de-l-instance).

{{ <screenshot name="app-settings-dark" alt="Sélecteur de thème des paramètres de l’application, dans le thème sombre" lang={lang} /> }}

### Apparence

La carte **Thème** présente chaque thème sous forme de petite vignette d’aperçu : ses couleurs, ses polices, ses angles et ses espacements. **Clair** et **Sombre** en font partie. Cliquez sur une vignette et toute l’application change aussitôt.

OxidGene ne bascule pas de lui-même entre clair et sombre : il garde le thème que vous avez choisi.

#### Vos propres thèmes (application de bureau)

Dans l’application de bureau, vous pouvez ajouter vos propres thèmes sous forme de fichiers JSON. La section Apparence indique le dossier où les placer (`~/.config/oxidgene/themes/` sous Linux). Déposez-y un fichier et rouvrez la section : le thème apparaît avec l’étiquette **Personnalisé**. Un fichier illisible est signalé sous le sélecteur, avec la raison.

Un thème n’a besoin d’indiquer que ce qui diffère d’un thème intégré :

```json
{
  "id": "sepia",
  "name": "Sépia",
  "base": "light",
  "colors": { "orange": "#8a5a2b", "bg-deep": "#f6f0e4" },
  "style": { "heading_font": "serif", "corners": "round" }
}
```

- `id` : lettres minuscules, chiffres et `-`, différent des thèmes intégrés.
- `name` : le nom affiché sous la vignette.
- `base` : le thème intégré dont on part.
- `colors` : les couleurs à changer, uniquement en valeurs hexadécimales.
- `style` : des préréglages facultatifs pour les polices (`body_font`, `heading_font`), les angles (`corners`), les ombres (`elevation`) et la densité (`density`).

La liste complète des noms de couleurs et des préréglages figure dans la [spécification de l’interface commune](@/tech/ui-common.md) (en anglais).

### Langue

Cliquez sur une langue pour changer aussitôt celle de l’interface : English, Français, Deutsch, Español, Italiano, Nederlands, Polski ou Português. Votre généalogie elle-même (noms, notes, sources) n’est jamais traduite.

Dans la version web, une fois connecté, la langue choisie est aussi celle de votre compte : les courriels qu’OxidGene vous envoie sont écrits dans cette langue, et tout appareil où aucune langue n’a été choisie s’ouvre dans celle-ci.

#### Vos propres langues (application de bureau)

Dans l’application de bureau, vous pouvez ajouter une langue sous forme de fichier JSON portant son code, par exemple `ca.json`. La section Langue indique le dossier où le placer (`~/.config/oxidgene/languages/` sous Linux). Déposez-y le fichier et rouvrez la section pour le voir dans la liste. Partez de l’un des fichiers de langue de l’application, dans son dépôt de sources (`assets/i18n/`) : un texte absent de votre fichier s’affiche en anglais, et un fichier illisible est signalé par **Fichier de langue invalide.**

### Pedigree

**Type de pedigree** choisit la façon dont la vue arbre dessine le pedigree sur cet appareil :

- **Graphique** : **Arbre**, **Roue des ancêtres**, **Éventail**, **Roue des descendants**, **Éventail des descendants**, **Lignée**, **Lignée des descendants**, **Sablier** ou **Papillon**. Chaque vignette décrit le graphique en une ligne.
- **Thème du pedigree** : **Classique** (cartes sobres et connecteurs courbes) ou **Médiéval** (blasons et traits à l’équerre).

**Profondeur du pedigree** fixe le nombre de générations affichées à la première ouverture d’un arbre : **Générations ascendantes** (4 par défaut) et **Générations descendantes** (3 par défaut), chacune de 0 à 10. Un arbre dont vous avez déjà ajusté la vue garde ses propres profondeurs.

Voir [Le pedigree](@/guide/pedigree.fr.md) pour ce que montre chaque graphique.

### Noms

**Tri des patronymes** décide où se classe un nom de famille à particule dans les listes et le dictionnaire :

- **Particule incluse** (par défaut) : « de la Cruz » est classé à la lettre D.
- **Particule ignorée** : « de la Cruz » est classé à la lettre C.

Le nom est toujours affiché en entier ; seule sa place dans l’ordre alphabétique change.

### Affichage des dates

Comment les pages écrivent les dates, dans tous les arbres que vous ouvrez sur cet appareil. Vos dates elles-mêmes ne sont jamais modifiées, seule leur présentation change. Un **Aperçu**, sous les réglages, montre quelques dates telles que les pages les écriront.

- **Format des dates** : la date complète avec le mois abrégé (par défaut), la forme numérique (`12/03/1842`), le mois et l’année, ou l’année seule. Chaque option de la liste est écrite sous la forme qu’elle produit. La précision d’une date, comme « avant » ou « vers », est toujours écrite, quel que soit le format.
- **Symboles des événements** : avec **Oui**, les dates de vie s’écrivent `* 1842 + 1907` au lieu de `1842-1907`.
- **« Circa » pour les dates approximatives** : avec **Oui**, une date approximative s’écrit *v. 1842* plutôt que *vers 1842*.
- **Calendrier d’affichage** : **Grégorien** (par défaut), **Julien**, **Républicain** ou **Hébreu**. Une date enregistrée dans un autre calendrier est suivie de son équivalent dans celui-ci, entre parenthèses. Les années seules, comme sur les fiches du pedigree, restent grégoriennes.

### Options de saisie

Comment les formulaires vous aident pendant la saisie, dans tous les arbres que vous ouvrez sur cet appareil.

- **Suggestions de saisie** (Oui par défaut) : les champs de lieu, de nom, de prénom, de profession et de source proposent, pendant la saisie, ce que l’arbre contient déjà et les dictionnaires intégrés. Vous pouvez toujours taper autre chose.
- **Noms de famille en majuscules** (Oui par défaut) : les noms de famille s’écrivent en capitales au fil de la frappe. Avec **Non**, un nom est enregistré tel que tapé.
- **Proposer les personnes existantes** (Oui par défaut) : quand vous ajoutez un parent, un conjoint, un enfant, un frère ou une sœur depuis la vue arbre, les personnes déjà présentes sont proposées avant d’en créer une. Avec **Non**, seule une nouvelle personne est proposée.
- **Format de saisie des dates** : l’ordre des champs jour, mois et année de chaque champ de date : jour/mois/année (par défaut), jour-mois-année, année-mois-jour (ISO 8601), ou jour, mois choisi par son nom, année.
- **Calendrier de saisie par défaut** : le calendrier dans lequel commence un champ de date vide. Chaque champ peut toujours passer à un autre.

Les suggestions de lieux viennent d’un dictionnaire des lieux intégré à l’application, qui couvre douze pays. Il ne demande ni téléchargement ni accès au réseau.

### API

Cette section sert à relier d’autres programmes à OxidGene ; vous n’en avez pas besoin pour votre généalogie au quotidien.

- **Spécification OpenAPI** ouvre la description de l’API REST.
- **Connecter un client** donne l’adresse de l’API et un exemple de commande à copier.
- Dans l’application de bureau, la section affiche aussi un **Jeton d’accès**. Quiconque le détient peut lire et modifier tous les arbres tant que l’application est ouverte : ne le confiez qu’à des outils de confiance. L’adresse et le jeton changent à chaque démarrage de l’application.
- Dans la version web, l’adresse GraphQL et un exemple sont également indiqués.

La carte **Assistant IA (MCP)**, dans l’application de bureau, donne la commande qui permet à un assistant IA de lire vos arbres, et indique comment l’autoriser aussi à les modifier. Voir [Assistant IA](@/guide/assistant.fr.md).

En savoir plus : [spécification des paramètres de l’arbre](@/tech/ui-settings.md), [spécification des paramètres de l’application](@/tech/ui-app-settings.md) (en anglais).
