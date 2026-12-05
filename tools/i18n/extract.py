"""Writes tools/i18n/en/<app>.json: every text of an app with a number, its English and its French.
A translation is tools/i18n/<code>/<app>.json: {"<number>": "the text in that language", ...}. Run after the texts change:
a text keeps its number for good (the translations hang on it), a new text gets the next free one, and a text that
is gone leaves the file (its translations are then ignored)."""
import json, os, re
from common import BS, HERE, LIT, PAIRS, ROOT, STRUCT_APPS, TR_APPS, read, struct_body, unescape
from common import SETUP

os.makedirs(os.path.join(HERE, "en"), exist_ok=True)
ONE = '"((?:[^"' + BS * 2 + ']|' + BS * 2 + '.)*)"'
ARM = re.compile(r"^\s*" + ONE + r"\s*=>\s*(?:[{]\s*)?" + ONE, re.S | re.M)


def old_ids(app, key):
    """The numbers already given: {key of a text: its id}, and the next free one."""
    p = os.path.join(HERE, "en", app + ".json")
    if not os.path.exists(p):
        return {}, 0
    items = json.load(open(p, encoding="utf-8"))["items"]
    # (a file written before a field's strings were numbered: they are numbered in the order of their ids)
    seen = {}
    for it in sorted(items, key=lambda it: it["id"]):
        if "field" in it and "n" not in it:
            it["n"] = seen.get(it["field"], 0)
            seen[it["field"]] = it["n"] + 1
    return {key(it): it["id"] for it in items}, max([it["id"] for it in items], default=-1) + 1


def write(app, kind, found, key):
    known, free = old_ids(app, key)
    items = []
    for it in found:
        k = key(it)
        if k in known:
            it["id"] = known[k]
        else:
            it["id"] = free
            free += 1
        items.append(it)
    items = [dict([("id", it["id"])] + [(k, v) for k, v in it.items() if k != "id"]) for it in items]
    json.dump({"app": app, "kind": kind, "items": items}, open(os.path.join(HERE, "en", app + ".json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print("%-10s %4d texts" % (app, len(items)))
    return len(items)


def lits(body):
    """Every string of a `Strings` value, in order, with the field it belongs to and its place in that field."""
    out, seen = [], {}
    for m in LIT.finditer(body):
        fields = re.findall(r"(?:^|[\s,{(])([a-z_][a-z0-9_]*):", body[:m.start()])
        field = fields[-1] if fields else ""
        n = seen.get(field, 0)
        seen[field] = n + 1
        out.append((field, n, unescape(m.group(1))))
    return out


def pair_files(path):
    """The Rust files of a folder (or the one file), in a steady order, without the generated tables."""
    full = os.path.join(ROOT, path)
    if os.path.isfile(full):
        return [path]
    out = []
    for folder, _, names in os.walk(full):
        for n in sorted(names):
            if n.endswith(".rs") and not n.endswith("_more.rs"):
                out.append(os.path.relpath(os.path.join(folder, n), ROOT).replace(os.sep, "/"))
    return sorted(out)


def pairs_of(app):
    """The (English, French) pairs written where they are used (see PAIRS), in the order of the code."""
    out = []
    for a, path, opener, n, which in PAIRS:
        if a != app:
            continue
        rx = re.compile(opener + r"\s*" + (ONE + r"\s*,\s*") * (n - 1) + ONE, re.S | re.M)
        for f in pair_files(path):
            for m in rx.finditer(read(f)):
                for e, fr in which:
                    out.append((unescape(m.group(e + 1)), unescape(m.group(fr + 1))))
    return out


total = 0
for app, path in TR_APPS:
    found, seen = [], set()
    # (a table that only has pairs has no arms: its file is then one of PAIRS)
    arms = [] if any(a == app and p == path for a, p, *_ in PAIRS) else [(unescape(m.group(1)), unescape(m.group(2))) for m in ARM.finditer(read(path))]
    for en, fr in arms + pairs_of(app):
        if en in ("fr", "en") or en in seen or not en.strip():  # the language switch itself; a key written twice
            continue
        seen.add(en)
        found.append({"en": en, "fr": fr})
    total += write(app, "tr", found, lambda it: it["en"])
for app, path in STRUCT_APPS + [SETUP]:
    text = read(path)
    e, f = lits(struct_body(text, "EN")[0]), lits(struct_body(text, "FR")[0])
    assert len(e) == len(f), (app, len(e), len(f))
    found = [{"field": a[0], "n": a[1], "en": a[2], "fr": b[2]} for a, b in zip(e, f)]
    total += write(app, "struct", found, lambda it: (it["field"], it.get("n", 0)))
print("total", total)
