# What's new screens

Plume Suite shows one picture per new thing when a version comes out, and once more after the update. The texts and
pictures come from this folder, read **at the tag of the version**:

    https://raw.githubusercontent.com/shxmacrypto/Plume/v<version>/docs/whatsnew/<version>/whatsnew.json

So the folder of a version must be committed **before** its tag is pushed (`release.ps1` commits everything, then tags).
Nothing here takes part in the update itself: the installer and its SHA-256 are chosen and checked as always. Without
this folder, Plume Suite shows the text of the release notes instead.

**What you missed.** Someone who skipped versions (1.2.0 straight to 1.3.2) also sees, under the pictures, the titles
and sentences of every version in between, newest first, at most 8 (then a line to the release notes). Plume Suite
finds them in the list of folders here, at the tag of the version shown (one call to GitHub's API), then reads each
`whatsnew.json` at its own tag. Their pictures are never downloaded. A version without a folder is simply left out, so
keep the folders of older versions here.

## whatsnew.json

```json
{
  "schema": 1,
  "version": "1.3.0",
  "apps": ["music", "web"],
  "items": [
    {
      "app": "music",
      "title": { "en": "Jam: listen together", "fr": "Jam : écouter ensemble" },
      "text": { "en": "One sentence.", "fr": "Une phrase." },
      "picture": { "dark": "jam-dark.png", "light": "jam-light.png" }
    }
  ]
}
```

| Field | What |
|---|---|
| `schema` | Always 1. Another number: the file is ignored. |
| `version` | The version, digits and dots only, the same as the folder. Otherwise the file is ignored. |
| `apps` | The apps in this update, by key, shown with their logos (`web`, `fex`, `mail`, `music`, `viewer`...). Left out: the apps of the items. |
| `items` | 1 to 12, shown in this order. The best first. |
| `app` | The app's key, or `suite`. Its logo stands beside the title, and in place of a picture that could not be loaded. |
| `title` | Up to 80 characters; about 40 looks best. English and French. |
| `text` | Up to 240 characters; one sentence of about 120 looks best. English and French. |
| `picture` | One file for both themes (`"jam.png"`), or one for dark and one for light. May be left out. |

## Pictures

- **1600 x 900** (16:9), the same for every item. The screen shows them about 830 wide, sharp up to 190 % display scale.
  Another shape is cropped around its middle.
- **PNG or JPEG**. No WebP: Windows needs an extension from the Store to read it on some PCs.
- Aim for less than **400 KB** each (JPEG quality 85 for photos and colourful windows, PNG for flat ones).
- File names: small letters, digits, `-` and `_`, then `.png`, `.jpg` or `.jpeg`. No folders.
- Give both a dark and a light picture when the window in it has a theme: each person downloads only the one they see.
- Refused by the app: more than 2 MB for a file or 12 MB in all, wider than 2560 or higher than 1600, smaller than 32.

`cargo test -p plume-suite published_sample` checks every folder here: the texts in both languages, the app keys, and
that every picture is one the app accepts, at 16:9.

## A video (optional)

A version can also have one short video that shows what is new. It is the **first slide** of the screen, before the
pictures, shown as its poster with a Play button. Nothing is downloaded and nothing plays until the person clicks it
(no surprise download, no surprise sound); then it downloads (with its progress on the slide), plays inside the screen
with its controls (play and pause, the time and a seek bar, sound and volume, a larger view), and is kept on the PC
with the pictures until the next version.

The video is **not** in this folder of the repository (a video would make every copy of the repository heavier,
for ever): it is a file of the **GitHub release** of the version, next to PlumeSetup.exe. Plume Suite downloads it from

    https://github.com/shxmacrypto/Plume/releases/download/v<version>/<file>

Its poster pictures stay here, in the version's folder, like the other pictures.

Plume Suite 1.8.1 and older do not know videos: they read only `schema`, `version`, `apps` and `items`, so they show
the items as before and never download the poster or the video. That is why `schema` stays 1 and why `items` are still
needed (1 at least) when there is a video.

```json
{
  "schema": 1,
  "version": "1.10.0",
  "video": {
    "file": "whatsnew-1-10-0.mp4",
    "poster": { "dark": "video-dark.jpg", "light": "video-light.jpg" },
    "title": { "en": "A tour of 1.10", "fr": "Visite de la 1.10" },
    "text": { "en": "Two minutes of what is new.", "fr": "Deux minutes de nouveautés." }
  },
  "items": [ ... ]
}
```

| Field | What |
|---|---|
| `file` | The name of the video, exactly as it is uploaded to the release: small letters, digits, `-` and `_`, then `.mp4`. Another name: no video slide (the items show as usual). |
| `poster` | The picture shown before the video plays: one for both themes (`"video.jpg"`), or one for dark and one for light. Same rules as the pictures (1600 x 900). Left out: the Plume Suite logo on the accent colour. |
| `title` | Up to 80 characters, English and French. Left out: "What's new, in a video" in the person's language. |
| `text` | Up to 240 characters, English and French. Left out: a sentence saying it is downloaded only when played. |

### The video file

- **MP4, H.264 video and AAC sound**: every Windows 10 and 11 plays it without anything to install. Not HEVC (H.265),
  not VP9 or AV1: many PCs need an extension from the Store for those, and the slide would only say it cannot be played.
- **1920 x 1080** is best (16:9, like the slide). Refused: wider than 2560 or higher than 1600, or sound without picture.
- **One or two minutes**, about **20 to 60 MB** (3 to 4 Mbit/s). Refused above **128 MB**. The download must finish
  within 10 minutes and is given up after 16 seconds without any data: a smaller file reaches more people.
- The index at the start of the file (`-movflags +faststart` below).

With FFmpeg, from a screen recording:

    ffmpeg -i recording.mov -vf "scale=1920:-2" -c:v libx264 -preset slow -crf 23 -pix_fmt yuv420p -c:a aac -b:a 128k -movflags +faststart whatsnew-1-10-0.mp4

What Plume Suite does with what it downloads: the name is checked like a picture's; only github.com and GitHub's own
file servers are followed; the file's MP4 structure is checked (a file cut on the way, a web page or a program is
refused) before Windows' Media Foundation reads it; nothing in it is run. A missing, cut, too large or damaged video
leaves its poster with one sentence ("could not be downloaded, click to try again" or "can't be played"). The update
itself never depends on it.

### Adding a video to a release, step by step

1. Record the video and export it as above: `whatsnew-<version with dashes>.mp4`, for example `whatsnew-1-10-0.mp4`.
2. Put it in the version's folder here, next to `whatsnew.json`: `docs/whatsnew/1.10.0/whatsnew-1-10-0.mp4`. Git
   ignores `.mp4` files in these folders: it is never committed. (It is only there so that `release.ps1` finds it.)
3. Make the poster: a 1600 x 900 picture of a good moment of the video, `video-dark.jpg` (and `video-light.jpg` when
   the video shows a window in a theme), in the same folder. These are committed.
4. Add the `video` entry to `whatsnew.json` (above), with its title and sentence in English and French.
5. Check: `cargo test -p plume-suite published_sample`. It checks the name, the posters, and the video file itself
   when it is in the folder (its MP4 structure and its size).
6. Release as usual with `release.ps1`: it uploads the video to the release with PlumeSetup.exe, under the same name.
   Without the GitHub CLI, drag the video into the release page with the two other files.
7. On the release page, check that the video is listed under exactly the name of `file`.
