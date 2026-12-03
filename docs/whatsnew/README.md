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
