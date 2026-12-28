"""Tests of tools/versions.py (python -m unittest tools.test_versions, or python tools\\test_versions.py).

The guard is tried on a scratch git repository made in a temporary folder (never the project's own), shaped like
Plume Suite: a workspace Cargo.toml, apps/<name>/Cargo.toml, crates/plume-ui, a Cargo.lock, a v1.0.0 tag.
"""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import versions as V  # noqa: E402

WS = '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "1.0.0"\n\n[profile.release]\nlto = true\n'
APP = '[package]\nname = "plume-%s"\nversion.workspace = true\nedition = "2024"\n\n[dependencies]\nplume-ui = { path = "../../crates/plume-ui" }\n'
WEB = '[package]\nname = "plume"\ndescription = "x"\nversion.workspace = true\nedition = "2024"\n'


def lock(extra=""):
    pk = ['[[package]]\nname = "plume-ui"\nversion = "1.0.0"\ndependencies = ["serde"]\n', '[[package]]\nname = "serde"\nversion = "1.0.1%s"\nsource = "registry"\n' % extra,
          '[[package]]\nname = "plume"\nversion = "1.0.0"\n']
    for k in V.APPS:
        if k != "web":
            pk.append('[[package]]\nname = "plume-%s"\nversion = "1.0.0"\ndependencies = ["plume-ui"]\n' % k)
    return "version = 4\n\n" + "\n".join(pk)


class Repo:
    """A scratch repository shaped like Plume Suite, tagged v1.0.0."""

    def __init__(self):
        self.dir = tempfile.mkdtemp(prefix="plume-versions-test-")
        self.write("Cargo.toml", WS)
        self.write("Cargo.lock", lock())
        self.write("crates/plume-ui/Cargo.toml", '[package]\nname = "plume-ui"\nversion.workspace = true\n')
        self.write("crates/plume-ui/src/lib.rs", "pub fn ui() {}\n")
        self.write("apps/web/Cargo.toml", WEB)
        self.write("apps/web/src/main.rs", "fn main() {}\n")
        for k in V.APPS:
            if k != "web":
                self.write("apps/%s/Cargo.toml" % k, APP % k)
                self.write("apps/%s/src/main.rs" % k, "fn main() {}\n")
                self.write("apps/%s/README.md" % k, "# %s\n" % k)
        self.git("init", "-q")
        self.git("-c", "user.name=t", "-c", "user.email=t@t", "add", "-A")
        self.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "1.0.0")
        self.git("tag", "v1.0.0")
        self.old_root = V.ROOT
        V.ROOT = self.dir

    def write(self, path, text):
        p = os.path.join(self.dir, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)

    def git(self, *a):
        subprocess.run(["git", "-C", self.dir, *a], check=True, capture_output=True)

    def close(self):
        V.ROOT = self.old_root
        shutil.rmtree(self.dir, ignore_errors=True)


def judge():
    tag, rows, shared = V.survey()
    return tag, rows, *V.judge(rows, shared)


