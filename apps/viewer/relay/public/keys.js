/* Plume Viewer, the viewer page: what a key and a phone's keyboard mean for the PC (kept apart so it can be tested with
 * Node alone).
 */
'use strict';

/* A key of a real keyboard: its place (`c`), what it typed here (`k`), and whether it was meant to type a character
 * (`x`) or to be a shortcut. The PC plays the key at that place when its own layout has the same character there, and
 * the character itself otherwise: an "a" is an "a" whatever the two layouts.
 * A phone's keyboard may not say the place of its keys: Enter, Backspace and the arrows have only one.
 * On a Mac, Cmd stands for Ctrl (Cmd+C copies), and Option types characters. */
const ONE_PLACE = /^(Backspace|Enter|Tab|Escape|Delete|Insert|Home|End|PageUp|PageDown|Arrow(Left|Right|Up|Down))$/;
// eslint-disable-next-line no-unused-vars
function keyMessage(e, mac) {
  const place = e.code && e.code !== 'Unidentified' ? e.code : ONE_PLACE.test(e.key) ? e.key : '';
  const c = mac && /^Meta/.test(place) ? 'ControlLeft' : place;
  const m = { c, k: e.key };
  if (e.key === 'Process' || e.key === 'Unidentified') return { c, k: '' }; // an input method took it: only its place is known
  const altgr = !!(e.getModifierState && e.getModifierState('AltGraph'));
  m.x = [...String(e.key)].length === 1 && !e.metaKey && (altgr || (!e.ctrlKey && (!e.altKey || mac)));
  return m;
}

/* An emoji made of several characters (a flag, a skin tone, a family): one Backspace erases it whole. */
const EMOJI = /\p{RI}\p{RI}|\p{Emoji}(?:\p{EMod}|\u{FE0F}\u{20E3}?|[\u{E0020}-\u{E007E}]+\u{E007F})?(?:\u{200D}\p{Emoji}(?:\p{EMod}|\u{FE0F}\u{20E3}?|[\u{E0020}-\u{E007E}]+\u{E007F})?)*/gu;
/* Where each press of Backspace would stop in `text`: the place (in characters) where each emoji, or other sign, starts. */
function backspaceStops(text) {
  const stops = [];
  let at = 0, done = 0;
  const each = (s) => { for (const _ of s) stops.push(at++); };
  for (const m of text.matchAll(EMOJI)) {
    each(text.slice(done, m.index));
    stops.push(at);
    at += [...m[0]].length;
    done = m.index + m[0].length;
  }
  each(text.slice(done));
  return stops;
}

/* What changed in the hidden field since the last look: `del` presses of Backspace at the end, then the text `ins`.
 * (Phone keyboards correct whole words, join letters, and tell no "Backspace" key: only the field says the truth.)
 * `pad`: how many characters at its start were not typed. A text that lands among them (a keyboard that loses its place)
 * is only added: nothing the person wrote is erased for it. */
// eslint-disable-next-line no-unused-vars
function typedChange(before, now, pad = 0) {
  const a = [...before], b = [...now];
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  if (i < pad && i < a.length && b.length > a.length && a.slice(i).join('') === b.slice(b.length - (a.length - i)).join('')) return { del: 0, ins: b.slice(i, b.length - (a.length - i)).join('') };
  const stops = backspaceStops(before);
  // (the change is inside an emoji: it goes, and comes whole)
  if (i < a.length) i = stops.filter((n) => n <= i).pop();
  return { del: stops.filter((n) => n >= i).length, ins: b.slice(i).join('') };
}

/* Chinese and Japanese are typed as Latin letters that become characters: those letters are not for the PC. */
// eslint-disable-next-line no-unused-vars
const waitsForEnd = (languages) => (languages || []).some((l) => /^(zh|ja)\b/i.test(String(l)));

/* A notch of the wheel in pixels, whatever the unit this browser counts in (Firefox may count lines). */
// eslint-disable-next-line no-unused-vars
function wheelPixels(e) {
  const k = e.deltaMode === 1 ? 100 / 3 : e.deltaMode === 2 ? 800 : 1;
  return { dx: Math.round(-e.deltaX * k), dy: Math.round(-e.deltaY * k) };
}

if (typeof module !== 'undefined') module.exports = { keyMessage, typedChange, waitsForEnd, wheelPixels };
