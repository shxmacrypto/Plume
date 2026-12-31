// The invite page in every language, without the network.   node --test test/page.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { LANGS, TEXTS, esc, invite, pick } from "../src/page.js";

const CODES = ["en", "fr", "es", "de", "it", "pt", "nl", "pl", "tr", "ja", "zh"];
const KEYS = ["title", "head", "sub", "now", "open", "web", "none", "get", "how", "over", "oversub", "desc"];
const page = (lang, more = {}) => invite({ code: "abcdefgh2345", song: null, origin: "https://x.test", lang, ...more });
const over = (lang) => invite({ code: null, song: null, origin: "https://x.test", lang });

test("eleven languages, every text written", () => {
  assert.deepEqual([...LANGS].sort(), [...CODES].sort());
  for (const l of CODES) {
    for (const k of KEYS) {
      const s = TEXTS[l][k];
      assert.ok(typeof s === "string" && s.trim() === s && s.length > 1, `${l}.${k}`);
      // the texts go in the page as they are: no markup, no placeholder
      assert.ok(!/[<>&"`{}]/.test(s), `${l}.${k}: ${s}`);
    }
    // nothing left in English (the names of the apps stay)
    if (l !== "en") for (const k of ["head", "sub", "open", "web", "get", "how", "over", "oversub", "desc"]) assert.notEqual(TEXTS[l][k], TEXTS.en[k], `${l}.${k}`);
  }
});

test("the language comes from the browser's list, by preference", () => {
  const cases = [
    ["", "en"],
    [null, "en"],
    [undefined, "en"],
    ["*", "en"],
    ["en-US,en;q=0.9", "en"],
    ["fr-CA,fr;q=0.9,en;q=0.8", "fr"],
    ["FR", "fr"],
    ["de-DE,de;q=0.9,en;q=0.8", "de"],
    ["es-419,es;q=0.9", "es"],
    ["it-IT", "it"],
    ["pt-BR,pt;q=0.9,en-US;q=0.8", "pt"],
    ["pt-PT", "pt"],
    ["nl-BE,nl;q=0.9", "nl"],
    ["pl-PL,pl;q=0.9,en-US;q=0.8,en;q=0.7", "pl"],
    ["tr-TR,tr;q=0.9", "tr"],
    ["ja,en-US;q=0.9,en;q=0.8", "ja"],
    ["zh-CN,zh;q=0.9", "zh"],
    ["zh-SG", "zh"],
    ["zh-Hans-CN", "zh"],
    ["zh", "zh"],
    // Traditional Chinese is not written: like the apps, the next language the person reads
    ["zh-TW,en;q=0.8", "en"],
    ["zh-Hant-HK,ja;q=0.5", "ja"],
    ["zh-HK", "en"],
    ["zh-MO,fr;q=0.3", "fr"],
    // an unknown language first, a known one after
    ["ko-KR,ko;q=0.9,de;q=0.8", "de"],
    // the order of preference, not the order of writing
    ["en;q=0.5, pl;q=0.8", "pl"],
    ["es;q=0, de", "de"],
    ["es;q=0", "en"],
    ["de;q=0.7, ja;q=0.7", "de"],
    ["de;q=abc, it", "it"],
    ["de;q=1.5, it;q=0.9", "it"],
    ["%%%,,;;=", "en"],
    ["e", "en"],
    ["english", "en"],
    ["french", "en"],
    ["fr_FR", "fr"],
  ];
  for (const [h, want] of cases) assert.equal(pick(h), want, JSON.stringify(h));
  // a header made to be long costs nothing and gives the default
  assert.equal(pick("xx;q=0.1,".repeat(20_000) + "de"), "en");
  assert.equal(pick("x".repeat(100_000)), "en");
});

test("each page is in its language, and says so", () => {
  for (const l of CODES) {
    const t = TEXTS[l];
    const h = page(l, { song: { title: "Paper Lanterns", artist: "The Quiet Pines" } });
    const tag = l === "zh" ? "zh-Hans" : l;
    assert.ok(h.includes(`<html lang="${tag}">`), l);
    for (const k of ["title", "head", "sub", "now", "open", "web", "none", "get", "how"]) assert.ok(h.includes(t[k]), `${l}.${k}`);
    assert.ok(h.includes(`<title>${t.title}</title>`) && h.includes(`og:title" content="${t.title}"`), l);
    assert.ok(h.includes('href="plume-music://jam/abcdefgh2345"') && h.includes("PlumeSetup.exe"), l);
    assert.ok(h.includes('href="https://plumeweb.netlify.app/musique#jam=abcdefgh2345"'), `${l}: the web player`);
    assert.ok(/<meta name="description" content="[^"]*Paper Lanterns · The Quiet Pines">/.test(h), l);
    if (l !== "en") assert.ok(!h.includes(TEXTS.en.head) && !h.includes(TEXTS.en.open), `${l}: English left`);
    const o = over(l);
    assert.ok(o.includes(`<h1>${t.over}</h1>`) && o.includes(t.oversub) && !o.includes("plume-music://") && !o.includes("#jam="), `${l}: over`);
    assert.ok(o.includes(`<meta name="description" content="${t.oversub}">`), `${l}: over description`);
  }
  // without a song: the invitation itself is the description
  assert.ok(page("de").includes(`<meta name="description" content="${TEXTS.de.desc}">`));
});

test("an unknown language gives the English page", () => {
  for (const l of [undefined, null, "", "xx", "__proto__", "constructor", "toString", "EN", "zh-TW"]) {
    const h = page(l);
    assert.ok(h.includes('<html lang="en">') && h.includes(TEXTS.en.head), String(l));
  }
});

test("nothing from the outside breaks a page, in any language", () => {
  for (const l of CODES) {
    const h = page(l, { song: { title: '"><script>alert(1)</script>', artist: "<img src=x onerror=1>" }, origin: 'https://x.test"><script>' });
    assert.ok(!/<script/i.test(h) && !/<img src=x/i.test(h), l);
    assert.ok(!/style=/.test(h), `${l}: no inline style`);
  }
  assert.equal(esc("<b>\"'&`"), "&#60;b&#62;&#34;&#39;&#38;&#96;");
});
