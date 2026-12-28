"""The documentation for AI agents (docs/ai): the generated maps, and the checks of the written files.

    python tools/ai_docs.py maps            write MAP.md and SYMBOLS.md of every area, global/ENV.md, global/HOSTS.md and INDEX.md
    python tools/ai_docs.py check [folder]  check the written files: size, links, paths, names and forbidden words
    python tools/ai_docs.py stale           say which maps no longer match the code (exit code 1)

MAP.md: one line per source file. SYMBOLS.md: one line per item, with its line number, made to be searched, not read.
Nothing here is compiled or shipped. Only Python's standard library.
"""
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DOCS = "docs/ai"
CODE = {".rs", ".js", ".mjs", ".css", ".html", ".py", ".ps1", ".toml", ".json"}
TEXT = CODE | {".md", ".txt", ".yml", ".svg", ".rc", ".manifest"}
LIMIT = 24_000  # bytes of one written file: about 6,000 tokens
GENERATED = ("MAP.md", "SYMBOLS.md", "INDEX.md", "ENV.md", "HOSTS.md")
# what must never be in a public file
FORBIDDEN = [r"[Cc]:[\\/]+Users[\\/]+(?!<|you|name|sasha|%)\w+", r"\bsamue\b", r"api/webhooks/\d", r"(?i)inspired by", r"(?i)telegram"]


def files():
    out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8").stdout
    return sorted({f for f in out.splitlines() if os.path.isfile(os.path.join(ROOT, f))})


def read(f):
    with open(os.path.join(ROOT, f), encoding="utf-8", errors="replace", newline="") as h:
        return h.read().replace("\r\n", "\n")


def tokens(n):
    n = n / 4
    return f"{n / 1000:.1f}k" if n >= 1000 else str(int(n))


def areas():
    """area (folder under docs/ai) -> source folders"""
    a = {}
    for kind in ("apps", "crates"):
        for d in sorted(os.listdir(os.path.join(ROOT, kind))):
            if os.path.isfile(os.path.join(ROOT, kind, d, "Cargo.toml")):
                a[f"{kind}/{d}"] = [f"{kind}/{d}/"]
    a["launcher"] = ["launcher/"]
    a["tools"] = ["tools/"]
    return a


WORDS = re.compile(r"(^|/)(i18n_more\.(rs|js)|words_more\.rs|i18n07\.js|i18n_tables?\.rs)$")


def note(f, t):
    """The first sentence a file says about itself."""
    if WORDS.search(f):
        return "TRANSLATIONS, generated: never read it whole"
    lines = t.split("\n")[:40]
    got = []
    for l in lines:
        s = l.strip()
        m = re.match(r"^(//[/!]?|/\*+|\*|#(?!!|\[)|<!--|\"\"\"|--)\s?(.*)$", s)
        if m:
            w = m.group(2).strip().rstrip("*/").replace("-->", "").replace('"""', "").strip()
            if w and not w.startswith(("SPDX", "eslint", "requires")):
                got.append(w)
                continue
            if len(" ".join(got)) > 60:
                break
        elif s and got:
            break
        elif s and not s.startswith(("#", "'use", '"use', "<!", "use ", "mod ")):
            break
    s = " ".join(got)
    s = re.split(r"(?<=[.;])\s", s)[0] if len(s) > 170 else s
    return (s[:170].rstrip() + ("…" if len(s) > 170 else "")).replace("|", "/")


def rust(t):
    out, owner, tests, doc = [], "", False, []
    for i, l in enumerate(t.split("\n"), 1):
        s = l.strip()
        if l.startswith("mod tests") or l.startswith("mod test "):
            tests = True
        if tests:
            if l == "}":
                tests = False
            continue
        if s.startswith("///"):
            doc.append(s[3:].strip())
            continue
        if s.startswith("#[") or s.startswith("//"):
            continue
        ind = len(l) - len(l.lstrip())
        m = re.match(r"(pub(\([^)]*\))? )?(default )?(const |async |unsafe |extern \"[^\"]*\" )*(fn|struct|enum|union|trait|type|const|static|macro_rules!)\s+(mut )?([A-Za-z_]\w*)", s)
        if ind == 0:
            k = re.match(r"(unsafe )?impl(<.*?>)?\s+(.*?)\s*(where.*)?\{?$", l)
            if k:
                owner = re.sub(r"<.*?>", "", k.group(3)).split(" for ")[-1].strip()
            elif re.match(r"(pub(\([^)]*\))? )?trait ", l):
                owner = m.group(7) if m else ""
            elif l and l[0] not in "}) ":
                owner = owner if l.startswith("#") else ""
        if m and (ind == 0 or (ind == 4 and owner and m.group(5) in ("fn", "const"))):
            sig = re.sub(r"\s+", " ", s).rstrip("{ ").rstrip()
            sig = re.sub(r"^pub(\([^)]*\))? ", "pub ", sig)
            if m.group(5) in ("const", "static"):
                sig = sig.split(" = ")[0] + (" = " + sig.split(" = ", 1)[1] if " = " in sig and len(sig) < 90 else "")
            name = f"{owner}::" if ind else ""
            d = " ".join(doc)
            d = re.split(r"(?<=[.;])\s", d)[0] if d else ""
            out.append((i, (name + sig)[:150], d[:130]))
        if s:
            doc = []
    return out


