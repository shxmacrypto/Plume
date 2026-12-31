import { test } from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { open } from "./db.mjs";

const B = (n = 40) => randomBytes(n).toString("base64");
const code = (c) => (e) => { assert.equal(e.code, c, e.message); return true; };

test("two people never see nor change each other's rows", async () => {
  const { db, as, rpc, person, session } = await open();
  const ana = await session(await person()), bob = await session(await person());
  await rpc(ana, "plume_hello", { label: "PC of Ana", kind: "pc" });
  await rpc(bob, "plume_hello", { label: "Phone", kind: "phone" });
  const body = B();
  assert.deepEqual(await rpc(ana, "plume_push", { app: "music", body }), { was: 0, seq: 1 });
  assert.deepEqual(await rpc(bob, "plume_read", { app: "music", since: 0 }), { seq: 0, next: null, parts: [], rows: 0, first: [0, 0], rest: 0 });
  assert.deepEqual((await rpc(ana, "plume_read", { app: "music", since: 0 })).parts, [[1, 0, 0, body, false]]);
  assert.equal((await rpc(bob, "plume_devices")).length, 1);
  await assert.rejects(rpc(bob, "plume_sign_out", { device: ana.session }), code("PT404"));

  // straight at the tables, as the API lets anybody try
  await as(bob, async (tx) => {
    assert.equal((await tx.query("select * from public.plume_batch")).rows.length, 0);
    assert.equal((await tx.query("select * from public.plume_device")).rows.length, 1);
    assert.equal((await tx.query("delete from public.plume_batch where user_id = $1 returning seq", [ana.user])).rows.length, 0);
    assert.equal((await tx.query("update public.plume_device set label = 'x' where user_id = $1 returning id", [ana.user])).rows.length, 0);
    assert.equal((await tx.query("delete from public.plume_device where user_id = $1 returning id", [ana.user])).rows.length, 0);
  });
  const tries = [
    ["insert into public.plume_batch (user_id, app, seq, low, body) values ($1, 'music', 9, 0, '\\x0102')", [ana.user]],
    ["update public.plume_batch set body = '\\x0102'", []],
    ["update public.plume_batch set user_id = $1", [ana.user]],
    ["insert into public.plume_device (user_id, id) values ($1, $2)", [ana.user, bob.session]],
    ["update public.plume_device set user_id = $1", [ana.user]],
    ["update public.plume_device set gone = false", []],
    ["select * from auth.users", []],
    ["select * from auth.sessions", []],
    ["delete from auth.sessions", []],
    ["select plume_private.forget_idle()", []],
    ["truncate public.plume_batch", []],
  ];
  for (const [sql, args] of tries) await assert.rejects(as(bob, (tx) => tx.query(sql, args)), code("42501"), sql);
  // a device row for a session that is not one's own
  await assert.rejects(as(bob, (tx) => tx.query("insert into public.plume_device (id) values ($1)", [ana.session])), code("42501"));
  assert.equal((await db.query("select count(*)::int n from public.plume_batch")).rows[0].n, 1);
});

test("nobody signed in: nothing at all", async () => {
  const { as, rpc } = await open();
  for (const [name, args] of [["plume_hello", {}], ["plume_devices", {}], ["plume_read", { app: "music" }],
    ["plume_push", { app: "music", body: B() }], ["plume_usage", {}]]) await assert.rejects(rpc(null, name, args), code("42501"), name);
  for (const t of ["plume_batch", "plume_device"]) await assert.rejects(as(null, (tx) => tx.query(`select * from public.${t}`)), code("42501"));
  await assert.rejects(as(null, (tx) => tx.query("select plume_private.live()")), code("42501"));
});

