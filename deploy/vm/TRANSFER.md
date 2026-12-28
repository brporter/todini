# Transfer to Todini

## Summary

Move a version 11 PostgreSQL installation into a fresh Todini database
without replacing its migration history. Skip the transfer on new installs.
Keep the previous site and database recoverable until you verify all accounts.

## Before switching

The signup function and live sync channel changed in
`backend/migrations/0008_admin_telemetry.sql:9-18` and
`backend/migrations/0011_live_sync.sql:1-32`. SQLx checks applied scripts
at startup (`backend/src/main.rs:204-207`). **Do not start this image
against the previous database or overwrite its migration checksums.**

1. Rehearse on isolated copies. Confirm the source reached version 11
   with all 11 migrations successful. Confirm no pending deletions or
   uploads. Finish sync on each device. Wait for outstanding invitation
   links to expire or revoke and reissue them after the move.
2. Export unsynced and guest work from each original browser profile and
   device. The new domain and bundle have separate storage and credentials.
   Verify backup imports before clearing originals. Keep private exports
   off shared drives. Do not import a second copy of already synced data.
3. Configure [provider registrations](../../docs/todini-setup.md) first.
   Test returning users on a copy. Stop on any unexpected new account.
   Preserve provider identities and never associate accounts by email alone.
4. Stop all source writers and create a protected, tested full backup.
   Use a separate PostgreSQL 17 database and volume. Run the new image
   once with `sync maintenance` on the empty destination to install its
   schema. Keep both servers offline throughout the copy.

## Copy application data

Run on a trusted host with PostgreSQL 17 tools and protected connection
settings. Set SOURCE and TARGET to distinct database names or service
connections. Keep passwords outside command arguments. The source must be
a dedicated application database. Inspect the dump before loading it.

```sh
set -eu
umask 077
transfer=$(mktemp -d)
pg_dump --data-only --no-owner --no-privileges --schema=public \
  --exclude-table=public._sqlx_migrations --exclude-table=public.sync_deployment \
  --exclude-table=public.sessions --exclude-table=public.native_sessions \
  --exclude-table=public.login_attempts --exclude-table=public.native_login_codes \
  --exclude-table=public.native_challenges --exclude-table=public.identity_links \
  --exclude-table=public.sign_in_receipts \
  --file="$transfer/data.sql" "${SOURCE:?}"
```

Use the destination owner. Keep foreign keys active. Disable only the two
account triggers that would recreate existing identities and double-count
signups. Keep the destination in maintenance mode.

```sh
psql -X --set=ON_ERROR_STOP=1 --single-transaction "${TARGET:?}" \
  -c 'DO $$ BEGIN
    IF EXISTS (SELECT FROM accounts)
       OR NOT EXISTS (SELECT FROM sync_deployment WHERE maintenance)
       OR (SELECT count(*) FROM _sqlx_migrations WHERE success) <> 11
    THEN RAISE EXCEPTION $msg$TARGET must be freshly initialized$msg$;
    END IF;
  END $$' \
  -c 'ALTER TABLE accounts DISABLE TRIGGER first_identity;
      ALTER TABLE accounts DISABLE TRIGGER account_signup;
      DELETE FROM telemetry_signup_total;' \
  -f "$transfer/data.sql" \
  -c 'ALTER TABLE public.accounts ENABLE TRIGGER first_identity;
      ALTER TABLE public.accounts ENABLE TRIGGER account_signup;'
```

## Verify before opening traffic

- Compare every copied table, sequence position, identity, group, task,
  list, share, revision, generation, receipt, tombstone and signup total.
  Check that all triggers work on subsequent writes. A failed import can
  advance sequences. Retry only with another empty destination.
- In development only, update the development provider issuer in both
  accounts and account_identities to `todini-local` before login.
  Keep third-party subjects and issuers intact.
- Run `sync resume` on the target, restart twice and follow
  [startup checks](README.md#startup). Verify fresh login, sharing,
  notifications and two-way sync before routing traffic. Do not reset
  generations during an exact, frozen transfer.
- Before new writes, roll back by restoring the old routes and starting
  the intact source. After new writes, stop both sites and reconcile
  edits before choosing either copy. Never serve both databases at once.
  Retire transfer files and old credentials under the backup policy.
