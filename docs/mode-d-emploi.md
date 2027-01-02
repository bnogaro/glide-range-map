# Mode d'emploi

Ce programme gratuit imprime une carte aéronautique avec des cercles autour des terrains. Sur chaque cercle est écrite
l'altitude minimale pour rejoindre le terrain en planeur.

Comptez une première carte en cinq étapes :
[installer](#1-installer-le-programme), [télécharger les terrains](#2-télécharger-les-terrains),
[ajouter le fond de carte](#3-ajouter-le-fond-de-carte), [choisir votre terrain](#4-choisir-votre-terrain),
[imprimer](#5-enregistrer-et-imprimer). Les fois suivantes, le programme retrouve vos fichiers : il ne reste que les deux
dernières.

> **Cette carte ne remplace pas la carte officielle en vigueur.** Les altitudes ignorent toujours le vent. Lisez
> [ce que les cercles comptent](#ce-que-les-cercles-comptent) avant de voler avec.

Les images montrent une carte inventée, car celles du SIA ne peuvent pas être reproduites ici.

## 1. Installer le programme

Ouvrez la [page de téléchargement](https://github.com/bnogaro/glide-range-map/releases/latest). En bas, sous « Assets »,
cliquez sur le fichier de votre ordinateur.

### Windows

1. Téléchargez le fichier qui finit par `windows.zip`.
2. Ouvrez le dossier Téléchargements. Faites un clic droit sur le fichier, puis **Extraire tout**.
3. Dans le nouveau dossier, ouvrez **Glide Range Map**.
4. La première fois, Windows affiche « Windows a protégé votre ordinateur ». C'est normal : le programme n'a pas de
   signature payante. Cliquez sur **Informations complémentaires**, puis sur **Exécuter quand même**.

### Mac

1. Téléchargez le fichier qui finit par `macos.zip`, et ouvrez-le.
2. Glissez **Glide Range Map** dans le dossier Applications, et ouvrez-le.
3. La première fois, le Mac refuse de l'ouvrir. Allez dans **Réglages Système**, puis **Confidentialité et sécurité**, et
   cliquez sur **Ouvrir quand même**. Avant macOS 15, faites plutôt un clic droit sur le programme, puis **Ouvrir**.

### Linux

Téléchargez le fichier qui finit par `linux.tar.gz`, décompressez-le et lancez `glide-range-map`.

## 2. Télécharger les terrains

À l'ouverture, cliquez sur **Carte simple**.

![Les trois choix de l'accueil : carte simple, livret de vol et règle de finesse](images/accueil.png)

Cliquez ensuite sur le bouton bleu **Télécharger pour une région…**, puis choisissez votre région dans la liste. Le
programme ajoute les terrains, le relief et les espaces aériens. Cela peut prendre quelques minutes.

| Le bouton bleu | La liste des régions |
| --- | --- |
| ![La partie Fichiers, avec le bouton bleu en haut](images/fichiers.png) | ![La liste des régions, où la France est en premier](images/region.png) |

## 3. Ajouter le fond de carte

Le fond de carte est un PDF du SIA, l'organisme officiel. Il est gratuit, mais il faut le « commander » :

1. Ouvrez la page des
   [cartes au 1:250 000 du SIA](https://www.sia.aviation-civile.gouv.fr/produits-numeriques-en-libre-disposition/cartes-sia-1-250-000.html).
2. Créez un compte, ou connectez-vous.
3. Ajoutez votre carte au panier et validez la commande. Le prix est de 0 €.
4. Téléchargez le PDF.

Prenez la carte où se trouve votre terrain : Lyon, Marseille, Nice, Paris, Strasbourg ou Toulouse. Si aucune ne convient,
les cartes **France Nord** et **France Sud** du SIA, au 1:1 000 000, marchent aussi. Elles sont moins détaillées, et la
Corse n'y est pas utilisable.

Dans le programme, sur la ligne **Fond de carte**, cliquez sur **Ajouter…** et choisissez ce PDF.

> Le programme reconnaît la 2e édition de 2026. Pour une autre, il ouvre « Placer le fond de carte » et demande de
> montrer au moins quatre terrains : choisissez un terrain, cliquez près de lui, puis exactement au milieu de son
> symbole. Demandez de l'aide à quelqu'un du club si c'est la première fois.

## 4. Choisir votre terrain

La carte apparaît. Au-dessus, à la question **Pour quel terrain est la carte ?**, ouvrez la liste, tapez le début du nom ou
le code, comme LFMG, et cliquez sur votre terrain.

![La carte, avec au-dessus la liste pour choisir son terrain](images/terrain.png)

Si vous cliquez sur la carte, elle se déplace à cet endroit. Pour revenir en arrière, cliquez sur **Annuler**, en haut à
droite.

À gauche, chaque titre ouvre des réglages. Pour commencer, deux suffisent :

- **Centre et page** : la taille du papier et l'échelle ;
- **Cercles** : les finesses et la marge au-dessus du terrain. Mettez une finesse prudente pour votre planeur.

## 5. Enregistrer et imprimer

1. Cliquez sur **Enregistrer le PDF…** et choisissez où le ranger, par exemple sur le Bureau.
2. Ouvrez ce fichier et imprimez-le. Dans la fenêtre d'impression, choisissez **Taille réelle** ou **100 %**, jamais
   « Ajuster à la page ».
3. Mesurez la barre d'échelle avec une règle. Sa longueur est écrite dessous, ici 4 cm. Si elle est plus courte,
   l'imprimante a réduit la carte : recommencez à 100 %.

![La barre d'échelle imprimée : 10 km font 4 cm](images/echelle.png)

## Lire la carte

![Des cercles autour de Montagne Noire, avec les altitudes pour les finesses 10 et 20](images/lire-la-carte.png)

Sur le premier cercle autour de Montagne Noire, à 5 km, il est écrit :

- **10: 1250** : avec une finesse de 10, il faut au moins 1250 m pour rejoindre le terrain ;
- **20: 1000** : avec une finesse de 20, il faut au moins 1000 m.

Ce sont des altitudes QNH, avec la marge déjà comptée : vous arrivez 300 m au-dessus du terrain, si vous n'avez pas changé ce
réglage. Entre deux cercles, lisez le plus grand des deux.

Les lignes grises séparent deux terrains voisins. Dessus, la même altitude suffit pour rejoindre l'un ou l'autre. Un point
noir donne l'altitude à l'endroit le plus bas de la ligne, puis comptez les barres.

### Ce que les cercles comptent

- **Le vent** n'est jamais compté.
- **Le relief** est compté si son fichier est là, ce que fait le téléchargement de l'étape 2. Les cercles se déforment
  alors pour passer à côté des montagnes, ou au-dessus.
- **Les espaces aériens** aussi. Les classes E et G et les RMZ sont autorisées au départ. Les autres bloquent le passage :
  autorisez-les dans la partie **Espaces aériens**, si vous avez le droit d'y voler.

Le texte sous la carte dit ce qui est compté sur la vôtre.

## Questions fréquentes

**Mon terrain n'a pas de cercles.** Cliquez sur le bouton orange au-dessus de la carte, qui dit pourquoi. Le plus
souvent, il est dans une zone qui n'est pas autorisée : ouvrez **Espaces aériens** et autorisez-la si vous le pouvez.

**Mon terrain n'est pas dans la liste.** Seuls les terrains qui sont sur le fond de carte sont proposés. Prenez la
carte de la bonne région.

**Une date est orange sous un fichier.** Il en existe peut-être un plus récent. Pour les espaces aériens, refaites l'étape
2. Pour le fond de carte, regardez si le SIA a une nouvelle édition.

**Un message rouge parle de la connexion.** Vérifiez qu'internet marche dans votre navigateur, puis réessayez.

**Comment mettre à jour le programme ?** Refaites l'étape 1, et remplacez l'ancien programme par le nouveau. Vos fichiers et
vos réglages sont gardés.

**Cela ne marche toujours pas.** Cliquez sur **Détails** à côté du message rouge, puis sur **Copier le texte**. Envoyez ce
texte à la personne qui vous a donné le programme, ou
[signalez le problème](https://github.com/bnogaro/glide-range-map/issues/new) si vous avez un compte GitHub.

## Aller plus loin

- **Livret de vol**, à l'accueil : plusieurs cartes, les cartes VAC et vos check-lists dans un livret A5 ou A6. Le programme
  vous guide étape par étape.
- **Règle de finesse**, à l'accueil : une règle à découper, à poser sur la carte pour lire la distance et l'altitude perdue.
- Tous les détails sont dans la [documentation de référence](reference.md), en anglais.