class Guard(unittest.TestCase):
    def setUp(self):
        self.r = Repo()

    def tearDown(self):
        self.r.close()

    def test_nothing_changed_is_fine(self):
        tag, rows, errors, notices = judge()
        self.assertEqual(tag, "v1.0.0")
        self.assertEqual((errors, notices), ([], []))
        self.assertEqual(rows["music"], {"published": "1.0.0", "now": "1.0.0", "changed": []})

    def test_a_changed_app_must_be_bumped(self):
        self.r.write("apps/music/src/main.rs", "fn main() { println!(\"new\"); }\n")
        _, rows, errors, _ = judge()
        self.assertEqual(len(errors), 1)
        self.assertIn("music changed", errors[0])
        self.assertIn("apps/music/src/main.rs", errors[0])
        # bumped: fine (the version line is written in place of version.workspace)
        self.assertEqual(V.main(["bump", "music", "minor"]), 0)
        with open(os.path.join(self.r.dir, "apps/music/Cargo.toml"), encoding="utf-8") as f:
            self.assertIn('version = "1.1.0"', f.read())
        _, rows, errors, _ = judge()
        self.assertEqual(errors, [])
        self.assertEqual(rows["music"]["now"], "1.1.0")

    def test_committed_and_new_files_count_too(self):
        self.r.write("apps/cut/src/new.rs", "pub fn x() {}\n")  # not added to git
        self.r.write("apps/pdf/src/main.rs", "fn main() {}\n// more\n")
        self.r.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-am", "pdf")
        _, _, errors, _ = judge()
        self.assertEqual(sorted(e.split(" ")[0] for e in errors), ["cut", "pdf"])

    def test_an_app_that_gets_no_more_updates_keeps_its_last_version(self):
        last = dict.fromkeys(V.RETIRED, "1.0.0")
        with unittest.mock.patch.object(V, "RETIRED", last):
            self.r.write("apps/pdf/src/main.rs", "fn main() { /* new */ }\n")
            self.r.write("crates/plume-ui/src/lib.rs", "pub fn ui() { /* new */ }\n")
            _, _, errors, notices = judge()
            self.assertEqual(errors, [])
            self.assertTrue(notices[0].startswith("pdf changed, but it gets no more updates"), notices)
            self.assertTrue(all(k not in notices[1] for k in ("pdf", "media", "calendar", "notepad", "task")) and "fex" in notices[1], notices)
            V.main(["bump", "pdf", "patch"])
            _, _, errors, _ = judge()
            self.assertEqual([e.split(" ")[0] for e in errors], ["pdf"])
        # before its last version is published, it is an app like the others
        with unittest.mock.patch.object(V, "RETIRED", dict.fromkeys(V.RETIRED, "1.0.1")):
            self.assertEqual(judge()[2], [])

    def test_readme_tests_and_a_version_only_change_do_not_count(self):
        self.r.write("apps/clean/README.md", "# better words\n")
        self.r.write("apps/clean/tests/t.py", "print(1)\n")
        self.r.write("apps/clean/src/tests/data.txt", "x\n")
        # the published 1.0.0 written out instead of version.workspace: no change
        self.r.write("apps/drop/Cargo.toml", (APP % "drop").replace("version.workspace = true", 'version = "1.0.0"  # own'))
        _, _, errors, notices = judge()
        self.assertEqual((errors, notices), ([], []))
        # but a new dependency in its Cargo.toml is a change
        self.r.write("apps/drop/Cargo.toml", (APP % "drop") + 'serde = "1"\n')
        _, _, errors, _ = judge()
        self.assertEqual([e.split(" ")[0] for e in errors], ["drop"])

    def test_a_version_that_goes_down_is_refused(self):
        self.r.write("apps/fex/Cargo.toml", (APP % "fex").replace("version.workspace = true", 'version = "0.9.0"'))
        _, _, errors, _ = judge()
        self.assertTrue(errors and "went down" in errors[0] and errors[0].startswith("fex"))

    def test_a_version_that_is_not_plain_is_refused(self):
        self.r.write("apps/fex/Cargo.toml", (APP % "fex").replace("version.workspace = true", 'version = "1.1.0-beta"'))
        _, _, errors, _ = judge()
        self.assertTrue(errors and "not x.y.z" in errors[0])

    def test_shared_code_is_a_notice_naming_the_apps_not_bumped(self):
        self.r.write("crates/plume-ui/src/lib.rs", "pub fn ui() { /* new */ }\n")
        V.main(["bump", "music", "patch"])
        self.r.write("apps/music/src/main.rs", "fn main() { /* uses the new ui */ }\n")
        _, _, errors, notices = judge()
        self.assertEqual(errors, [])
        self.assertEqual(len(notices), 1)
        self.assertIn("crates/plume-ui changed", notices[0])
        self.assertIn("fex", notices[0])
        self.assertNotIn("music", notices[0], "bumped: not listed")
        self.assertNotIn(" web", notices[0], "Plume Web does not use plume-ui here")

    def test_a_dependency_moved_in_the_lock_is_a_notice(self):
        self.r.write("Cargo.lock", lock("9"))
        _, _, errors, notices = judge()
        self.assertEqual(errors, [])
        self.assertTrue(notices and "Cargo.lock (serde)" in notices[0] and "fex" in notices[0] and " web" not in notices[0])

    def test_the_suite_version_alone_changing_is_nothing(self):
        self.r.write("Cargo.toml", WS.replace('version = "1.0.0"', 'version = "2.0.0"'))
        _, rows, errors, notices = judge()
        self.assertEqual((errors, notices), ([], []))
        # an app on version.workspace now reads 2.0.0: it went UP, which is allowed (but it should have its own)
        self.assertEqual(rows["fex"]["now"], "2.0.0")
        # a profile change is shared
        self.r.write("Cargo.toml", WS.replace("lto = true", "lto = false"))
        _, _, _, notices = judge()
        self.assertTrue(notices and notices[0].startswith("Cargo.toml changed"))

    def test_since_another_tag(self):
        self.r.write("apps/music/src/main.rs", "fn main() { 1; }\n")
        self.r.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-am", "x")
        self.r.git("tag", "v1.0.1")
        tag, _, errors, _ = judge()
        self.assertEqual((tag, errors), ("v1.0.1", []))
        _, _, errors, _ = (lambda t: (t[0], t[1], *V.judge(t[1], t[2])))(V.survey("v1.0.0"))
        self.assertEqual([e.split(" ")[0] for e in errors], ["music"])


