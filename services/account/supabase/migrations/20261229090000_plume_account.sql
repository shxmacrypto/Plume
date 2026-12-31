-- The Plume account: the devices of a person, and the batches of changes of their apps ("music" first).
--
-- * One person = one row of auth.users (Google, by Supabase Auth). Nothing here belongs to anybody else.
-- * Every function of `public` runs with the rights of the person who calls it: the policies decide, not the functions.
--   The functions of `plume_private` that run with more rights only look at the caller's own sessions; that schema is
--   not served by the API.
-- * Only `authenticated` is given anything. `anon` (nobody signed in) has nothing here.
-- * The server never opens a batch: it checks its size, its number and whose it is.

create schema if not exists plume_private;
revoke all on schema plume_private from public;
grant usage on schema plume_private to authenticated;

-- ---- the devices

create table public.plume_device (
  user_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  -- the session this device got when it signed in
  id uuid not null,
  label text not null default '' check (char_length(label) <= 60 and label !~ '[[:cntrl:]]'),
  kind text not null default 'pc' check (kind in ('pc', 'phone', 'web')),
  made date not null default current_date,
  used date not null default current_date,
  -- signed out from another device
  gone boolean not null default false,
  primary key (user_id, id)
);

-- ---- the batches

create table public.plume_batch (
  user_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  app text not null check (app ~ '^[a-z]{1,16}$'),
  -- this row holds the changes after `low`, up to `seq`; a big one is cut in parts
  seq integer not null check (seq > 0),
  part smallint not null default 0 check (part >= 0 and part < 64),
  low integer not null check (low >= 0 and low < seq),
  -- sealed on the device with a passphrase of the person (for apps to come; "music" is not)
  sealed boolean not null default false,
  body bytea not null check (octet_length(body) between 2 and 524288),
  primary key (user_id, app, seq, part)
);
-- (packed already: no second try at compressing it)
alter table public.plume_batch alter column body set storage external;

-- ---- who is asking

-- The session of the caller.
create function plume_private.session() returns uuid
language sql stable set search_path = ''
as $$ select nullif(auth.jwt() ->> 'session_id', '')::uuid $$;

-- The caller's session still exists: a token lives up to an hour after its session was ended.
create function plume_private.live() returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (select 1 from auth.sessions s where s.id = plume_private.session() and s.user_id = (select auth.uid()))
     and not exists (select 1 from public.plume_device d
                     where d.user_id = (select auth.uid()) and d.id = plume_private.session() and d.gone);
$$;

-- The caller's own sessions.
create function plume_private.sessions() returns table (id uuid, made timestamptz)
language sql stable security definer set search_path = ''
as $$ select s.id, s.created_at from auth.sessions s where s.user_id = (select auth.uid()) $$;

-- Signs one of the caller's own sessions out: it is kept away from the data at once, and its session is ended for good
-- where the project lets this role do it (true). Null: the caller has no such session.
create function plume_private.end_session(which uuid) returns boolean
language plpgsql security definer set search_path = ''
as $$
declare me uuid := auth.uid();
begin
  if me is null or not plume_private.live() or not exists (select 1 from auth.sessions s where s.id = which and s.user_id = me) then
    return null;
  end if;
  insert into public.plume_device (user_id, id, gone) values (me, which, true)
  on conflict (user_id, id) do update set gone = true;
  begin
    delete from auth.sessions s where s.id = which and s.user_id = me;
    return true;
  exception when insufficient_privilege then
    return false;
  end;
end $$;

revoke all on all functions in schema plume_private from public;
grant execute on function plume_private.session(), plume_private.live(), plume_private.sessions(), plume_private.end_session(uuid) to authenticated;

-- ---- the policies

alter table public.plume_device enable row level security;
alter table public.plume_batch enable row level security;
revoke all on public.plume_device, public.plume_batch from anon, authenticated, public;
grant select, insert, update, delete on public.plume_device, public.plume_batch to service_role;

-- A device enters and renames itself; `gone` is only written by plume_private.end_session, and never taken back.
grant select, delete on public.plume_device to authenticated;
grant insert (id, label, kind) on public.plume_device to authenticated;
grant update (label, kind, used) on public.plume_device to authenticated;

