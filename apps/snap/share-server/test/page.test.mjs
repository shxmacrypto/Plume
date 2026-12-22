// The page and its tags, without a server.  node --test test/page.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { LANGS, TEXTS, page, pick, remaining, weight } from "../src/page.js";

const NOW = Date.UTC(2026, 11, 22, 12);
const DAY = 86_400_000;
const id = "a".repeat(26);
const photo = { type: "image/png", bytes: 2_400_000, w: 1920, h: 1080, seconds: 0, expires: NOW + 7 * DAY, poster: 0 };
const video = { ...photo, type: "video/mp4", seconds: 42.4, poster: 90_000 };
const make = (file, more = {}) => page({ id, file, origin: "https://s.example", lang: "en", now: NOW, ...more });

test("eleven languages, each complete", () => {
  assert.deepEqual(LANGS, ["en", "fr", "es", "de", "it", "pt", "nl", "pl", "tr", "ja", "zh"]);
  const keys = Object.keys(TEXTS.en).sort();
  for (const l of LANGS) {
    assert.deepEqual(Object.keys(TEXTS[l]).sort(), keys, l);
    for (const k of keys) {
      assert.ok(TEXTS[l][k].trim(), `${l}.${k}`);
      assert.ok(!/—/.test(TEXTS[l][k]), `${l}.${k}`);
      assert.equal(TEXTS[l][k].includes("{t}"), k === "left", `${l}.${k}`);
      assert.equal(TEXTS[l][k].includes("{d}"), k === "desc", `${l}.${k}`);
      if (l !== "en") assert.notEqual(TEXTS[l][k], TEXTS.en[k], `${l}.${k} is not translated`);
    }
    // Discord cuts longer ones
    const html = make(video, { lang: l });
    const get = (k) => new RegExp(`"${k}" content="([^"]*)"`).exec(html)[1].replace(/&#(\d+);/g, (_, c) => String.fromCharCode(c));
    assert.ok(Buffer.byteLength(get("og:title")) <= 70 && Buffer.byteLength(get("og:description")) <= 350, l);
    for (const error of ["gone", "full", "closed", "rate"]) assert.match(page({ error, origin: "https://s.example", lang: l }), /<h1>[^<]+<\/h1><p>[^<]+<\/p>/);
  }
});

test("the language of the browser", () => {
  for (const [header, lang] of [[null, "en"], ["fr-CA,fr;q=0.9,en;q=0.8", "fr"], ["sv,de;q=0.5", "de"], ["zh-TW,ja;q=0.5", "ja"], ["zh-CN", "zh"], ["fr;q=0,es", "es"], ["constructor", "en"], ["*", "en"]]) assert.equal(pick(header), lang, header);
});

test("time left", () => {
  const plain = (s) => s.replace(/[\u00a0\u202f]/g, " ");
  assert.equal(plain(remaining(7 * DAY - 1000, "en")), "7 days");
  assert.equal(plain(remaining(1.2 * DAY, "fr")), "1 jour");
  assert.equal(plain(remaining(DAY - 1, "en")), "23 hours");
  assert.equal(plain(remaining(5 * 60_000, "de")), "5 Minuten");
  assert.equal(plain(remaining(10, "en")), "1 minute");
  assert.equal(plain(remaining(5 * DAY, "pl")), "5 dni");
  assert.deepEqual([1, 2, 5, 12, 22, 23].map((n) => plain(remaining(n * 3_600_000, "pl"))), ["1 godzina", "2 godziny", "5 godzin", "12 godzin", "22 godziny", "23 godziny"]);
  assert.deepEqual(["en", "fr", "es", "de", "it", "pt", "nl", "pl", "tr", "ja", "zh"].map((l) => plain(remaining(7 * DAY, l))), ["7 days", "7 jours", "7 días", "7 Tage", "7 giorni", "7 dias", "7 dagen", "7 dni", "7 gün", "7 日", "7 天"]);
  assert.equal(plain(weight(2_400_000, "fr")), "2,4 Mo");
});

test("no way in for markup, no script but ours", () => {
  const html = make(photo, { origin: 'https://s.example"><script>x</script>' });
  assert.ok(!html.includes("<script>x"));
  assert.deepEqual(make(photo).match(/<script[^>]*>/g), ['<script src="/snap.js" defer>']);
  assert.ok(!/ style=| on[a-z]+=|javascript:/i.test(make(video)));
});

test("a video without its first frame shows the picture of Plume Snap", () => {
  const html = make({ ...video, poster: 0 });
  assert.match(html, /"og:image" content="https:\/\/s\.example\/video\.png"/);
  assert.match(html, /"og:image:width" content="1200"/);
  assert.ok(!/<video[^>]* poster=/.test(html));
});
