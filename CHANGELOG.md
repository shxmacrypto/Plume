# Changelog

All notable changes to Plume. Each `## x.y.z` section becomes the release notes when you run `.\release.ps1 x.y.z`.

## 1.9.0 - 2026-12-15

**More than 150 fixes across the 21 apps, and your Plume apps can start with Windows.** Plume Task can open any Plume app you installed when you sign in. Plume Mail gets Bcc, Plume FEx reorders its tabs and checks a server's key before trusting it, Plume Drop sends whole folders, Plume Notepad prints, and the update screen can show a video. An early version of Plume Music for phones is in too, still being worked on.

### Plume Task
- **Add a Plume app**: on the Startup apps page, choose any Plume app you have installed and it opens by itself when you sign in to Windows; Plume Suite's *Startup and shortcuts* page shows it too. A Plume app's start can also be removed there, and it goes when the app is uninstalled.
- **Restart as administrator**: to end a program that runs as administrator, or change a startup entry of all accounts, Plume Task can open again with administrator rights (Windows asks you first) and bring you back where you were.
- *End task* ends a program's processes in the right order, so a helper no longer comes back the moment it is ended.
- A startup entry whose path holds a Turkish İ no longer closes the Startup page.
- The network graph no longer jumps when an adapter comes back (Wi-Fi after sleep).
- The selection stays on screen when you move it with the keyboard.
- The time since Windows started and the numbers are written the way your language writes them.

