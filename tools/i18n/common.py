"""Shared by the i18n tools: where each app's texts are, and how Rust string literals are read and written."""
import json, os, re

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
HERE = os.path.dirname(os.path.abspath(__file__))


def space_separator(item, text):
    """A thousands separator may itself be a non-breaking space."""
    return item.get("field") == "group" and item["en"] == "," and text in ("\u00a0", "\u202f")


# code, the Rust name of the language, its own name
LANGS = [("es", "Es", "Español"), ("de", "De", "Deutsch"), ("it", "It", "Italiano"), ("pt", "Pt", "Português"),
         ("nl", "Nl", "Nederlands"), ("pl", "Pl", "Polski"), ("tr", "Tr", "Türkçe"), ("ja", "Ja", "日本語"),
         ("zh", "Zh", "简体中文")]
# apps whose texts are English keys given to `tr`: (app, the file with the French table)
TR_APPS = [("music", "apps/music/src/i18n.rs"), ("create", "apps/create/src/i18n_fr.rs"), ("passwords", "apps/passwords/src/i18n.rs"),
           ("boost", "apps/boost/src/i18n.rs"), ("calendar", "apps/calendar/src/i18n.rs"), ("cut", "apps/cut/src/i18n.rs"),
           ("convert", "apps/convert/src/i18n.rs"), ("clean", "apps/clean/src/i18n.rs"), ("backup", "apps/backup/src/i18n.rs"),
           ("media", "apps/media/src/i18n.rs"), ("task", "apps/task/src/i18n.rs"), ("clipboard", "apps/clipboard/src/i18n.rs"),
           ("snap", "apps/snap/src/i18n.rs"), ("replay", "apps/replay/src/i18n.rs"),
           ("pdf", "apps/pdf/src/i18n.rs"), ("notepad", "apps/notepad/src/i18n.rs"), ("drop", "apps/drop/src/i18n.rs"),
           ("launcher", "apps/launcher/src/i18n.rs"),
           # the pages of the hub (Today, Settings): the rest of the hub is the `suite` of STRUCT_APPS
           ("suite-pages", "apps/suite/src/pages/i18n.rs"),
           # Plume Web's texts written in Rust (dialogs, focus page, reader bar…); its page's texts are "web" (web_extract.js)
           ("web-native", "apps/web/src/i18n.rs"),
           # what Plume Mail explains (a provider's advice, why something failed): pairs only, see PAIRS
           ("mail-words", "apps/mail/src/app/words.rs")]
# where a TR app's generated table goes when it is not `i18n_more.rs` next to the file above
TR_OUT = {"mail-words": "apps/mail/src/app/words_more.rs"}
# Texts written as an (English, French) pair at the place they are used, outside the French table. They join the
# app's texts under their English: (app, a file or a folder of .rs files, what opens the pair, how many string
# literals follow it, [(which one is the English, which one the French)]).
PAIRS = [
    ("boost", "apps/boost/src", r"\b(?:tf|l)\(", 2, [(0, 1)]),
    ("clean", "apps/clean/src", r"\btf\(", 2, [(0, 1)]),
    ("passwords", "apps/passwords/src", r"\btf\(", 2, [(0, 1)]),
    ("launcher", "apps/launcher/src/pages.rs", r"\bp\(", 4, [(1, 2)]),
    ("create", "apps/create/src/engine/templates.rs", r"\btr\(", 2, [(0, 1)]),
    ("music", "apps/music/src/taste.rs", r"^[ \t]*\(", 5, [(1, 3), (2, 4)]),
    ("media", "apps/media/src/video.rs", r"=>\s*\[", 2, [(0, 1)]),
    ("mail-words", "apps/mail/src/app/words.rs", r"\bpair\(\s*fr\s*,", 2, [(0, 1)]),
]
# apps whose texts are the fields of a `Strings` value, one per language: (app, file)
STRUCT_APPS = [("suite", "apps/suite/src/i18n.rs"), ("viewer", "apps/viewer/src/i18n.rs"), ("fex", "apps/fex/src/app/i18n.rs"),
               ("mail", "apps/mail/src/app/i18n.rs")]
# the installer (PlumeSetup.exe): a `Strings` value too, but its own `Lang` (it does not use plume-ui)
SETUP = ("setup", "launcher/src/i18n.rs")

BS = chr(92)  # a backslash
LIT = re.compile('"((?:[^"' + BS * 2 + ']|' + BS * 2 + '.)*)"', re.S)
SIMPLE = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", BS: BS, '"': '"', "'": "'"}
BIDI = "‪‫‬‭‮⁦⁧⁨⁩﻿"


def unescape(s):
    """The text of a Rust string literal (without its quotes)."""
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c != BS:
            out.append(c)
            i += 1
            continue
        n = s[i + 1]
        if n == "u":
            j = s.index("}", i)
            out.append(chr(int(s[i + 3:j], 16)))
            i = j + 1
            continue
        if n == "\n":  # a line continued: the break and the spaces after it are dropped
            i += 2
            while i < len(s) and s[i] in " \t\r\n":
                i += 1
            continue
        out.append(SIMPLE[n])
        i += 2
    return "".join(out)


def escape(s):
    """A text as a Rust string literal (with its quotes)."""
    out = []
    for c in s:
        if c == BS:
            out.append(BS + BS)
        elif c == '"':
            out.append(BS + '"')
        elif c == "\n":
            out.append(BS + "n")
        elif c == "\t":
            out.append(BS + "t")
        elif c == "\r":
            out.append(BS + "r")
        elif ord(c) < 0x20 or c in BIDI:
            out.append(BS + "u{%x}" % ord(c))
        else:
            out.append(c)
    return '"' + "".join(out) + '"'


def read(path):
    return open(os.path.join(ROOT, path), encoding="utf-8", newline="").read().replace("\r\n", "\n")


def load(code, app):
    p = os.path.join(HERE, code, app + ".json")
    return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else None


def struct_body(text, name):
    """The text between the braces of `<name>: Strings = Strings { ... };` and where it starts."""
    m = re.search(r"(?:pub )?(?:const|static) %s: Strings = Strings [{]" % name, text)
    start = m.end()
    depth, i = 1, start
    in_str = False
    while depth:
        c = text[i]
        if in_str:
            if c == BS:
                i += 1
            elif c == '"':
                in_str = False
        elif c == '"':
            in_str = True
        elif c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
        i += 1
    return text[start:i - 1], start
