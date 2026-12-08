# Notes de version

Toutes les nouveautés de Plume, version après version (en anglais : [CHANGELOG.md](CHANGELOG.md)). Le site les affiche sur sa page « Notes de version ».

## 1.8.1 - 2026-12-08

**Lire sur un autre appareil, un import plus clair, et la fin de la revue de sécurité.** Plume Music peut envoyer son son vers n'importe quelle sortie du PC et connecter lui-même une enceinte Bluetooth déjà jumelée. Les points que la revue de la 1.8.0 avait laissés ouverts sont corrigés.

### Plume Music
- **Lire sur** : un nouveau bouton à côté du volume liste toutes les sorties son que Windows connaît (haut-parleurs, casque, écran, Bluetooth). En choisir une y déplace tout de suite le son de Plume Music, sans changer le réglage de Windows, et le choix est retenu. Une enceinte ou un casque Bluetooth jumelé mais pas connecté a son bouton *Connecter* : une fois connecté, le son y passe tout seul. Si l'appareil disparaît pendant un titre, le son revient sur la sortie de Windows et Plume Music le dit. Un appareil neuf se jumelle toujours dans Windows.
- **Import** : la ligne Spotify dit maintenant simplement *Lien : tous les titres*, comme les autres services. Copier les titres depuis Spotify n'est proposé que si un import revient incomplet, avec le nombre de titres manquants.

### Corrections
- **Plume Music** : le champ de recherche n'affiche plus de rectangle gris à l'intérieur pendant la saisie.
- **Plume Notepad** : quand un autre programme a modifié un fichier ouvert, l'enregistrement demande : garder votre texte, ou recharger le fichier (votre texte passe alors dans un nouvel onglet ; rien n'est perdu). Un fichier que vous n'avez pas modifié est rechargé tout seul. Un fichier qui mélange plusieurs sortes de fins de ligne garde chacune à l'enregistrement, et un fichier ouvert puis enregistré sans changement reste identique, octet pour octet. Un texte illisible dans l'encodage du PC est maintenant signalé au lieu d'être modifié en silence.
- **Plume Media** : faire pivoter un PNG, un TIFF ou un BMP garde sa profondeur de couleur, son profil de couleur et ses informations (date de prise de vue, appareil, résolution). Quand un format ne peut pas tout garder, Plume Media demande avant de réécrire le fichier, et peut faire pivoter l'image dans l'appli seulement.
- **Plume PDF** : enregistrer un PDF protégé garde exactement sa protection (même chiffrement, mêmes permissions, même mot de passe propriétaire). Quand elle ne peut pas être gardée, Plume PDF demande avant d'enregistrer une copie sans protection ; il n'en écrit jamais une plus faible en silence.
- **Plume FEx** : envoyer des fichiers vers un serveur demande maintenant avant de remplacer un fichier déjà présent (remplacer, garder les deux, ignorer), car un serveur n'a pas de corbeille. Ouvrir depuis un serveur un fichier qui peut lancer des programmes demande d'abord. Une archive qui a besoin de plus de place que le disque n'en a, ou qui contient plus qu'elle ne l'annonce, est refusée et ne laisse rien derrière elle.
- **Plume Boost** : annuler un changement remet exactement la valeur qui était là, quelle que soit sa nature.
- **Plume Passwords** : *Déverrouiller avec Windows Hello* dit maintenant clairement que c'est moins sûr que le mot de passe maître : un programme lancé sous votre compte pourrait ouvrir le coffre.
- **Plume Convert, Plume Cut, Plume Music, Plume Web** : FFmpeg n'est installé que si le fichier téléchargé est exactement celui attendu, et yt-dlp seulement quand sa propre version confirme le fichier.

### En coulisses
- **Le désinstalleur de Plume Web** peut maintenant être testé sans toucher au vrai PC, et il l'est : il laisse les autres applis et leurs fichiers tranquilles.

## 1.8.0 - 2026-12-07

**Des pages d'artiste, des mixes faits pour vous, les playlists de la communauté, et un rapport envoyé en un clic.** Plume Music ouvre la page d'un artiste depuis n'importe quel nom, compose de nouveaux mixes chaque jour et montre les playlists que les gens partagent. Les playlists Spotify s'importent en entier, quelle que soit leur longueur. Dans Plume Suite, un problème ou une suggestion part directement à l'équipe Plume.