create policy "own devices: read" on public.plume_device for select to authenticated
  using (user_id = (select auth.uid()) and (select plume_private.live()));
create policy "own devices: enter" on public.plume_device for insert to authenticated
  with check (user_id = (select auth.uid()) and id = (select plume_private.session()) and (select plume_private.live()));
create policy "own devices: change" on public.plume_device for update to authenticated
  using (user_id = (select auth.uid()) and id = (select plume_private.session()) and (select plume_private.live()))
  with check (user_id = (select auth.uid()) and id = (select plume_private.session()));
create policy "own devices: forget" on public.plume_device for delete to authenticated
  using (user_id = (select auth.uid()) and (select plume_private.live()) and id not in (select s.id from plume_private.sessions() s));

grant select, delete on public.plume_batch to authenticated;
grant insert (app, seq, part, low, sealed, body) on public.plume_batch to authenticated;

create policy "own batches: read" on public.plume_batch for select to authenticated
  using (user_id = (select auth.uid()) and (select plume_private.live()));
create policy "own batches: add" on public.plume_batch for insert to authenticated
  with check (user_id = (select auth.uid()) and (select plume_private.live()));
create policy "own batches: remove" on public.plume_batch for delete to authenticated
  using (user_id = (select auth.uid()) and (select plume_private.live()));

-- ---- the limits, whatever way a row comes

create function plume_private.batch_limits() returns trigger
language plpgsql set search_path = ''
as $$
declare
  rows_here integer;
  bytes_here bigint;
  bytes_all bigint;
begin
  -- one writer at a time for a person
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(new.user_id::text, 7401));
  select count(*) filter (where b.app = new.app),
         coalesce(sum(octet_length(b.body)) filter (where b.app = new.app), 0),
         coalesce(sum(octet_length(b.body)), 0)
    into rows_here, bytes_here, bytes_all
    from public.plume_batch b where b.user_id = new.user_id;
  if rows_here >= 400 then
    raise exception 'plume: pack first' using errcode = 'PT409';
  end if;
  -- 4 MB for an app (about 60,000 songs), 12 MB for a person
  if bytes_here + octet_length(new.body) > 4194304 or bytes_all + octet_length(new.body) > 12582912 then
    raise exception 'plume: account full' using errcode = 'PT413';
  end if;
  -- the free plan stops writing at 500 MB: new things stop a little before, so that people can still take things out
  if pg_catalog.pg_database_size(pg_catalog.current_database()) > 471859200 then
    raise exception 'plume: server full' using errcode = 'PT507';
  end if;
  return new;
end $$;

create trigger plume_batch_limits before insert on public.plume_batch
  for each row execute function plume_private.batch_limits();

create function plume_private.device_limits() returns trigger
language plpgsql set search_path = ''
as $$
begin
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(new.user_id::text, 7401));
  if (select count(*) from public.plume_device d where d.user_id = new.user_id) >= 200 then
    raise exception 'plume: too many devices' using errcode = 'PT409';
  end if;
  return new;
end $$;

create trigger plume_device_limits before insert on public.plume_device
  for each row execute function plume_private.device_limits();

grant execute on function plume_private.batch_limits(), plume_private.device_limits() to authenticated;

-- ---- what the apps call (POST /rest/v1/rpc/<name>)

-- This device is here: enters it after a sign-in, and notes the day it comes.
create function public.plume_hello(label text default null, kind text default 'pc') returns jsonb
language plpgsql set search_path = ''
as $$
declare me uuid := plume_private.session();
begin
  if auth.uid() is null or me is null or not plume_private.live() then
    raise exception 'plume: signed out' using errcode = 'PT401';
  end if;
  -- devices whose session ended leave the list
  delete from public.plume_device d where d.user_id = (select auth.uid()) and d.id not in (select s.id from plume_private.sessions() s);
  update public.plume_device d
     set used = current_date, label = coalesce(plume_hello.label, d.label)
   where d.user_id = (select auth.uid()) and d.id = me and (d.used <> current_date or d.label <> coalesce(plume_hello.label, d.label));
  if not found and not exists (select 1 from public.plume_device d where d.user_id = (select auth.uid()) and d.id = me) then
    insert into public.plume_device (id, label, kind) values (me, coalesce(plume_hello.label, ''), plume_hello.kind);
  end if;
  return jsonb_build_object('device', me);
