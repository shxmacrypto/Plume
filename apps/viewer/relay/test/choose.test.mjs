// The viewer page's choice between one-time code and password, and the relay's count of addresses (Node alone,
// no relay needed). Run: node test/choose.test.mjs
import { createRequire } from 'node:module';
import { sourceOf } from '../src/source.js';
const require = createRequire(import.meta.url);
const { secretPlan } = require('../public/choose.js');

let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, JSON.stringify(got)); } };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const both = ['code', 'password'];

// a permanent password of 8 small letters and digits is tried as a password too (it never worked before 1.7.1)
let p = secretPlan('monchat1', both);
ok(same(p.modes, ['code', 'password']), 'monchat1 with a password set: code and password in one offer', p);
ok(same(secretPlan('monchat1', ['code']).modes, ['code']), 'monchat1 on a PC without password: the code only', secretPlan('monchat1', ['code']));
// a real code, as shown and as typed
ok(same(secretPlan('abcd efgh', both).modes, ['code', 'password']), 'a code with its space', secretPlan('abcd efgh', both));
ok(same(secretPlan('ABCD-EFGH', ['code']).modes, ['code']), 'a code in capitals with a dash, PC without password', secretPlan('ABCD-EFGH', ['code']));
ok(same(secretPlan('MonChat1', both).modes, ['password', 'code']), 'capitals: the password first, the code too', secretPlan('MonChat1', both));
// anything else is a password
ok(same(secretPlan('correct horse battery', both).modes, ['password']), 'a long password', secretPlan('correct horse battery', both));
ok(same(secretPlan('correct horse battery', ['code']).modes, []), 'a long password on a PC without one: said so', secretPlan('correct horse battery', ['code']));
// spaces before and after are dropped (the PC drops them too when the password is set)
ok(secretPlan('  hunter22pw  ', both).secret === 'hunter22pw', 'trimmed', secretPlan('  hunter22pw  ', both));
ok(secretPlan(' pass word ', both).secret === 'pass word', 'inside spaces kept', secretPlan(' pass word ', both));

// the rule of the released page (1.7.0 viewer.js:88), for the record: the code only, so "monchat1" never worked
const released = (secret) => (/^[a-z0-9]{8}$/i.test(secret.replace(/[\s-]/g, '')) && !/[A-Z]/.test(secret) ? 'code' : 'password');
ok(released('monchat1') === 'code', 'released rule: monchat1 was taken for a code (the defect)', released('monchat1'));

// addresses as the PC counts them
ok(sourceOf('203.0.113.9') === '203.0.113.9', 'IPv4 as it is', sourceOf('203.0.113.9'));
ok(sourceOf('2001:db8:1:2:aaaa:bbbb:cccc:dddd') === '2001:db8:1:2::/64', 'IPv6: its /64', sourceOf('2001:db8:1:2:aaaa:bbbb:cccc:dddd'));
ok(sourceOf('2001:db8:1:2::9') === sourceOf('2001:db8:1:2:ffff::1'), 'one /64, one source', [sourceOf('2001:db8:1:2::9'), sourceOf('2001:db8:1:2:ffff::1')]);
ok(sourceOf('2001:db8::1') === '2001:db8:0:0::/64', 'IPv6 with ::', sourceOf('2001:db8::1'));
ok(sourceOf('') === '', 'no address (local test): empty', sourceOf(''));

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