def script(t, py):
    out = []
    for i, l in enumerate(t.split("\n"), 1):
        if py:
            m = re.match(r"( {4})?(def|class) (\w+.*?):?\s*$", l)
        else:
            m = re.match(r"( {2,4})?(export )?(default )?((async )?function\*? \w+\s*\([^)]*\)|class \w+|(const|let|var) \w+\s*=\s*(async )?(\([^)]*\)|\w+)\s*=>|function [A-Z][\w-]+)", l)
        if m:
            out.append((i, l.strip().rstrip("{").strip()[:130], ""))
    return out


def symbols(f, t):
    if WORDS.search(f) or f.startswith("tools/i18n/") and f.endswith(".json"):
        return []
    e = os.path.splitext(f)[1]
    if e == ".rs":
        return rust(t)
    if e in (".js", ".mjs", ".ps1", ".py"):
        return script(t, e == ".py")
    return []


def maps():
    """{path: text} of every generated file but INDEX.md"""
    out, every = {}, files()
    for area, folders in areas().items():
        mine = [f for f in every if f.startswith(tuple(folders)) and os.path.splitext(f)[1] in CODE | {".md", ".txt"}]
        rows, syms, total, small = [], [], 0, {}
        for f in mine:
            t = read(f)
            total += len(t.encode())
            short = f[len(folders[0]):]
            if area == "tools" and re.match(r"i18n/[a-z]{2}/", short):
                k = small.setdefault("i18n/<language>/" + short.split("/", 2)[2], [0, 0])
                k[0] += 1
                k[1] += len(t.encode())
                continue
            got = symbols(f, t)
            rows.append(f"| `{short}` | {t.count(chr(10))} | {tokens(len(t.encode()))} | {len(got)} | {note(f, t)} |")
            if got:
                syms.append(f"\n## {f}")
                syms += [f"{i}: {s}" + (f" — {d}" if d else "") for i, s, d in got]
        for k, (n, b) in sorted(small.items()):
            rows.append(f"| `{k}` | | {tokens(b)} | | {n} files, translations: never read them whole |")
        head = f"<!-- Generated by tools/ai_docs.py maps. Do not edit. -->\n# {area}: "
        out[f"{DOCS}/{area}/MAP.md"] = (
            head + f"files\n\nPaths start at `{folders[0]}`. Reading everything would cost about {tokens(total)} tokens: open only the file you need, "
            f"at the line given by `SYMBOLS.md`.\n\n| File | Lines | Tokens | Items | What it says about itself |\n|---|---:|---:|---:|---|\n" + "\n".join(rows) + "\n")
        out[f"{DOCS}/{area}/SYMBOLS.md"] = (
            head + "items, with their line\n\nSearch this file (`rg -n \"name\" SYMBOLS.md`), do not read it whole. `line: item — what its comment says`. Unit tests are left out.\n"
            + "\n".join(line.rstrip() for line in syms) + "\n")
    out.update(lists(every))
    return out


def lists(every):
    """Two lists for the whole project: the environment variables, and the web addresses, with the files that name them"""
    env, hosts = {}, {}
    for f in every:
        if not f.startswith(("apps/", "crates/", "launcher/", "tools/", "build.ps1", "release.ps1")) or f.startswith("tools/i18n/") or WORDS.search(f):
            continue
        if os.path.splitext(f)[1] not in CODE or f.endswith(("package-lock.json", "tools/ai_docs.py")):
            continue
        t = read(f)
        for v in set(re.findall(r"\bPLUME_[A-Z0-9_]*[A-Z0-9]\b", t)):
            env.setdefault(v, []).append(f)
        if "/tests/" in f or "/test/" in f or "fuzz" in f:
            continue
        t = re.split(r"(?m)^mod tests \{", t)[0]
        for h in set(re.findall(r"(?:https|wss)://([a-z0-9][a-z0-9.-]*\.[a-z]{2,})\b", t)):
            if not re.search(r"(^|\.)(example|test|invalid|localhost)(\.|$)", h):
                hosts.setdefault(h, []).append(f)

    def table(d, title, about, head):
        rows = [f"| `{k}` | " + ", ".join(f"`{x}`" for x in v[:6]) + (f" and {len(v) - 6} more" if len(v) > 6 else "") + " |" for k, v in sorted(d.items())]
        return f"<!-- Generated by tools/ai_docs.py maps. Do not edit. -->\n# global: {title}\n\n{about}\n\n| {head} | Named in |\n|---|---|\n" + "\n".join(rows) + "\n"

    return {
        f"{DOCS}/global/ENV.md": table(env, "environment variables", "Search this file, do not read it whole. Every `PLUME_...` name of the code. What each one does is in the `interfaces.md` of its app.", "Variable"),
        f"{DOCS}/global/HOSTS.md": table(hosts, "web addresses", "Every host written in the code outside the tests (some are only links that the user opens, or names the browser recognises). Why an app contacts one is in its `interfaces.md`.", "Host"),
    }