end $$;

-- Every living session of the person, also one that never said hello.
create function public.plume_devices() returns jsonb
language sql stable set search_path = ''
as $$
  select coalesce(jsonb_agg(jsonb_build_object('id', s.id, 'label', coalesce(d.label, ''), 'kind', coalesce(d.kind, ''),
                                               'made', s.made::date, 'used', coalesce(d.used, s.made::date),
                                               'here', s.id = plume_private.session())
                            order by coalesce(d.used, s.made::date) desc, s.made desc, s.id), '[]'::jsonb)
    from plume_private.sessions() s left join public.plume_device d on d.user_id = (select auth.uid()) and d.id = s.id
   where plume_private.live() and not coalesce(d.gone, false);
$$;

-- Signs one device out. `ended`: its session is over too (else it only lost the data: see the README).
create function public.plume_sign_out(device uuid) returns jsonb
language plpgsql set search_path = ''
as $$
declare ended boolean;
begin
  if auth.uid() is null or not plume_private.live() then
    raise exception 'plume: signed out' using errcode = 'PT401';
  end if;
  ended := plume_private.end_session(plume_sign_out.device);
  if ended is null then
    raise exception 'plume: no such device' using errcode = 'PT404';
  end if;
  return jsonb_build_object('ended', ended);
end $$;

-- What came after `since`. `next`: ask again with it (null: that was all). About 1 MB at once. For whoever decides to
-- pack: `rows` in all, `first` = [number, bytes] of the oldest batch, `rest` = bytes of the others.
create function public.plume_read(app text, since integer default 0, after_seq integer default 0, after_part integer default -1) returns jsonb
language plpgsql stable set search_path = ''
as $$
declare
  r record;
  size integer := 0;
  parts jsonb := '[]'::jsonb;
  nxt jsonb := null;
  head integer;
  n integer;
  oldest integer;
  first_bytes bigint;
  bytes bigint;
begin
  if auth.uid() is null or not plume_private.live() then
    raise exception 'plume: signed out' using errcode = 'PT401';
  end if;
  select coalesce(max(b.seq), 0), count(*), coalesce(min(b.seq), 0), coalesce(sum(octet_length(b.body)), 0),
         coalesce(sum(octet_length(b.body)) filter (where b.low = 0), 0)
    into head, n, oldest, bytes, first_bytes
    from public.plume_batch b where b.user_id = (select auth.uid()) and b.app = plume_read.app;
  for r in
    select b.seq, b.part, b.low, b.sealed, b.body from public.plume_batch b
     where b.user_id = (select auth.uid()) and b.app = plume_read.app and b.seq > plume_read.since
       and (b.seq, b.part) > (plume_read.after_seq, plume_read.after_part)
     order by b.seq, b.part
  loop
    if size > 0 and size + octet_length(r.body) > 1048576 then
      nxt := jsonb_build_array((parts -> -1 -> 0), (parts -> -1 -> 1));
      exit;
    end if;
    size := size + octet_length(r.body);
    parts := parts || jsonb_build_array(jsonb_build_array(r.seq, r.part, r.low, pg_catalog.translate(pg_catalog.encode(r.body, 'base64'), E'\n', ''), r.sealed));
  end loop;
  return jsonb_build_object('seq', head, 'next', nxt, 'parts', parts, 'rows', n,
                            'first', jsonb_build_array(oldest, first_bytes), 'rest', bytes - first_bytes);
end $$;

