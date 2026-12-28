# replay: which program is a game

Read this when a game is not noticed, a program is taken for a game, or a name is wrong: `src/games.rs`, `src/stores.rs`.

## The verdict (`judge`)

In this order, the first that answers wins:

1. What the person said in the settings (`Rule`): game or never.
2. Never: Plume's own programs, helpers (launchers, crash reporters, anti-cheat, updaters: `BESIDE`), screen savers, Windows' own programs.
3. Never: the list `NEVER` (browsers, chat, players, recorders, tools…). A few of its names are plain words (`WORDS`): inside the folder of an installed game, they are the game.
4. Java: inside the folder of an installed game, a game. Elsewhere, a game only if its window is of a kind games draw in (GLFW, LWJGL), else unknown.
5. Game: installed by a store, on Windows' own list of games **with a title of its store**, or in the table `GAMES`.
6. `Maybe`: unknown. So is what Windows' list holds without a title: the Game Bar was used in it once, and that can be a film or another computer. It is asked, never kept at once.

`NEVER` comes before Windows' list because browsers and chat programs are found there.

## The stores (`Stores::read`)

One small function per store: Steam, Epic Games, GOG, Ubisoft, EA, Rockstar, Battle.net, Riot, Xbox. Each reads the store's own files or registry keys and adds a folder and a name. Nothing is asked online. `narrow` refuses a folder that holds everything (a whole disk, Program Files): one damaged entry would make a game of every program. `beside` reads the file EA and Xbox games carry in their folder. `marked` is Windows' own list.

They are read when the watch starts, and again when an unknown program is met for the first time (not more than once every five seconds): a game may have just been installed.

## The name (`best_name`)

The person's, the store's, the table's, what the program's file says, its folder, the window's title, the file's name; words that say nothing ("UnityPlayer", "game") are skipped. Java has its own rule after the person's: "Minecraft" when the title or the path says so, else the store's, the title, the file's name. The name becomes the folder of the clips.

## The watch (`Watch`, thread `games`)

- Windows tells of the window in front and of minimized ones from outside (`SetWinEventHook`, no code in other programs). A slow timer (2 s; 10 s when nothing in front can be a game) catches what no event says: a window that becomes full screen.
- The game's process is opened with the least right there is, to read its file's name and to be told of its end.
- A look at a window that did not change asks nearly nothing.
- `Mind` decides what is told, without Windows: it is a pure machine with times given to it, so tests play whole scenes. A window in front for less than 800 ms was only passing; a game without a window for 3 s is closed; a program must fill the screen for 2 s before a question.
- Overlays, notifications, the taskbar, Alt+Tab, and Plume Replay itself say nothing of what is played (`Front::Nothing`).

## The question

`Seen::Unknown` → the sidebar and a word over the program ask "Is … a game?". The key says yes, the sidebar says yes or no. The word is shown once in the life of a program (`Settings::met`); without a key to press it is not shown, and does not count. While a game holds the whole screen for itself nobody would see it: it does not count as asked, and waits for the next time the watch tells of this program (`App::wonder`, `toast::exclusive`). The key says yes meanwhile, and the sound of a press that saved nothing answers (`App::yes`). Yes or no becomes a `Rule`, which the settings page can change or forget.

## Limits

- Small windows (under about 630 × 350) are launchers or splash screens, never games.
- A program that Windows lets nobody ask gives only its file's name (from the list of processes): it cannot be compared with the stores.
