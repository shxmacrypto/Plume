// What the page says of a key to the PC (Node alone). Run: node test/keys.test.mjs
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { keyMessage, typedChange, waitsForEnd, wheelPixels } = require('../public/keys.js');
let pass = 0, fail = 0;
const same = (a, b, name) => { if (JSON.stringify(a) === JSON.stringify(b)) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, JSON.stringify(a), '!=', JSON.stringify(b)); } };
const ev = (code, key, o = {}) => ({ code, key, getModifierState: (m) => m === 'AltGraph' && !!o.altgr, ...o });

same(keyMessage(ev('KeyQ', 'a')), { c: 'KeyQ', k: 'a', x: true }, 'a letter: its place and what it types');
same(keyMessage(ev('KeyC', 'c', { ctrlKey: true })), { c: 'KeyC', k: 'c', x: false }, 'Ctrl+C is a shortcut');
same(keyMessage(ev('Digit0', '@', { ctrlKey: true, altKey: true, altgr: true })), { c: 'Digit0', k: '@', x: true }, 'AltGr types a character');
same(keyMessage(ev('F4', 'F4', { altKey: true })), { c: 'F4', k: 'F4', x: false }, 'Alt+F4');
same(keyMessage(ev('KeyL', '@', { altKey: true }), true), { c: 'KeyL', k: '@', x: true }, 'Mac: Option types a character');
same(keyMessage(ev('MetaLeft', 'Meta', { metaKey: true }), true).c, 'ControlLeft', 'Mac: Cmd is Ctrl');
same(keyMessage(ev('KeyV', 'v', { metaKey: true }), true).x, false, 'Mac: Cmd+V is a shortcut');
same(keyMessage(ev('MetaLeft', 'Meta')).c, 'MetaLeft', 'Windows keeps its key');
same(keyMessage(ev('KeyA', 'Process')), { c: 'KeyA', k: '' }, 'an input method: the place alone');
same([keyMessage(ev('', 'Backspace')).c, keyMessage(ev('Unidentified', 'Enter')).c, keyMessage(ev('', 'Shift')).c, keyMessage(ev('', 'a')).c], ['Backspace', 'Enter', '', ''], 'a phone that does not say the place of its keys');
same(keyMessage(ev('BracketLeft', 'Dead')), { c: 'BracketLeft', k: 'Dead', x: false }, 'a dead key');

same(typedChange('____', '____h'), { del: 0, ins: 'h' }, 'a letter');
same(typedChange('____he', '____h'), { del: 1, ins: '' }, 'erased');
same(typedChange('____teh', '____the '), { del: 2, ins: 'he ' }, 'a word corrected by the phone');
same(typedChange('__', '__😀'), { del: 0, ins: '😀' }, 'an emoji is one character');
same(typedChange('__👍', '__'), { del: 1, ins: '' }, 'and one Backspace');
same(typedChange('____hé', 'yo____hé', 4), { del: 0, ins: 'yo' }, 'a keyboard that lost its place erases nothing');
same(typedChange('____', '___', 4), { del: 1, ins: '' }, 'more erased than typed');
same(typedChange('____teh cat', '____the cat', 4), { del: 6, ins: 'he cat' }, 'an earlier word corrected');

same([waitsForEnd(['ja-JP']), waitsForEnd(['zh-CN', 'en']), waitsForEnd(['fr-FR']), waitsForEnd(undefined)], [true, true, false, false], 'Chinese and Japanese wait for the end of the word');
same([wheelPixels({ deltaX: 0, deltaY: 100, deltaMode: 0 }), wheelPixels({ deltaX: 0, deltaY: 3, deltaMode: 1 })], [{ dx: 0, dy: -100 }, { dx: 0, dy: -100 }], 'a notch is a notch in Firefox too');

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
