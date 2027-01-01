<div align="center">

<img src="assets/icon.svg" alt="Logo de Koi" width="128">

# Koi

**Un assistant de bureau pour Windows qui fonctionne sur votre propre ordinateur.**

Rust · Slint · Ollama · GPL v3

[English](README.md) · [Español](README_ES.md) · Français · [日本語](README_JA.md) · [简体中文](README_ZH.md)

</div>

> Traduction automatique : elle peut contenir des erreurs. En cas de doute, la
> [version anglaise](README.md) fait foi. Les corrections sont les bienvenues.

Koi discute, se souvient, parle, écoute et agit sur votre PC, avec des modèles locaux servis par
[Ollama](https://ollama.com). Sans compte ni clé d'API.

## Pour commencer

Téléchargez `koi.exe` depuis la
[dernière version](https://github.com/nullbyte6/koi/releases/latest) et lancez-le sous
Windows 11. C'est tout : au premier démarrage, il installe Ollama, les modèles que vous
choisissez et la voix, dans les dossiers de votre choix. Cela occupe de nombreux gigaoctets, et un
téléchargement interrompu reprend au démarrage suivant.

Koi parle à voix haute avec CosyVoice sur une carte NVIDIA RTX ou une AMD RX 9070 XT, et avec
Kokoro, bien plus petit et sur le processeur, sur tout autre ordinateur.

## Ce qu'il fait

- **Discuter** avec deux modèles locaux, un petit pour parler et un plus grand qui raisonne et
  utilise des outils, avec des réponses mises en forme, des graphiques, des pièces jointes, un
  historique et une mémoire.
- **Travailler sur votre PC :** fichiers, PowerShell, git, recherche web, contrôle multimédia,
  événements, tâches, rappels et routines. « Où en étais-je ? », « Qu'est-ce qui remplit mon disque ? » ou
  « Annule ça » fonctionnent.
- **Organiser vos journées** dans un calendrier avec événements, tâches, rappels et routines.
- **Mémoire de poisson :** un réglage facultatif avec lequel Koi se souvient des autres
  discussions du même dossier.
- **Parler** en mode direct ou dicter, et l'interrompre en disant « Koi ».
- **Le personnaliser :** votre koï, vos commandes, sa façon de répondre et la place de chaque
  élément, en anglais, espagnol, français, japonais ou chinois simplifié.
- **L'avoir sous la main :** une mini-fenêtre, une palette de commandes et une icône dans la zone
  de notification.
- **Garder des mots de passe** dans Kura, un coffre intégré à Koi qui fonctionne sans modèle.

## Autorisations

Les modèles et la voix s'exécutent sur votre machine. Koi se connecte à internet pour installer
ce dont il a besoin, pour chercher, lire des pages et afficher des médias, et à travers les
commandes que vous le laissez exécuter. Par défaut, il demande l'autorisation avant de faire plus
que lire. Avec **Agir sans demander**, il agit seul, mais demande toujours avant de regarder
l'écran, ou avant d'exécuter des commandes, d'ouvrir des éléments et de lire des pages web après
avoir lu un contenu externe. Chaque utilisation d'un outil est journalisée.

> [!NOTE]
> Les commandes peuvent désormais s’exécuter dans un bac à sable : choisissez **Autoriser isolé**
> quand Koi demande l’autorisation, et la commande n’a pas de réseau et n’accède qu’au dossier de
> travail. Les commandes exécutées autrement ne sont pas isolées, et la lecture des fichiers du
> dossier de travail (votre dossier personnel par défaut) ne demande jamais d'autorisation. Si ce
> dossier est votre dossier personnel ou un disque entier, une commande isolée n’accède à aucun de
> vos fichiers.

Vos discussions, souvenirs et réglages se trouvent dans `%USERPROFILE%\.koi`, et la zone de danger
de la barre latérale les efface.

## Calendrier

La section Accueil de la barre latérale contient un calendrier : le mois, ce qui se passe le jour
choisi, les tâches en retard et celles sans date. Appuyez sur **Ajouter** pour créer un événement,
une tâche ou un rappel, et sur une entrée pour la modifier ou la supprimer.

Les événements ont un début et une fin, ou durent toute la journée, avec un lieu facultatif et une
alerte avant leur début. Ils peuvent se répéter tous les N jours, semaines, mois ou années, jusqu'à une
date si vous en donnez une, et une seule répétition peut être sautée. Vous pouvez aussi le demander
à Koi dans la discussion, par exemple « Dentiste mardi à 17 h ». Tout reste sur votre ordinateur ;
rien n'est synchronisé avec d'autres calendriers.

## Kura

Le bouton au cadenas de la zone de saisie ouvre Kura, un coffre de mots de passe : rechercher,
ajouter, générer et copier des mots de passe, importer le CSV d'un navigateur, déverrouiller avec
Windows Hello et changer le mot de passe principal.

Tout ce qu'il conserve tient dans un seul fichier chiffré, `%USERPROFILE%\.koi\db\vault.kura`
(Argon2id et XChaCha20-Poly1305). Sans le mot de passe principal, il est irrécupérable : sauvegardez
ce fichier. Les modèles ne peuvent pas l'ouvrir : tant que Kura est affiché, la fenêtre est exclue
des captures d'écran, et tant qu'il est affiché ou qu'un mot de passe est dans le presse-papiers,
ils ne peuvent ni regarder l'écran, ni lire le presse-papiers, ni exécuter des commandes. La zone
de danger de la barre latérale n'efface pas le coffre ; les paramètres de Kura le font.

## Raccourcis clavier

| Touches | Action |
| --- | --- |
| `Ctrl` + `Shift` + `K` | Mini-fenêtre, depuis n'importe où (modifiable dans les réglages) |
| `Ctrl` + `Alt` + `K` | Interroger sur le texte sélectionné dans une application |
| `Ctrl` + `Alt` + `S` | Interroger sur une partie de l’écran |
| `Ctrl` + `K` | Palette de commandes |
| `Ctrl` + `N` | Nouvelle discussion |
| `Ctrl` + `H` | Historique |
| `Ctrl` + `B` | Barre latérale, puis `1` à `7` pour ses sections |
| `Ctrl` + `1` à `9` | Vos commandes |
| `Ctrl` + `Shift` + `C` | Masquer ou afficher la conversation |
| `Ctrl` + `+` / `-` / `0` | Zoom avant, arrière ou réinitialisation |
| `F11` | Passer en plein écran ou le quitter |
| `Alt`, maintenu | Déplacer et redimensionner les widgets |

## Ligne de commande

Lancez-les depuis le dossier qui contient `koi.exe`, ou ajoutez-le à votre `PATH` :

```powershell
.\koi                                             # Ouvre Koi dans votre dossier personnel
.\koi .                                           # L'ouvre dans le dossier actuel
.\koi --ask "Qu'ai-je laissé en attente ?"        # Envoie un message, ou l'une de vos /commandes
.\koi --new --ask "Qu'ai-je laissé en attente ?"  # Commence une nouvelle discussion et y envoie le message
.\koi --live                                      # Ouvre le mode live pour parler
.\koi --background                                # Démarre sans ouvrir la fenêtre
.\koi --help                                      # Affiche les options
.\koi --version                                   # Affiche la version
```

Placez un dossier avant les options pour y travailler, comme dans `koi . --ask "Qu'est-ce qui a changé ?"`. Si Koi est déjà ouvert, c'est lui qui reçoit la demande ; si elle vise un autre dossier, Koi redémarre là, sauf s'il est occupé. Les autorisations fonctionnent comme d'habitude.

## Compiler depuis les sources

La compilation nécessite [Rust](https://rustup.rs), les Build Tools C++ de Visual Studio,
[CMake](https://cmake.org/download/) et [LLVM](https://releases.llvm.org). Avec
[Python](https://www.python.org/downloads/) 3.10 ou plus récent, un script installe ce qui manque,
puis compile et lance Koi :

```powershell
python develop.py
```

`python release.py` l'installe dans le `PATH`, pour que `koi <dossier>` l'ouvre dans ce dossier.

## Plus

[Contribuer](CONTRIBUTING.md) · [Code de conduite](CODE_OF_CONDUCT.md) ·
[Sécurité](SECURITY.md) · [Journal des modifications](CHANGELOG.md) · [Licence GPL v3](LICENSE)
