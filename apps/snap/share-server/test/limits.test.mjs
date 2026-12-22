// The checks on what people send, without a server.  node --test test/limits.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { ALPHABET, DEFAULTS, ID, duration, home, limits, matches, newId, range, size, sniff } from "../src/limits.js";

const bytes = (s) => Uint8Array.from(Buffer.from(s.padEnd(40, "\0"), "latin1"));

test("ids: 26 characters, more than 128 bits, all different", () => {
  assert.ok(26 * Math.log2(ALPHABET.length) >= 128);
  const seen = new Set();
  for (let i = 0; i < 20_000; i++) {
    const id = newId();
    assert.match(id, ID);
    seen.add(id);
  }
  assert.equal(seen.size, 20_000);
  for (const bad of ["", "a".repeat(25), "a".repeat(27), "A".repeat(26), "0".repeat(26), "a".repeat(25) + "l", "../" + "a".repeat(23)]) assert.doesNotMatch(bad, ID);
});

test("types are told by the bytes", () => {
  assert.equal(sniff(bytes("\x89PNG\r\n\x1a\n\0\0\0\rIHDR")), "image/png");
  assert.equal(sniff(bytes("\xff\xd8\xff\xe0")), "image/jpeg");
  assert.equal(sniff(bytes("GIF89a")), "image/gif");
  assert.equal(sniff(bytes("RIFF\0\0\0\0WEBPVP8 ")), "image/webp");
  for (const b of ["isom", "iso2", "mp41", "mp42", "avc1", "M4V "]) assert.equal(sniff(bytes("\0\0\0\x20ftyp" + b)), "video/mp4");
  for (const s of ["<!doctype html><script>", "<svg xmlns=", "%PDF-1.7", "MZ\x90", "PK\x03\x04", "\0\0\0\x20ftypqt  ", "\0\0\0\x20ftypheic", "\0\0\0\x20ftypM4A ", "RIFF\0\0\0\0WAVE", "GIF88a", "\x89PNG\r\n\x1a\n\0\0\0\rXXXX", ""]) assert.equal(sniff(bytes(s)), null, s);
  assert.equal(sniff(new Uint8Array(3)), null);
});

test("sizes and durations", () => {
  assert.deepEqual(size("1920x1080"), { w: 1920, h: 1080 });
  for (const s of [null, "", "0x5", "5x0", "-1x5", "1.5x2", "70000x5", "5X5", "5x5 ", "1920x1080x3", '1"x2']) assert.equal(size(s), null, s);
  assert.equal(duration("12.5"), 12.5);
  for (const s of [null, "", "0", "-1", "1e3", "NaN", "Infinity", "99999", "1,5"]) assert.equal(duration(s), null, s);
});

test("ranges", () => {
  assert.deepEqual(range("bytes=0-99", 1000), { from: 0, to: 99 });
  assert.deepEqual(range("bytes=990-", 1000), { from: 990, to: 999 });
  assert.deepEqual(range("bytes=990-5000", 1000), { from: 990, to: 999 });
  assert.deepEqual(range("bytes=-10", 1000), { from: 990, to: 999 });
  assert.deepEqual(range("bytes=-5000", 1000), { from: 0, to: 999 });
  for (const r of ["bytes=1000-", "bytes=1000-1001", "bytes=-0"]) assert.equal(range(r, 1000), "bad", r);
  for (const r of [null, "", "bytes=-", "bytes=5-2", "bytes=0-1,5-6", "items=0-5", "bytes=a-b"]) assert.equal(range(r, 1000), null, r);
});

test("tags", () => {
  assert.ok(matches('"a"', '"a"') && matches('W/"a", "b"', '"a"') && matches("*", '"a"'));
  assert.ok(!matches('"b"', '"a"') && !matches(null, '"a"'));
});

test("one home is one address", () => {
  assert.equal(home("203.0.113.7"), "203.0.113.7");
  assert.equal(home("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2");
  assert.equal(home("2001:db8:1:2::9"), "2001:db8:1:2");
  assert.equal(home("2001:0DB8:0001:0002::9"), "2001:db8:1:2");
  assert.equal(home("2001:db8::1"), "2001:db8:0:0");
  assert.equal(home("::1"), "0:0:0:0");
});

test("a variable makes a limit smaller, never larger", () => {
  assert.equal(limits({ SNAP_VIDEO: "1000" }).VIDEO, 1000);
  for (const v of ["99999999999", "0", "-5", "abc", ""]) assert.equal(limits({ SNAP_VIDEO: v }).VIDEO, DEFAULTS.VIDEO);
});

test("Plume Snap's part stays below half of the account's, except for storage (60 %)", () => {
  assert.ok(DEFAULTS.REQUESTS <= 100_000 / 2 && DEFAULTS.ROWS <= 100_000 / 2 && DEFAULTS.SECONDS * 0.128 <= 13_000 / 2);
  assert.ok(DEFAULTS.STORED <= 5e9 * 0.6);
  assert.ok(DEFAULTS.VIDEO <= 50e6 && DEFAULTS.LIFE_MS === 7 * 24 * 3600 * 1000);
});
