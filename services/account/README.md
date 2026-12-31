# The Plume account

An account that is never needed. Someone who wants the same Plume Music library on several devices signs in with
Google; the account is a Plume account that other Plume apps can use later. It runs on Supabase (Auth + Postgres), free plan.

| File | What |
|---|---|
| `PROTOCOL.md` | what a client does, call by call; what people must be told |
| `supabase/migrations/20261229090000_plume_account.sql` | tables, policies, limits, the calls |
| `supabase/functions/delete-account/` | deletes the caller's account and everything in it |
| `supabase/config.toml` | the settings, for the command line |
| `client/plume-library.mjs` | the reference of the batches and of the merge, usable in a page |
| `test/` | database in this process (PGlite), false server, vectors |

The Windows client is `crates/plume-account`; Plume Music's side is `apps/music/src/account/`.

## Tests

`npm install` once, then `npm test` (Node 24, about 30 seconds, nothing online). `node test/vectors.mjs` writes `test/vectors.json` again; the Rust crate reads the same file.

## Setting it up, in order

1. **Project**: https://<project>.supabase.co . Run the migration (SQL editor or `supabase db push`). Then run this check, every column must say `true`:
   ```sql
   select has_table_privilege('postgres', 'auth.sessions', 'SELECT') as list_devices,
          has_table_privilege('postgres', 'auth.sessions', 'DELETE') as end_a_session,
          has_table_privilege('postgres', 'auth.users', 'DELETE') as forget_idle_accounts;
   ```
   `end_a_session` false: a device signed out from another one still loses the data at once, but keeps an empty session until it signs out itself.
   `forget_idle_accounts` false: do not write anywhere that unused accounts are deleted before another way is made.
2. **Function**: deploy `delete-account` with "Verify JWT" **off** (it checks the session and the device itself). It needs no secret of ours: Supabase gives it its keys.
3. **Weekly clean-up**: Database > Extensions, switch `pg_cron` on, then
   ```sql
   select cron.schedule('plume-idle-accounts', '17 4 * * 1', 'select plume_private.forget_idle()');
   ```
4. **Google** (free): https://console.cloud.google.com/auth/overview , a new project named Plume.
   - Branding: name Plume, the logo, the site, the privacy page. Without a verified brand Google's page shows the address of the project instead of "Plume"; the check takes a few days.
   - Audience: External, then **Publish app** (in "Testing", only listed people can sign in).
   - Data access: `openid`, `.../auth/userinfo.email`, `.../auth/userinfo.profile`. Nothing else.
   - Clients > Create > **Web application**. Authorized redirect URI: `https://<project>.supabase.co/auth/v1/callback`
   - Supabase > Authentication > Sign In / Providers > Google: on, paste the client ID and the secret. "Skip nonce check" stays off.
5. **Authentication settings** (dashboard):
   | Page | Setting | Value |
   |---|---|---|
   | Sign In / Providers | Allow new users to sign up | on |
   | | Allow manual linking | off (Google is the only sign-in) |
   | | Allow anonymous sign-ins | off |
   | | Email, Phone and all others | **off** |
   | URL Configuration | Site URL | `https://plumeweb.netlify.app` |
   | | Redirect URLs | `https://plumeweb.netlify.app/musique` ; nothing for the PC: Supabase always accepts `http://127.0.0.1` |
   | Sessions | Detect and revoke compromised refresh tokens | on, reuse interval 10 s |
   | | Time-box, inactivity timeout, single session per user | not set (they belong to the paid plan; a device stays signed in until it signs out) |
   | JWT keys | Access token expiry | 3600 s (the data calls also check that the session still lives) |
   | API keys | | give the apps the **publishable** key only; the secret key goes nowhere |
   | Data API | Exposed schemas | `public` only |
6. **Address in the apps**: only when all this answers. PC: `PLUME_ACCOUNT_URL` and `PLUME_ACCOUNT_KEY` when Plume Music is built; page: its two constants. Empty = no account anywhere.

## The free plan

500 MB of database, 5 GB of answers a month, 50,000 people a month; a project nobody uses for a week is paused.
Measured in Postgres with everything around it (index, storage, three devices, twelve small batches):

| Songs, all also in playlists | One person | People in 450 MB |
|---|---|---|
| 1,000 | 67 KB | about 7,000 |
| 5,000 | 300 KB | about 1,500 |
| 20,000 | 1.1 MB | about 430 |

Count a fifth less in life: Postgres keeps some room for itself. The answers are the other limit: a device in use asks every five minutes (about 1 KB).
The database refuses more than 4 MB for an app and 12 MB for a person, and new things when it reaches 450 MB (taking things out still works).