test("every table has policies on, and no function of public runs with more rights", async () => {
  const { db } = await open();
  const off = await db.query("select relname from pg_class c join pg_namespace n on n.oid = c.relnamespace where n.nspname = 'public' and c.relkind = 'r' and not c.relrowsecurity");
  assert.deepEqual(off.rows, []);
  const def = await db.query("select proname from pg_proc p join pg_namespace n on n.oid = p.pronamespace where n.nspname = 'public' and p.prosecdef and p.proname like 'plume%'");
  assert.deepEqual(def.rows, []);
  const path = await db.query("select proname from pg_proc p join pg_namespace n on n.oid = p.pronamespace where p.proname like 'plume%' and n.nspname in ('public','plume_private') and not coalesce(p.proconfig::text, '') like '%search_path=%'");
  assert.deepEqual(path.rows, []);
});

for (const mayEnd of [true, false]) test(`a device signed out loses the data at once (sessions can be ended: ${mayEnd})`, async () => {
  const { rpc, as, person, session } = await open({ mayEnd });
  const me = await person();
  const pc = await session(me), phone = await session(me);
  await rpc(pc, "plume_hello", { label: "PC", kind: "pc" });
  await rpc(pc, "plume_push", { app: "music", body: B() });
  // the phone never said hello: it is in the list all the same
  let list = await rpc(pc, "plume_devices");
  assert.deepEqual(list.map((d) => [d.label, d.here]).sort(), [["", false], ["PC", true]]);
  await rpc(phone, "plume_hello", { label: "Phone", kind: "phone" });
  assert.deepEqual(await rpc(pc, "plume_sign_out", { device: phone.session }), { ended: mayEnd });
  for (const [name, args] of [["plume_read", { app: "music" }], ["plume_push", { app: "music", body: B() }], ["plume_hello", {}],
    ["plume_pack", { app: "music", low: 0, high: 1, bodies: [B()] }], ["plume_sign_out", { device: pc.session }]]) {
    await assert.rejects(rpc(phone, name, args), code("PT401"), name);
  }
  assert.deepEqual(await rpc(phone, "plume_devices"), []);
  await as(phone, async (tx) => {
    assert.equal((await tx.query("select * from public.plume_batch")).rows.length, 0);
    assert.equal((await tx.query("delete from public.plume_batch returning seq")).rows.length, 0);
    assert.equal((await tx.query("delete from public.plume_device returning id")).rows.length, 0);
  });
  await assert.rejects(as(phone, (tx) => tx.query("insert into public.plume_batch (app, seq, low, body) values ('music', 5, 1, '\\x0102')")), code("42501"));
  await rpc(pc, "plume_hello", {});
  list = await rpc(pc, "plume_devices");
  assert.deepEqual(list.map((d) => d.label), ["PC"]);
  await assert.rejects(rpc(phone, "plume_read", { app: "music" }), code("PT401"));
});

test("batches: numbers, reading what is new, packing, a pack that comes too late", async () => {
  const { rpc, person, session } = await open();
  const me = await session(await person());
  const b = [];
  for (let i = 0; i < 6; i++) { b.push(B()); assert.deepEqual(await rpc(me, "plume_push", { app: "music", body: b[i] }), { was: i, seq: i + 1 }); }
  await rpc(me, "plume_push", { app: "notes", body: B() });
  let r = await rpc(me, "plume_read", { app: "music", since: 4 });
  assert.deepEqual([r.seq, r.parts.map((p) => p[3])], [6, [b[4], b[5]]]);
  const p1 = B(), p2 = B();
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 0, high: 4, bodies: [p1, p2] }), { packed: true });
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 0, high: 4, bodies: [p1, p2] }), { packed: true });
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 2, high: 6, bodies: [B()] }), { packed: false });
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 4, high: 9, bodies: [B()] }), { packed: false });
  // whoever was at 2 gets the whole packed one again: merging it twice changes nothing
  r = await rpc(me, "plume_read", { app: "music", since: 2 });
  assert.deepEqual(r.parts.map((p) => p.slice(0, 4)), [[4, 0, 0, p1], [4, 1, 0, p2], [5, 0, 4, b[4]], [6, 0, 5, b[5]]]);
  assert.deepEqual([r.rows, r.first, r.rest], [4, [4, 80], 80]);
  // packing everything keeps the count going
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 0, high: 6, bodies: [p1] }), { packed: true });
  assert.deepEqual(await rpc(me, "plume_push", { app: "music", body: B() }), { was: 6, seq: 7 });
  const u = await rpc(me, "plume_usage");
  assert.deepEqual([u.apps.music, u.apps.notes, u.max], [80, 40, 4194304]);
});