class Pieces(unittest.TestCase):
    def test_version_lines(self):
        self.assertEqual(V.bumped("1.9.0", "patch"), "1.9.1")
        self.assertEqual(V.bumped("1.9.3", "minor"), "1.10.0")
        self.assertEqual(V.bumped("1.9.3", "major"), "2.0.0")
        t = '[package]\nname = "x"\nversion = "1.9.0"  # mine\n\n[dependencies]\nversion = "9"\n'
        self.assertEqual(V.set_version(t, "1.9.1"), t.replace('"1.9.0"', '"1.9.1"'))
        w = '[package]\nname = "x"\nversion.workspace = true\n'
        self.assertIn('version = "2.1.0"  # this app', V.set_version(w, "2.1.0"))
        self.assertEqual(V.without_version(t), V.without_version(t.replace('"1.9.0"  # mine', '"3.0.0"')))
        self.assertNotEqual(V.without_version(t), V.without_version(t.replace('version = "9"', 'version = "10"')))
        self.assertEqual(V.package_version(w, WS), "1.0.0")
        # compared as numbers
        self.assertGreater(V.vtuple("1.10.0"), V.vtuple("1.9.9"))

    def test_what_counts_for_a_program(self):
        for f in ["apps/x/src/main.rs", "apps/x/assets/logo.png", "apps/x/build.rs", "apps/x/Cargo.toml", "apps/x/src/ui/app.js"]:
            self.assertTrue(V.counts_for_exe(f), f)
        for f in ["apps/x/README.md", "apps/x/readme.txt", "apps/x/NOTES.md", "apps/x/tests/a.py", "apps/x/src/tests/t.rs", "apps/x/.gitignore"]:
            self.assertFalse(V.counts_for_exe(f), f)


