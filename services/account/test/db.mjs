// A Postgres in this process (PGlite) made to look like a Supabase project: its roles, its default rights, the parts of
// the `auth` schema the migration uses. Nothing goes online.
import { PGlite } from "@electric-sql/pglite";
import { readFile, readdir } from "node:fs/promises";
import { randomUUID } from "node:crypto";

const MIGRATIONS = new URL("../supabase/migrations/", import.meta.url);

// `mayEnd`: the role that owns the functions may delete sessions (what a real project allows is checked by the README).
// Made once for each kind (starting one takes seconds): tests use people of their own.
const made = new Map();
export const open = ({ mayEnd = true } = {}) => made.get(mayEnd) ?? made.set(mayEnd, make(mayEnd)).get(mayEnd);

async function make(mayEnd) {
  const db = await PGlite.create();
  await db.exec(`
    create role anon nologin; create role authenticated nologin; create role service_role nologin bypassrls;
    create role owner_like nologin createrole bypassrls;
    grant anon, authenticated, service_role to owner_like;
    create schema auth;
    create table auth.users (id uuid primary key, email text, created_at timestamptz default now(), last_sign_in_at timestamptz default now());
    create table auth.sessions (id uuid primary key, user_id uuid not null references auth.users on delete cascade, created_at timestamptz default now());
    create function auth.jwt() returns jsonb language sql stable as $$ select coalesce(nullif(current_setting('request.jwt.claims', true), ''), '{}')::jsonb $$;
    create function auth.uid() returns uuid language sql stable as $$ select (auth.jwt() ->> 'sub')::uuid $$;
    grant usage on schema auth to anon, authenticated, service_role, owner_like;
    grant execute on all functions in schema auth to public;
    grant select, references, delete on auth.users to owner_like;
    grant select ${mayEnd ? ", delete" : ""} on auth.sessions to owner_like;
    grant create, usage on schema public to owner_like;
    grant usage on schema public to anon, authenticated, service_role;
    grant create on database postgres to owner_like;
    set role owner_like;
    -- an older project gives everything by default: the migration must take it back
    alter default privileges in schema public grant all on tables to anon, authenticated, service_role;
    alter default privileges in schema public grant all on functions to anon, authenticated, service_role;
  `);
  for (const f of (await readdir(MIGRATIONS)).sort()) await db.exec(await readFile(new URL(f, MIGRATIONS), "utf8"));
  await db.exec("reset role");

  const as = (who, work) => db.transaction(async (tx) => {
    const claims = who ? { sub: who.user, session_id: who.session, role: "authenticated" } : { role: "anon" };
    await tx.query("select set_config('request.jwt.claims', $1, true)", [JSON.stringify(claims)]);
    await tx.exec(`set local role ${who ? "authenticated" : "anon"}`);
    return work(tx);
  });
  // what PostgREST does for POST /rpc/<name>
  const rpc = (who, name, args = {}) => {
    const keys = Object.keys(args);
    const types = { bodies: "text[]", device: "uuid" };
    const list = keys.map((k, i) => `"${k}" => $${i + 1}${types[k] ? "::" + types[k] : ""}`).join(", ");
    return as(who, async (tx) => (await tx.query(`select public.${name}(${list}) as r`, keys.map((k) => args[k]))).rows[0].r);
  };
  const person = async (email = "x@example.com") => {
    const user = randomUUID();
    await db.query("insert into auth.users (id, email) values ($1, $2)", [user, email]);
    return user;
  };
  const session = async (user) => {
    const id = randomUUID();
    await db.query("insert into auth.sessions (id, user_id) values ($1, $2)", [id, user]);
    return { user, session: id };
  };
  return { db, as, rpc, person, session };
}
