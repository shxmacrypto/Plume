// The ICE servers the relay hands out (Node alone, a fake TURN service on 127.0.0.1). Run: node test/ice.test.mjs
import { createServer } from 'node:http';
import { iceServers, clean } from '../src/ice.js';

let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, got === undefined ? '' : JSON.stringify(got)); } };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// the fake TURN service: answers as told by `mode`
let mode = 'ok';
const seen = [];
const GIVEN = { iceServers: [{ urls: ['stun:stun.example.test:3478', 'turn:turn.example.test:3478?transport=udp', 'turn:turn.example.test:53?transport=udp', 'turns:turn.example.test:443?transport=tcp'], username: 'u-1', credential: 'c-1' }] };
const fake = createServer((req, res) => {
  let body = '';
  req.on('data', (d) => (body += d));
  req.on('end', () => {
    seen.push({ method: req.method, url: req.url, auth: req.headers.authorization, body });
    if (mode === 'slow') return; // never answers
    if (mode === 'fail') { res.writeHead(500); return res.end('no'); }
    if (mode === 'junk') { res.writeHead(200); return res.end('not json'); }
    if (mode === 'old') { res.writeHead(201, { 'content-type': 'application/json' }); return res.end(JSON.stringify({ iceServers: { urls: ['turn:old.example.test:3478'], username: 'u', credential: 'c' } })); }
    res.writeHead(201, { 'content-type': 'application/json' });
    res.end(JSON.stringify(GIVEN));
  });
});
await new Promise((r) => fake.listen(48910, '127.0.0.1', r));
const env = { TURN_KEY_ID: 'key-id-1', TURN_KEY_API_TOKEN: 'token-1', TURN_API: 'http://127.0.0.1:48910/v1/turn/keys/' };

// no key: nothing handed out, nothing asked
ok((await iceServers({})) === null && (await iceServers(undefined)) === null, 'no key: null (STUN alone, as before)');
ok((await iceServers({ TURN_KEY_ID: 'x' })) === null, 'a key ID without its token: null');
ok(seen.length === 0, 'no key: the TURN service is not called', seen);

// with a key
let got = await iceServers(env);
ok(seen.length === 1 && seen[0].method === 'POST' && seen[0].url === '/v1/turn/keys/key-id-1/credentials/generate-ice-servers', 'the key\'s address is asked (POST)', seen[0]);
ok(seen[0].auth === 'Bearer token-1', 'with the token as bearer', seen[0].auth);
ok(JSON.parse(seen[0].body || '{}').ttl >= 3600, 'credentials asked for at least an hour', seen[0].body);
ok(same(got, [{ urls: ['stun:stun.example.test:3478', 'turn:turn.example.test:3478?transport=udp', 'turns:turn.example.test:443?transport=tcp'], username: 'u-1', credential: 'c-1' }]), 'servers handed out, port 53 dropped', got);

// the service fails: the devices go on with STUN alone
mode = 'fail';
ok((await iceServers(env)) === null, 'service error: null');
mode = 'junk';
ok((await iceServers(env)) === null, 'not JSON: null');
mode = 'old';
ok(same(await iceServers(env), [{ urls: ['turn:old.example.test:3478'], username: 'u', credential: 'c' }]), 'one object instead of a list: taken');
mode = 'slow';
const t0 = Date.now();
ok((await iceServers(env)) === null && Date.now() - t0 < 5000, 'no answer: null within seconds', Date.now() - t0);
ok((await iceServers(env, () => Promise.reject(new Error('down')))) === null, 'network error: null');

// what is kept of a list
ok(clean(null) === null && clean([]) === null && clean('x') === null, 'nothing usable: null');
ok(same(clean([{ urls: 'stun:a.test:3478' }]), [{ urls: ['stun:a.test:3478'] }]), 'one address as a string');
ok(clean([{ urls: ['http://a.test', 'javascript:x'] }, 5, null]) === null, 'anything but stun/turn/turns is dropped');
ok(same(clean([{ urls: ['turn:a.test:3478'], username: 7, credential: 'c' }]), [{ urls: ['turn:a.test:3478'], credential: 'c' }]), 'a username that is not text is dropped');

fake.closeAllConnections();
fake.close();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
