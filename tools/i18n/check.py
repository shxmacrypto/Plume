"""Checks a translation: python tools/i18n/check.py <code> [app]
Every text of tools/i18n/en/<app>.json must be in tools/i18n/<code>/<app>.json as {"<id>": "text"}, with the same
{placeholders}, line breaks and spaces at both ends, and not much longer than the English or the French."""
import json, os, re, sys
from common import HERE, space_separator

code = sys.argv[1]
only = sys.argv[2] if len(sys.argv) > 2 else None
HOLE = re.compile(r"[{][a-zA-Z0-9_]*[}]|%[sd]|<[^<>]{1,12}>")


def width(t):
    """Its length on screen, in Latin letters: a Chinese, Japanese or Korean sign is about two wide."""
    return sum(2 if ord(c) >= 0x2E80 else 1 for c in t)

errors, done, total, missing_files = 0, 0, 0, []
for name in sorted(os.listdir(os.path.join(HERE, "en"))):
    app = name[:-5]
    if only and app != only:
        continue
    items = json.load(open(os.path.join(HERE, "en", name), encoding="utf-8"))["items"]
    total += len(items)
    path = os.path.join(HERE, code, name)
    if not os.path.exists(path):
        missing_files.append(app)
        continue
    try:
        got = json.load(open(path, encoding="utf-8"))
    except Exception as e:
        print("%s: not valid JSON: %s" % (name, e))
        errors += 1
        continue
    bad = 0
    for it in items:
        k, en, fr = str(it["id"]), it["en"], it["fr"]
        t = got.get(k)
        why = None
        if space_separator(it, t):
            done += 1
            continue
        if not isinstance(t, str) or (not t.strip() and en.strip()):
            why = "missing"
        elif sorted(HOLE.findall(t)) != sorted(HOLE.findall(en)):
            why = "placeholders differ: %s / %s" % (HOLE.findall(en), HOLE.findall(t))
        elif t.count("\n") != en.count("\n"):
            why = "line breaks differ"
        elif (en[:1].isspace(), en[-1:].isspace()) != (t[:1].isspace(), t[-1:].isspace()):
            why = "space at an end differs"
        elif width(t) > max(len(en), len(fr)) * 1.6 + 8:
            why = "too long (%d wide against %d in English, %d in French)" % (width(t), len(en), len(fr))
        if why:
            bad += 1
            if bad <= 12:
                print("%s #%s: %s | en: %r" % (app, k, why, en[:70]))
        else:
            done += 1
    extra = set(got) - {str(it["id"]) for it in items}
    if extra:
        # (texts that left the app or the site: their translations are simply not used)
        print("%s: %d translations of texts that are gone (ignored)" % (app, len(extra)))
    errors += bad
    print("%-10s %4d texts, %d to fix" % (app, len(items), bad))
if missing_files:
    print("not translated yet:", ", ".join(missing_files))
print("%s: %d of %d texts good, %d to fix, %d files missing" % (code, done, total, errors, len(missing_files)))
sys.exit(1 if errors or missing_files else 0)