### Plume Music
- **Pages d'artiste** : cliquez sur le nom d'un artiste partout (titres, file d'attente, lecteur, En cours) pour ouvrir sa page : titres les plus écoutés, tous ses albums et singles, clips, artistes similaires, et vos propres titres de lui. Elle fonctionne aussi hors ligne, avec ce que contient votre bibliothèque.
- **Des mixes faits pour vous** : l'accueil propose de nouveaux mixes chaque jour, composés sur votre PC à partir de ce que vous écoutez : autour de vos artistes préférés, les titres que vous écoutez beaucoup ces temps-ci, ceux que vous n'avez pas écoutés depuis un moment, des nouveautés proches de vos goûts, et vos genres préférés. Ils arrivent après quelques jours d'écoute.
- **Playlists de la communauté** : l'accueil montre des playlists choisies par l'équipe Plume parmi celles que vous partagez. Pour partager l'une des vôtres, ouvrez son menu et choisissez *Partager sur Plume Music* : vous voyez exactement ce qui part avant l'envoi (le nom des titres, jamais un chemin de fichier, rien sur votre PC).
- **Les playlists Spotify de plus de 100 titres s'importent en entier** : Plume Music lit la page publique de la playlist comme un visiteur la voit, dans une page cachée (une playlist de 1 589 titres a été lue en 30 secondes environ). Quand ce n'est pas possible, l'import dit combien de titres il a trouvés sur combien.
- **Des titres proches de celui que vous cherchiez** : un titre lancé depuis une recherche est maintenant suivi de titres similaires (même artiste et artistes proches) au lieu des autres résultats. Avec la *Lecture automatique* désactivée, rien ne change.
- **Réorganiser la file d'attente** : faites glisser un titre dans *À suivre*, ou utilisez Alt + ↑/↓. Le menu d'un titre propose *Lire ensuite* et *Retirer de la file d'attente*.
- **Plus léger et plus rapide** : Plume Music ne se redessine plus sans arrêt quand un titre sans pochette est à l'écran. Au repos, le processeur passe d'environ 74 % d'un cœur à moins de 1 % (mesuré avec une bibliothèque de 2 300 titres), les pages se dessinent 2 à 4 fois plus vite, et les résultats de recherche arrivent environ 0,2 s plus tôt.
- **Longs imports** : un import peut être annulé et garde les titres déjà trouvés. Quand un service demande de ralentir, l'import attend puis reprend.

### Plume Suite
- **Envoyer un rapport ou une suggestion** : *Réglages > Réparer > Signaler un problème* propose maintenant le choix entre un problème et une suggestion, une place pour vos propres mots, et un bouton **Envoyer**. Cela part au Discord de l'équipe Plume, seulement quand vous appuyez sur Envoyer, et c'est exactement ce que la fenêtre affiche : ni nom, ni fichier. Copier, Enregistrer dans un fichier et Ouvrir Discord restent là.

### Sécurité
Le code de chaque appli a été relu ligne par ligne, à la recherche de ce qu'un fichier, une page web ou un autre programme pourrait faire contre vous. Ce qui a été trouvé est corrigé dans cette version.
- **Plume Web** : une page web ne peut plus piloter l'interface du navigateur. Les mots de passe enregistrés ne sont proposés que sur le site exact où ils ont été enregistrés, jamais sur une page non chiffrée (http), et sont remplis quand vous cliquez dans le champ ou choisissez le compte. Les fenêtres popup affichent leur adresse et restent à l'écran. Une page ne peut plus ouvrir ou fermer d'onglets, écrire de fichiers ni remplir votre liste de lecture sans votre clic. La barre d'adresse montre toujours la page réellement affichée. La protection SmartScreen est réactivée. Une extension affiche son nom et les sites auxquels elle aura accès avant d'être ajoutée.
- **Plume Passwords** : le raccourci de saisie automatique vous laisse toujours choisir l'identifiant (Entrée saisit le meilleur), car une page web peut imiter le titre de sa fenêtre. Le bouton Saisie auto indique la fenêtre où il va saisir.
- **Plume Backup** : *Restaurer à sa place* n'écrit plus que dans les dossiers sauvegardés de ce PC, et montre où avant le clic. Un disque de sauvegarde modifié par quelqu'un d'autre ne peut plus envoyer de fichiers ailleurs, et les liens placés dans un dossier de sauvegarde sont refusés.
- **Plume Drop** : un téléphone que vous acceptez reçoit maintenant sa propre clé secrète du PC, exigée à chaque requête : connaître son nom ne suffit plus. Après cette mise à jour, chaque téléphone est redemandé une fois. Les fichiers reçus portent la marque « provenant d'Internet » de Windows et perdent les caractères cachés de droite à gauche, un fichier n'en remplace jamais un autre, et des inconnus sur le Wi-Fi ne peuvent plus occuper les connexions des téléphones.
- **Plume Viewer** : les codes faux bloquent l'adresse d'où ils viennent, plus votre PC. Quand quelqu'un se connecte, Plume Viewer passe toujours au premier plan et dit qui, même en arrière-plan.
- **Plume Boost** : la liste d'annulation et les instantanés ne peuvent remettre que des réglages que Plume Boost change lui-même ; tout le reste trouvé dans ces fichiers est refusé et signalé.
- **Plume FEx** : *Ouvrir dans le terminal* sur un dossier dont le nom contient un `;` ne peut plus lancer un autre programme. Un téléchargement depuis un serveur ne remplace jamais un fichier du même nom, et porte la marque « provenant d'Internet » de Windows.
- **Plume Suite** : *Changer de PC* refuse les fichiers abîmés ou trafiqués, vérifie l'espace libre avant, et annonce les extensions de navigateur qu'un fichier contient avant de restaurer. Plume Suite ne lance jamais deux installations à la fois, et n'installe qu'une version plus récente.
- **Plume Music** : la page cachée qui lit une playlist Spotify ne peut aller nulle part ailleurs, ne télécharge rien, et se voit refuser toute autorisation. Les noms et les mots partagés avec la communauté perdent les caractères cachés, et les liens qu'ils contiennent ne sont pas cliquables dans le Discord de l'équipe Plume.
- **Plume Cut, Plume Create, Plume PDF, Plume Media, Plume Calendar** : un fichier fabriqué pour fermer l'appli, remplir la mémoire ou joindre un partage réseau est maintenant refusé.

### Corrections
- **Plume Suite** : retirer Plume Web n'efface plus que les données du navigateur, jamais celles d'une autre appli Plume (Passwords, Music, Notepad…). La langue choisie dans un fichier de réglages écrit à la main (avec des espaces) est reconnue, et *Langue de Windows* choisie dans Plume Suite l'emporte désormais sur la langue choisie dans Plume Web, dans toutes les applis.
- **Toutes les applis** : une appli pouvait occuper tout un cœur du processeur, et ne plus répondre, pendant qu'une fenêtre de choix de fichier ou de dossier de Windows était ouverte. Les champs de texte n'affichent une barre de défilement que quand le texte en a besoin.
- **Plume Music** : le nom d'un artiste avec certaines lettres (comme İ) ne ferme plus l'appli. *Lire ensuite* et *Retirer de la file d'attente* agissent sur le titre dont vous avez ouvert le menu, même si la file a bougé entre-temps. Une bibliothèque illisible est mise de côté, jamais écrasée. La fenêtre de partage liste tous les titres qui seront envoyés.
- **Plume Notepad** : les textes non enregistrés ne sont plus perdus quand la liste des onglets ouverts ne peut pas être lue au démarrage : ils sont rouverts. L'enregistrement écrit d'abord le nouveau fichier à côté de l'ancien : un enregistrement raté ne laisse jamais un fichier vide ou à moitié écrit. Désinstaller Plume Notepad rend le Bloc-notes à Windows, ou le garde et explique comment faire.
- **Plume Clean** : *Dossiers vides* supprime maintenant vraiment les dossiers cochés (il ne faisait rien avant), et jamais un dossier qui a reçu un fichier entre-temps. *Fichiers temporaires* refuse un dossier temporaire qui serait un disque ou votre propre dossier. Une copie de chaque groupe de doublons reste toujours, et une copie modifiée depuis la comparaison est gardée.
- **Plume Calendar** : un calendrier abonné avec un caractère inhabituel dans une date ne ferme plus l'appli à chaque démarrage. Une liste de calendriers illisible est reconstruite à partir de vos événements au lieu d'être remplacée par une liste vide.
- **Plume Passwords** : un champ 2FA importé avec des lettres accentuées ne ferme plus l'appli.
- **Plume Viewer** : un mot de passe qui ressemble à un code (8 lettres et chiffres) fonctionne.
- **Plume FEx** : annuler un collage ou une suppression ne peut plus toucher un fichier plus récent du même nom.
- **Plume PDF** : diviser n'écrit jamais par-dessus un fichier du même nom.
- **Plume Clipboard, Plume Boost** : un historique ou une liste d'annulation illisible est mis de côté, jamais écrasé.
- **Plume Task** : une très longue entrée de démarrage ne cache plus celles qui la suivent.

### En coulisses
- **Deux petits relais sur le site** transmettent à Discord les rapports et les playlists partagées, pour qu'aucune adresse secrète ne se trouve dans les applis. Ils refusent tout ce qui n'est pas ce que les applis envoient, et les mentions et liens d'invitation dans ce que les gens écrivent sont rendus inoffensifs.

## 1.7.0 - 2026-12-06

**Le verre dans toutes les applis, un accueil au premier lancement, et des mises à jour qui ne laissent rien traîner.** Un seul interrupteur dans Plume Suite donne à chaque appli Plume des panneaux de verre dépoli sur un fond doux à sa couleur. Un nouveau PC est accueilli par un écran pour choisir la langue et l'apparence. Et quand quelque chose ne va pas, Plume Suite prépare un rapport que vous lisez avant de le partager.

### Toutes les applis
- **Verre** : *Réglages > Apparence > Verre* dans Plume Suite transforme les cartes, les menus et les dialogues en panneaux de verre dépoli, sur un fond doux à la couleur de chaque appli, en clair comme en sombre. Désactivé par défaut. Plume Suite change tout de suite, les autres applis à leur prochaine ouverture.
- **Ce que ça coûte** : sur notre PC d'essai, environ une milliseconde de plus par image dessinée et 10 à 20 Mo de mémoire en plus par appli. Rien n'est dessiné tant qu'une fenêtre ne bouge pas, avec ou sans verre.

### Plume Suite
- **Un accueil au premier lancement** : la première fois que Plume Suite s'ouvre sur un PC, un écran propose la langue (les onze, celle de Windows déjà choisie), le thème et le Verre, appliqués à chaque clic. *Commencer* ouvre Plume Suite comme d'habitude. L'écran s'affiche une seule fois, et jamais après une mise à jour.
- **Signaler un problème** : *Réglages > Réparer > Signaler un problème* écrit un court texte sur votre PC et vos applis Plume (versions, Windows, échelle d'affichage, langue, apparence, carte graphique, mémoire) et vous le montre en entier avant quoi que ce soit d'autre. Copiez-le, enregistrez-le dans un fichier, ou ouvrez le Discord de Plume pour le poster. Plume n'envoie rien de lui-même, et le rapport ne contient ni nom, ni dossier à vous, ni nom de fichier, ni historique.
- **Les mises à jour ne laissent rien traîner** : après une mise à jour, Plume Suite supprime les anciens fichiers de programme qu'il avait dû mettre de côté et l'installeur qu'il avait téléchargé (environ 10 Mo restaient sur le disque à chaque mise à jour jusqu'ici). La désinstallation emporte aussi ces installeurs. Vos réglages et vos données restent, comme toujours.
- **Les applis de fond suivent la mise à jour** : une appli ouverte pendant une mise à jour (Plume Launcher derrière son raccourci, Plume Clipboard) continuait de tourner sur la version d'avant jusqu'à sa fermeture ou la fin de session. Plume Suite dit maintenant lesquelles, et un bouton les relance sur la nouvelle version, après leur avoir dit d'enregistrer. Une appli peut-être occupée (une sauvegarde, une chanson, un export) n'est jamais fermée à votre place : Plume Suite vous demande de la fermer et de la rouvrir.

### Plume Music
- **Suit le Verre** : avec le Verre activé dans Plume Suite, Plume Music affiche son propre Liquid glass. Son interrupteur dans *Réglages* décide à nouveau dès que vous y touchez.
- **Un fondu enchaîné qui se voit** : avec le *Fondu enchaîné* activé, le clip, les paroles, la pochette, le titre et les couleurs passent d'une chanson à la suivante en même temps que le son, au lieu de changer en retard d'un coup. Les paroles et le clip de la chanson suivante sont prêts quelques secondes à l'avance, même sans fondu.
- **Plus de chansons ont leur clip** : Plume Music ne prenait que ce que YouTube Music appelle un clip officiel. Il prend maintenant aussi le clip qu'un artiste a posté sur sa propre chaîne ordinaire, et le clip officiel posté par un label ou un réalisateur dont YouTube a vérifié la chaîne. Un titre écrit un peu différemment ne cache plus un clip, un clip avec des scènes peut durer jusqu'à trois minutes de plus que la chanson, et une chanson sans clip est recherchée à nouveau après trois jours au lieu de trente. Les vidéos de paroles, l'audio avec la pochette, les republications et les « récaps » restent refusés.

### Plume Web
- **Verre** : la page Nouvel onglet, les menus, les pages de réglages et les barres autour d'une page suivent aussi le Verre. Les pages web elles-mêmes ne sont jamais teintées, et le réglage Contraste élevé de Plume Web coupe le verre.

### Plume Launcher
- **Sa barre de recherche en verre** : avec le Verre activé, la barre est un panneau de verre comme les fenêtres des autres applis.

### Corrections
- **Plume Calendar** : dans l'agenda, le libellé « Toute la journée » n'est plus coupé (en français et en italien).
- **Plume Create** : les libellés et les aides qui étaient coupés en allemand, en polonais, en français et en japonais tiennent maintenant (graisses du texte, options des outils, notes d'export, noms des modèles), et l'aide de l'outil Cloner ne se pose plus sur un curseur.
- **Plume Notepad** : F5 écrit l'heure et la date comme la région de votre Windows. Hors du français, c'était toujours la forme américaine.
- **Plume Boost** : deux explications corrigées (le mode Performances élevées garde le processeur à pleine vitesse sur secteur ; le Mode d'alimentation de Windows 11 est un choix dans les Paramètres, pas un curseur), et une phrase sur les fenêtres que sept langues avaient comprise comme « Windows ».

### En coulisses
- **Des mises à jour testées pour de vrai** : avant chaque sortie, un test installe maintenant la 1.5.0 publiée, la laisse se mettre à jour toute seule en 1.6.0 puis vers la nouvelle version, revient d'une version en arrière et désinstalle, en vérifiant chaque fichier, les réglages et un plan de sauvegarde à chaque étape.

## 1.6.0 - 2026-12-05

**Onze langues, votre récap, et un Plume Suite plus complet.** Toutes les applis, l'installeur et Plume Web parlent maintenant onze langues. Plume Suite gagne une page Aujourd'hui, une apparence commune à toutes les applis, une page pour ce qui démarre avec Windows et pour les raccourcis clavier, de quoi tout emporter sur un autre PC, et la réparation. Plume Music montre le récap de vos écoutes, traduit les paroles ou les lit en lettres latines, et affiche le vrai clip de l'artiste, calé sur le son.

### Toutes les applis
- **Neuf langues de plus** : Español, Deutsch, Italiano, Português, Nederlands, Polski, Türkçe, 日本語 et 简体中文 rejoignent le français et l'anglais. Plume suit la langue de Windows ; pour en choisir une autre, cliquez sur le nom de la langue en bas de Plume Suite. Le réglage Langue de chaque appli les propose maintenant toutes, et « Système » suit ce choix. L'installeur les parle aussi. Un texte pas encore traduit s'affiche en anglais ; les notes de version restent en français et en anglais.
- **Traduit par IA** : ces neuf langues n'ont pas encore été relues par une personne dont c'est la langue. Si un texte sonne faux, dites-le sur Discord, ou corrigez-le vous-même : une traduction, c'est une ligne d'un fichier JSON dans `tools/i18n` sur GitHub.
- **Une apparence pour toutes les applis** : *Réglages > Apparence* dans Plume Suite règle une fois le thème (comme Windows, clair, sombre), la couleur d'accent et la taille du texte et de l'interface (de 90 à 150 %). Plume Suite change tout de suite, les autres applis à leur prochaine ouverture. Le thème ou la couleur réglés dans une appli gardent la priorité.

### Plume Suite
- **Trois onglets** : Applis, Aujourd'hui et Réglages, dans la barre de titre.
- **Aujourd'hui** : une ligne par appli qui a quelque chose à dire maintenant : le titre en cours, votre prochain rendez-vous, la dernière sauvegarde et la prochaine, un fichier tout juste reçu, un appareil connecté à ce PC, un export en cours, les mails non lus, l'espace libre sur le disque. Un clic ouvre l'appli. Tout est lu sur votre PC ; rien de vos mots de passe, des objets de vos mails ni du presse-papiers n'est jamais affiché.
- **Démarrage et raccourcis** : quelles applis Plume démarrent avec Windows, chacune avec son interrupteur, et tous les raccourcis clavier qui marchent partout, avec un avertissement quand deux applis veulent les mêmes touches ou quand Windows les utilise déjà.
- **Plus de choix sur la carte de chaque appli** (les trois points) : ajouter l'appli au bureau ou l'en retirer, la démarrer avec Windows, ouvrir son dossier de données.
- **Changer de PC** : enregistre les réglages et les données des applis de votre choix dans un seul fichier, protégé par un mot de passe si vous voulez, et les remet sur un autre PC en gardant de côté ce qui s'y trouvait, pour pouvoir annuler. Les caches sont laissés de côté. Ce que Windows attache à ce PC ne peut pas suivre, et la page le dit avant d'enregistrer : les connexions aux sites dans Plume Web, les mots de passe des comptes mail, l'historique chiffré du presse-papiers.
- **Réparer** : compare chaque fichier installé à l'installeur gardé sur votre PC, montre ce qui manque ou est abîmé, et le remet en état sans toucher à vos données. Si l'installeur gardé est abîmé, il est téléchargé de nouveau et vérifié.
- **Revenir à la version précédente** : à partir de la prochaine mise à jour, Plume Suite garde l'installeur précédent, et *Réglages > Réparer* y revient en un clic, après vous avoir dit ce que cela implique.

### Plume Music
- **Récap** : une nouvelle page avec votre temps d'écoute, vos artistes, titres et genres préférés, le jour et l'heure où vous écoutez le plus et votre meilleure série, pour ce mois, cette année ou depuis le début. *Enregistrer en image* en fait une carte à partager. Il se construit à partir d'un historique d'écoute gardé sur votre PC seulement, jamais envoyé ; à désactiver ou à effacer dans *Paramètres > Historique d'écoute*.
- **Pour vous suit ce que vous écoutez vraiment** : les mix et les suggestions tiennent maintenant compte des titres joués récemment, pas seulement de vos playlists, et un artiste que vous passez sans cesse compte moins.
- **Traduire les paroles** : *Traduire* dans le panneau des paroles affiche chaque ligne dans votre langue sous l'originale. Gratuit et sans compte pour deux ou trois chansons par jour (le service MyMemory, qui garde le texte qu'il reçoit) ; collez votre propre clé DeepL dans *Paramètres > Traduction des paroles* pour davantage. Rien n'est envoyé avant votre clic, et une traduction est gardée pour ne jamais être redemandée.
- **Les paroles en lettres latines** : pour les paroles en coréen, en kana japonais, en russe, ukrainien, bulgare, serbe et en grec, *Lettres latines* affiche la lecture de chaque ligne en dessous, calculée sur votre PC. Les kanji restent tels quels ; le chinois et l'arabe ne sont pas lus.
- **Le bon clip** : seul le vrai clip de l'artiste est affiché. Les vidéos de paroles, les mises en ligne « audio », les visualizers et les chaînes qui republient des chansons sont refusés, et dans le doute il n'y a pas de clip plutôt qu'un mauvais. Les clips choisis par la 1.5.0 sont revérifiés une fois.
- **Calé sur le son** : l'image suit maintenant la chanson du début à la fin, à quelques millisecondes près, y compris dans les clips qui ont une scène en plus au milieu, après un saut dans la chanson et après une pause.
- **Suggestions** : la page Rechercher, avant de taper, montre des mix faits pour vous et des titres que vous n'avez pas encore. Un mix s'enregistre comme playlist en un clic. Pour connaître leur genre, les titres et artistes de vos chansons sont envoyés à la recherche publique d'Apple ; à désactiver dans *Paramètres > Suggestions pour vous*.
- **Les chansons démarrent plus vite** : une chanson que vous pointez, ou l'une des premières de la page, démarre maintenant en moins d'une demi-seconde au lieu d'environ deux.
- **Scène** : les lettres de verre tremblent, une par une, quand les basses sont fortes. *Paramètres > Les lettres tremblent sur les basses* règle la force : désactivé, doux, normal ou fort.
- **Corrigé** : une chanson était parfois passée juste à son démarrage, quand un autre programme (un antivirus, un outil de synchronisation) tenait son fichier un instant. Plume Music attend maintenant qu'il le libère.

### Plume Web
- **Ses fenêtres dans votre langue** : les messages qui ne viennent pas de la page (désinstallation, téléchargements, import, mises à jour, page de concentration, boutons du lecteur) suivent maintenant la langue eux aussi, et le premier lancement propose les onze langues.
- **Suit l'apparence de Plume Suite** : tant que son thème, sa couleur d'accent et la taille de son interface sont à leur valeur par défaut, Plume Web prend ceux choisis dans Plume Suite.

### Installeur
- **Des erreurs plus claires** : « un fichier de Plume est encore utilisé » et « cet installeur est abîmé » sont maintenant dits en clair, dans votre langue.
- **Son numéro de version est juste** dans toutes les compilations (il pouvait en afficher un plus ancien).

## 1.5.0 - 2026-12-04

**Sur scène.** Plume Music a maintenant une scène : le clip seul, avec les paroles en verre. Les paroles s'allument mot par mot, la barre des tâches a ses boutons de lecture, votre chanson s'affiche sur Discord, et les clips comme les chansons démarrent plus vite.

### Plume Music
- **Scène** : cliquez sur *Scène* dans « En cours » (ou appuyez sur K) et il ne reste que le clip, avec la ligne chantée au milieu. Ses mots arrivent un par un, chaque lettre est un morceau de verre transparent qui déforme le clip derrière elle. Deux styles : la ligne qui se remplit, ou un mot à la fois. Échap pour revenir.
- **Paroles mot par mot** : la ligne chantée se remplit maintenant mot par mot, dans le panneau des paroles et dans le style « karaoké » des paroles sur vos jeux. Quand YouTube a des sous-titres pour la chanson, chaque mot s'allume au moment où il est vraiment chanté (une vingtaine de secondes pour les trouver la première fois, puis ils sont gardés) ; sinon les mots sont répartis sur leur ligne. Les fichiers de paroles avec un temps par mot (LRC étendu) sont lus aussi.
- **Boutons dans la barre des tâches** : survolez Plume Music dans la barre des tâches pour précédent, lecture ou pause, et suivant, sans ouvrir la fenêtre.
- **Votre chanson sur Discord** : le titre, l'artiste et la pochette sur votre profil Discord, avec un bouton « Écouter sur Plume Music », et « Rejoindre la Jam » pendant une Jam. À désactiver dans *Paramètres > Jam*.
- **Les clips arrivent bien plus vite** : plus de deux fois plus vite pour une nouvelle chanson, environ une demi-seconde pour la chanson suivante de la file, et tout de suite pour un clip déjà vu.
- **Les chansons démarrent plus vite** : environ une seconde de moins avant le son, avec une copie de yt-dlp qui démarre plus vite.
- **Rien à installer à la main** : yt-dlp, l'outil qui lit YouTube et SoundCloud, arrive tout seul au premier lancement. Une chanson demandée entre-temps démarre dès qu'il est là.

## 1.4.1 - 2026-12-03

**Encore plus léger.** Un téléchargement quatre fois plus petit, des applis plus légères, et des notes de version qui s'ouvrent directement à votre version.

### Toutes les applis
- **Un téléchargement quatre fois plus petit** : PlumeSetup.exe fait maintenant 9 Mo au lieu de 35 (il faisait 51 Mo en 1.4.0). Les programmes y voyagent compressés : l'installation et chaque mise à jour se téléchargent plus vite.
- **Environ 19 Mo de moins sur le disque** : Inter, la police de toutes les applis Plume, est maintenant un seul fichier partagé à côté des applis au lieu d'une copie dans chacune, et Plume Music (-1,1 Mo), Plume FEx (-0,6 Mo) et Plume Web (-0,4 Mo) ont maigri de leur côté. Les 21 programmes pèsent maintenant 32 Mo ensemble. Si le fichier de la police manque, les applis prennent la police de Windows.

### Plume Suite
- **Notes de version sur le site** : *Notes de version* et *Notes de version complètes* ouvrent maintenant la page des notes du site Plume directement à votre version, dans votre langue, au lieu de GitHub.

## 1.4.0 - 2026-12-02

**Verre liquide.** Plume Music en verre, le clip officiel derrière vos chansons, un cache plus malin, un nouvel égaliseur et la version de chaque chanson que vous préférez. Plume Web ne se fait plus voler l'onglet par les pubs. Et toutes les applis Plume écrivent maintenant en Inter.

### Plume Music
- **Verre liquide** : à activer dans *Paramètres > Apparence* (demande plus de performance). La barre latérale, la barre du lecteur, les menus, les cartes et « En cours » deviennent des plaques de verre qui courbent les couleurs derrière elles sur leurs bords, avec une lumière qui suit le curseur. Les pages arrivent en rebondissant, les menus s'ouvrent comme de la gelée, la barre du lecteur s'étire jusqu'à « En cours ». Deux intensités : subtil et fort. Désactivé, Plume Music reste exactement comme avant.
- **Fond clip vidéo** : choisissez *Clip vidéo* dans le menu des fonds de « En cours » et le clip officiel de l'artiste joue derrière la chanson, sans le son et calé sur elle, même quand le clip a une intro plus longue. La pochette s'efface et la carte de la chanson rétrécit pour laisser voir la vidéo. Choisissez la qualité dans *Paramètres* (une qualité plus haute demande plus de performance). Les chansons sans clip officiel gardent les couleurs de la pochette.
- **Cache plus malin** : les chansons que vous avez téléchargées ne sont jamais supprimées. Les chansons écoutées en streaming que vous écoutez souvent ou que vous aimez sont gardées, jusqu'à la taille choisie (de 500 Mo à illimité), et celles écoutées une seule fois peuvent être supprimées quelques chansons plus tard. *Paramètres* montre la place prise et peut le vider.
- **Nouvel égaliseur** : dix bandes qui suivent vraiment la courbe dessinée, un préampli, treize préréglages, plus aucun clic quand on bouge un curseur, et aucune saturation quand on monte.
- **Explicite ou propre** : choisissez la version que vous préférez. La recherche et la lecture automatique la trouvent directement, et un clic remplace les chansons de vos playlists par cette version (et un clic les remet).
- **Paroles en verre sur vos jeux** : un septième style pour Ctrl+Maj+L, une plaque de verre où la ligne chantée brille à travers.
- **Pochette sombre, fond sombre** : une pochette surtout noire donne maintenant un fond sombre, et plus un fond clair dans ses quelques autres couleurs.
- **Contrôles plus compacts** dans « En cours ».

### Plume Web
- **Les pubs ne volent plus votre onglet** : sur les sites qui ouvrent des pop-ups (les sites de streaming par exemple), la page reste où elle est. Les pop-ups sans clic sont bloqués, ceux après un clic s'ouvrent dans un nouvel onglet, et une page ne peut plus envoyer votre onglet vers une pub.
- **Les fenêtres de connexion marchent bien** : « Se connecter avec Google, Microsoft ou Discord » ouvre une vraie fenêtre qui répond au site et se ferme toute seule.
- **Barre d'adresse** : un clic juste à côté du bouclier ou d'une autre icône l'ouvre au lieu de passer en saisie, et le panneau du bouclier s'ouvre juste en dessous.

### Plume Suite
- **Ce que vous avez manqué** : si vous sautez des versions, l'écran de mise à jour montre ce que chaque version sautée a apporté, de la plus récente à la plus ancienne.

### Toutes les applis
- **Une nouvelle police** : toutes les applis Plume et le site utilisent maintenant Inter, intégrée, pour que le texte soit le même sur tous les PC.

## 1.3.2 - 2026-12-02

**Interface améliorée.** Les paroles par-dessus vos jeux, des fonds qui coulent avec la musique dans les couleurs de toute la pochette, un vrai plein écran et un aspect plus net partout dans Plume Music.

### Plume Music
- **Les paroles par-dessus vos jeux** : Ctrl+Maj+L affiche les paroles au-dessus de n'importe quel jeu, en transparence, et Plume Music descend dans la barre des tâches. Les clics passent à travers. Six styles : ombre douce, karaoké (la ligne s'allume pendant qu'elle est chantée), une ligne, voile léger, colonne et carte en verre. Déplacez-le, changez sa taille, la couleur de la ligne chantée, la taille des mots et le sombre derrière, dans *Paramètres*. Ça marche sur les jeux en fenêtre ou en fenêtre sans bordure ; Windows ne laisse rien s'afficher sur un jeu en plein écran exclusif.
- **Quatre fonds doux qui suivent la musique** : fluide, soie, spectre doux et marée.
- **Toutes les couleurs de la pochette** : une pochette rouge, jaune et bleue donne maintenant les trois aux fonds, et plus trois rouges, et une pochette blanche avec un peu de bleu glacé reste blanche et bleue au lieu de virer au rose.
- **F11 sur « En cours »** : un vrai plein écran, sans les bords de la fenêtre. F11 ou Échap pour revenir.
- **Aspect plus net** : de nouveaux boutons précédent et suivant partout, et le haut de chaque page se fond doucement sous la barre quand on fait défiler, au lieu d'être coupé net.

### Plume Web
- **Appelé « Plume Web » sur votre PC** : dans le menu Démarrer, la recherche Windows, la liste des applications et le raccourci, là où il s'appelait seulement « Plume ». L'ancien raccourci est remplacé.

## 1.3.1 - 2026-11-30

Vous venez de Plume Suite 1.2 ? La Jam, Plume Mail, le panneau des sites et le reste sont dans les [notes de la 1.3.0](https://github.com/shxmacrypto/Plume/releases/tag/v1.3.0).

### Plume Music
- **Les albums restent en place** : sur la page Albums et l'accueil, les albums ajoutés au même moment (une playlist importée) changeaient de place à chaque mouvement de la souris.

## 1.3.0 - 2026-11-29

Écoutez à plusieurs avec une **Jam** dans Plume Music, avec vos playlists dans votre ordre, des fonds qui suivent le son et des paroles pour bien plus de titres. **Plume Mail** rejoint la suite, Plume Web gagne un panneau pour chaque site, et Plume Suite vous montre les nouveautés, en images.

Déjà sur Plume Suite 1.2 ? Plume Suite et chaque application affichent la mise à jour : un clic l'installe. Plume Mail est ensuite à un clic dans Plume Suite.

### Plume Music
- **Jam : écouter ensemble.** Lancez une Jam, envoyez le lien (sur Discord ou ailleurs), et tout le monde entend le même titre au même moment. Le Plume Music de chacun le joue sur son propre PC : aucun son ne passe d'un PC à l'autre. Un petit serveur (un Worker Cloudflare, dans `apps/music/jam-server`) garde la Jam synchronisée, seulement pendant que vous y êtes.
- **Vos playlists, dans votre ordre** : glissez un titre ou plusieurs, dans les playlists importées aussi ; au clavier avec Alt+Haut et Alt+Bas ; Ctrl+Z annule. Réimporter la même playlist la complète : votre ordre reste et les nouveaux titres vont à la fin.
- **Des paroles pour bien plus de titres** : plusieurs orthographes sur LRCLIB, puis YouTube Music, puis les sous-titres écrits par des personnes. Un titre sans paroles est recherché de nouveau plus tard. *Autres paroles* liste tout ce qui a été trouvé, un fichier .lrc peut être importé, et le décalage se règle plus tôt ou plus tard.
- **Des fonds qui suivent le son** : barres, cercle, vagues, particules et aurore, aux couleurs de la pochette. Ils s'arrêtent quand rien ne joue ou que la fenêtre est cachée.
- **« En cours » refait** : la petite pochette grandit jusqu'à la grande et revient, en douceur, et peut repartir dans l'autre sens à mi-chemin. Les paroles sont fermées au départ : un clic les montre, un clic les enlève. La pochette remplit toute la fenêtre derrière.

### Plume Mail (nouveau)
- **Plume Mail rejoint Plume Suite** : Gmail, Yahoo, iCloud, Fastmail, Proton (avec son Bridge) et d'autres, en texte sûr, sans pixel espion et sans rien qui s'exécute. L'appli dit ce que demande chaque fournisseur (un *mot de passe d'application* pour la plupart) et ouvre sa page ; les deux serveurs sont essayés avant de garder quoi que ce soit.
- **Pas encore là** : Outlook.com, Hotmail, Live et Microsoft 365 (Microsoft n'accepte les applis que par sa propre page de connexion ; Plume Mail le dit et ne demande rien), un agenda, le Cci, et les notifications quand la fenêtre est fermée.

### Plume Web
- **Un panneau pour chaque site** : l'icône à gauche de l'adresse l'ouvre. Connexion, caméra, micro et toutes les autorisations demandées par le site, avec *Réinitialiser les autorisations*, les cookies et données du site, les paramètres du site, et à propos de cette page.

### Plume Suite
- **Les nouveautés, en images** : à l'ouverture de session, quand une nouvelle version est sortie, Plume Suite s'ouvre et la montre, avec une image par nouveauté. Elle ne s'ouvre qu'à ce moment, et une fois de plus après la mise à jour ; un interrupteur sur cet écran et dans le menu la désactive. Pour le savoir, Plume Suite vérifie la dernière version de ce dépôt à l'ouverture de session, et lit les images sur `raw.githubusercontent.com`.
- **Plume Viewer affiche « En panne »** sur sa carte tant que certains téléphones n'arrivent pas à se connecter. Elle reste ouvrable et retirable.

### Plume FEx
- **Les plus récents d'abord** : les dossiers s'ouvrent avec vos derniers fichiers en haut, les dossiers toujours avant les fichiers. Choisissez un autre tri et il est maintenant retenu.

### Plume Viewer
- **Les téléphones de votre Wi-Fi peuvent se connecter quand Windows considère le réseau comme « Public »** : le pare-feu de Windows bloquait sans rien dire la connexion du téléphone (« les deux appareils n'ont pas pu se joindre »). Plume Viewer le signale maintenant et le règle avec un seul bouton **Autoriser** (Windows vous demande de confirmer une fois). Retirer Plume Viewer retire aussi sa règle de pare-feu.

## 1.2.0 - 2026-11-12

Quatre nouvelles applications rejoignent Plume Suite : **Plume Notepad** remplace le Bloc-notes de Windows et ajoute des pense-bêtes, **Plume Cut** monte vos vidéos, **Plume Create** retouche vos photos et crée vos visuels, et **Plume Boost** applique des réglages de performance mesurés et annulables. Plume FEx gagne les dossiers récents, les catégories et les mini-panneaux, Plume Media les dossiers épinglés et une frise, et Plume Suite peut faire des applis Plume vos applications par défaut de Windows. Win+E ouvre de nouveau Plume FEx sur le dernier Windows 11, et Plume Viewer fonctionne depuis un iPhone.

Déjà sur Plume Suite 1.1 ? Plume Suite et chaque application affichent la mise à jour : un clic l'installe. Les nouvelles applis sont ensuite à un clic dans Plume Suite.

### Nouvelles applications
- **Plume Notepad** : des onglets qui reviennent après un redémarrage, rechercher-remplacer avec expressions régulières, tous les encodages, d'énormes fichiers en un clin d'œil. Un interrupteur, et Windows l'ouvre à la place du Bloc-notes. Des **pense-bêtes** restent au-dessus de toutes les fenêtres (Ctrl+Alt+N).
- **Plume Cut** : un éditeur vidéo avec une vraie frise (pistes vidéo, texte, incrustation, son et musique), coupes, textes, transitions, couleur et vitesse, et des exports en 9:16, 16:9 ou 1:1 avec votre carte graphique. Sans filigrane.
- **Plume Create** : retouche photo et création graphique en une appli : calques, recadrage, réglages et looks, détourage en un clic, effets de texte, et des modèles de stories, posts et miniatures.
- **Plume Boost** : les réglages de performance de Windows qui changent vraiment quelque chose, chacun expliqué (gain, coût, preuves, comment le vérifier), trois profils, des chiffres en direct avant et après, et un clic pour tout annuler. Pas de faux score, pas de « nettoyeur de RAM », et il ne coupe jamais Defender, l'UAC ni Windows Update.
  - **Réglage de la carte graphique** NVIDIA, AMD et Intel Arc : décalage des fréquences et de la mémoire, tension (AMD, Arc), limite de puissance et ventilateurs, toujours dans les limites données par le pilote. Chaque changement est d'abord essayé et revient seul après 15 secondes si vous ne le gardez pas ; un test de stabilité le vérifie ; un plantage du pilote ou un redémarrage brutal remet les réglages d'avant. Profils, application à l'ouverture de session, et un moniteur toujours au premier plan.
  - **Réglages du processeur** que Windows propose par mode d'alimentation : préférence énergie/performance, mode turbo, état minimum et maximum, mise en veille des cœurs.
  - **Une copie de vos réglages avec Plume Backup** avant chaque changement, et chaque copie peut être restaurée. Installer Plume Boost installe aussi Plume Backup.

### Plume Suite
- **Définir par défaut** : Plume Media, Music, PDF, Notepad, Cut et Create peuvent devenir l'application par défaut de Windows pour leurs fichiers, depuis leur carte.
- **Les applis amènent ce dont elles ont besoin** : installer une appli qui en demande une autre installe les deux (Plume Boost et Plume Backup), et retirer une appli dont une autre se sert le dit d'abord.

### Plume FEx
- **Dossiers récents** sous Ce PC, et des **catégories** de dossiers que vous créez, nommez et colorez.
- **Réordonnez la barre latérale en glissant** : vos dossiers du haut, les catégories et les dossiers qu'elles contiennent.
- **Ctrl+clic droit sur un dossier** l'ouvre dans un petit panneau par-dessus la barre latérale, pour glisser des fichiers d'un dossier à l'autre ; Ctrl+Z annule.
- **Filtres de recherche** par date de modification et par taille, et *Trier par* dans le menu Affichage.
- **Revenir en arrière garde votre place** : le dossier d'où vous venez reste sélectionné dans son parent.
- **Win+E ouvre de nouveau Plume FEx** sur Windows 11 25H2, où Windows ne demande plus au registre quel explorateur ouvrir. Quand *Ouvrir les dossiers et Win+E avec Plume FEx* est activé, un tout petit assistant (lancé avec Windows) attrape Win+E et ouvre Plume FEx ; le menu Démarrer reste fermé.
- **Retirer Plume FEx rend toujours tout à l'Explorateur de fichiers de Windows** : double-clic sur les dossiers et les lecteurs, Win+E et l'entrée du clic droit, même si Plume FEx n'a pas pu faire le ménage lui-même.

### Plume Viewer
- **Fonctionne depuis un iPhone (Safari)** : l'écran du téléphone reste allumé pendant qu'il attend l'accord du PC, la connexion ne tombe plus pendant que vous allez au PC.
- Un téléphone qui a décroché ne laisse plus le PC « déjà connecté » : l'essai suivant prend sa place.
- Depuis un ordinateur, votre pointeur reste visible sur l'écran du PC.

### Plume Media
- **Dossiers épinglés** dans la barre latérale, avec une **frise** par dossier (tri, filtres, sous-dossiers) et un rail de dates pour remonter les années.
- **Ouvrir dans Plume Cut** envoie vos vidéos et photos directement dans un nouveau projet vidéo.

### Plume Clipboard
- **Les mots de passe, adresses IP, clés et jetons copiés sont masqués** dans l'historique, scellés sur ce PC et retirés après quelques minutes (chaque type peut être désactivé).

### Plume Convert
- **Photos en GIF** : une photo devient un GIF, plusieurs photos deviennent un GIF animé (durée par photo, boucle, taille).

### Toutes les applications
- **Un seul style** : les mêmes couleurs, cartes arrondies, boutons en pilule, interrupteurs, espacements et fenêtres de dialogue dans toutes les applications Plume, en clair et en sombre, avec la couleur de chaque application assortie à son icône.
- **« Afficher dans le dossier » ouvre Plume FEx** : quand Plume FEx ouvre vos dossiers, un téléchargement de Plume Web (et « Afficher dans le dossier » dans Convert, Media, Music, Clean, Drop, Task et Launcher) ouvre Plume FEx sur le dossier, le fichier sélectionné, au lieu de l'Explorateur de fichiers de Windows.

## 1.1.0 - 2026-11-11

Treize nouvelles applications rejoignent Plume Suite. **Plume Music** joue votre musique et YouTube Music, avec vos playlists Spotify et Apple Music. **Plume Viewer** vous permet de contrôler votre PC depuis votre téléphone. Onze outils du quotidien les accompagnent : Drop, Launcher, Passwords, Media, Task, Clean, Backup, Clipboard, PDF, Calendar et Convert.

Déjà sur Plume Suite 1.0 ? Mettez-la à jour, puis installez les nouvelles applications depuis Plume Suite en un clic.

### Plume Music
- **Tout dans un seul lecteur** : la musique de votre PC, n'importe quel titre de YouTube Music (recherche pendant la frappe, avec suggestions), SoundCloud, et vos playlists.
- **Importer une playlist en collant son lien** : Spotify (playlist, album, titre), Apple Music, SoundCloud et YouTube. Les titres Spotify et Apple sont retrouvés sur YouTube Music par titre, artiste et durée (100 titres en 25 secondes environ). Une playlist Spotify entière, au-delà des 100 titres d'un lien partagé : sélectionnez ses titres dans Spotify (Ctrl+A, Ctrl+C) et cliquez sur **Coller les titres copiés**.
- **Sans attente** : un titre démarre en 3 secondes environ et le suivant est préparé pendant l'écoute. Lecture sans blanc, fondu enchaîné, normalisation du volume, égaliseur 10 bandes avec préréglages, aléatoire, répétition, minuteur, et lecture automatique de titres similaires à la fin de la file.
- **Paroles synchronisées** qui s'allument ligne par ligne, dans un panneau ou en plein écran ; un clic sur une ligne y va.
- **« En cours » en plein écran** : pochettes animées quand Apple Music en a une, sur un fond vivant (les couleurs de la pochette, la pochette floutée, ou votre GIF animé, aussi possible derrière toute la fenêtre).
- **Téléchargements** d'un titre, d'un album ou d'une playlist, en M4A (sans perte) ou MP3 320 kbit/s, avec titre, artiste, album et pochette.
- Albums, artistes, titres likés, playlists, thèmes clair et sombre, couleur d'accent prise sur la pochette, panneau multimédia de Windows et touches multimédia, anglais et français.

### Plume Viewer
- **Scannez, c'est parti** : Plume Viewer affiche l'ID du PC, un code à usage unique et un QR code. Scannez-le avec l'appareil photo du téléphone (ou tapez l'ID et le code dans n'importe quel navigateur), la personne devant le PC accepte, et le téléphone voit l'écran et utilise la souris et le clavier. Rien à installer sur le téléphone.
- **Rapide** : seul ce qui change à l'écran est envoyé, directement du PC au téléphone, chiffré. Un réseau lent reçoit moins d'images, jamais un retard qui s'accumule.
- **Pensé pour le tactile** : un appui pour cliquer, un appui long pour le clic droit, glisser, deux doigts pour zoomer ou défiler, le clavier du téléphone pour écrire, plus la touche Windows, Échap et le plein écran. Depuis un ordinateur, la souris et le clavier marchent comme sur le PC.
- **Mot de passe permanent** pour vos propres appareils : se connecter sans que personne n'accepte. Plume Viewer reste alors près de l'horloge et peut démarrer avec Windows.
- **Sûr par conception** : le code et le mot de passe ne quittent jamais les appareils ; cinq essais faux bloquent le PC 5 minutes ; un bandeau rouge montre qui est connecté, avec un bouton Déconnecter.

### Onze applications de plus
- **Plume Drop** : envoyez fichiers, photos, textes et liens entre le PC et votre téléphone. Scannez le QR code, le navigateur du téléphone fait le reste. Rien à installer sur le téléphone, les fichiers arrivent dans `Téléchargements\Plume Drop`, et un nouveau téléphone demande votre accord une fois.
- **Plume Launcher** : appuyez sur **Alt+Espace** et tapez. Il trouve les applications, les fichiers de vos dossiers (indexés avec le moteur de Plume FEx), les pages des paramètres de Windows et les calculs rapides (unités et pourcentages compris). La fenêtre apparaît en quelques millisecondes, et les derniers choix passent en premier.
- **Plume Passwords** : un coffre chiffré pour vos identifiants, codes 2FA (avec leur compte à rebours), cartes et notes. Il a un générateur de mots de passe, un rapport sur les mots de passe faibles et réutilisés, la saisie automatique dans la bonne fenêtre, le déverrouillage avec Windows Hello, l'import CSV et des sauvegardes chiffrées. Il ne va jamais en ligne.
- **Plume Media** : une visionneuse de photos instantanée (une photo de 12 Mpx à l'écran en une demi-seconde) et un lecteur vidéo. Elle ajoute une frise par mois qui reste fluide avec des milliers de photos, la rotation sans perte des JPEG, les détails des photos, les sous-titres, les pistes audio et la reprise là où vous vous êtes arrêté.
- **Plume Task** : les applications et les processus en arrière-plan, regroupés par programme. Une carte nomme ce qui ralentit le PC, et **Fin de tâche** l'arrête. Des graphiques en direct montrent le processeur, la mémoire, le disque, le réseau et la carte graphique, et les applications au démarrage s'activent ou se désactivent. Il utilise lui-même moins de 0,1 % du processeur.
- **Plume Clean** : une carte de ce qui remplit chaque disque, les plus gros fichiers, et des suggestions sûres : fichiers temporaires, caches, anciens téléchargements, doublons et dossiers vides. Chaque suggestion dit ce que c'est et rien n'est libéré sans votre accord.
- **Plume Backup** : des sauvegardes automatiques de vos dossiers sur une clé USB, un autre disque ou un partage réseau, toutes les heures, chaque jour ou au branchement du disque. Les sauvegardes sont incrémentielles et versionnées (un fichier inchangé ne prend pas de place en plus) et reprennent après un arrêt. Rien n'est jamais effacé à la source, et un fichier retiré de la source est gardé dans un dossier daté. Vous pouvez restaurer n'importe quelle version, à sa place ou ailleurs.
- **Plume Clipboard** : **Ctrl+Maj+V** ouvre l'historique du presse-papiers (textes, liens, images, fichiers) près du curseur, avec la recherche, les épingles, des extraits appelés par un court déclencheur (`;sig`) et le collage en texte brut. Les mots de passe copiés depuis un gestionnaire ne sont jamais gardés, et l'historique peut être scellé par Windows pour votre compte.
- **Plume PDF** : lisez vos PDF avec la recherche, le sommaire, les miniatures et les pages sombres. Surlignez, ajoutez des notes, dessinez, ajoutez du texte et signez. Fusionnez, découpez, réordonnez, faites pivoter et extrayez des pages, et remplissez des formulaires. Les modifications sont enregistrées en vraies annotations PDF, visibles dans les autres lecteurs.
- **Plume Calendar** : vues mois, semaine, jour et agenda, avec glisser pour créer, déplacer et redimensionner. L'ajout rapide comprend « Déjeuner avec Max demain 12h30 » en français et en anglais. Il gère les événements récurrents, les rappels, plusieurs calendriers, l'import et l'export `.ics`, et les abonnements à des liens de calendrier (école, sport, jours fériés).
- **Plume Convert** : déposez une vidéo, un son ou une image et choisissez un préréglage : pour téléphone, pour Discord (10, 25 ou 50 Mo), fichier plus léger, audio seul, GIF, images (WebP, JPEG, PNG, ICO), couper, sans son ou pivoter. Il utilise l'encodeur de la carte graphique quand elle en a un, n'écrase jamais un fichier, et télécharge FFmpeg la première fois qu'il en a besoin.

### Plume Suite
- Les treize nouvelles applications rejoignent la liste : installez-les, ouvrez-les, mettez-les à jour et retirez-les comme les autres. La fenêtre les montre sur deux colonnes et défile quand elles ne tiennent pas toutes.

### Plume Music
- Corrigé : sur un PC sans FFmpeg, son téléchargement (nécessaire aux téléchargements en MP3) échouait, car l'archive dépassait la taille acceptée par l'application.

## 1.0.1 - 2026-11-11

Des icônes plus grandes dans Plume FEx, des dossiers qui s'ouvrent avec lui une fois installé, et une correction de l'assistant de bienvenue sur batterie.

Déjà sur Plume Suite 1.0.0 ? Plume Suite et chaque application annoncent la mise à jour : un clic l'installe.

### Plume FEx
- **Les tailles d'icônes de l'Explorateur** : très grandes, grandes, moyennes et petites icônes, en plus de Détails. Choisissez-les avec le nouveau bouton **Affichage** à côté du menu `…`, avec Ctrl+Maj+1 à 4 (Ctrl+Maj+6 pour Détails) ou avec **Ctrl + molette**. Photos et vidéos montrent leur vraie miniature à chaque taille ; la taille est gardée.
- **Installé depuis Plume Suite, Plume FEx ouvre vos dossiers** : un double-clic sur un dossier ou un lecteur, et Win+E, l'ouvrent dans Plume FEx. Plume Suite le dit, avec le moyen de l'annuler : menu `…` de Plume FEx, *Ouvrir les dossiers et Win+E avec Plume FEx*. Retirer Plume FEx rend tout à l'Explorateur de Windows.

### Plume Web
- Corrigé : *Revoir l'assistant de bienvenue* (Paramètres › À propos) restait figé sur un portable sur batterie. L'économie de batterie coupe toujours les animations de l'interface, mais plus celles de l'écran de démarrage et de l'assistant de bienvenue ; *Réduire les animations* coupe toujours tout.

### En coulisses
- Le code du navigateur est maintenant dans `apps/web`, à côté des autres applications ; tous les logos sont dans `assets/brand`.

## 1.0.0 - 2026-11-11

Plume devient **Plume Suite** : de petites applications natives au même visage, installées et mises à jour ensemble.

- **Plume Web**, le navigateur que vous connaissez.
- **Plume FEx** (nouveau), un explorateur de fichiers qui cherche dans tout le PC à la frappe.
- **Plume Mail** arrive bientôt : il est prêt et attend sa connexion Microsoft. Plume Suite l'affiche déjà.

Déjà sur Plume 0.7 ? Acceptez la barre de mise à jour comme d'habitude : elle installe Plume Suite avec Plume Web dedans, garde votre profil, et vous ajoutez FEx depuis l'application Plume Suite si vous le voulez.

### Plume Suite
- **Une application pour installer les autres** : Plume Suite présente les applications Plume avec *Installer*, *Ouvrir* et *Retirer*. Rien n'est téléchargé : l'installeur les contient déjà.
- **Une mise à jour pour tout** : une nouvelle version s'annonce dans Plume Suite et dans chaque application (un bouton dans sa barre de titre). Un clic met à jour la suite et toutes les applications installées, vérifiées avec le SHA-256 publié avec la version.
- **Une seule entrée dans Paramètres › Applications** : *Plume Suite*. La désinstaller retire toutes les applications ; vos données restent dans `%LOCALAPPDATA%\Plume`.

### Plume FEx (nouveau)
- Les dossiers s'ouvrent en quelques millisecondes, et la recherche répond à la frappe, dans le dossier ouvert ou partout, avec la syntaxe d'Everything (mots, jokers, expressions régulières, types, tailles, dates, doublons).
- Sans droits d'administrateur : l'index suit le journal des modifications NTFS. Les clés USB, cartes mémoire et lecteurs réseau sont indexés aussi, et quittent les résultats quand on les débranche.
- **Recherche dans le contenu des fichiers** (`content:`, ou le menu des filtres), un **volet d'aperçu** (Alt+P), un affichage en **miniatures** (Ctrl+Maj+2) et **annuler** (Ctrl+Z) pour renommer, nouveau dossier, déplacer et supprimer.
- Windows fait le travail sur les fichiers : le vrai menu contextuel de l'Explorateur, la Corbeille, les fenêtres de copie, le glisser-déposer.
- Archives : extraire ZIP, 7z, RAR et tar ; créer un **ZIP ou un 7z protégé par mot de passe AES-256** (un 7z cache aussi les noms de fichiers), ou un RAR quand WinRAR est installé.
- La taille des dossiers tirée de l'index, les serveurs en **SFTP** (bêta, avec la progression de chaque transfert), des onglets, sombre et clair, français et anglais.
- En option : *Ouvrir dans Plume FEx* dans le menu des dossiers, et un réglage réversible qui ouvre les dossiers et Win+E dans Plume FEx.

### Plume Web
- **Des onglets entre les fenêtres** : glissez un onglet hors de la barre pour l'ouvrir dans une nouvelle fenêtre, ou sur une autre fenêtre Plume pour l'y déplacer, sans recharger. Les autres onglets s'écartent pendant que vous réordonnez.
- **Les pages de Plume en onglets** (Paramètres › Onglets, désactivé par défaut) : Paramètres, Historique, Téléchargements et les autres pages de Plume s'ouvrent comme de vrais onglets (`plume://settings`…).
- Le panneau de téléchargement vidéo et audio s'ouvre tout de suite ; l'analyse le complète.
- La barre *Enregistrer le mot de passe* survit aux redirections qui suivent une connexion.
- Corrigé : Plume 0.7.0 et 0.7.1 pouvaient se fermer au démarrage quand le PC était sur batterie.

## 0.7.1 - 2026-11-10

Les mises à jour fonctionnent même quand GitHub est lent, et on voit toujours ce qu'elles font.

Déjà sur Plume 0.6 ou 0.7 ? Il installe cette mise à jour tout seul : acceptez la barre, puis *Redémarrer*.

### Mises à jour
- **Vérifiées à chaque démarrage** : Plume compare sa version à la dernière publiée à chaque lancement, au lieu de réutiliser une réponse vieille d'un jour au plus : une nouvelle version apparaît tout de suite. La vérification lit vers où pointe la page « dernière version » de GitHub : une seule requête légère, sans passer par l'API de GitHub (limitée pour les visiteurs anonymes, et la première à lâcher quand GitHub est surchargé). L'API ne sert qu'au moment d'installer.
- **Plus de blocage silencieux** : les requêtes à GitHub abandonnent après environ 15 s sans connexion ou 30 s sans réponse, et sont refaites une fois après une erreur du serveur (5xx), un délai dépassé ou une connexion coupée. Un téléchargement incomplet est repéré et recommencé. La vérification SHA-256 de l'installeur ne change pas.
- **On voit ce qui se passe** : « Recherche de mises à jour… » et « Connexion à GitHub… » dans la barre de mise à jour et dans Réglages › À propos. Après 10 secondes sans progrès : « GitHub tarde à répondre… » avec un bouton *Télécharger sur GitHub*.
- **Les échecs s'affichent** : une vérification ou une installation qui échoue affiche la raison, avec *Réessayer* et *Télécharger sur GitHub*. Avant, une installation ratée faisait disparaître la barre : on avait l'impression qu'il ne se passait rien.
- Une vérification qui se termine pendant une installation ne cache plus sa progression ni le bouton *Redémarrer*.
- La météo, l'image du jour, la vérification des mots de passe divulgués et les autres fonctions en ligne profitent des mêmes délais.

## 0.7.0 - 2026-11-09

36 nouvelles fonctions, des téléchargements repensés, et Plume peut maintenant être votre navigateur par défaut. Chaque fonction se coupe, et une fonction coupée ne travaille pas en arrière-plan : aucun minuteur, aucun script dans les pages, aucun appel réseau. En mode **Ultra-léger** avec ses réglages par défaut, Plume utilise à peu près autant de mémoire que la 0.6.1.

Déjà sur Plume 0.6 ? Il installe cette mise à jour tout seul : acceptez la barre, puis *Redémarrer*.

Les valeurs par défaut sont notées *Ultra-léger / Complet*. 🌐 = contacte un service en ligne, seulement si vous l'activez.

### Réglages
- Réglages refaits : chaque option a une description d'une ligne et sa propre valeur par défaut en mode Ultra-léger et Complet. Les options que vous changez vous-même sont retenues : changer de mode ne les écrase jamais.
- Recherche dans tous les réglages, réinitialisation d'une section ou de tout, et de nouvelles sections : Performances, Onglets, Navigation, Confidentialité, Apparence, Outils.
- Votre profil 0.6 est migré automatiquement.

### Performances
- **Badge mémoire et gestionnaire de tâches** (non / oui) : la mémoire utilisée par chaque onglet. `Maj+Échap` ouvre un gestionnaire de tâches qui liste les onglets, les extensions et les processus WebView2 avec leur processeur et leur mémoire, avec *Terminer le processus* et *Décharger*.
- **Économie de batterie** (oui / oui) : dès que vous débranchez, les onglets s'endorment plus tôt et les animations de l'interface s'arrêtent ; une feuille s'affiche dans la barre d'outils. Elle peut aussi attendre un niveau de batterie.
- **Liste « jamais en veille »** (oui / oui) : les sites choisis, les onglets qui jouent du son, ceux qui ont un formulaire non envoyé et ceux en appel ne sont jamais mis en veille.
- **Préchargement intelligent** (non / oui) : survoler un lien prépare la connexion (ou toute la page) pour qu'il s'ouvre plus vite ; en pause sur batterie ou sur une connexion limitée.
- **Mode Lite par site** (disponible, rien n'est bloqué par défaut) : coupez JavaScript, les images, les polices web ou la lecture automatique des vidéos pour un site, avec un badge dans la barre d'adresse.
- **Statistiques « Plume vous a fait économiser »** (oui / oui) : mémoire libérée, traqueurs bloqués, données et temps économisés, sur la nouvelle page et dans `plume://stats`. Tout reste sur votre PC.

### Onglets
- **Espaces de travail** (non / oui) : des ensembles d'onglets séparés (Travail, Perso…) avec leur icône et leur couleur, `Ctrl+Alt+1…9`, et au choix leurs propres favoris et un conteneur.
- **Fermer les onglets inactifs** (non / non) : les onglets que vous n'avez pas ouverts depuis un moment vont dans une archive (`plume://archive`) d'où vous pouvez les rouvrir.
- **Écran partagé** (oui / oui) : deux onglets côte à côte ou l'un au-dessus de l'autre, séparateur réglable, défilement synchronisé au choix (`Ctrl+Maj+S`).
- **Recherche dans les onglets** (oui / oui) : recherche approximative dans les onglets ouverts, les onglets fermés récemment et l'archive (`Ctrl+Maj+A`).
- **Aperçu** (non / oui) : `Maj`+clic (ou appui long) ouvre un lien dans un aperçu flottant, sans quitter la page.
- **Sessions** (oui / oui) : enregistrez une fenêtre ou un groupe d'onglets comme session, puis rouvrez-la, renommez-la, exportez-la ou importez-la ; la dernière session est gardée automatiquement.
- **Notes d'onglet** (non / oui) : une note par page ou par site, chiffrée avec votre coffre de mots de passe si vous en avez un.

### Navigation
- **Palette de commandes** (oui / oui) : `Ctrl+K` pour les actions, les onglets, les favoris, l'historique et les réglages au même endroit.
- **Calculs et conversions dans la barre d'adresse** (oui / oui) : `12*7`, `10 km en miles`, `20 °C en F` ; devises 🌐 (taux du jour de frankfurter.app).
- **Rechercher dans un site avec Tab** (oui / oui) : tapez le début d'un site comme `yout`, appuyez sur `Tab`, et la barre d'adresse cherche directement sur YouTube. Fonctionne avec une vingtaine de sites populaires (Wikipédia, Amazon, GitHub, Reddit, Twitch…).
- **Gestes de la souris** (non / non) : clic droit et dessinez pour reculer, avancer, recharger, fermer ou rouvrir un onglet, avec une trace visible.
- **Boutons latéraux de la souris et balayage du pavé tactile** (oui / oui) pour reculer et avancer.

### Confidentialité
- **Conteneurs** (non / oui) : des onglets avec leurs propres cookies et connexions, pour utiliser deux comptes à la fois. Une ligne de couleur les signale ; clic droit sur un onglet pour le rouvrir dans un conteneur ou pour toujours ouvrir un site dans l'un d'eux ; un espace de travail peut utiliser un conteneur ; les extensions sont ajoutées à chaque conteneur.
- **Effacer les données à la fermeture** (non / non) : cookies, stockage des sites, cache et historique effacés quand Plume se ferme, ou quand le dernier onglet d'un site se ferme, sauf pour les sites que vous gardez.
- **Rapport de confidentialité** (oui / oui) : cliquez sur le bouclier pour voir les traqueurs bloqués sur ce site (avec leur entreprise), les autres sites contactés, les cookies, les autorisations accordées et le HTTPS.
- **Générateur et audit de mots de passe** (oui / oui) : un mot de passe solide (ou une phrase de passe) est proposé sur les formulaires d'inscription ; Mots de passe signale ceux qui sont faibles ou réutilisés.
- **Vérification des fuites de données** 🌐 (non / non) : Have I Been Pwned avec l'anonymat k, donc seuls 5 caractères d'une empreinte SHA-1 quittent votre PC ; vérification au choix quand un mot de passe est enregistré.
- **Windows Hello** (non / non) : déverrouillez vos mots de passe avec votre code PIN, votre empreinte ou votre visage, une fois par déverrouillage ou avant chaque remplissage. Le mot de passe maître fonctionne toujours aussi.
- **DNS sécurisé** 🌐 (non / non) : DNS over HTTPS avec Cloudflare, Quad9, NextDNS, Google ou votre propre serveur, appliqué au prochain démarrage.

### Apparence
- **Teinte adaptative** (non / oui) : la barre d'outils prend la couleur du site. L'intensité de l'**effet verre** se règle.
- **Fond de la nouvelle page** : dégradé (par défaut), dégradé animé (arrêté sur batterie), couleur unie, votre propre image avec flou et assombrissement, ou image du jour 🌐 (Bing, désactivée par défaut).
- **Widgets de la nouvelle page** (aucun / horloge et sites les plus visités) : horloge, météo 🌐 (Open-Meteo, seulement avec une ville que vous saisissez), liste de tâches et sites les plus visités ; ajoutez-les, retirez-les, réorganisez-les.
- **CSS et JavaScript personnalisés par site** (non / non) : menu de la page › *Personnaliser ce site*. Le CSS s'applique pendant le chargement de la page, même sur les sites avec une politique de sécurité stricte. Le JavaScript doit être autorisé à part et affiche un avertissement clair. Export et import.
- **Densité compacte** et **mode Zen** (non / non) : Zen cache les onglets et la barre d'adresse ; ils reviennent quand la souris touche le haut de la fenêtre, avec `Ctrl+Maj+Z`, ou automatiquement en plein écran.
- **Plein écran** : `F11`, et les vidéos qui passent en plein écran remplissent maintenant tout l'écran.

### Outils
- **Picture-in-picture automatique** (non / oui) : quittez un onglet qui joue une vidéo et elle continue dans une fenêtre flottante ; elle revient quand vous revenez. Des sites peuvent être exclus.
- **Contrôle des médias** (oui / oui) : un bouton apparaît dans la barre d'outils quand un onglet joue du son (lecture / pause, suivant, aller à l'onglet), une icône de haut-parleur sur les onglets les met en sourdine, et les onglets ouverts en arrière-plan peuvent démarrer en sourdine.
- **Onglets en arrière-plan** : `Ctrl`+clic ou clic du milieu sur un lien l'ouvre maintenant en arrière-plan, comme dans Chrome.
- **Mode focus et Pomodoro** (non / non) : bloque une liste de sites pendant 25 minutes avec un minuteur dans la barre d'outils et une page douce « revenez dans 12 min », des pauses entre deux, *5 minutes de plus* si vous l'autorisez, et un son à la fin.
- **Outils de développement rapides** (oui / oui) : pipette avec loupe (couleur copiée en HEX, RGB ou HSL) et règle, depuis la palette de commandes et Plume DevTools.
- **QR code de la page** (oui / oui) : créé sur votre PC, sans service en ligne, depuis une icône de la barre d'adresse, avec *Copier l'image*.
- **Enregistrer en PDF ou en Markdown** (oui / oui) : depuis le menu de la page ; le Markdown reprend le texte du mode lecture.
- **Lire plus tard** (oui / oui) : enregistre le texte et les images de l'article pour les lire hors ligne dans `plume://reading-list`, avec lu / non lu et un nettoyage automatique.

### Téléchargements
- **Enregistrer sous à chaque fois** (oui / oui) : choisissez le dossier et le nom de chaque fichier avant qu'il se télécharge ; Plume retient le dernier dossier choisi. Désactivez-le dans Réglages › Général pour enregistrer directement dans Téléchargements.
- **Bulle des téléchargements** : le bouton de la barre d'outils ouvre vos derniers téléchargements juste en dessous, avec leur progression, *Ouvrir*, *Afficher dans le dossier*, *Annuler* et *Tous les téléchargements*. Elle s'ouvre aussi un instant quand un téléchargement commence.
- **Fini les onglets vides** : un lien qui ne fait que télécharger un fichier ne laisse plus d'onglet vide derrière lui.
- **Les téléchargements continuent** quand vous fermez leur onglet ou quand Plume le met en veille (avant, ils restaient bloqués sur *en cours*).
- **Fermer Plume** pendant un téléchargement vous demande maintenant confirmation.

### Navigateur par défaut
- **Faire de Plume votre navigateur par défaut** : proposé à la fin de l'assistant de bienvenue. Windows ouvre ses paramètres sur Plume, où vous cliquez sur *Définir par défaut*.
- **Rappel** (oui / oui) : une petite barre le propose environ une fois par semaine tant que Plume n'est pas votre navigateur par défaut, avec *Ne plus demander*.
- **Réglages › Général** indique si Plume est votre navigateur par défaut, avec un bouton pour qu'il le devienne (version installée).
- **Liens des autres applications** : les liens et les fichiers `.html` ouverts depuis d'autres applications s'ouvrent dans un nouvel onglet de la fenêtre Plume déjà ouverte, au lieu de lancer un deuxième Plume.

### Corrections
- Le bouclier, le mode lecture et les autres icônes de la barre d'adresse répondent maintenant au premier clic (la barre les cachait en prenant le focus).
- Les menus, réglages et pages ouverts ne rejouent plus leur animation et ne ratent plus de clic quand un onglet se met à jour en arrière-plan.
- Ouvrir un fichier `.html` local pouvait faire planter Plume.

### Sous le capot
- Plume se construit maintenant avec une petite copie modifiée de wry (`vendor/wry`) qui ajoute les profils WebView2 (utilisés par les conteneurs) et ne plante plus sur les messages des pages locales.
- Tests unitaires pour la migration des réglages, la calculatrice et les conversions, la recherche approximative, la génération de mots de passe, l'anonymat k, les QR codes, le DNS sécurisé et les conteneurs : `cargo test --release` et `node --test tests/ui07.test.js`.

## 0.6.1 - 2026-11-06

- **Correction** : Windows Defender signalait à tort `PlumeSetup.exe` 0.6.0 comme `Trojan:Win32/Bearfoos.A!ml` (un faux positif de l'apprentissage automatique) et le supprimait. L'installeur ne vérifie plus si Plume est ouvert avec un mutex nommé, le procédé qui le déclenchait.
- `PlumeSetup.exe` et `plume.exe` affichent maintenant leur nom, leur éditeur et leur version dans Propriétés › Détails, et indiquent qu'ils s'exécutent sans droits administrateur.
- Plume 0.6.0 installe cette mise à jour tout seul : acceptez la barre, puis *Redémarrer*.

## 0.6.0 - 2026-11-06

- **Installeur** : `PlumeSetup.exe` remplace le fichier unique `Plume.exe`. Plume s'installe pour votre compte dans `%LOCALAPPDATA%\Programs\Plume` sans droits administrateur, ajoute des raccourcis dans le menu Démarrer et sur le bureau, et apparaît dans Paramètres Windows › Applications, d'où vous pouvez le désinstaller (en gardant vos données ou non).
- **Mises à jour en un clic** : quand une nouvelle version sort, une barre vous prévient. Plume télécharge l'installeur depuis GitHub, vérifie son SHA-256, l'installe en arrière-plan, et *Redémarrer* rouvre vos onglets dans la nouvelle version.
- Votre profil, vos favoris et vos mots de passe passent de la 0.5 automatiquement.

## 0.5.0 - 2026-11-06

Première version publique.

- **Navigateur ultra-léger** pour Windows 10/11, écrit en Rust sur le moteur WebView2 (Edge) du système : un seul `Plume.exe` d'environ 2 Mo.
- **Économiseur de mémoire** : les onglets en arrière-plan sont suspendus, puis déchargés après quelques minutes ; les onglets restaurés dorment jusqu'à ce que vous les ouvriez.
- **Bloqueur de pubs et de traqueurs** (environ 3 600 domaines + filtres visuels, interrupteur par site) et la protection contre le pistage d'Edge.
- **Coffre de mots de passe chiffré** (Argon2id + AES-256-GCM) avec proposition d'enregistrement et remplissage automatique ; import CSV.
- **Import** de l'historique, des favoris et de leurs icônes depuis Chrome, Edge, Brave, Opera, Opera GX, Vivaldi et Firefox.
- **Extensions Chrome** depuis le Chrome Web Store, épinglage dans la barre d'outils, popups flottantes et panneau latéral.
- **Onglets** : groupes, onglets épinglés, onglets verticaux, fenêtres InPrivate, plusieurs fenêtres, glisser pour réorganiser, déplacer un onglet dans une nouvelle fenêtre.
- **Mode lecture**, lecture à voix haute, traduction des pages, mode sombre par site.
- **Téléchargement de vidéos et d'audio** (MP4, WEBM, MKV, MP3, WAV, FLAC…) avec yt-dlp + FFmpeg, installés à la demande.
- **Plume DevTools**, panneau intégré (console, éléments, réseau, stockage, performances).
- Assistant de bienvenue (prénom, mode Ultra-léger / Complet, import), interface en français et en anglais, réglages d'accessibilité.
- Vérification des mises à jour : Plume vous prévient quand une nouvelle version est disponible sur GitHub.