### Plume Music
- **Every playlist from a song's menu**: the menu lists as many playlists as the window has room for, and *More playlists…* shows the others. Only the first 8 were there, so a newer playlist could never get a song from a menu.
- **The sidebar scrolls**: every playlist in it can be reached, even in a small window.
- **Sleep timer at every window size**: when the player bar has no room for its button (under 1000 px wide), it is at the end of the *Play on* menu.
- **Big libraries are much faster**: Home, Albums and Artists draw 8 to 60 times faster with thousands of songs.
- **Gapless playback switched off** now leaves 2 seconds of silence between songs, as between the tracks of a CD (never with a crossfade, nor in a Jam). Before, switching it off changed nothing.
- Shuffle plays the whole playlist: the songs placed before the one you picked were skipped. Turning shuffle off puts the order back, keeps the songs added meanwhile, and also works after a restart.
- The Pause button of headphones and of Windows' media overlay no longer starts a song that was paused.
- Switching off *Notifications* takes Plume Music out of Windows' media overlay at once.
- A song whose file is gone is skipped with *File not found*, instead of stopping the music.
- Some MP3 files showed a wrong length: it is now right.
- An artist whose name holds a comma (*Tyler, The Creator*) keeps its whole name in Artists, the Recap and the mixes, and its page finds its songs.
- An animated GIF background with an odd frame closed Plume Music at every launch: it now plays.
- The listening history is no longer erased when another program held its file at start.
- Putting back the other version of songs (explicit or clean) now works after the playlist changed; it said the songs were put back when they were not.
- Songs on a drive that is unplugged, or on a network share that is away, are no longer removed from the library.
- Lyrics files whose times are written another way (`[01:02:03]`, or with hours) are read.
- Importing a YouTube channel's page adds only its videos, no longer playlists and channels as songs that cannot play.
- Lyrics you pick while the search is still running are kept.
- A Jam whose connection drops right at its start joins again by itself.
- Discord: your status is sent again only when something changes (it was sent every 4 seconds while a song played), and its buttons are in your language.
- Ctrl+N and Ctrl+I over an open window no longer keep the text of the one before (a link could become a playlist's name).
- Now playing's Lyrics, Queue and Stage buttons no longer slip under the window's buttons in a narrow window, and the buttons under the lyrics stay inside their panel.
- Long languages fit: *Clear queue*, the Recap's title, the share window and Settings in a small window.
- Linking a phone works even when the phone scans the code the instant it appears.

### Plume Suite
- **The update screen can show a video**: a version can come with a short video, shown first. It is downloaded from the release on GitHub only when you press *Play the video*.
- **Move to another PC**: a file that cannot be read now stops the save, with its name, instead of being left out without a word.
- **Move to another PC**: saving asks you to close the apps whose data is open, as restoring does, instead of showing a Windows error.
- **Move to another PC**: an undo stopped halfway can be run again without losing a file, and two names that differ only by an accented capital (É and é) are the same file: a second undo no longer deletes it.
- **Move to another PC**: a file that grew during the save no longer makes the whole saved file impossible to open.
- **Move to another PC**: a failed restore, or an undo, leaves no empty folder behind, and the Plume Viewer line says the truth: its settings stay with this PC's Viewer ID.
- **Updates**: when an antivirus held the new version of a program during an update, the program could be left missing: the old one now comes back.
- **Updates**: the new program is fully written to the disk before it replaces the old one, and a half-written file is removed when the disk is full.
- **Updates**: a release whose name held a folder path could make the update write the installer outside Plume's updates folder: such a name is now refused before anything is downloaded.
- The reason given on Plume Viewer's *Broken* card is in your language.
- A removal you refuse no longer shows a second error message.
- On the Today page, a long title is no longer cut in the middle of an accented letter or an emoji.
- On a narrow update screen, the *Full release notes* link no longer covers the switch beside it.

### Plume Web
- **Saved passwords in sign-in boxes inside a frame** (a sign-in form embedded in a page): Plume Web offers and saves them for the frame's own site. It never fills one without you picking the login, and never in a private window.
- In a private window, a peek used the normal profile and sent its cookies, and opening a peek as a tab or reopening a closed tab made normal tabs, recorded in the history: all of them stay private now.
- A private tab's title no longer replaces a title in your history, and downloads made in a private window are no longer listed in normal windows.
- Creating a password vault when one already exists (locked) no longer replaces it with an empty one: Plume Web asks you to unlock it.
- Links inside a frame open again on a middle click, Ctrl+click or Shift+click.

### Plume Mail
- **Bcc**: a Bcc line beside Cc. The people in it get the message without the others seeing them, and your copies in Drafts and Sent keep it.
- A badly written address in Bcc now stops the sending with a message, instead of being dropped without a word. A bad address in Cc is said to be in Cc, no longer in To.

### Plume FEx
- **Reorder tabs**: drag a tab, or press Ctrl+Shift+Page Up or Page Down.
- **A server's key, checked first**: the first connection to a server shows its key and connects only if you choose *Trust*. A server whose key has changed is refused, with a warning. Before, a new server was trusted without a word.
- **Download by dragging**: drag items of a server onto a folder of this PC in the window (another tab, the sidebar, a mini panel) and they are downloaded there.
- A right-click on 30,000 selected folders took more than 3 minutes: now under 2 seconds. Past 1,000 items, the menu holds Windows' own commands and Plume FEx's, not those other programs add.
- *Delete* from the right-click menu can be undone with Ctrl+Z, like the Delete key.
- Extracting into a folder that holds a link (a junction) no longer writes through it into another place.
- A protected or damaged archive says what is wrong: a compression method not supported yet, a damaged archive or a wrong password, or WinRAR's error.
- In search results, a folder and a file with the same name are no longer mixed up by the right-click menu.
- Server messages are in your language, and long error messages wrap instead of being cut.

### Plume Viewer
- Someone who knows your PC's ID can no longer keep you out by starting connections and leaving them unfinished.

### Plume Drop
- **Send a folder**: drop a folder on the window and it reaches the phone as one ZIP file, with its folders inside. Links and files that cannot be read are left out, and the window says so. A folder of more than 10,000 items, or more than 64 levels deep, is refused with a word.
- **The phone page speaks the phone's language** when it is one of Plume's eleven, English otherwise.
- More than 60 files dropped at once: the first 60 are offered and the window says how many were left out. It said they were all offered.
- When the PC is busy, the phone page says so and tries again by itself.
- Someone who has the code can no longer fill the PC with requests to connect.
- A file received with a name Windows reserves (such as `COM¹` or `CONIN$`) is saved under a safe name.
- A file of the folder named like a transfer in progress is no longer erased, and what a transfer cut by a crash left behind is removed at start, once a day old.

### Plume Launcher
- **The calculator in every language**: `20% von 150`, `5 kilómetros en millas`, `2 ore in minuti`, `150の20%` are understood whatever the launcher's language, full-width digits too.
- **Windows settings in your own words**: the settings pages are found by everyday words of the eleven languages (`fondo de pantalla`, `Hintergrundbild`, `壁紙`).
- A word typed in full now comes before a page name it only begins: *update* gives Windows Update first.
- A long paste of brackets closed the launcher, and some sums inside sums froze it: neither happens now.

### Plume Passwords
- Auto-type checks the window in front before each step: if another window comes forward, typing stops, so a password can no longer go into a window that took the focus.
- Locking the vault clears a password you copied at once.
- Memory the app gives back is wiped first, so no copy of your secrets stays behind after saving, opening or importing.
- Import: Bitwarden's custom fields and extra addresses go to the notes, logins with only a note are kept, and the message says how many rows were left out.
- A backup with settings made to keep the PC busy for ever is refused at once, and opening a backup no longer freezes the window.
- A backup made by a newer Plume Passwords restores what this version knows and counts the rest. A vault made by a newer version is not opened, so nothing in it is lost.
- The vault is fully written to the disk before it replaces the old one, and a file beside a backup whose name ends in `.tmp` is left alone.

### Plume Media
- Leaving a video before it had loaded erased the point where you had stopped it: it is kept.
- C on a video without subtitles no longer turns subtitles off for the next videos.
- Untidy `.srt` files, and subtitles in Windows-1252 or UTF-16, are read.
- A video shows only its own subtitles, no longer those of a longer name that starts like it (`Movie.part2.srt` for `Movie.mp4`).
- A video whose picture changes size while it plays is now shown right.
- A GIF that announces a huge size no longer closes Plume Media.
- A damaged list of favorites and resume points is kept aside, and one another program holds is never written over: your favorites stay.
- The 500 videos stopped last keep their place, and a video deleted from the PC's drives loses it at the next start.

### Plume Clean
- If a folder was swapped for a link (a junction) between the scan and the cleanup, files elsewhere could be deleted through it: every file and folder is now checked again just before it goes, and stays if its path leads somewhere else. The last copy of a duplicate stays too.
- A temporary folder that is a link to another folder (Downloads, for example) is no longer offered as temporary files, and a scan started inside a protected folder (AppData, Windows, a `.git` folder) protects its content too.
- The confirmation says that what the Recycle Bin cannot take (too big for it, or on a drive without one, like a network folder) is deleted for good.
- A large file written again since the scan is kept.
- A name ending in a dot or a space can no longer make Plume Clean remove the file next to it.

### Plume Backup
- A file whose name ended like Plume Backup's temporary files (`.plume-part`) was skipped, then deleted from the backup: it is now saved like any other, and a restore no longer destroys a file of that name on the PC.
- A restore never writes into the backup, and brings back empty folders.
- Names up to Windows' longest (255 characters) are backed up and restored.
- A run that was interrupted and then resumed keeps only what the sources still hold, and finishes the folder of removed files once instead of making two.
- A mirror whose last run was interrupted is shown as partly updated.
- Hidden files and folders stay hidden in the backup and come back hidden.
- When Plume Boost backs up your settings, Plume Backup's messages are in your language and the summary counts each file once.

### Plume Clipboard
- Pasting a hidden item (a password, a key) keeps it out of Windows' own clipboard history (Win+V) and cloud clipboard.
- Big copies no longer freeze the window (40 copies of 2 MB froze it for seconds): the history is saved on its own thread, and search stays quick.
- After a history that could not be read was set aside, new pictures no longer overwrite or delete its pictures. Pictures nothing refers to are cleaned at start.
- Settings that cannot be read, or that another program holds, are kept aside, never replaced by the defaults.

### Plume PDF
- **More form fields**: radio buttons, drop-down lists (with *Other value…* where the list allows one of your own) and list boxes (several choices where allowed) can be filled. Read-only fields stay as they are.
- Deleted or extracted pages leave nothing in the saved file: their content, filled values, notes and bookmarks are gone too. They stayed hidden inside it.
- A password typed in a form's password field is no longer written into the saved file.
- Merging two copies of the same form keeps each copy's answers apart.
- A file whose bookmarks or fields loop on themselves no longer freezes Plume PDF.
- The text of a long PDF, for search and selection, is read several times faster.

### Plume Calendar
- **Quick add in every language**: "Zahnarzt am Freitag um 15 Uhr", "Cumpleaños de Ana 20 de noviembre", "明日12:30に田中さんとランチ": the words of the eleven languages are understood, whatever the interface language. Japanese and Chinese need no spaces.
- **Click a reminder**: a reminder shown as a Windows notification opens the event's day when you click it.
- **First hour shown** (Settings): the hour where the week and day views open.
- **Extra dates**: repeating events from other calendar apps that have dates added to their series (RDATE) are read, shown, moved and written back.
- Moving a repeating event with *All events* moves its changed occurrences and its end date with it, and an all-day one now moves in every time zone.
- Exported changed occurrences keep the form of their series, so other calendar apps put them in the right place.
- Skipped dates and all-day end dates written in other forms by other apps are read right.
- Many repeating events started long ago with a set number of times no longer freeze the view, and a subscription whose server answers drop by drop stops after two minutes.
- A large calendar imports much faster (50,000 events: 1.5 s instead of 36).

### Plume Convert
- A `%` in a file or folder name no longer breaks exports to pictures and GIFs made from photos.
- *Advanced*: MOV with Opus sound, which always failed, is refused before it starts.
- The errors and notes of a conversion are in your language.
- Closing the window during a conversion no longer leaves a half-made file, even when another program holds it for a moment.

### Plume Notepad
- **Print** (Ctrl+P, or *Print…* in the … menu): Windows' print dialog (printer, copies, some pages or the selection), then pages with margins, long lines wrapped, the file's name at the top and the page number at the bottom. Chinese, Japanese, Korean and emoji print too. *Print* in Explorer's menu of a text file prints with Plume Notepad when it replaces Notepad or opens your text files.
- A sticky pads file that cannot be read no longer wipes your sticky pads: it is kept aside.
- A tab restored at start keeps its file's own encoding and line endings, even when the file was rewritten while Plume Notepad was closed.
- *Reopen as* another encoding keeps your unsaved changes in a new tab, and refuses files over 512 MB like opening does.
- An unsaved tab whose backup another program held at start is kept for the next start.
- Saving over a file read with bytes that are not valid in its encoding asks first: saved, they are gone for good. A file reloaded after a change on disk says so too.
- Your tabs, sticky pads, settings and backups are fully written to the disk before they replace the old files.

### Plume Cut
- **Add and remove tracks**: *Add a track* in the timeline's tools, or a click on a track's name, adds a video, text or sound track. The same click removes a track, after a question when it holds clips; the main track always stays. Undo covers both.
- **The sound of video clips**: a video clip with sound shows its sound wave on the timeline.
- Closing during an export no longer leaves a half-made video.
- Opening the project that is already open, right after a change, no longer loses that change.
- A text with `%` or `\` no longer breaks the export, and a text of several lines is centred in the export as in the preview.
- Text transitions are exported, and playing from inside a fade, a transition or a text animation shows what the export gives.
- A frame FFmpeg cannot give (a video shorter than its sound) is no longer asked for again and again.
- A file imported after an undo no longer shows the pictures of the one before.
- Changing the frame rate keeps the playhead where it was.
- Plume Cut's messages are in your language.

### Plume Create
- **Drop from Explorer**: pictures and Plume Create projects can be dropped on the window.
- **Copy and paste**: Ctrl+C, Ctrl+X and Ctrl+V copy, cut and paste layers, and pictures to and from other apps.
- **Unsaved work**: closing the window, starting another document or opening one asks first: *Save*, *Don't save* or *Cancel*.
- "nan" typed in a value no longer breaks the project, and projects already saved that way open again, the empty values set back to their default (a message says which).
- Exports go up to 16,000 px a side and are drawn in bands: a large export needs far less memory (about 120 MB more for 8000 × 8000).
- Sharpen and blur no longer change at the edges of the view, of an export band or of a group.
- Faint, see-through pixels keep their colour when a picture is opened or exported.

### Plume Boost
- The sign-in notice of graphics card tuning follows the language.
- Undo deletes every copy of a power plan Plume Boost made, and the hidden High performance plan shows as On when it is active.
- After an undo, the Graphics page no longer says your settings are applied at sign-in.
- *Undo everything* after a change that could not be undone leaves no stale entry behind.
- When the power plan used before was deleted since, undo makes Balanced active and says so.
- The DirectX setting comes back exactly as it was, and the registry keys a change created are removed when empty.
- Undo from the command line also clears the sign-in profile.

### Plume Music: link a phone (early version)
- **Phone** (Settings > Phone): *Link a phone* shows a code to scan with the phone's camera. The code works once, within 5 minutes, and the PC asks you to confirm the phone. From then on the phone lists your songs and playlists and asks for the ones it wants; the PC sends them straight to it, encrypted. The phone can only list and fetch your songs: it cannot change anything on the PC. Every linked phone is listed with its date and can be removed. Off by default.
- **Away from home**: when the phone and the PC cannot reach each other directly (mobile data, the Wi-Fi of a gym or a cafe), the songs pass through Plume's relay, sealed so that the relay cannot read them. The page says which way is used, *Direct* or *Through the relay*. The relay carries about 60 songs a day for a PC; a direct connection has no limit.
- **Keep serving my phone when I close Plume Music**: with this setting, closing the window leaves Plume Music near the clock, silent, so the phone can still fetch songs. The PC must be on and awake: Plume Music says so when the PC is set to go to sleep.
- A song the phone cannot play as it is gets converted before it is sent (this needs FFmpeg; Plume Music says when it is missing).

### Plume Music for phones (early version)
- **In the phone's browser**, at plumeweb.netlify.app/musique: nothing to install, no account. Your library, liked songs, playlists, queue, lyrics that follow the song, artist and album pages, the community's playlists and your recap. English and French.
- **Keep on this phone**: every playlist, album and song has one control that brings it from your PC and keeps it. Kept songs play anywhere, screen locked, with the lock screen's buttons and the cover. Kept lists stay up to date by themselves, on Wi-Fi only unless you allow mobile data, within the room you choose (1 to 10 GB, or no limit).
- **Songs from the phone itself**: audio files chosen on the phone (MP3, M4A, FLAC, Ogg, WAV) are added to the library and play the same way.
- **Search**: songs found through search play in YouTube's player, on screen. A phone stops that player when its screen locks; the page says so where it plays them, and *Keep on this phone* is the way around it.
- **Private**: the library, the listens and the songs stay on the phone. *Export* gives one file to move them to another phone.

### Behind the scenes
- The link between the phone and the PC is tested from end to end at each release: pairing, a refused phone, a song brought directly and through the relay, a connection cut in the middle, and the limits.

### All apps
- In text boxes of several lines, Ctrl+Backspace no longer erases the end of the line above.
- Every new text of this version is in the eleven languages.

## 1.8.1 - 2026-12-08

**Play on another device, a clearer import, and the rest of the security review.** Plume Music can send its sound to any output of the PC and connect a paired Bluetooth speaker by itself. The points the review of 1.8.0 had left open are fixed.

### Plume Music
- **Play on**: a new button next to the volume lists every sound output Windows knows (speakers, headphones, a screen, Bluetooth). Choosing one moves Plume Music's sound there at once, without changing Windows' own setting, and the choice is remembered. A Bluetooth speaker or headset that is paired but not connected has *Connect*: once it is connected, the sound goes to it by itself. If the device goes away while a song plays, the sound comes back to Windows' output and Plume Music says so. A new device is still paired in Windows.
- **Import**: the Spotify line now simply says *Link: every song*, like the other services. Copying the songs from Spotify is only suggested when an import comes back incomplete, with how many songs are missing.

### Fixes
- **Plume Music**: the search field no longer shows a grey rectangle inside it while you type.
- **Plume Notepad**: when another program changed a file that is open, saving now asks: keep your text, or reload the file (your text then moves to a new tab; nothing is lost). A file you did not change is reloaded by itself. A file that mixes kinds of line endings keeps each of them when saved, and a file opened and saved without a change stays identical, byte for byte. Text that cannot be read in the PC's own encoding is now reported instead of being changed silently.
- **Plume Media**: rotating a PNG, TIFF or BMP keeps its colour depth, its colour profile and its information (date taken, camera, resolution). When a format cannot keep something, Plume Media asks before rewriting the file, and can rotate the picture in the app only.
- **Plume PDF**: saving a protected PDF keeps its protection exactly (same encryption, same permissions, same owner password). When it cannot be kept, Plume PDF asks before saving a copy without protection; it never writes a weaker one silently.
- **Plume FEx**: sending files to a server now asks before replacing a file that is already there (replace, keep both, skip), because a server has no recycle bin. Opening a file that can run programs, straight from a server, asks first. An archive that needs more room than the drive has, or that holds more than it says, is refused and leaves nothing behind.
- **Plume Boost**: undoing a change puts back the exact value that was there, whatever its kind.
- **Plume Passwords**: *Unlock with Windows Hello* now says plainly that it is less safe than the master password: a program running under your account could open the vault.
- **Plume Convert, Plume Cut, Plume Music, Plume Web**: FFmpeg is installed only when the downloaded file is exactly the expected one, and yt-dlp only when its own release confirms the file.

### Behind the scenes
- **Plume Web's own uninstaller** can now be tested without touching the real PC, and is: it leaves the other apps and their files alone.

## 1.8.0 - 2026-12-07

**Artist pages, mixes made for you, playlists from the community, and a report you send with one click.** Plume Music opens an artist's page from any name, builds new mixes for you every day and shows the playlists people share. Spotify playlists of any length now import whole. In Plume Suite, a problem or a suggestion goes straight to the Plume team.

### Plume Music
- **Artist pages**: click an artist's name anywhere (songs, queue, player, Now playing) to open their page: most played songs, every album and single, music videos, similar artists, and your own songs by them. It works offline too, with what your library holds.
- **Mixes made for you**: the home has new mixes every day, made on your PC from what you listen to: around your favourite artists, songs you play a lot lately, songs you have not heard in a while, new songs close to your taste, and your favourite genres. They come after a few days of listening.
- **Community playlists**: the home shows playlists chosen by the Plume team among the ones people share. To share one of yours, open its menu and choose *Share on Plume Music*: you see exactly what is sent before it goes (the songs' names, never a file path, nothing about your PC).
- **Spotify playlists of more than 100 songs import whole**: Plume Music reads the playlist's public page as a visitor sees it, in a hidden page (a playlist of 1,589 songs was read in about 30 seconds). When it cannot, the import says how many songs it found out of how many.
- **Songs like the one you searched**: a song played from a search is now followed by songs like it (the same artist and similar ones) instead of the other results. With *Autoplay* off, nothing changes.
- **Reorder the queue**: drag a song in *Next up*, or use Alt + ↑/↓. A song's menu has *Play next* and *Remove from the queue*.
- **Lighter and faster**: Plume Music no longer redraws itself all the time when a song without a cover is on screen. At rest the processor goes from about 74% of a core to under 1% (measured with a library of 2,300 songs), pages draw 2 to 4 times faster, and search results appear about 0.2 s sooner.
- **Long imports**: an import can be cancelled and keeps the songs found so far. When a service asks to slow down, the import waits and goes on.

### Plume Suite
- **Send a report or a suggestion**: *Settings > Repair > Report a problem* now has a choice between a problem and a suggestion, a place for your own words, and a **Send** button. It goes to the Plume team's Discord, only when you press Send, and it is exactly what the window shows: no name, no file. Copy, Save as a file and Open Discord are still there.

### Security
Every app's code was read line by line looking for ways a file, a web page or another program could harm you. What was found is fixed in this version.
- **Plume Web**: a web page can no longer control the browser's own interface. Saved passwords are offered only on the exact site they were saved for, never on an unencrypted (http) page, and are filled when you click the field or pick the account. Popup windows show their address and stay on screen. A page can no longer open or close tabs, write files or add to your reading list without your click. The address bar always shows the page really displayed. SmartScreen protection is back on. An extension shows its name and the sites it can access before it is added.
- **Plume Passwords**: the auto-type shortcut now always lets you choose the login (Enter types the best match), because a web page can fake its window title. The Auto-type button says which window it will type into.
- **Plume Backup**: *Restore to its place* only ever writes into this PC's own backed-up folders, and shows where before you click. A backup drive edited by someone else can no longer send files elsewhere, and links planted in a backup folder are refused.
- **Plume Drop**: a phone you let in now gets its own secret key from the PC, needed on every request: knowing its name is no longer enough. After this update each phone is asked about once more. Received files carry Windows' "from the internet" mark and lose hidden right-to-left characters, a file never replaces another one, and strangers on the Wi-Fi can no longer take up the phones' connections.
- **Plume Viewer**: wrong codes lock out the address they come from, not your PC. When someone connects, Plume Viewer always comes forward and says who, even when it runs in the background.
- **Plume Boost**: the undo list and the snapshots can only put back settings that Plume Boost itself changes; anything else found in those files is refused and reported.
- **Plume FEx**: *Open in terminal* on a folder whose name holds a `;` can no longer start another program. A download from a server never replaces a file of the same name, and carries Windows' "from the internet" mark.
- **Plume Suite**: *Move to another PC* refuses damaged or crafted files, checks the free space first, and names the browser extensions a file carries before restoring. Plume Suite never runs two installations at once, and only installs a newer version.
- **Plume Music**: the hidden page that reads a Spotify playlist can go nowhere else, download nothing, and is refused every permission. Names and words shared with the community lose hidden characters, and links in them cannot be clicked in the Plume team's Discord.
- **Plume Cut, Plume Create, Plume PDF, Plume Media, Plume Calendar**: a file made to crash the app, fill the memory or reach a network share is now refused.

### Fixes
- **Plume Suite**: removing Plume Web now deletes only the browser's own data, never another Plume app's (Passwords, Music, Notepad…). The language chosen in a settings file written by hand (with spaces) is recognised, and *Windows' language* chosen in Plume Suite now wins over the language chosen in Plume Web, in every app.
- **Every app**: an app could use a whole processor core, and stop responding, while a Windows file or folder window was open. Text fields show a scroll bar only when the text needs one.
- **Plume Music**: an artist's name with certain letters (such as İ) no longer closes the app. *Play next* and *Remove from the queue* act on the song whose menu you opened, even when the queue moved in the meantime. A library that cannot be read is kept aside, never written over. The share window lists every song that will be sent.
- **Plume Notepad**: unsaved texts are no longer lost when the list of open tabs cannot be read at start: they are reopened. Saving writes the new file beside the old one first, so a failed save never leaves an empty or half-written file. Uninstalling Plume Notepad gives Notepad back to Windows, or keeps it and says how.
- **Plume Clean**: *Empty folders* now really removes the folders you ticked (it did nothing before), and never a folder that got a file in the meantime. *Temporary files* refuses a temporary folder that is a drive or your own folder. One copy of every group of duplicates always stays, and a copy changed since the comparison is kept.
- **Plume Calendar**: a subscribed calendar with an unusual character in a date no longer closes the app at every start. A list of calendars that cannot be read is rebuilt from your events instead of being replaced by an empty one.
- **Plume Passwords**: an imported 2FA field with accented letters no longer closes the app.
- **Plume Viewer**: a password that looks like a code (8 letters and digits) now works.
- **Plume FEx**: undoing a paste or a delete can no longer touch a newer file of the same name.
- **Plume PDF**: splitting never writes over a file of the same name.
- **Plume Clipboard, Plume Boost**: a history or an undo list that cannot be read is kept aside, never written over.
- **Plume Task**: one very long startup entry no longer hides the ones after it.

### Behind the scenes
- **Two small relays on the website** pass reports and shared playlists on to Discord, so that no secret address ever sits inside the apps. They refuse anything that is not what the apps send, and mentions and invitation links in what people write are made harmless.

## 1.7.0 - 2026-12-06

**Glass in every app, a welcome on first launch, and updates that clean up after themselves.** One switch in Plume Suite gives every Plume app panes of frosted glass over a soft background in its own colour. A new PC is greeted by one screen to choose the language and the look. And when something goes wrong, Plume Suite prepares a report that you read before you share it.

### All apps
- **Glass**: *Settings > Appearance > Glass* in Plume Suite turns cards, menus and dialogs into panes of frosted glass, over a soft background in each app's own colour, in light and in dark. Off by default. Plume Suite changes at once, the other apps the next time they open.
- **What it costs**: on our test PC, about one millisecond more for each image drawn and 10 to 20 MB more memory per app. Nothing is drawn while a window sits still, with or without glass.

### Plume Suite
- **A welcome on first launch**: the first time Plume Suite opens on a PC, one screen offers the language (the eleven of them, the one of Windows already chosen), the theme and Glass, each applied as you click. *Get started* opens Plume Suite as usual. The screen shows once, and never after an update.
- **Report a problem**: *Settings > Repair > Report a problem* writes a short text about your PC and your Plume apps (versions, Windows, display scale, language, look, graphics card, memory) and shows all of it before anything else happens. Copy it, save it as a file, or open the Plume Discord to post it. Plume sends nothing itself, and the report holds no name, no folder of yours, no file name and no history.
- **Updates leave nothing behind**: after an update, Plume Suite removes the old program files it had to set aside and the installer it downloaded (about 10 MB stayed on the disk at each update until now). Uninstalling takes those installers with it. Your settings and your data stay, as always.
- **Background apps follow the update**: an app that was running during an update (Plume Launcher behind its shortcut, Plume Clipboard) kept running the version before until you closed it or signed out. Plume Suite now says which ones, and one button restarts them on the new version, after telling them to save. An app that may be busy (a backup, a song, an export) is never closed for you: Plume Suite asks you to close it and open it again.

### Plume Music
- **Follows Glass**: with Glass on in Plume Suite, Plume Music shows its own Liquid glass. Its own switch in *Settings* decides again as soon as you touch it.
- **Crossfade you can see**: with *Crossfade* on, the music video, the lyrics, the cover, the title and the colours now go from one song to the next at the same time as the sound, instead of changing late with a jump. The next song's lyrics and video are made ready a few seconds ahead, also without crossfade.
- **More songs get their music video**: Plume Music only took what YouTube Music calls an official video. It now also takes the video an artist posted on a plain channel of their own, and the official video posted by a label or a director whose channel YouTube has verified. Titles spelled a little differently no longer hide a video, a video with scenes can be up to three minutes longer than the song, and a song without a video is looked up again after three days instead of thirty. Lyric videos, audio with a cover, reposts and "recaps" are still refused.

### Plume Web
- **Glass**: the new tab page, the menus, the settings pages and the bars around a page follow Glass too. The web pages themselves are never tinted, and Plume Web's high contrast setting switches glass off.

### Plume Launcher
- **Its search box on glass**: with Glass on, the box is a pane of glass like the other apps' windows.

### Fixes
- **Plume Calendar**: in the agenda, the "All day" label is no longer cut in French and Italian.
- **Plume Create**: labels and hints that were cut in German, Polish, French and Japanese now fit (text weights, tool options, export notes, template names), and the Clone hint no longer sits on top of a slider.
- **Plume Notepad**: F5 writes the time and the date the way your Windows region does. Outside French it always used the American form.
- **Plume Boost**: two explanations corrected (the High performance plan keeps the processor at full speed when plugged in; Windows 11's Power mode is a choice in Settings, not a slider), and a sentence about windows that seven languages had read as "Windows".

### Behind the scenes
- **Updates tested for real**: before each release, a test now installs the published 1.5.0, lets it update itself to 1.6.0 and then to the new version with its own updater, goes back one version and uninstalls, checking every file, the settings and a backup plan at each step.

## 1.6.0 - 2026-12-05

**Eleven languages, your Recap, and a Plume Suite that does more.** Every app, the installer and Plume Web now speak eleven languages. Plume Suite gains a Today page, one look for every app, a page for what starts with Windows and for keyboard shortcuts, a way to move everything to another PC, and repair. Plume Music shows your listening Recap, translates lyrics or reads them in Latin letters, and plays the artist's real music video in time with the sound.

### All apps
- **Nine more languages**: Español, Deutsch, Italiano, Português, Nederlands, Polski, Türkçe, 日本語 and 简体中文 join English and French. Plume follows the language of Windows; to choose another one, click the language's name at the bottom of Plume Suite. Each app's own Language setting now lists them all, and "System" follows that choice. The installer speaks them too. A text that is not translated yet is shown in English; the release notes stay in English and French.
- **Translated by AI**: these nine languages have not been read by a native speaker yet. If a text reads wrong, tell us on Discord, or fix it yourself: a translation is one line of one JSON file in `tools/i18n` on GitHub.
- **One look for every app**: *Settings > Appearance* in Plume Suite sets the theme (like Windows, light, dark), the accent colour and the size of text and interface (90 to 150 %) once. Plume Suite changes at once, the other apps the next time they open. An app's own theme or colour, when you set one there, still wins.

### Plume Suite
- **Three tabs**: Apps, Today and Settings, in the title bar.
- **Today**: one line per app that has something to say now: the song playing, your next event, the last backup and the next one, a file just received, a device connected to this PC, an export in progress, unread mail, free space on the disk. A click opens the app. Everything is read on your PC; nothing about your passwords, mail subjects or clipboard is ever shown.
- **Startup and shortcuts**: which Plume apps start with Windows, each with a switch, and every keyboard shortcut that works everywhere, with a warning when two apps want the same keys or when Windows already uses them.
- **More on each app's card** (the three dots): add the app to the desktop or remove it, start it with Windows, open its data folder.
- **Move to another PC**: saves the settings and data of the apps you choose in one file, protected by a password if you like, and brings them back on another PC, keeping what was there aside so you can undo. Caches are left out. What Windows ties to this PC cannot move, and the page says so before you save: website sign-ins in Plume Web, mail account passwords, the encrypted clipboard history.
- **Repair**: checks every installed file against the installer kept on your PC, shows what is missing or damaged, and puts it right without touching your data. If the kept installer is damaged, it is downloaded again and verified.
- **Go back to the version before**: from the next update on, Plume Suite keeps the previous installer, and *Settings > Repair* can return to it in one click, after telling you what that means.

### Plume Music
- **Recap**: a new page with your time listened, top artists, songs and genres, the day and the hour you listen most and your best streak, for this month, this year or all time. *Save as picture* makes a card to share. It is built from a listening history kept on your PC only, never sent anywhere; switch it off or erase it in *Settings > Listening history*.
- **For you follows what you really listen to**: the mixes and suggestions now weigh the songs you played lately, not only what is in your playlists, and an artist you keep skipping counts less.
- **Translate the lyrics**: *Translate* in the lyrics panel shows each line in your language under the original. Free and without an account for two or three songs a day (the MyMemory service, which keeps the text it is sent); paste your own DeepL key in *Settings > Lyrics translation* for more. Nothing is sent before you click, and a translation is kept so it is never asked for twice.
- **Lyrics in Latin letters**: for Korean, Japanese kana, Russian, Ukrainian, Bulgarian, Serbian and Greek lyrics, *Latin letters* shows the reading of each line under it, worked out on your PC. Kanji are left as they are; Chinese and Arabic are not read.
- **The right music video**: only the artist's real music video is shown. Lyric videos, "audio" uploads, visualizers and channels that repost songs are refused, and when there is a doubt there is no video rather than a wrong one. The videos chosen by 1.5.0 are checked again once.
- **In time with the sound**: the picture now follows the song all along, to a few milliseconds, also in videos that have an extra scene in the middle, after a jump in the song and after a pause.
- **Suggestions**: the Search page, before you type, shows mixes made for you and songs you do not have yet. A mix can be saved as a playlist in one click. To learn their genre, the titles and artists of your songs go to Apple's public search; switch it off in *Settings > Suggestions for you*.
- **Songs start sooner**: a song you point at, or one of the first of the page, now starts in less than half a second instead of about two.
- **Stage**: the glass letters shake, one by one, when the bass is heavy. *Settings > Letters shake on the bass* sets how much: off, soft, normal or strong.
- **Fixed**: a song was sometimes skipped right as it started, when another program (an antivirus, a sync tool) held its file for an instant. Plume Music now waits for it.

### Plume Web
- **Its dialogs in your language**: the messages that come from outside the page (uninstall, downloads, import, updates, the focus page, the reader's buttons) now follow the language too, and the first launch offers the eleven languages.
- **Follows Plume Suite's look**: while its own theme, accent and interface size are on their defaults, Plume Web takes the ones chosen in Plume Suite.

### Installer
- **Clearer errors**: "a Plume file is still in use" and "this installer is damaged" are now said in plain words, in your language.
- **Its version number is right** in every build (it could show an older one).

## 1.5.0 - 2026-12-04

**On stage.** Plume Music gets a stage: the music video alone with the words in glass. Lyrics light up word by word, the taskbar gets play buttons, your song shows on Discord, and videos and songs start sooner.

### Plume Music
- **Stage**: click *Stage* in Now playing (or press K) and only the music video stays, with the line being sung in the middle. Its words arrive one by one, each letter a piece of clear glass that bends the video behind it. Two styles: the line filling up, or one word at a time. Esc goes back.
- **Lyrics word by word**: the line being sung now fills word by word, in the lyrics panel and in the "karaoke" look of the lyrics over your games. When YouTube has captions for the song, each word lights up when it is really sung (about twenty seconds to find them the first time, then they are kept); otherwise the words are spread over their line. Lyrics files with a time for each word (enhanced LRC) are read too.
- **Buttons in the taskbar**: hover over Plume Music in the taskbar for previous, play or pause, and next, without opening the window.
- **Your song on Discord**: the title, the artist and the cover on your Discord profile, with a "Listen on Plume Music" button, and "Join the Jam" while you are in one. Switch it off in *Settings > Jam*.
- **Music videos appear much sooner**: more than twice as fast for a new song, about half a second for the next song of the queue, and at once for a video you have already seen.
- **Songs start sooner**: about a second less before the sound, with a copy of yt-dlp that starts faster.
- **Nothing to install by hand**: yt-dlp, the tool that reads YouTube and SoundCloud, comes by itself at the first launch. A song asked for meanwhile starts as soon as it is there.

## 1.4.1 - 2026-12-03

**Lighter again.** A download four times smaller, lighter apps, and release notes that open right at your version.

### All apps
- **A download four times smaller**: PlumeSetup.exe is now 9 MB instead of 35 (it was 51 MB in 1.4.0). The programs travel compressed inside it, so installing and every update are faster to download.
- **About 19 MB lighter on disk**: Inter, the font of every Plume app, is now one shared file next to the apps instead of a copy inside each of them, and Plume Music (-1.1 MB), Plume FEx (-0.6 MB) and Plume Web (-0.4 MB) lost weight of their own. The 21 programs now weigh 32 MB together. If the font file is missing, the apps use Windows' own font.

### Plume Suite
- **Release notes on the website**: *Release notes* and *Full release notes* now open the Plume website's notes page right at your version, in your language, instead of GitHub.

## 1.4.0 - 2026-12-02

**Liquid Glass.** Plume Music in glass, the official music video behind your songs, a smarter cache, a new equalizer and the version of each song you prefer. Plume Web no longer loses your tab to ads. And every Plume app now writes in Inter.

### Plume Music
- **Liquid glass**: turn it on in *Settings > Appearance* (it uses more performance). The sidebar, the player bar, menus, cards and Now playing become panes of glass that bend the colours behind them at their edges, with a light that follows the cursor. Pages spring in, menus open like jelly, the player bar stretches up into Now playing. Two strengths: subtle and strong. Off, Plume Music looks exactly as before.
- **Music video background**: choose *Music video* in the background menu of Now playing and the artist's official clip plays behind the song, muted and in time with it, even when the clip has a longer intro. The cover steps aside and the song's card gets smaller so you see the video. Choose the quality in *Settings* (higher quality uses more performance). Songs without an official clip keep the cover's colours.
- **Smarter cache**: songs you downloaded are never deleted. Streamed songs you play often or like are kept, up to the size you choose (500 MB to unlimited), and songs heard once can be removed a few songs later. *Settings* shows how much it takes and can clear it.
- **New equalizer**: ten bands that really match the curve you draw, a preamp, thirteen presets, no clicks when you move a slider, and no distortion when you boost.
- **Explicit or clean**: choose the version you prefer. Search and autoplay find it directly, and one click replaces the songs of your playlists with that version (and one click puts them back).
- **Glass lyrics over your games**: a seventh look for Ctrl+Shift+L, a pane of glass with the sung line glowing through it.
- **Dark covers, dark background**: a cover that is mostly black now gives a dark background instead of a bright one in its few other colours.
- **More compact controls** in Now playing.

### Plume Web
- **Ads can no longer steal your tab**: on sites that open pop-ups (streaming sites, for example), the page stays where it is. Pop-ups without a click are blocked, pop-ups after a click open in a new tab, and a page can no longer send your tab to an ad.
- **Sign-in windows work properly**: "Sign in with Google, Microsoft or Discord" opens a real window that talks back to the site and closes by itself.
- **Address bar**: a click just next to the shield or another icon now opens it instead of starting to type, and the shield's panel opens right under it.

### Plume Suite
- **What you missed**: if you skip versions, the update screen lists what each skipped version brought, newest first.

### All apps
- **A new font**: every Plume app and the website now use Inter, built in, so the text looks the same on every PC.

## 1.3.2 - 2026-12-02

**UI Improvement.** The lyrics over your games, backgrounds that flow with the music in the colours of the whole cover, a real full screen and a cleaner look all over Plume Music.

### Plume Music
- **Lyrics over your games**: Ctrl+Shift+L shows the lyrics above any game, see-through, and Plume Music goes down to the taskbar. Clicks go through it. Six looks: soft shadow, karaoke (the line lights up as it is sung), one line, light veil, column and glass card. Move it, resize it, choose the colour of the line sung, the size and how dark behind the words, in *Settings*. It works over games in borderless or windowed mode; Windows lets nothing over a game in exclusive full screen.
- **Four soft backgrounds that follow the music**: fluid, silk, soft spectrum and tide.
- **All the colours of the cover**: a cover in red, yellow and blue now gives the three to the backgrounds, not three reds, and a white cover with a touch of icy blue stays white and blue instead of turning pink.
- **F11 on Now playing**: a real full screen, without the edges of the window. F11 or Esc again goes back.
- **Cleaner look**: new previous and next buttons everywhere, and the top of each page melts softly into the bar when you scroll instead of being cut under it.

### Plume Web
- **Named "Plume Web" on your PC**: in the Start menu, Windows search, the apps list and the shortcut, where it was only "Plume". The old shortcut is replaced.

## 1.3.1 - 2026-11-30

Coming from Plume Suite 1.2? Jam, Plume Mail, the site panel and the rest are in the [1.3.0 notes](https://github.com/shxmacrypto/Plume/releases/tag/v1.3.0).

### Plume Music
- **Albums stay in place**: on the Albums page and on Home, albums added at the same moment (an imported playlist) changed places at every move of the mouse.

## 1.3.0 - 2026-11-29

Listen together with a **Jam** in Plume Music, with your playlists in your own order, backgrounds that follow the sound and lyrics for many more songs. **Plume Mail** joins the suite, Plume Web gets a panel for each site, and Plume Suite shows you what is new, in pictures.

Already on Plume Suite 1.2? Plume Suite and each app show the update: one click installs it. Plume Mail is then one click away in Plume Suite.

### Plume Music
- **Jam: listen together.** Start a Jam, send the link (on Discord or anywhere), and everyone hears the same song at the same moment. Each person's Plume Music plays it on their own PC: no sound goes from one PC to another. A small server (a Cloudflare Worker, in `apps/music/jam-server`) keeps the Jam in step, only while you are in one.
- **Your playlists, in your order**: drag one song or several, imported playlists too; from the keyboard with Alt+Up and Alt+Down; Ctrl+Z undoes it. Importing the same playlist again completes it: your order stays and the new songs go to the end.
- **Lyrics for many more songs**: several spellings on LRCLIB, then YouTube Music, then captions written by people. A song without lyrics is looked up again later. *Other lyrics* lists everything found, a .lrc file can be imported, and the timing moves earlier or later.
- **Backgrounds that follow the sound**: bars, circle, waves, particles and aurora, in the colours of the cover. They stop when nothing plays or the window is hidden.
- **Now playing, remade**: the small cover grows into the big one and goes back, smoothly, and can be turned around midway. Lyrics are off at first: one click shows them, one click hides them. The cover fills the whole window behind.

### Plume Mail (new)
- **Plume Mail joins Plume Suite**: Gmail, Yahoo, iCloud, Fastmail, Proton (with its Bridge) and other mail, as safe text, with no tracking pixel and nothing that runs. The app says what each provider asks for (an *app password* for most of them) and opens its page; both servers are tried before anything is kept.
- **Not there yet**: Outlook.com, Hotmail, Live and Microsoft 365 (Microsoft only lets apps in through its own sign-in page; Plume Mail says so and asks for nothing), a calendar, Bcc, and notifications when the window is closed.

### Plume Web
- **A panel for each site**: the icon left of the address opens it. Connection, camera, microphone and every permission the site asked for, with *Reset permissions*, cookies and site data, site settings, and about this page.

### Plume Suite
- **What's new, in pictures**: when you sign in and a new version is out, Plume Suite opens and shows it, with a picture for each new thing. It opens only then, and once more after the update; a switch on that screen and in the menu turns it off. To know, Plume Suite checks this repository's latest release at sign-in, and reads the pictures from `raw.githubusercontent.com`.
- **Plume Viewer shows "Broken"** on its card while some phones still cannot connect. It stays openable and removable.

### Plume FEx
- **Newest first**: folders open with your latest files at the top, folders still before files. Choose another sort and it is now remembered.

### Plume Viewer
- **Phones on your Wi-Fi can connect when Windows calls the network "Public"**: Windows Firewall silently dropped the phone's connection ("the two devices could not reach each other"). Plume Viewer now says so and fixes it with one **Allow** button (Windows asks you to confirm once). Removing Plume Viewer removes its firewall rule too.

## 1.2.0 - 2026-11-12

Four new apps join Plume Suite: **Plume Notepad** replaces Windows Notepad and adds sticky pads, **Plume Cut** edits your videos, **Plume Create** retouches photos and designs posts, and **Plume Boost** applies measured performance tweaks you can undo. Plume FEx gets recent folders, categories and mini panels, Plume Media gets pinned folders and a timeline, and Plume Suite can make Plume apps your Windows default apps. Win+E opens Plume FEx again on the latest Windows 11, and Plume Viewer works from an iPhone.

Already on Plume Suite 1.1? Plume Suite and each app show the update: one click installs it. The new apps are then one click away in Plume Suite.

### New apps
- **Plume Notepad**: tabs that come back after a restart, find and replace with regular expressions, every encoding, huge files in a blink. One switch makes Windows open it instead of Notepad. **Sticky pads** stay on top of every window (Ctrl+Alt+N).
- **Plume Cut**: a video editor with a real timeline (video, text, overlay, sound and music tracks), cuts, text, transitions, colour and speed, and exports in 9:16, 16:9 or 1:1 with your graphics card. No watermark.
- **Plume Create**: photo editing and graphic design in one app: layers, crop, adjustments and looks, a one-click background remover, text effects, and templates for stories, posts and thumbnails.
- **Plume Boost**: Windows performance tweaks that make a measurable difference, each explained (gain, cost, evidence, how to check it), three profiles, live numbers before and after, and one click to undo everything. No fake score, no RAM cleaner, and it never turns off Defender, UAC or Windows Update.
  - **Graphics card tuning** for NVIDIA, AMD and Intel Arc: clock and memory offsets, voltage (AMD, Arc), power limit and fans, always inside the limits the driver reports. Each change is tried first and goes back by itself after 15 seconds unless you keep it; a stability test checks it; a driver crash or an unclean restart puts the previous settings back. Profiles, apply at sign-in, and an always-on-top monitor.
  - **Processor settings** Windows offers per power plan: energy performance preference, turbo mode, minimum and maximum state, core parking.
  - **A copy of your settings with Plume Backup** before every change, and any copy can be restored. Installing Plume Boost installs Plume Backup with it.

### Plume Suite
- **Set as default**: Plume Media, Music, PDF, Notepad, Cut and Create can become the Windows default app for their files, from their card.
- **Apps bring what they need**: installing an app that needs another one installs both (Plume Boost and Plume Backup), and removing an app another one uses says so first.

### Plume FEx
- **Recent folders** under This PC, and **categories** of folders you create, name and colour.
- **Reorder the sidebar by dragging**: your top folders, categories and the folders inside them.
- **Ctrl+right-click a folder** opens it in a small panel over the sidebar, to drag files from one folder to another; undo with Ctrl+Z.
- **Search filters** by date modified and size, and *Sort by* in the View menu.
- **Going back keeps your place**: the folder you came from stays selected in its parent.
- **Win+E opens Plume FEx again** on Windows 11 25H2, where Windows stopped asking the registry which explorer to open. When *Open folders and Win+E with Plume FEx* is on, a tiny helper (started with Windows) catches Win+E and opens Plume FEx; the Start menu stays closed.
- **Removing Plume FEx always gives everything back to Windows' File Explorer**: double-click on folders and drives, Win+E and the right-click entry, even if Plume FEx could not clean up after itself.

### Plume Viewer
- **Works from an iPhone (Safari)**: the phone's screen stays on while it waits for the PC to accept, so the connection no longer drops while you walk to the PC.
- A phone that dropped out no longer leaves the PC "already connected": the next try takes its place.
- From a computer, your own mouse pointer stays visible over the PC's screen.

### Plume Media
- **Pinned folders** in the sidebar, with a **timeline** per folder (sort, filters, subfolders) and a date rail to jump through the years.
- **Open in Plume Cut** sends your videos and photos straight to a new video project.

### Plume Clipboard
- **Passwords, IP addresses, keys and tokens you copy are hidden** in the history, sealed on this PC and removed after a few minutes (each kind can be switched off).

### Plume Convert
- **Photos to GIF**: one photo becomes a GIF, several photos become an animated GIF (time per photo, loop, size).

### Every app
- **One look**: the same colors, rounded cards, pill buttons, switches, spacing and dialogs in every Plume app, in light and dark, with each app's accent matching its icon.
- **"Show in folder" opens Plume FEx**: when Plume FEx opens your folders, a download in Plume Web (and "Show in folder" in Convert, Media, Music, Clean, Drop, Task and Launcher) opens Plume FEx on the folder, the file selected, instead of Windows' File Explorer.

## 1.1.0 - 2026-11-11

Thirteen new apps join Plume Suite. **Plume Music** plays your music and YouTube Music, with your Spotify and Apple Music playlists. **Plume Viewer** lets you control your PC from your phone. Eleven everyday tools come with them: Drop, Launcher, Passwords, Media, Task, Clean, Backup, Clipboard, PDF, Calendar and Convert.

Already on Plume Suite 1.0? Update it, then install the new apps from Plume Suite in one click.

### Plume Music
- **Everything in one player**: the music files on your PC, any song of YouTube Music (search as you type, with suggestions), SoundCloud, and your own playlists.
- **Import a playlist by pasting its link**: Spotify (playlist, album, song), Apple Music, SoundCloud and YouTube. Spotify and Apple songs are found on YouTube Music by title, artist and length (100 songs in about 25 seconds). A whole Spotify playlist, beyond the 100 songs a shared link shows: select its songs in Spotify (Ctrl+A, Ctrl+C) and click **Paste copied songs**.
- **No waiting**: a song starts in about 3 seconds and the next one is fetched while the current one plays. Gapless playback, crossfade, volume normalization, a 10-band equalizer with presets, shuffle, repeat, sleep timer, and autoplay of similar songs when the queue ends.
- **Synced lyrics** that light up line by line, in a side panel or in full window; click a line to go there.
- **Now playing in full window**: animated covers when Apple Music has one, over a moving background (the cover's colors, the blurred cover, or your animated GIF, which can also go behind the whole window).
- **Downloads** of a song, an album or a playlist, in M4A (no loss) or MP3 320 kbps, with title, artist, album and cover.
- Albums, artists, liked songs, playlists, light and dark themes, an accent color taken from the cover, Windows' media overlay and media keys, English and French.

### Plume Viewer
- **Scan and you're in**: Plume Viewer shows the PC's ID, a one-time code and a QR code. Scan it with the phone's camera (or type the ID and code in any browser), the person at the PC accepts, and the phone sees the screen and uses the mouse and keyboard. Nothing to install on the phone.
- **Fast**: only what changes on the screen is sent, directly from the PC to the phone, encrypted. A slow network gets fewer images, never a growing delay.
- **Made for touch**: tap to click, long press for a right-click, drag, two fingers to zoom or scroll, the phone's keyboard to type, plus Windows key, Esc and full screen. From a computer, the mouse and keys work as on the PC.
- **Permanent password** for your own devices: connect without anyone accepting. Plume Viewer then stays near the clock and can start with Windows.
- **Safe by design**: the code and the password never leave the devices; five wrong tries lock the PC for 5 minutes; a red banner shows who is connected, with a Disconnect button.

### Eleven more apps
- **Plume Drop**: send files, photos, text and links between the PC and your phone. Scan the QR code, and the phone's browser does the rest. Nothing to install on the phone, files go straight to `Downloads\Plume Drop`, and a new phone needs your OK once.
- **Plume Launcher**: press **Alt+Space** and type. It finds apps, the files of your own folders (indexed with Plume FEx's engine), Windows settings pages and quick sums (units and percentages too). The box shows up in a few milliseconds, and recent picks come first.
- **Plume Passwords**: an encrypted vault for logins, 2FA codes (with their countdown), cards and notes. It has a password generator, a report on weak and reused passwords, auto-type into the right window, unlock with Windows Hello, CSV import and encrypted backups. It never goes online.
- **Plume Media**: an instant photo viewer (a 12 MP photo on screen in half a second) and a video player. It adds a timeline by month that stays smooth with thousands of photos, lossless rotation of JPEG photos, photo details, subtitles, audio tracks and resume where you stopped.
- **Plume Task**: the apps and background processes, grouped by program. A card names what slows the PC down, and **End task** stops it. Live graphs show the processor, memory, disk, network and graphics card, and startup apps can be switched on and off. It uses less than 0.1 % of the processor itself.
- **Plume Clean**: a map of what fills each drive, the biggest files, and safe suggestions: temporary files, caches, old downloads, duplicates and empty folders. Every suggestion says what it is and frees nothing until you confirm.
- **Plume Backup**: automatic backups of your folders to a USB drive, another disk or a network share, every hour, every day or when the drive is plugged in. Backups are incremental and versioned (unchanged files take no extra space) and resume after a stop. Nothing is ever deleted at the source, and a file removed from the source is kept in a dated folder. You can restore any version, to its place or elsewhere.
- **Plume Clipboard**: **Ctrl+Shift+V** opens your clipboard history (text, links, pictures, files) next to the cursor, with search, pins, snippets you call with a short trigger (`;sig`) and paste as plain text. Passwords copied from password managers are never kept, and the history can be sealed by Windows for your account.
- **Plume PDF**: read PDFs with search, the outline, thumbnails and dark pages. Highlight, add notes, draw, add text and sign. Merge, split, reorder, rotate and extract pages, and fill forms. Changes are saved as real PDF annotations that other readers show too.
- **Plume Calendar**: month, week, day and agenda views, with drag to create, move and resize. Quick-add understands "Lunch with Max tomorrow 12:30" in English and French. It handles recurring events, reminders, several calendars, `.ics` import and export, and subscriptions to calendar links (school, sports, public holidays).
- **Plume Convert**: drop a video, a song or a picture and pick a preset: for phone, for Discord (10, 25 or 50 MB), smaller file, audio only, GIF, images (WebP, JPEG, PNG, ICO), trim, mute or rotate. It uses the graphics card's encoder when it has one, never overwrites a file, and downloads FFmpeg the first time it's needed.

### Plume Suite
- The thirteen new apps join the list: install, open, update and remove them like the other apps. The window shows them on two columns and scrolls when they don't all fit.

### Plume Music
- Fixed: on a PC without FFmpeg, downloading it (needed for MP3 downloads) failed because the archive was larger than the app allowed.

## 1.0.1 - 2026-11-11

Bigger icons in Plume FEx, folders that open in it once installed, and a fix for the welcome setup on battery.

Already on Plume Suite 1.0.0? Plume Suite and each app show the update: one click installs it.

### Plume FEx
- **Explorer's icon sizes**: extra large, large, medium and small icons beside Details. Choose them with the new **View** button next to the `…` menu, with Ctrl+Shift+1 to 4 (Ctrl+Shift+6 for Details), or with **Ctrl + mouse wheel**. Photos and videos show their real thumbnail at every size; the size is remembered.
- **Installed from Plume Suite, Plume FEx opens your folders**: double-clicking a folder or a drive, and Win+E, open it in Plume FEx. Plume Suite says so and how to undo it: Plume FEx's `…` menu, *Open folders and Win+E with Plume FEx*. Removing Plume FEx gives everything back to Windows' Explorer.

### Plume Web
- Fixed: *Replay the welcome setup* (Settings › About) stayed frozen on a laptop on battery. The battery saver still stops the interface's animations, but no longer the startup screen and the welcome setup; *Reduce motion* still stops everything.

### Inside
- The browser's code moved to `apps/web`, next to the other apps; every logo is in `assets/brand`.

## 1.0.0 - 2026-11-11

Plume becomes **Plume Suite**: small native apps with one look, installed and updated together.

- **Plume Web**, the browser you know.
- **Plume FEx** (new), a file explorer with instant search of the whole PC.
- **Plume Mail** is coming soon: it is ready, and waits for its *Sign in with Microsoft*. Plume Suite already shows it.

Already on Plume 0.7? Accept the update bar as usual: it installs Plume Suite with Plume Web inside, keeps your profile, and you add FEx from the Plume Suite app if you want it.

### Plume Suite
- **One app to install the others**: Plume Suite lists the Plume apps with *Install*, *Open* and *Remove*. Nothing is downloaded: the installer already holds them.
- **One update for everything**: a new version shows up in Plume Suite and in each app (a button in its title bar). One click updates the suite and every installed app, checked against the SHA-256 published with the release.
- **One entry in Windows Settings › Apps**: *Plume Suite*. Uninstalling removes every app; your data stays in `%LOCALAPPDATA%\Plume`.

### Plume FEx (new)
- Folders open in a few milliseconds, and instant search as you type, in the open folder or everywhere, with Everything's search syntax (words, wildcards, regular expressions, types, sizes, dates, duplicates).
- No administrator rights: the index follows the NTFS change journal. USB sticks, memory cards and network drives are indexed too, and leave the results when unplugged.
- **Search inside files** (`content:`, or the filter menu), a **preview pane** (Alt+P), a **thumbnails** view (Ctrl+Shift+2) and **undo** (Ctrl+Z) for rename, new folder, move and delete.
- Windows does the file work: the real Explorer context menu, Recycle Bin, copy dialogs, drag and drop.
- Archives: extract ZIP, 7z, RAR and tar; create **ZIP or 7z with an AES-256 password** (a 7z hides the file names too), or RAR when WinRAR is installed.
- Folder sizes from the index, servers over **SFTP** (beta, with the progress of each transfer), tabs, dark and light, English and French.
- Optional: *Open in Plume FEx* in the folder menu, and a reversible switch that makes folders and Win+E open in Plume FEx.

### Plume Web
- **Tabs between windows**: drag a tab out of the tab bar to open it in a new window, or onto another Plume window to move it there, without reloading. Other tabs slide aside while you reorder.
- **Plume pages as tabs** (Settings › Tabs, off by default): Settings, History, Downloads and the other Plume pages open as real tabs (`plume://settings`…).
- The video and audio download panel opens at once; the analysis fills it in.
- The *Save password* bar survives the redirects that follow a login.
- Fixed: Plume 0.7.0 and 0.7.1 could close at start when the PC ran on battery.

## 0.7.1 - 2026-11-10

Updates now work when GitHub is slow, and you can always see what they are doing.

Already on Plume 0.6 or 0.7? It installs this update by itself: accept the bar, then *Restart now*.

### Updates
- **Checked at every start**: Plume compares its version with the latest release each time it starts, instead of reusing an answer up to a day old, so a new version shows up right away. The check reads where GitHub's "latest release" page points: one light request that doesn't use GitHub's API (limited for anonymous users, and the first part to fail when GitHub is overloaded). The API is only used when you install.
- **No more silent hangs**: requests to GitHub give up after about 15 s without a connection or 30 s without an answer, and are retried once after a server error (5xx), a timeout or a cut connection. An incomplete download is detected and started again. The SHA-256 check of the installer is unchanged.
- **You can see what is happening**: "Checking for updates…" and "Connecting to GitHub…" in the update bar and in Settings › About. After 10 seconds without progress: "GitHub is slow to answer…" with a *Download from GitHub* button.
- **Failures are shown**: a failed check or installation shows the reason, with *Try again* and *Download from GitHub*. Before, a failed installation hid the update bar, so it looked like nothing had happened.
- A check that finishes while an update is installing no longer hides its progress or the *Restart now* button.
- The weather, the image of the day, the leaked-password check and the other online features get the same timeouts.

## 0.7.0 - 2026-11-09

36 new features, reworked downloads, and Plume can now be your default browser. Every feature can be switched off, and a switched-off feature does no work in the background: no timer, no page script, no network call. In **Ultra-light** mode with its default settings, Plume uses about as much memory as 0.6.1.

Already on Plume 0.6? It installs this update by itself: accept the bar, then *Restart now*.

Defaults are written *Ultra-light / Full*. 🌐 = contacts an online service, only when you turn it on.

### Settings
- Rebuilt settings: every option has a one-line description and its own default in Ultra-light and Full mode. Options you change yourself are remembered, so switching modes never overwrites them.
- Search across all settings, reset one section or everything, and new sections: Performance, Tabs, Navigation, Privacy, Appearance, Tools.
- Your 0.6 profile is migrated automatically.

### Performance
- **Memory badge and task manager** (off / on): RAM used by each tab. `Shift+Esc` opens a task manager listing tabs, extensions and WebView2 processes with their CPU and RAM, with *End process* and *Unload*.
- **Battery saver** (on / on): as soon as you unplug, tabs fall asleep sooner and interface animations stop; a leaf shows in the toolbar. It can wait for a battery level instead.
- **Never-sleep list** (on / on): chosen sites, tabs playing sound, tabs with an unsent form and tabs in a call are never put to sleep.
- **Smart preloading** (off / on): hovering a link warms up the connection (or the whole page) so it opens faster; paused on battery or metered connections.
- **Lite mode per site** (available, nothing blocked by default): turn off JavaScript, images, web fonts or video autoplay for one site, with a badge in the address bar.
- **"Plume saved you" statistics** (on / on): memory freed, trackers blocked, data and time saved, on the new tab page and in `plume://stats`. Everything stays on your PC.

### Tabs
- **Workspaces** (off / on): separate sets of tabs (Work, Personal…) with their own icon and color, `Ctrl+Alt+1…9`, optionally their own favorites and a container.
- **Close inactive tabs** (off / off): tabs not visited for a while move to an archive (`plume://archive`) that you can reopen.
- **Split screen** (on / on): two tabs side by side or stacked, adjustable divider, optional synchronized scrolling (`Ctrl+Shift+S`).
- **Tab search** (on / on): fuzzy search in open tabs, recently closed tabs and the archive (`Ctrl+Shift+A`).
- **Peek** (off / on): `Shift`+click (or long press) opens a link in a floating preview without leaving the page.
- **Sessions** (on / on): save a window or a tab group as a session, reopen, rename, export and import it; the last session is kept automatically.
- **Tab notes** (off / on): a note per page or per site, encrypted with your password vault when you have one.

### Navigation
- **Command palette** (on / on): `Ctrl+K` for actions, tabs, favorites, history and settings in one place.
- **Calculator and conversions in the address bar** (on / on): `12*7`, `10 km in miles`, `20 °C to F`; currencies 🌐 (daily rates from frankfurter.app).
- **Search a site with Tab** (on / on): type the start of a site such as `yout`, press `Tab`, and the address bar searches YouTube directly. Works with about 20 popular sites (Wikipedia, Amazon, GitHub, Reddit, Twitch…).
- **Mouse gestures** (off / off): right-click and draw to go back, forward, reload, close or reopen a tab, with a visible trail.
- **Mouse side buttons and touchpad swipe** (on / on) for back and forward.

### Privacy
- **Containers** (off / on): tabs with their own cookies and sign-ins, to use two accounts at once. A colored line marks them; right-click a tab to reopen it in a container or to always open a site in one; a workspace can use a container; extensions are added to each container.
- **Clear data when closing** (off / off): cookies, site storage, cache and history deleted when Plume closes, or when the last tab of a site closes, except for the sites you keep.
- **Privacy report** (on / on): click the shield to see the trackers blocked on this site (with their company), other sites contacted, cookies, permissions granted and HTTPS.
- **Password generator and audit** (on / on): a strong password (or passphrase) is offered on sign-up forms; Passwords shows weak and reused ones.
- **Data breach check** 🌐 (off / off): Have I Been Pwned with k-anonymity, so only 5 characters of a SHA-1 hash leave your PC; optional check when a password is saved.
- **Windows Hello** (off / off): unlock your passwords with your PIN, fingerprint or face, once per unlock or before every autofill. The master password always works too.
- **Secure DNS** 🌐 (off / off): DNS over HTTPS with Cloudflare, Quad9, NextDNS, Google or your own server, applied at the next start.

### Appearance
- **Adaptive tint** (off / on): the toolbar takes the color of the site. **Glass effect** intensity can be adjusted.
- **New tab background**: gradient (default), animated gradient (stops on battery), solid color, your own picture with blur and dimming, or picture of the day 🌐 (Bing, off by default).
- **New tab widgets** (none / clock and most visited sites): clock, weather 🌐 (Open-Meteo, only with a city you enter), to-do list and most visited sites; add, remove and reorder them.
- **Custom CSS and JavaScript per site** (off / off): page menu › *Customize this site*. CSS applies as the page loads, even on sites with a strict security policy. JavaScript must be allowed separately and shows a clear warning. Export and import.
- **Compact density** and **Zen mode** (off / off): Zen hides the tabs and address bar; they come back when the mouse touches the top of the window, with `Ctrl+Shift+Z`, or automatically in full screen.
- **Full screen**: `F11`, and videos that go full screen now fill the whole screen.

### Tools
- **Automatic picture-in-picture** (off / on): leave a tab playing a video and it keeps playing in a floating window; it returns when you come back. Sites can be excluded.
- **Media control** (on / on): a toolbar button appears when a tab plays sound (play / pause, next, go to tab), a speaker icon on tabs mutes them, and tabs opened in the background can start muted.
- **Background tabs**: `Ctrl`+click or middle-click on a link now opens it in the background, as in Chrome.
- **Focus mode and Pomodoro** (off / off): blocks a list of sites for 25 minutes with a timer in the toolbar and a gentle "come back in 12 min" page, breaks in between, *5 more minutes* if allowed, and a sound at the end.
- **Quick developer tools** (on / on): color picker with a magnifier (copied as HEX, RGB or HSL) and ruler, from the command palette and Plume DevTools.
- **QR code of the page** (on / on): generated on your PC, no online service, from an icon in the address bar, with *Copy image*.
- **Save as PDF or Markdown** (on / on): from the page menu; Markdown uses the reader-mode text.
- **Read later** (on / on): saves the article text and pictures for offline reading in `plume://reading-list`, with read / unread and automatic cleanup.

### Downloads
- **Save as each time** (on / on): choose the folder and the name of each file before it downloads; Plume remembers the last folder you picked. Turn it off in Settings › General to save straight to your Downloads folder.
- **Downloads bubble**: the toolbar button opens your latest downloads right under it, with their progress, *Open*, *Show in folder*, *Cancel* and *All downloads*. It also opens for a moment when a download starts.
- **No more empty tabs**: a link that only downloads a file no longer leaves an empty tab behind.
- **Downloads keep going** when you close their tab or when Plume puts the tab to sleep (they used to stay stuck at *in progress*).
- **Closing Plume** while a download is running now asks you first.

### Default browser
- **Make Plume your default browser**: offered at the end of the welcome setup. Windows opens its settings on Plume, where you click *Set default*.
- **Reminder** (on / on): a small bar suggests it about once a week until Plume is your default browser, with *Don't ask again*.
- **Settings › General** shows whether Plume is your default browser, with a button to make it so (installed version).
- **Links from other apps**: links and `.html` files opened from other apps open in a new tab of the Plume window that is already open, instead of starting a second Plume.

### Fixes
- The shield, reader and other icons in the address bar now respond to the first click (the bar used to hide them as it took focus).
- Open menus, settings and pages no longer replay their animation or miss a click when a tab updates in the background.
- Opening a local `.html` file could crash Plume.

### Under the hood
- Plume now builds with a small patched copy of wry (`vendor/wry`) that adds WebView2 profiles (used by containers) and no longer crashes on messages from local pages.
- Unit tests for settings migration, calculator and conversions, fuzzy search, password generation, k-anonymity, QR codes, secure DNS and containers: `cargo test --release` and `node --test tests/ui07.test.js`.

## 0.6.1 - 2026-11-06

- **Fix**: Windows Defender wrongly flagged `PlumeSetup.exe` 0.6.0 as `Trojan:Win32/Bearfoos.A!ml` (a machine-learning false positive) and deleted it. The installer no longer checks for a running Plume through a named mutex, the pattern that triggered it.
- `PlumeSetup.exe` and `plume.exe` now show their name, publisher and version in Properties › Details, and declare that they run without admin rights.
- Plume 0.6.0 installs this update by itself: accept the bar, then *Restart now*.

## 0.6.0 - 2026-11-06

- **Installer**: `PlumeSetup.exe` replaces the single-file `Plume.exe`. Plume installs for your account in `%LOCALAPPDATA%\Programs\Plume` without admin rights, adds Start menu and desktop shortcuts, and appears in Windows Settings › Apps, where you can uninstall it (keeping your data or not).
- **Updates in one click**: when a new version is out, a bar tells you. Plume downloads the installer from GitHub, checks its SHA-256, installs it in the background, and *Restart now* reopens your tabs in the new version.
- Your profile, favorites and passwords carry over from 0.5 automatically.

## 0.5.0 - 2026-11-06

First public release.

- **Ultra-light browser** for Windows 10/11, written in Rust on the system WebView2 (Edge) engine — a single ~2 MB `Plume.exe`.
- **Memory saver**: background tabs are suspended, then unloaded after a few minutes; restored tabs sleep until opened.
- **Ad & tracker blocker** (~3,600 domains + cosmetic filters, per-site toggle) and Edge tracking prevention.
- **Encrypted password vault** (Argon2id + AES-256-GCM) with save prompt and autofill; CSV import.
- **Import** history, favorites and their icons from Chrome, Edge, Brave, Opera, Opera GX, Vivaldi and Firefox.
- **Chrome extensions** from the Chrome Web Store, toolbar pinning, floating popups and side panel.
- **Tabs**: groups, pinned tabs, vertical tabs, InPrivate windows, multiple windows, drag to reorder, move tab to a new window.
- **Reader mode**, read aloud, page translation, per-site dark mode.
- **Video & audio download** (MP4, WEBM, MKV, MP3, WAV, FLAC…) through yt-dlp + FFmpeg, installed on demand.
- **Plume DevTools** docked panel (console, elements, network, storage, performance).
- Welcome setup (name, Ultra-light / Full mode, import), French & English UI, accessibility settings.
- Update check: Plume tells you when a new release is available on GitHub.