class Store(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="plume-store-test-")
        os.environ["PLUME_RELEASED_STORE"] = self.dir

    def tearDown(self):
        os.environ.pop("PLUME_RELEASED_STORE", None)
        shutil.rmtree(self.dir, ignore_errors=True)

    def put(self, key, version, data, sha=None):
        exe = V.APPS[key][2]
        d = os.path.join(self.dir, key, version)
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, exe), "wb") as f:
            f.write(data)
        with open(os.path.join(d, exe + ".sha256"), "w", encoding="ascii") as f:
            f.write("%s  %s\n" % (sha or hashlib.sha256(data).hexdigest(), exe))
        return os.path.join(d, exe)

    def test_a_stored_program_is_used_only_when_intact(self):
        self.assertEqual(V.store_dir(), self.dir, "PLUME_RELEASED_STORE moves the store")
        p = self.put("clean", "1.9.0", b"MZ clean 1.9.0")
        self.assertEqual(V.stored("clean", "1.9.0"), p)
        self.assertIsNone(V.stored("clean", "1.9.1"), "another version: built")
        self.assertIsNone(V.stored("drop", "1.9.0"))
        self.put("pdf", "1.9.0", b"MZ pdf", sha="0" * 64)
        self.assertIsNone(V.stored("pdf", "1.9.0"), "damaged: built, never packed")
        os.remove(p + ".sha256")
        self.assertIsNone(V.stored("clean", "1.9.0"), "no checksum: not used")

    def test_the_plan_packs_what_is_stored_and_builds_the_rest(self):
        p = self.put("clean", V.app_version_now("clean"), b"MZ clean")
        plan = {x["key"]: x for x in V.plan()}
        self.assertEqual(plan["clean"]["stored"], p)
        self.assertIsNone(plan["web"]["stored"])
        self.assertEqual(plan["web"]["package"], "plume")
        self.assertEqual(plan["music"]["exe"], "plume-music.exe")
        os.environ["PLUME_WITH_MAIL"] = "0"
        try:
            self.assertNotIn("mail", {x["key"] for x in V.plan()})
        finally:
            os.environ.pop("PLUME_WITH_MAIL")

    def test_only_a_published_installer_fills_the_store(self):
        # a program with version information that is not that release's published installer
        win = os.environ.get("SystemRoot", r"C:\Windows")
        local_build = os.path.join(self.dir, "PlumeSetup.exe")
        shutil.copyfile(os.path.join(win, "System32", "notepad.exe"), local_build)
        with self.assertRaises(V.Fail) as e:
            V.store_fill(local_build, sha="1" * 64, log=lambda *_: None)
        self.assertIn("only a published installer", str(e.exception))
        self.assertEqual(sorted(os.listdir(self.dir)), ["PlumeSetup.exe"], "nothing stored")
        # a file without version information is not an installer at all
        txt = os.path.join(self.dir, "x.exe")
        with open(txt, "wb") as f:
            f.write(b"not a program")
        with self.assertRaises(V.Fail):
            V.store_fill(txt, sha=hashlib.sha256(b"not a program").hexdigest(), log=lambda *_: None)
        # the address of the published checksum: only the local test server may stand in for GitHub
        os.environ["PLUME_RELEASES_BASE"] = "http://evil.example"
        try:
            with self.assertRaises(V.Fail):
                V.published_sha256("1.9.0")
        finally:
            os.environ.pop("PLUME_RELEASES_BASE")


class AppsJson(unittest.TestCase):
    def test_it_says_each_program_and_checks_its_version(self):
        # a real program with version information stands for an app whose Cargo.toml says that version
        win = os.environ.get("SystemRoot", r"C:\Windows")
        exe = os.path.join(win, "System32", "notepad.exe")
        v = V.file_version(exe)
        real = V.app_version_now
        try:
            V.app_version_now = lambda key: v
            data = V.apps_json({"clean": exe}, "2.0.0")
            self.assertEqual(data["format"], 1)
            self.assertEqual(data["suite"], "2.0.0")
            e = data["apps"]["clean"]
            self.assertEqual((e["version"], e["exe"], e["size"]), (v, "plume-clean.exe", os.path.getsize(exe)))
            self.assertEqual(e["sha256"], V.sha256_file(exe))
            # what the hub's parser accepts: same keys, plain values
            json.dumps(data)
            V.app_version_now = lambda key: "9.9.9"
            with self.assertRaises(V.Fail):
                V.apps_json({"clean": exe}, "2.0.0")
            with self.assertRaises(V.Fail):
                V.apps_json({"weather": exe}, "2.0.0")
            with self.assertRaises(V.Fail):
                V.apps_json({}, "2.0")
        finally:
            V.app_version_now = real


if __name__ == "__main__":
    unittest.main()