-- Adds one batch. `was`: the last number before it.
create function public.plume_push(app text, body text, sealed boolean default false) returns jsonb
language plpgsql set search_path = ''
as $$
declare was integer;
begin
  if auth.uid() is null or not plume_private.live() then
    raise exception 'plume: signed out' using errcode = 'PT401';
  end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended((select auth.uid())::text, 7401));
  select coalesce(max(b.seq), 0) into was from public.plume_batch b where b.user_id = (select auth.uid()) and b.app = plume_push.app;
  insert into public.plume_batch (app, seq, part, low, sealed, body)
  values (plume_push.app, was + 1, 0, was, plume_push.sealed, pg_catalog.decode(plume_push.body, 'base64'));
  return jsonb_build_object('was', was, 'seq', was + 1);
end $$;

-- Puts `bodies` (one batch, cut in parts) in the place of every batch after `low` and up to `high`. What a range holds
-- never changes, only how it is cut: so a device that merged the whole range may always do it. False when another device
-- packed across `low` or `high` meanwhile.
create function public.plume_pack(app text, low integer, high integer, bodies text[], sealed boolean default false) returns jsonb
language plpgsql set search_path = ''
as $$
declare
  first_low integer;
  n integer := coalesce(array_length(plume_pack.bodies, 1), 0);
begin
  if auth.uid() is null or not plume_private.live() then
    raise exception 'plume: signed out' using errcode = 'PT401';
  end if;
  if n < 1 or n > 64 or plume_pack.low < 0 or plume_pack.high <= plume_pack.low then
    raise exception 'plume: bad pack' using errcode = 'PT400';
  end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended((select auth.uid())::text, 7401));
  select min(b.low) into first_low from public.plume_batch b
   where b.user_id = (select auth.uid()) and b.app = plume_pack.app and b.seq > plume_pack.low and b.seq <= plume_pack.high;
  if first_low is distinct from plume_pack.low
     or not exists (select 1 from public.plume_batch b where b.user_id = (select auth.uid()) and b.app = plume_pack.app and b.seq = plume_pack.high) then
    return jsonb_build_object('packed', false);
  end if;
  delete from public.plume_batch b
   where b.user_id = (select auth.uid()) and b.app = plume_pack.app and b.seq > plume_pack.low and b.seq <= plume_pack.high;
  insert into public.plume_batch (app, seq, part, low, sealed, body)
  select plume_pack.app, plume_pack.high, (t.i - 1)::smallint, plume_pack.low, plume_pack.sealed, pg_catalog.decode(t.b, 'base64')
    from unnest(plume_pack.bodies) with ordinality as t (b, i);
  return jsonb_build_object('packed', true);
end $$;

-- How much the account holds.
create function public.plume_usage() returns jsonb
language sql stable set search_path = ''
as $$
  select jsonb_build_object('max', 4194304, 'apps', coalesce(jsonb_object_agg(x.app, x.bytes), '{}'::jsonb))
    from (select b.app, sum(octet_length(b.body)) as bytes from public.plume_batch b where b.user_id = (select auth.uid()) group by b.app) x;
$$;

revoke all on function public.plume_hello(text, text), public.plume_devices(), public.plume_sign_out(uuid),
  public.plume_read(text, integer, integer, integer), public.plume_push(text, text, boolean),
  public.plume_pack(text, integer, integer, text[], boolean), public.plume_usage() from public, anon;
grant execute on function public.plume_hello(text, text), public.plume_devices(), public.plume_sign_out(uuid),
  public.plume_read(text, integer, integer, integer), public.plume_push(text, text, boolean),
  public.plume_pack(text, integer, integer, text[], boolean), public.plume_usage() to authenticated;

-- ---- accounts nobody uses

-- Deletes the accounts no device used for 24 months, with everything they hold. Run every week by pg_cron (README).
create function plume_private.forget_idle(older interval default interval '24 months') returns integer
language plpgsql set search_path = ''
as $$
declare n integer;
begin
  delete from auth.users u
   where coalesce(u.last_sign_in_at, u.created_at) < now() - older
     and u.created_at < now() - older
     and not exists (select 1 from public.plume_device d where d.user_id = u.id and d.used > (now() - older)::date);
  get diagnostics n = row_count;
  return n;
end $$;
revoke all on function plume_private.forget_idle(interval) from public, anon, authenticated;