test("a long answer comes in pieces, whole", async () => {
  const { rpc, person, session } = await open();
  const me = await session(await person());
  const sent = [];
  for (let i = 0; i < 7; i++) { const x = B(400000); sent.push(x); await rpc(me, "plume_push", { app: "music", body: x }); }
  const got = [];
  let at = [0, -1], turns = 0;
  do {
    const r = await rpc(me, "plume_read", { app: "music", since: 0, after_seq: at[0], after_part: at[1] });
    got.push(...r.parts.map((p) => p[3])); at = r.next; turns++;
  } while (at);
  assert.equal(turns, 4);
  assert.deepEqual(got, sent);
});

test("limits: size of a batch, of an app, number of batches, names", async () => {
  const { db, rpc, person, session } = await open();
  const me = await session(await person());
  await assert.rejects(rpc(me, "plume_push", { app: "music", body: B(524289) }), code("23514"));
  await assert.rejects(rpc(me, "plume_push", { app: "music", body: "" }), code("23514"));
  await assert.rejects(rpc(me, "plume_push", { app: "../x", body: B() }), code("23514"));
  await assert.rejects(rpc(me, "plume_push", { app: "music", body: "not base64 !" }), code("22023"));
  await assert.rejects(rpc(me, "plume_hello", { label: "a\nb" }), code("23514"));
  await assert.rejects(rpc(me, "plume_hello", { label: "x".repeat(61) }), code("23514"));
  for (let i = 0; i < 8; i++) await rpc(me, "plume_push", { app: "music", body: B(524288) });
  await assert.rejects(rpc(me, "plume_push", { app: "music", body: B() }), code("PT413"));
  // things can still be taken out when it is full
  assert.deepEqual(await rpc(me, "plume_pack", { app: "music", low: 0, high: 8, bodies: [B()] }), { packed: true });
  await db.query("insert into public.plume_batch (user_id, app, seq, low, body) select $1, 'small', g, g - 1, '\\x0102' from generate_series(1, 400) g", [me.user]);
  await assert.rejects(rpc(me, "plume_push", { app: "small", body: B() }), code("PT409"));
  assert.deepEqual(await rpc(me, "plume_pack", { app: "small", low: 0, high: 400, bodies: [B()] }), { packed: true });
  await rpc(me, "plume_push", { app: "small", body: B() });
});

test("deleting the account takes everything; idle accounts go after 24 months", async () => {
  const { db, rpc, person, session } = await open();
  const a = await session(await person()), b = await session(await person()), c = await session(await person());
  for (const x of [a, b, c]) { await rpc(x, "plume_hello", {}); await rpc(x, "plume_push", { app: "music", body: B() }); }
  await db.query("delete from auth.users where id = $1", [a.user]);
  assert.equal((await db.query("select count(*)::int n from public.plume_batch where user_id = $1", [a.user])).rows[0].n, 0);
  await assert.rejects(rpc(a, "plume_read", { app: "music" }), code("PT401"));
  await assert.rejects(rpc(a, "plume_push", { app: "music", body: B() }), code("PT401"));
  // both signed in long ago; only b was used since
  await db.query("update auth.users set created_at = now() - interval '3 years', last_sign_in_at = now() - interval '3 years'");
  await db.query("update public.plume_device set used = current_date - 1000 where user_id = $1", [c.user]);
  await db.exec("set role owner_like");
  assert.ok((await db.query("select plume_private.forget_idle() n")).rows[0].n >= 1);
  await db.exec("reset role");
  assert.deepEqual((await db.query("select id from auth.users where id in ($1, $2)", [b.user, c.user])).rows, [{ id: b.user }]);
  assert.equal((await db.query("select count(*)::int n from public.plume_batch where user_id = $1", [c.user])).rows[0].n, 0);
});