def written():
    for d, _, fs in os.walk(os.path.join(ROOT, DOCS)):
        for f in fs:
            if f.endswith(".md"):
                yield os.path.relpath(os.path.join(d, f), ROOT).replace("\\", "/")


def index():
    """docs/ai/INDEX.md: every file, its size and its title"""
    rows, last = [], None
    for f in sorted(written(), key=lambda f: (os.path.dirname(f), os.path.basename(f) != "README.md", f)):
        if f == f"{DOCS}/INDEX.md":
            continue
        d = os.path.dirname(f)[len(DOCS) + 1:] or "."
        if d != last:
            rows.append(f"\n## {d}\n")
            last = d
        t = read(f)
        title = next((l[2:] for l in t.split("\n") if l.startswith("# ")), "")
        rows.append(f"- [{os.path.basename(f)}]({f[len(DOCS) + 1:]}) ({tokens(len(t.encode()))}) {title}")
    return ("<!-- Generated by tools/ai_docs.py maps. Do not edit. -->\n# Every file of docs/ai\n\n"
            "In brackets, about how many tokens the file costs. Search this list, then open one file.\n" + "\n".join(rows) + "\n")


def put(f, t):
    p = os.path.join(ROOT, f)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="\n") as h:
        h.write(t)


def check(folder=""):
    every = files()
    known = set(every)
    folders = {"/".join(f.split("/")[:i]) for f in every for i in range(1, f.count("/") + 1)}
    tails = {}
    for f in every:
        p = f.split("/")
        for i in range(len(p)):
            tails.setdefault("/".join(p[i:]), f)
    for d in folders:
        p = d.split("/")
        for i in range(len(p)):
            tails.setdefault("/".join(p[i:]), d)
    words = set()
    for f in every:
        # (the scripts of tools/i18n count, not its translation tables)
        if f.startswith(DOCS) or f.startswith("tools/i18n/") and not f.endswith((".py", ".js")) or os.path.splitext(f)[1] not in TEXT or WORDS.search(f):
            continue
        words.update(re.findall(r"\w+", read(f)))
    bad = 0

    def say(f, n, what):
        nonlocal bad
        bad += 1
        print(f"{f}:{n}: {what}")

    for f in sorted(list(written()) + [x for x in ("AGENTS.md", "CLAUDE.md") if x in known]):
        if folder and not f.startswith(folder):
            continue
        t = read(f)
        base = os.path.basename(f)
        for n, l in enumerate(t.split("\n"), 1):
            for p in FORBIDDEN:
                if re.search(p, l):
                    say(f, n, f"forbidden text ({p})")
        if base in GENERATED:
            continue
        if len(t.encode()) > LIMIT:
            say(f, 1, f"too long: {len(t.encode())} bytes, the limit is {LIMIT}; split it")
        if not t.startswith(("# ", "@")):
            say(f, 1, "must start with a title")
        fence = False
        for n, l in enumerate(t.split("\n"), 1):
            if l.strip().startswith("```"):
                fence = not fence
                continue
            if fence:
                continue
            for x in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", l):
                if not re.match(r"[a-z]+:", x) and not os.path.exists(os.path.join(ROOT, os.path.dirname(f), x)):
                    say(f, n, f"broken link {x}")
            for x in re.findall(r"`([^`]+)`", l):
                y = re.sub(r":\d+(-\d+)?$", "", x.strip()).rstrip("/")
                if re.fullmatch(r"[\w.-]+(/[\w.-]+)*\.(rs|js|mjs|css|html|py|ps1|toml|md|svg|ico)", y) or re.fullmatch(r"(apps|crates|tools|docs|launcher|assets|vendor)(/[\w.-]+)+", y):
                    if y not in tails and not os.path.exists(os.path.join(ROOT, os.path.dirname(f), y)):
                        say(f, n, f"no such file: {x}")
                    continue
                z = re.sub(r"\(.*\)$", "", y).rstrip("!")
                if re.fullmatch(r"[A-Za-z_]\w*((::|\.)[A-Za-z_]\w*)*", z):
                    parts = re.split(r"::|\.", z)
                    if "_" in z or "::" in z or re.search(r"[a-z][A-Z]", z) or y.endswith(")"):
                        for p in parts:
                            if p not in words:
                                say(f, n, f"name not in the code: {x}")
                                break
    print(f"{bad} problem(s)")
    return 1 if bad else 0


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "maps":
        for f, t in maps().items():
            put(f, t)
        put(f"{DOCS}/INDEX.md", index())
        print("maps written")
    elif what == "check":
        return check(sys.argv[2].replace("\\", "/") if len(sys.argv) > 2 else "")
    elif what == "stale":
        old = [f for f, t in maps().items() if not os.path.isfile(os.path.join(ROOT, f)) or read(f) != t]
        print("\n".join(old) or "every map matches the code")
        return 1 if old else 0
    else:
        print(__doc__)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
