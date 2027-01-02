# Private cloud deployment

This is an **opt-in single-instance** private server. SQLite is the default;
PostgreSQL is optional. Neither private driver requires Cloudflare, Firebase,
or an external queue. It is not the hosted
cloud's Compose project. Keep the server behind a trusted VPN or narrow source
IP allowlist until the remaining public-service admission/rate-limit work and
physical phone acceptance are complete.

## Database driver selection

Both server modes use the same binary. Security policy is selected by
`ALERA_DEPLOYMENT_MODE=private|hosted`, independently of `DATABASE_DRIVER`.
Private mode supports SQLite and PostgreSQL; hosted mode supports PostgreSQL:

- `sqlite`: private single-instance server. Set either
  `ALERA_SQLITE_PATH=/var/lib/alera-cloud/private.sqlite` or
  `DATABASE_URL=sqlite:///var/lib/alera-cloud/private.sqlite`, not both.
  Initialize with `alera-cloud private init` before the first start.
- `postgres` (alias `postgresql`): in private mode set a dedicated, initially
  empty PostgreSQL database URL via `DATABASE_URL` or `DATABASE_URL_FILE`.
  Unset `ALERA_SQLITE_PATH` and run `alera-cloud private init`. All private
  operator commands are identical. Hosted mode uses its existing configuration.

Without an explicit deployment mode, legacy `private` commands and the
SQLite driver select private mode; the original no-argument entry point
defaults to hosted PostgreSQL. Private Compose sets both options explicitly.
An explicit unsupported mode/driver combination fails before reading
database credentials or opening storage; it never falls back to the other
mode. Hosted + SQLite is unsupported.
The private HTTP router, input parsing, no-store policy, admission and
WebSocket route declarations now depend on a typed backend interface,
not a concrete database. Both private adapters enforce the same pre-linked
OAuth, pending-device approval, key rotation, session revocation, and
single-use relay policy. PostgreSQL private data resides in a dedicated
`alera_private` schema. Initialization refuses occupied databases and the
hosted migrator refuses a private database. All private PostgreSQL writers
serialize on one guard row, while reads use consistent snapshots. Changing
the driver does not move, convert, or copy existing records. Back up before
database changes.

The configuration sync API now shares validation, wire response shapes,
revision comparison, retry fingerprints and quotas in one service. The
PostgreSQL and SQLite adapters own their native atomic transactions and
schema migrations. Access-token parsing, JWT claim and scope validation,
refresh credential hashing, rotation/revocation dispatch, session expiry
constants and token responses also share services. Each database adapter
enforces its live session and native transaction requirements. The hosted
adapter binds JWT client and authentication time to the persisted family.
The account read service builds the same account and device response from
session-checked native snapshots. Device identity registration and runtime
discovery share key validation, monotonic key-version checks and response
mapping. The PostgreSQL adapter serializes first registration and key
updates through the unique identity row. Private key rotation still clears
relay/MCP approval; private discovery still requires an approved phone and
an online relay socket, rather than the hosted last-seen window.
The relay grant service now shares path-safe runtime IDs, scope checks,
signing, expiry and response construction. Both adapters reload session
and device key versions after signing. Both private drivers retain a persisted
single-use grant ledger and WebSocket admission checks. Hosted PostgreSQL
retains its existing relay admission policy without the private ledger. Runtime IDs in both
modes are restricted to the private mode's existing path-safe alphabet.
Mobile pairing now shares canonical code generation, SHA-256 credential
hashing, device binding, validation and the five-minute lifetime. Both
adapters atomically consume the code, update the device and persist the
new session. PostgreSQL signs before taking database locks and checks
current account/runtime ownership. Hosted re-pairing policy is unchanged;
both private drivers additionally bind redemption to the live issuing session
and runtime key version and refuse revoked installations.
Local password credential creation and verification now share one service
and SQLite/PostgreSQL repositories. The new PostgreSQL migration stores
only independently salted password hashes; local login names are not
verified OAuth identities. The hosted router still exposes no local
password registration or sign-in endpoint. OAuth account selection is
also shared, with explicit private pre-linked-subject and hosted
verified-email policies. Neither database driver changes these policies
automatically.
Hosted and private deployment policies remain distinct even when both use
PostgreSQL. Private PostgreSQL does not enable hosted signup, push or
runtime transfer. The default Compose project continues to use SQLite.
For a dedicated PostgreSQL instance, add the optional Compose override:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml \\
  -f docker-compose.private.postgres.yml run --rm --no-deps cloud private init
docker compose --env-file .env.private -f docker-compose.private.yml \\
  -f docker-compose.private.postgres.yml up -d
```

Before running these commands, put the dedicated PostgreSQL connection URL
in `private-secrets/postgres-url` with the same restrictive ownership and
permissions as the signing seed. Configure a reachable database with TLS
where needed; the override does not start a PostgreSQL server. Provision an
account before serving. The existing SQLite volume is mounted read-only in
this mode and is not migrated. Private PostgreSQL is single-instance, not
horizontal scaling or an automatic SQLite-to-PostgreSQL conversion.

## Offline database migration

The private CLI supports both migration directions. This is an explicit
maintenance operation, not a live replication or automatic driver switch.
Stop both servers and all other writers first, back up both databases
(including SQLite WAL when applicable), and initialize a new, empty
destination using the same cloud binary. Keep the original backup offline
after cutover; do not run both databases as the same authority.

SQLite to PostgreSQL, with the destination configured as private PostgreSQL:

```sh
alera-cloud private migrate-from-sqlite /path/to/source.sqlite dry-run
alera-cloud private migrate-from-sqlite /path/to/source.sqlite confirm-offline
```

PostgreSQL to SQLite, with the destination configured as private SQLite
and the source URL provided through `ALERA_MIGRATION_SOURCE_POSTGRES_URL_FILE`
(or `ALERA_MIGRATION_SOURCE_POSTGRES_URL`):

```sh
alera-cloud private migrate-from-postgres dry-run
alera-cloud private migrate-from-postgres confirm-offline
```

Dry-run performs the same copies and read-back checks in a destination
transaction, then rolls back. Both directions require the exact current
private migration history and reject nonempty destinations. The source
is read through a consistent read-only snapshot. Each batch is copied
using typed, bound SQL parameters and compared to the destination rows
before commit; any failure rolls back the entire copy. The JSON report
contains counts only, not emails, settings, credential hashes or keys.

Persistent data copied: account IDs and revocations, pre-linked OAuth
identities, salted password hashes, device keys and approval/revocation
state, configuration revisions and rate-limit windows. No auth transactions,
refresh families/tokens, enrollment codes or issued/used relay grant
records are copied. **Every client must sign in again after cutover.**
An old bearer token cannot authenticate on the new database because its
session family is absent. Preserve the configured server origin and signing
seed separately. A return to the old database requires a fresh, controlled
migration into an empty database if newer writes must be preserved; do not
treat the old database as a synchronized fallback.


## Layout

- `cloud`: Rust private API, UID/GID 65532, read-only root filesystem, SQLite
  and WAL in the named `private-db` volume. The API listens only at
  `127.0.0.1:6769` **inside** its network namespace.
- `proxy`: Caddy, the same network namespace, UID/GID 65532, no Linux
  capabilities, admin API disabled. In the default configuration it listens
  at :8080, published only on host 127.0.0.1:16769. It forwards the private API
  and upgrades WebSockets; no remote admin endpoint is added, and `/mcp`
  answers 404 unless external authorization is turned on.
- The proxy does not mount SQLite or secret files. Certificate/config
  directories have separate named volumes. Only the Rust container mounts
  `private-secrets/`, read-only.
- The four non-secret Caddy files are baked into the proxy image with
  fixed mode `0444`, not bind-mounted from the host. A source archive
  extracted under `umask 077` remains usable by UID 65532. Rebuild the
  proxy image after changing configuration; never add secrets to these files.

Use a current Linux Docker Engine (28+ for localhost port publication
isolation) and Compose v2.24.4+. Do not use an untrusted shared Docker network;
Docker administrators can inspect or alter containers, mounted secrets,
and volumes. Keep this directory on local storage, not a live SQLite file
on a network or sync drive. The images use upstream Rust/Debian and Caddy
base tags; pin reviewed image digests when promoting to production.

## Prepare the server (first install)

Run from `cloud/`. Copy the example configuration, replace the domain
with a DNS hostname you control (no scheme, path, or port), and configure
either create a local password account (below), or configure at least one
OAuth client ID and matching secret-file path.

```sh
cp .env.private.example .env.private
chmod 600 .env.private
mkdir -m 700 private-secrets
```

Generate a 32-byte random signing seed exactly once. Do not replace the seed
on every restart; it is the private Ed25519 signing key. This command fails
if the file already exists rather than truncating it.

```sh
(
  umask 077
  set -C
  openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\r\n' > private-secrets/signing-seed
)
```

Use a local protected editor to create `private-secrets/google-client-secret`
or `private-secrets/github-client-secret` with the provider's secret, on one
line, and set the corresponding `ALERA_*_CLIENT_SECRET_FILE` in .env.private
to `/run/secrets/alera/google-client-secret` or
`/run/secrets/alera/github-client-secret`. Leave both settings empty for an
unused provider. Do not put signing seeds, OAuth secrets or SQLite backups
in Git, image build contexts or shell command arguments.

On ordinary Linux Docker (no UID remapping), the files must be readable only
by the container's UID. For rootless/user-namespace remapping use the mapped
host UID/GID instead. If a deployment uses a different ownership mapping,
verify access with the nonroot container rather than opening the files to all
users.

```sh
sudo chown -R 65532:65532 private-secrets
sudo chmod 700 private-secrets
sudo chmod 600 private-secrets/*
```

### Local accounts (no OAuth required)

Initialize the SQLite DB first, then create a local account using the
operator-only CLI. Send a password of at least 12 characters (prefer a
random password or long passphrase) through stdin; never place it in the
command arguments, shell history or environment. For Bash:

```sh
read -r -s -p 'Local account password: ' password; printf '\\n'
printf '%s\\n' "$password" | docker compose --env-file .env.private -f docker-compose.private.yml run --rm --no-deps -T cloud private local-account-add owner@example.com
unset password
```

The email is a case-insensitive local login, not a verified OAuth identity.
Local accounts use independent random salts and PBKDF2-HMAC-SHA256 (600,000
iterations); only salt and hash are stored. The server may start with no
OAuth providers once a local account exists. Local sign-in uses
`POST /v1/auth/local/login` with `login`, `password`, `clientId`,
`clientKind` and `deviceName`, returning the existing token envelope.
Device approval and Relay authorization remain separate. Clients must
explicitly support local sign-in before use; keep the VPN/source restriction.

### OAuth accounts (optional)

The provider must support the existing exact HTTP loopback callback/PKCE
flow. Google desktop clients and GitHub OAuth application setup have
provider-specific callback requirements; confirm the actual desktop and
phone browser sign-in before exposing the service. The private server does
not auto-create accounts from any verified email. Pre-link the immutable
provider subject after verifying ownership.

### External authorization (optional)

Lets an external application such as ChatGPT be authorized to reach one of your computers. It is off by default; without it the OAuth paths answer 404 and nothing else changes.

1. Set `ALERA_EXTERNAL_OAUTH=enabled` in `.env.private` and start the service again. The public origin must be HTTPS.
2. Register the application with the exact redirect URI it shows. The secret is printed once: `alera-cloud private oauth-client-add "ChatGPT" "https://chatgpt.com/connector_platform_oauth_redirect"`. Web Admin has the same under its external applications page. Update a Web Admin gateway to the new `Caddyfile.admin`.
3. Give the computer `read` or `full` access (`device-policy`). Consent cannot raise it, and gives writing only when the application asked for it. With `read`, or a read only consent, the application still sees the task and the files of shared projects, takes work and reports to the lead; only changing and committing files needs `full` and a consent that writes.
4. Enter the client ID and secret in the application, with `https://<host>/mcp` as the server URL. Its authorization server is discovered from there.

An existing reverse proxy in front of Alera (Option A) must pass `/mcp` bodies up to 256 KiB and wait at least 45 seconds for its answer. Rebuild the proxy image of the standalone gateway, and update a Web Admin gateway, because the route and its limits are in the Caddy files.

Local accounts sign in with their password. To also offer Google or GitHub, create a separate OAuth application at the provider with the redirect URI `https://<host>/oauth/callback` and set `ALERA_EXTERNAL_OAUTH_GOOGLE_CLIENT_ID` with `..._CLIENT_SECRET_FILE`, or the `GITHUB` pair. Only identities already linked to an account can sign in.

The owner revokes a grant on the consent page (start the connection again to reach it), the operator with `oauth-grant-list <account>` and `oauth-grant-revoke <grant>`, and `oauth-client-revoke <client>` ends an application with all its grants. A password reset ends the account's grants. A restore deletes all grants, but keeps the registered applications as they were in the backup: revoke again any that was revoked after it.

SQLite migration `0010` and private PostgreSQL migration `0004` only add the `external_oauth_*` tables. Back up before upgrading: an older binary refuses the newer schema.

## Option A — existing HTTPS reverse proxy (recommended)

The base Compose file does not publish port 6769, 80 or 443. It publishes
only the local Caddy hop. It is suitable when Caddy already runs on the host,
or when an existing trusted containerized reverse proxy joins this
dedicated network. Use the explicit file and environment on every command:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml config -q
docker compose --env-file .env.private -f docker-compose.private.yml build
# First install only: refuses an existing database.
docker compose --env-file .env.private -f docker-compose.private.yml run --rm --no-deps cloud private init
docker compose --env-file .env.private -f docker-compose.private.yml up -d --wait
curl --fail http://127.0.0.1:16769/health
```

Expected JSON: `{"status":"ok","storage":"sqlite"}`. The healthcheck checks
that the initialized API is listening; it is not an ongoing DB write test.

In the existing Caddy configuration, add a site matching the exact configured
domain. Replace the example CIDRs with your actual trusted client addresses,
and the upstream port if changed. This example assumes Caddy directly sees
the client IP, e.g. VPN. If there is another proxy, validate its trusted
proxy configuration separately; do not trust arbitrary forwarding headers.

```caddyfile
alera.example.com {
    @trusted remote_ip 10.8.0.0/24 127.0.0.1/32
    handle @trusted {
        reverse_proxy 127.0.0.1:16769
    }
    handle {
        respond 403
    }
}
```

Caddy terminates HTTPS and proxies WebSocket upgrades without manual
Upgrade headers. If Caddy is in a different container, its 127.0.0.1 is
not the Docker host. Prefer joining the isolated Compose network as a
trusted reverse proxy and using `cloud:8080` as upstream; never publish the
Rust API port or change its loopback bind. Inspect the actual network name
before connecting an existing proxy. Enforce the same access policy on the
external HTTPS listener; the internal HTTP hop cannot infer original
client identity. Do not enable request credential logging.

## Option B — standalone HTTPS gateway

Use only if the server is not already serving those addresses/ports with
another proxy. Set `ALERA_PRIVATE_LISTEN_IP` to the intended host IPv4 bind
address and `ALERA_PRIVATE_ALLOWED_CIDRS` to a narrow space-separated list of
trusted client CIDRs. The example binds loopback and permits only loopback
peers; this is deliberately not Internet-ready. Public ACME issuance needs
the configured domain to reach the intended HTTP/HTTPS listener or a
separately configured certificate strategy. The allowlist restricts API
requests over HTTPS, not ACME certificate validation. The remote IP seen
through Docker forwarding can differ on Desktop, userland proxy or
hairpin paths: test from a permitted and a non-permitted source before use.

Use both Compose files for this mode. The override replaces the base
publication with port 80 -> 8080 and 443 -> 8443, rather than adding a
plaintext API port. HTTPS uses Caddy's automatic certificate management.
No HTTP/3 port is opened.

```sh
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private.https.yml config -q
# Use the same -f flags for build, first-time init, up, ps and stop.
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private.https.yml up -d --wait
```

When switching modes, stop the previous mode first and recreate both
containers with `up -d --force-recreate --wait` using the selected files.
Caddy shares the Cloud network namespace; recreate both after a Cloud
container replacement, rather than assuming a manually restarted sidecar
has moved namespaces. A healthy HTTP probe does not prove that the external
TLS certificate or client source allowlist is correct. Check them separately.

## Browser client (optional)

The proxy can serve the web app of `web_app/` from the same origin as the API, behind the same source allowlist. It is off by default: without the overlay below, every path outside the API is a 404. Read "Security limits" in `web_app/readme.md` first. The page needs HTTPS in the browser, which both options above provide, and Chrome 133, Firefox 130, Safari 17 or later.

Build the app on a machine with Flutter, from the same revision as the server image, and copy the contents of `build/web` to `private-web/` beside the Compose files. The files hold no secrets and must be readable by UID 65532. Set `version` to the version you deploy. The script passes the parameters that Settings shows as Version and that let an open page notice a newer build, builds the WebAssembly and the JavaScript version, and fails when one of them or the build time in `version.json` is missing; "Build for a server" in `web_app/readme.md` explains them and has the commands without the script. Node is needed for it.

```sh
version=1.33.0
node ../web_app/tool/build_web.mjs "$version"
mkdir -p private-web
cp -R ../web_app/build/web/. private-web/
node ../web_app/tool/build_web.mjs --check private-web
chmod -R a+rX private-web
```

Add `-f docker-compose.private.web.yml` as the last file on every command, after the HTTPS or forwarded overlay if you use one:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private.web.yml build
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private.web.yml up -d --wait
```

Rebuild the proxy image when you update an older installation, because the routes and headers are baked into it. Open the configured HTTPS address, sign in with a local account, and approve the browser in the Alera desktop app of the same account, as described below.

To update the app, copy a new build, made and checked as above, over `private-web/`. Open pages notice it and offer to reload, or reload by themselves while in the background; see "Updates" in `web_app/readme.md`. Browsers revalidate every file, so no cache needs clearing. Remove the overlay and recreate the proxy to turn the browser client off.

With Option A the existing proxy must forward every path, not only `/v1`, must not replace the `Content-Security-Policy` header, and must not log `Sec-WebSocket-Protocol`, which carries a browser's single-use relay grant. Set `Strict-Transport-Security` there; only the Option B gateway sends it itself. A browser then refuses plain HTTP for that hostname for one year.

After changing a Caddy file or a server route, run `node web_app/tool/check_gateway.mjs <caddy>` from the repository root. It needs only Node and a Caddy binary, and checks all three configurations, that every API route is forwarded, and the page headers.

## Account / device approval

The account owner approves devices in the desktop app, under Settings / Account / Devices. The first desktop that registers its key for an account is approved automatically, as long as the account has no other approved device and no other desktop with a key. After that, every new desktop, browser and phone waits until an approved desktop approves it. A desktop that was turned off, or that has a new key, is never approved automatically. Browsers can list, rename, turn off and remove devices, but not approve them.

Whoever signs in first with an account password therefore owns the first desktop. Sign in on your own desktop right after creating an account.

Signing out of a desktop changes its key, so it needs approval from another approved desktop afterwards. When there is none, use Reset Device Approvals in Web Admin: it forgets the keys and approvals of every device of the account, and the next desktop that connects is the first one again. The command line below stays available for the operator and is the only way to set an MCP policy.

The following examples use Option A; include the HTTPS override consistently
for Option B. All administration is local Docker CLI. Use the actual immutable
provider subject, not a display name. Never approve an unverified device.

```sh
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private account-add owner@example.com github PROVIDER_SUBJECT
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private accounts
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private devices ACCOUNT_UUID
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private device-policy ACCOUNT_UUID runtime RUNTIME_ID relay
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private device-policy ACCOUNT_UUID mobile MOBILE_ID relay
```

1. Desktop Settings / Account / Private Cloud: enter the HTTPS domain,
   restart the Runtime Host, explicitly enable, then sign in.
2. The first Runtime of the account connects without a review. Approve
   another one from the first, after comparing the key fingerprint.
3. Mobile Accounts / Cloud Server: set the same HTTPS origin and restart
   the app. Sign in or redeem the direct-pairing enrollment. Approve the
   phone in the desktop app, then refresh discovery.
4. Confirm actual encrypted mobile connection, disconnection and renewal.
   The previous loopback integration runner exercises those paths but not
   this Docker or real OAuth environment.

Use `device-policy ... off` to disable access without permanent revocation,
or `device-revoke` to revoke the existing device identity. Choose the
MCP policy read or full only for a computer that external agents may reach.

A device that is not approved cannot use configuration sync either. After updating an older server, approve the desktops and phones that should keep synchronizing.

### Proof of the relay key

A password is enough to sign in under any device ID, so a computer also proves that it holds its approved relay key. Before it asks for a relay grant, the Host requests a challenge from `POST /v1/relay/grants/challenge` and answers it. A challenge works once, lasts one minute and belongs to one login, computer and key.

A computer with `read` or `full` access gets no grant, no relay connection and no approved-device access (configuration, device list, other Hosts) without that proof, so update Alera on it before you update the server. A wrong proof is always refused. A computer without that access may still leave the proof out, so that Alera 1.36 keeps connecting. Until the proof is required from every computer, someone with the password and such a computer's ID can take its relay connection away and read or publish the synchronized configuration as it. Calls of external applications never reach such a computer, and approving or removing devices already needs a key. Phones and browsers are not covered.

The server remembers in memory which logins proved their key. After a restart, configuration requests of a computer with `read` or `full` access are refused until its Host has renewed its relay connection.

## Account administrators

An administrator is a signed-in account that may list the accounts of this server, make other accounts administrators or take that away, and remove accounts, without the operator key. No account is one until the operator says so, also after an upgrade. Name the first one on the server, or with the form of the account in Web Admin:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private accounts
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private account-admin ACCOUNT_UUID on
```

Use the same `-f` files as for the running service. After signing in on an approved device, the administrator finds **Account Management** in the browser client (the button above the computers), in the account settings of both desktop apps, and in the menu of the account on the phone.

- Each request asks the database again, so taking the role away or removing the account has effect at once.
- A change asks for the password again. An account that signs in with Google or GitHub only has to have signed in within the last ten minutes.
- Nobody removes their own account, and the last administrator can be neither removed nor changed, also by the operator commands.
- Removing an account revokes it and its devices for good. Its email cannot be used for a new local account.
- An administrator sees the email, dates, device names and the number of saved configuration versions, never what an account holds. External applications (`/mcp`, OAuth) cannot reach these requests.
- Changes are written to `account_admin_audit`.

## Local operator console

### Optional Web Admin (RWD / PWA)

The separate, opt-in `alera-cloud private web-admin` command serves a responsive
operator console with an installable PWA manifest, PNG icons and a network-only
service worker. It uses the existing private operator repository and does not
mount administration routes on the public Relay listener. It is not started by
`private serve`. Use the same binary, database, and diagnostic configuration as
the Relay service. Start the two processes under trusted operator supervision.

Web Admin includes live status, account management, turning off and revoking
devices, resetting an account's device approvals, history and alerts, database preflight, backup/restore controls,
server settings, and an operation audit trail. Status/history refresh every ten
seconds while visible. Local account creation and password reset use the same
private password service as the CLI. Reset revokes existing login families in
the same transaction. Account/device revocation is irreversible; password reset
does not change an external OAuth provider password. All clients must keep their
device enrollment and approval requirements.

#### Persistent management state and server settings

Provision a private local directory (0700 on Unix; restricted operator ACL on
Windows) and set `ALERA_WEB_ADMIN_STATE_DIR` to its absolute path in both Relay
and Web Admin. Do not place it on an untrusted share, sync directory, or public
web root. The processes must refer to the same private database. Web Admin
holds an exclusive owner lock; only one writer may use the directory. Without
this setting, audit is in-memory only, and persistent settings and manual backup
actions are unavailable.

The settings page validates and atomically stores a revisioned numeric-only
configuration in `settings.json`. Only the displayed allowlist can be changed.
Configured values override environment defaults when each private process starts.
An outdated revision or invalid bounds are rejected. Restart both processes
under local operator supervision; the web page does not issue OS commands or
restart services. The startup values shown in the UI belong to Web Admin, not an
independent readback of the running Relay. Use the same environment in both.
The allowlist covers TCP and Relay socket capacity, WebSocket idle limit,
access-token lifetime (60–900 seconds), history and alert thresholds, and SQLite
backup enable/interval/retention limits. Relay grants and refresh-token lifetime
policies are unchanged. A shortened access-token lifetime can invalidate older
longer-lived access tokens. Enabling scheduled backups requires an existing
`ALERA_SQLITE_BACKUP_DIR`; enabling retained history requires
`ALERA_PRIVATE_DIAGNOSTICS_DIR`.

When the same protected diagnostics directory and management state are configured
in both processes, the device page shows the most recent actual Relay socket
observation. A separate protected file contains only hashed device identity
references, never keys, payloads or grant credentials. It is scoped to the live
diagnostic instance, is not included in history, and is treated as unavailable
after a stop, mismatch or stale observation. Login-family counts are displayed
separately; they are not evidence of an active socket.

#### Manual backups, restore candidates and audit

With SQLite and persistent management state configured, the backup page can
create a verified online SQLite snapshot, verify a completed manual/scheduled
snapshot, and restore it to a **new** candidate file. Snapshots are selected by
server-generated identifiers; arbitrary browser-supplied paths are rejected.
Manual snapshots are kept in `manual-backups/`, separate from scheduled
retention. The manual snapshot and restore candidate counts are bounded to 64
each. Monitor free space and archive unneeded files locally. Scheduled retention
only prunes its own verified snapshots. Restored candidates are stored under
`restore-candidates/restore-<candidateId>.sqlite`, with sessions/grants removed
and device approvals disabled. The original live database remains unchanged.
For actual cutover, stop Relay and Web Admin and all other writers, back up the
current database, and point both services to the verified candidate using the
normal deployment configuration. Restart and reauthenticate/reapprove devices.
Do not blindly revert if the new database has accepted additional writes.

The security page reads the latest 500 audit events. Persistent mode appends
attempts and results to `audit.jsonl`, with operation type, time, event ID,
account UUID where available, and HTTP result. It never logs request bodies,
passwords, cookies, tokens, keys or connection URLs. An attempt without a result
is an unknown outcome, not proof of failure. A 16 MiB file limit prevents
unbounded growth; stop Web Admin and archive the file locally before the limit
is reached. If a mutation's initial audit record cannot be persisted, that
mutation is refused. Logout is always permitted. Rate-limited login attempts
are not appended to the audit file. Do not treat this as tamper-proof external
compliance storage; keep OS-level access restricted and archive separately.

#### Isolated real-browser acceptance

Build the private Cloud executable and install the test-only Python packages
`playwright` (with Chromium available) and `websocket-client` on the development
host. From the repository root, run:

```sh
python tool/testing/private_web_admin_smoke.py /path/to/alera-cloud
python tool/testing/private_web_admin_smoke.py /path/to/alera-cloud --postgres-container
```

The first command starts both binaries on random loopback ports with a temporary
SQLite database and generated fixture credentials. It checks seven responsive
views at 1280, 768, 390 and 360 pixels, actual mobile-width account/settings/
backup actions, settings after restarting the services, live socket presence,
persistent audit and PWA offline behavior. The second command requires a local
WSLC or Docker engine with the cached `postgres:17-alpine` image and creates a
disposable PostgreSQL container bound to loopback. It checks the PostgreSQL
management path and isolated cross-driver migration. These are development
acceptance tests; they do not install the PWA on physical phones or validate a
production HTTPS reverse proxy. No existing deployment is used.

Create a separate high-entropy operator key (64 hexadecimal characters generated
from 32 cryptographically random bytes). Keep the file outside Git and readable
only by the operator account. For example, on Unix, in a private directory:

```sh
umask 077
set -C
openssl rand -hex 32 > web-admin.key
export ALERA_WEB_ADMIN_KEY_FILE="$PWD/web-admin.key"
export ALERA_WEB_ADMIN_BIND=127.0.0.1:6770
export ALERA_WEB_ADMIN_ORIGIN=http://127.0.0.1:6770
alera-cloud private web-admin
```

Open `http://127.0.0.1:6770/` on the server and enter the key locally. On Windows,
use an equivalent cryptographically random file with a restricted ACL. Never put
the key in a URL, environment value, command argument, shell transcript, or
repository. There is no default key. Stop/restart the Web Admin process to rotate
the key and invalidate every session.

For phone access and PWA installation, configure a **separate** HTTPS management
origin (e.g. `https://admin.example.test`) and set
`ALERA_WEB_ADMIN_ORIGIN` to that exact origin. The listener always binds to
loopback. Use a trusted reverse proxy that preserves Host and terminates HTTPS,
restrict access at the proxy/firewall to the management network or VPN, and never
mount the management origin under the public Relay origin or proxy public traffic
to it. A minimal Caddy site on the same host is:

```caddyfile
admin.example.test {
    reverse_proxy 127.0.0.1:6770
}
```

The example requires a real hostname/certificate and separate network access
controls before remote use. Do not open the listener on a public interface. The
existing Compose service does not automatically start Web Admin. To deploy it
as separate containers with a dedicated TLS gateway, use the optional overlay
described below.

#### Optional Docker Compose Web Admin gateway

The overlay `docker-compose.private.admin.yml` starts two additional services,
`web-admin` (the same private Cloud image, separate command) and `admin-proxy`
(the same Caddy image, separate TLS listener). Both share the Relay network
namespace but have independent secret mounts. The existing public proxy keeps
its Relay API allowlist; it cannot forward management routes. The management
proxy only forwards reviewed management routes to loopback port 6770. Neither
Rust listener is published. By default only the host loopback HTTPS port 18443
is published for management. Use Docker Engine 28+ and Compose v2.24.4+.

From `cloud/`, prepare separate directories on local storage. On ordinary Linux
Docker without UID remapping, the service UID is 65532; adjust mapped UID/GID
for other engines. Do not reuse or reset an existing directory or key.

```sh
sudo install -d -m 0700 -o 65532 -g 65532 \
  private-admin-state private-admin-secrets private-admin-tls \
  private-diagnostics private-backups
# Create a NEW operator key only if it does not already exist.
sudo -u '#65532' sh -c 'umask 077; set -C; openssl rand -hex 32 > private-admin-secrets/operator-key'
```

Provision a certificate chain at `private-admin-tls/cert.pem` and matching key
at `private-admin-tls/key.pem`, readable only by the admin proxy's UID. The
certificate must cover the separate management DNS hostname and be trusted by
the client devices. Mount the certificate and key only into the management
proxy. Set `ALERA_WEB_ADMIN_DOMAIN` (hostname without scheme/port) and
`ALERA_WEB_ADMIN_HTTPS_PORT` (default 18443; choose a non-standard high port)
in `.env.private`. Do not use the public Relay hostname. These files, all
management state and local database files are excluded from Git and Docker
build contexts. Rotate certificates by replacing the protected files and
recreating the admin proxy; rotate the operator key by restarting Web Admin.

Initialize the private database first using the existing instructions, and
provision an initial local account (or configure a supported OAuth provider)
before starting Relay. The management overlay does not bypass this startup
authentication prerequisite. Build
both images and opt in explicitly:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml \
  -f docker-compose.private.admin.yml build cloud proxy
docker compose --env-file .env.private -f docker-compose.private.yml \
  -f docker-compose.private.admin.yml up -d
```

Open `https://<management-hostname>:18443/` (use the selected port). For local
access, resolve the hostname to 127.0.0.1 on the management host. For remote
access, use an authorized VPN/SSH tunnel or a separately restricted VPN-bound
reverse proxy that preserves the original Host and Origin, validates the
upstream TLS certificate and uses the exact configured external origin. Never
publish port 6770, forward the management paths on the public Relay origin,
disable TLS verification, or attach the shared network namespace to an untrusted
network. The loopback publishing restriction alone is not a replacement for
host/network access controls. The trusted hostname/port must be reachable by
the phone for Add to Home Screen. A locally generated QA certificate is not a
production certificate.

For standalone public Relay HTTPS or the forwarded-source mode, add the
corresponding existing proxy overlay **before** `private.admin.yml`; the
standalone overlay replaces the base ports, then the admin overlay appends its
loopback publication. The admin overlay already configures diagnostics and
SQLite backup directories and settings, so the separate diagnostics/backup
overlays are unnecessary. For PostgreSQL, apply both existing driver and new
admin driver overlays in this order:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml \
  -f docker-compose.private.postgres.yml -f docker-compose.private.admin.yml \
  -f docker-compose.private.admin.postgres.yml up -d --build
```

PostgreSQL remains an externally provisioned private database, and SQLite
backup actions are disabled. Only its connection URL file is additionally
mounted into Web Admin; the Relay signing seed is not. Shared settings are
read-only to Relay and writable to Web Admin. The diagnostics and scheduled
backup directories are writable to Relay and read-only to Web Admin. Restart
the two services together (and recreate their dependent proxies when replacing
the network namespace) after saving settings. Database cutover still requires
the offline procedure. No Docker socket, host shell or arbitrary filesystem
access is mounted into Web Admin.

To opt in to migration preflight, supply the container absolute path of an
operator-provisioned target. In SQLite mode set
`ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE` to a protected target connection
file under `/run/secrets/alera-admin/`. In PostgreSQL mode set
`ALERA_WEB_ADMIN_TARGET_SQLITE_PATH` to a distinct initialized empty SQLite
database in a protected writable directory, for example
`/var/lib/alera-admin/empty-target.sqlite`. Read-only SQLite connections may
still need WAL shared-memory sidecars; do not place the alternate target in
the old read-only SQLite volume. Never point at an occupied database.

#### Cooperative offline maintenance fence

Opt in with `ALERA_PRIVATE_MAINTENANCE_FENCE=1` for all participating private
Relay, Web Admin and CLI processes, using the same local filesystem directory
`ALERA_WEB_ADMIN_STATE_DIR` and the same lock inode. Stop older processes before
enabling this feature. Run `alera-cloud private maintenance-init` once from an
operator process with writable access to that directory. For Compose, use the
explicit one-shot `maintenance` service (defined by the Web Admin overlay),
not `web-admin`, whose network namespace depends on the running Cloud service.
Use the same complete `--env-file` and `-f` selection as your deployment:

```sh
# SQLite example; append the selected HTTPS/PostgreSQL/backup overlays as needed.
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private.admin.yml run --rm --no-deps maintenance private maintenance-init
```

The helper is an opt-in Compose profile, uses the exact Web Admin image,
database configuration and input mounts, and has writable protected state.
It publishes no ports, starts no dependencies, uses its own normal project
network and exits after the explicit CLI command. Keep the helper on the same
database-reachable network if customizing the deployment. It does not require
the Cloud or Web Admin container to exist or be running.
This creates `maintenance.lock` without replacing an existing inode. Relay only
needs read access to the lock. Missing or invalid lock state prevents participating
processes from opening the database. Do not remove, replace, copy over or
synchronize the lock file.

Servers and ordinary database CLI operations take shared OS file locks. Both
directions of offline migration (including dry-run) and offline SQLite restore
require the exclusive lock before opening databases. A cooperating server still
running means the offline command fails without writing its target. An exclusive
operation also prevents a cooperating server from restarting mid-operation.
`private maintenance-status` reports whether an exclusive lock could be acquired
at that instant, not a reservation. The Web Admin database page shows whether
the fence is enabled.

This is a cooperative safeguard, not a distributed lock or proof that every
external SQL client, old binary, or separate deployment is offline. Stop all
other writers, back up both sides, and follow the existing offline confirmation
workflow. Use only a local filesystem with working interprocess file locking;
do not use an untrusted or synchronized share. The feature defaults to off for
backward compatibility. Automatic process shutdown/restart and driver cutover
are not performed by the Web Admin listener.

#### Durable offline maintenance jobs

With the cooperative fence initialized and enabled, the Database page allows
one current offline job to be queued. Migration requests must pass a fresh
read-only preflight, and restoration requests select a completed backup by
its server-issued ID. Requests and cancellation are authenticated and audited.
The queue records the current job ID, source/target drivers, configuration
binding, timestamps, stage and sanitized report in the protected state
directory. It does not accept a database URL, path or shell command from the
browser. The current terminal job can be replaced only by an explicitly
confirmed new request acknowledging its ID. Before replacement the prior
terminal job is atomically archived under `maintenance-history/<uuid>.json`.
The Database page and `private maintenance-job-status` display up to 128
immutable completed, cancelled or reviewed records. No history is discarded
automatically: when the limit is reached, archive records offline before
submitting another job. A crash between archive and replacement is idempotent.

Before execution, stop both services and all other database writers, confirm
the configured source and distinct empty destination, back up both databases
and deployment settings (independent operator backup confirmation remains
required even when scheduled backups are configured), and use
the same environment and mounted paths as Web Admin:

```sh
alera-cloud private maintenance-job-status
alera-cloud private maintenance-run <job-uuid> confirm-offline-backed-up
```

For separate Compose services, stop the gateways, Web Admin and Cloud first
(do not remove volumes). With the same full Compose file selection, run
`docker compose ... run --rm --no-deps maintenance private maintenance-status`,
`docker compose ... run --rm --no-deps maintenance private maintenance-job-status`,
and the explicitly confirmed `private maintenance-run` or `private maintenance-review`
command. Never start the live services merely to access an offline executor.

The runner takes the exclusive maintenance fence and a single-job lock before
opening databases, validates the stored configuration binding and persists
progress before each phase. SQLite sources receive a verified additional
snapshot under `maintenance-output/source-<job-uuid>.sqlite`. A restore writes
only a new verified `maintenance-output/restore-<job-uuid>.sqlite`; migration
performs the transactional dry-run and then the real migration. No active
database path, deployment configuration, or service process is switched by
this command. Keep the source offline until a separately verified cutover;
the `prepared` state means data is ready, not that a cutover succeeded. If the
old source is reopened for writes, reconcile the difference before cutover.
While the management service is stopped, check persisted progress with
`maintenance-job-status`; after restart the authenticated web page shows it.

Failures and interrupted nonterminal stages require offline inspection of the
original and destination. Never assume rollback after a crash near commit.
After an operator has independently reviewed the actual databases and resolved
any ambiguous outcome, acknowledge the job without replaying its operation:

```sh
alera-cloud private maintenance-review <job-uuid> confirm-reviewed
```

Only queued jobs may run or be cancelled. Review does not delete, repair or
rollback any database; it permits a new explicit request. The runner does not
automatically resume jobs or supervise Docker/systemd, and never accesses a
Docker socket. This is a supervised offline workflow, not live database
switching. Archive maintenance outputs locally; the output directory is
bounded and no automatic pruning is performed.

#### Optional native service supervisor

On a native host, after initializing the cooperative maintenance fence, stop
the existing private Relay and Web Admin processes and launch both under one
foreground supervisor instead of starting `serve` and `web-admin` separately:

```sh
alera-cloud private supervise
alera-cloud private supervisor-status
```

The supervisor only starts the same executable with the fixed `private serve`
and `private web-admin` commands, using the operator-provisioned environment.
It checks both distinct loopback listeners before starting, verifies HTTP
readiness, retains a single-instance lock and periodically writes a protected
generation-scoped heartbeat. The children gracefully stop when that heartbeat
expires or their supervisor enters a stopping phase. A failed child exit or
shutdown timeout prevents offline work. The parent never discovers or kills
unrelated processes. Native host users must restrict access to the shared
state and credentials; native process environment filtering is not an OS
security boundary equivalent to isolated container mounts.

An authenticated administrator can request a restart from the Database page
using the `RESTART` confirmation. It interrupts Relay connections and clears
in-memory Web Admin sessions. Both children must stop before a new generation
starts; the new processes reload saved settings and pass readiness checks.
The operator can also request the same fixed action locally:

```sh
alera-cloud private supervisor-restart <generation-uuid> confirm-restart
```

To authorize a queued migration or restore, first independently verify all
necessary backups and stop external writers, then use:

```sh
alera-cloud private supervisor-maintain <generation-uuid> <job-uuid> confirm-offline-backed-up
```

The supervisor gracefully stops both children and verifies the cooperative
offline fence before running that specific queued job. It exits in `held`
state after successful preparation; it deliberately does **not** restart the
old source or automatically switch the database. Review both databases and
the new deployment configuration before acknowledging that offline state:

```sh
alera-cloud private supervisor-acknowledge <generation-uuid> confirm-reviewed
# After explicitly configuring the selected database, start again.
alera-cloud private supervise
```

Acknowledgement does not delete, rollback, select or repair a database. It is
the local operator's explicit confirmation that the previous outcome was
reviewed and the next deployment is safe. Interrupted or ambiguous maintenance
jobs also need the separate `maintenance-review` workflow. Pending requests
are generation-bound; stale or duplicate requests cannot be replayed. A stale
supervisor record after a crash requires offline acknowledgement. While a
supervisor is stopped, inspect state using the CLI, not the web listener.
When selecting a different database, provision a new protected diagnostics
directory (and, for SQLite, a new scheduled-backup directory), preserving the
old directories for review. Diagnostics intentionally reject an unrelated
database configuration rather than mixing observations across deployments.

This opt-in supervisor is for a native single-host installation; the separate
Docker Compose services continue to use their existing external deployment
manager. Do not put `supervise` under an automatic restart policy that ignores
the held/review state. External database writers are outside the fence.

#### Explicit native automatic cutover

Instead of `supervisor-maintain` (which prepares data and holds both services
offline), the local operator can authorize the entire switch for the current
queued job, after independently verifying both backups and excluding other
writers:

```sh
alera-cloud private supervisor-switch <generation-uuid> <job-uuid> confirm-cutover-backed-up
```

The same exclusive fence covers copying, checking target inventory and
publishing `supervisor-active.json`. The record contains only a SQLite file
locator or a protected PostgreSQL URL-file path and a password-independent
locator digest, never a connection URL or credential. The target PostgreSQL
URL must use explicit host/database and supported TLS options; use the manual
workflow for complex connection options. Each activation receives a distinct
protected diagnostics directory and, for SQLite, a scheduled-backup directory.
The previous database, diagnostics and backup directories remain intact.

The supervisor starts a fresh generation using the durable locator rather
than the original shell's database variables. It checks the Relay health and
an authenticated Web Admin database status before reporting readiness. A
normal restart or a later fresh `supervise` process also uses the persisted
locator. For other direct private CLI operations, explicitly use the active
driver and database configuration; stale database environment values are
rejected. For an alternate empty database, initialize it in a separate
operator environment before provisioning it as the migration target. Do not
delete the active profile to bypass these checks.

A failure before publication leaves the previous active profile unchanged.
A failure during or after activation stops the managed services and records
`needsReview`. There is deliberately no automatic rollback after a target
service could have accepted writes, or automatic reopening of the previous
database following an ambiguous commit. Inspect both databases and the
profile offline, reconcile any data differences, and use the explicit review
and acknowledgement workflow before restarting. The cooperative fence is
required for every participant and does not block external writers or old
versions. This command remains native-host-only, not Docker orchestration.

#### Reviewed recovery and pre-exposure rollback

Each new automatic cutover persists a protected recovery record in its
activation directory before publishing the active profile. The record stores
only the previous credential-free locator and target job ID. At first cutover,
the supervisor captures a reversible baseline using the original SQLite path
or supported PostgreSQL URL-file locator, with its own diagnostics directory.
If the original PostgreSQL connection cannot be represented safely, no
rollback eligibility is recorded. Old diagnostics, backups and databases
remain intact. Profiles created by older releases without this record are
not eligible for the new rollback command.

Inspect `private supervisor-status` for the active profile, recovery phase,
previous profile and generation. Before the first child can open the new
target, the supervisor persists an irreversible `exposed` marker under the
exclusive fence. Even a failed child launch is treated as possible exposure.
While the record is `pending`, ordinary private database commands are blocked.
Only the supervisor can release the target. A missing or malformed recovery
record is not evidence that a target was never opened.

After independently verifying the source and excluding every external writer,
an offline operator may explicitly restore the previous profile only while
the target is still provably unexposed:

```sh
alera-cloud private supervisor-rollback <generation-uuid> <active-job-uuid> confirm-unopened-isolated
```

This checks supervisor ownership, the exclusive fence, current generation,
active job ID and terminal maintenance state; it validates the previous
database inventory and records rollback intent before atomically restoring its
locator. Neither database is overwritten or deleted. Services remain stopped
until the operator starts `private supervise`. An interrupted rollback requires
review of the actual active locator; never edit the recovery record to force
eligibility. Reverting after `exposed` is forbidden, even if startup failed.

To retain the selected target after resolving the underlying problem, use:

```sh
alera-cloud private supervisor-recover-active <generation-uuid> <active-job-uuid> confirm-reviewed-target
alera-cloud private supervise
```

Recovery checks the active database inventory without changing the locator or
replaying maintenance; the next startup still performs its normal health
checks. Review an interrupted maintenance job separately before recovery.
If the target may have accepted writes, reconcile any divergent databases
offline rather than using a rollback. This guarantee applies only to current
cooperating private binaries using the same protected state directory and
fence. It cannot prove that unrelated database clients have not written.

Reproduce native supervisor integration with a disposable SQLite fixture:

```sh
python tool/testing/private_supervisor_smoke.py /path/to/alera-cloud
python tool/testing/private_supervisor_switch_smoke.py /path/to/alera-cloud
python tool/testing/private_supervisor_recovery_smoke.py /path/to/alera-cloud
```

Linux Compose must be validated with `docker compose ... config` on the
deployment host. The fixture-only config smoke checks the actual merged models
for eight deployment combinations with the official Compose CLI; WSLC can run
it using a cached `docker:27-cli` image without a Docker socket. On Windows WSLC,
which lacks a Compose daemon and full rootfs/security
flags, run the equivalent isolated container acceptance using freshly built
images:

```sh
python tool/testing/private_web_admin_container_smoke.py <cloud-image> <proxy-image>
python tool/testing/private_web_admin_container_smoke.py <cloud-image> <proxy-image> --postgres
python tool/testing/private_offline_container_smoke.py <cloud-image> <proxy-image>
python tool/testing/private_compose_config_smoke.py
```

This uses a temporary CA, separate named volumes, random loopback ports, real
Caddy TLS and Chromium, and removes its own test containers and volumes. It
does not change the user's OS trust store or existing deployment.

The operator key is distinct from ordinary Alera account credentials. A random
64-character key is recommended. The key file may instead hold a chosen password
of at least 12 characters; it is easier to guess, so use it only when the
management origin is limited to a VPN or fixed addresses. Sessions
are random, stored only as hashes in memory, expire after 30 minutes, and use
HttpOnly / SameSite=Strict cookies (Secure and __Host- prefix for HTTPS).
Login attempts are globally bounded. The server checks the exact Host, custom
API header and mutation Origin, limits bodies and connections, and uses strict
content-security and no-store headers. Web Admin can turn a device off, but
cannot approve one or grant MCP permissions. No arbitrary shell, environment,
filesystem or database management endpoint is exposed. The PWA requires network
access; offline displays only a generic disconnected page, with no cached admin
data, session tokens or queued writes. Use browser Add to Home Screen on iOS or
the supported install action on Chromium. Actual device installation should be
verified on the chosen HTTPS management origin before release.

#### Database management and read-only migration preflight

The Database page reports the database actually opened by Web Admin and offers
the opposite private driver. It does not infer or change the running Relay's
configuration. To make a cross-driver destination available, provision an
initialized, dedicated, empty database using the current binary, then set the
appropriate optional Web Admin process setting:

| Current database | Target | Setting |
| --- | --- | --- |
| SQLite | PostgreSQL | `ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE` (absolute path to a protected connection URL file) |
| PostgreSQL | SQLite | `ALERA_WEB_ADMIN_TARGET_SQLITE_PATH` (absolute path to an initialized SQLite file) |

Do not supply a PostgreSQL URL directly in `ALERA_WEB_ADMIN_TARGET_POSTGRES_URL`.
Target locations are provisioned by a local operator; the authenticated browser
can select only the alternate driver, not send a DSN, password, filesystem path
or SQL. No location or database error is returned to the browser. Restart Web
Admin after changing these settings; this does not restart or switch Relay.

Preflight uses a consistent read snapshot of the existing management database,
counts the persistent and discarded temporary rows using the same table list
as offline migration, and checks the target's exact migration ledger and all
relevant tables for emptiness. The target opens without creating or upgrading
the database, and PostgreSQL target queries use read-only transactions. A
missing, inaccessible, dirty, older, future or occupied target cannot pass.
Only one preflight may execute at a time, with a 15-second deadline for each
side. The report is an observational snapshot, not proof that the destination
is writable, that it will accept all migrated rows, or that no writer exists.
Neither side is modified. Preflight is deliberately different from the CLI
dry-run, which inserts and verifies rows in a transaction before rolling back.

After preflight, follow [Offline database migration](#offline-database-migration)
with both Relay and Web Admin stopped, back up both databases, re-run the real
dry-run, confirm migration, and update both service configurations together.
Use the same source origin and signing identity. Clients must sign in again.
Keep the old database and configuration offline until validation is complete.
Do not directly revert to the old database after the new database has accepted
new writes; reconcile the difference first. Executing migrations, changing
the deployment driver, and restoring backups from the browser remain disabled.

Use `alera-cloud private manage` in an interactive terminal on the trusted
server. The console provides a status summary, account/device selection,
registered key fingerprints, device Relay/MCP policy updates, account and
device revocation, and the scheduled backup inventory. Account creation
and password entry continue to use the dedicated operator CLI commands
above. No administration route is exposed through the public Relay API.

For a native installation:

```sh
alera-cloud private manage
alera-cloud private status
alera-cloud private backups
```

For the running Docker service, reuse the Compose files and environment
from your deployment, including the optional backup overlay when enabled:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml exec cloud alera-cloud private manage
docker compose --env-file .env.private -f docker-compose.private.yml exec -T cloud alera-cloud private status
```

The status and backups commands produce JSON for local automation without
running migrations. SQLite status requires the schema to match the binary.
The status probe checks only the configured loopback health endpoint with
a bounded timeout and no redirects or proxy. An available health endpoint
does not prove that it belongs to the same database. Login-family counts
describe persisted, unexpired credentials, not active WebSocket connections;
the live socket count is unavailable unless the optional local diagnostics
below are enabled. Backup inventory reports
completed records and sizes, not a fresh integrity verification; it may
need to be retried if retention rotates a snapshot concurrently.

Policy approval binds the reviewed device key, key version and previous
policy to an atomic update. If they change before confirmation, refresh
and review again. Full MCP requires the separate confirmation
`APPROVE FULL`; mobile devices cannot receive MCP permissions. Device
and account revocation require their own explicit confirmation and cannot
be undone from the menu. Keep access to the operator console restricted
to trusted server administrators; ordinary Relay accounts do not grant it.

### Optional live Relay diagnostics

Set `ALERA_PRIVATE_DIAGNOSTICS_DIR` to an existing protected local
directory, dedicated to one server instance (0700 on Unix, restricted ACL
on Windows). Restart the private server with that setting; use the same
setting and database configuration when running `private status` or
`private manage`. Diagnostics are disabled by default. The configured
loopback bind must have an explicit nonzero port.

For Docker, a dedicated runtime directory can be mounted only into the
cloud container, not the proxy. Add the following optional overlay to the
same Compose files you already use:

```sh
mkdir -p private-diagnostics
sudo chown 65532:65532 private-diagnostics
sudo chmod 700 private-diagnostics
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private-diagnostics.yml up -d --build --wait
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private-diagnostics.yml exec -T cloud alera-cloud private status
```

Adjust mapped UID/GID for rootless Docker. Include existing proxy and
storage overlays as appropriate. Keep this directory on local storage
outside Git and do not expose it through a file server.

The server atomically replaces a small aggregate-only status record every
5 seconds. The record contains no account identifiers, device names, keys,
tokens or traffic contents. The local operator report distinguishes:

- Registered runtime and mobile WebSocket connections, with mobile
  handshake-ready connections counted separately. These count
  connections, not distinct physical devices.
- Occupied socket slots, including pending upgrades and retiring sockets,
  versus the configured socket capacity.
- The charged Relay queue bytes (including packet overhead and in-flight
  writes) versus its byte budget.
- Process-local upgrade attempts, admitted runtime/mobile connections and
  categorized rejected or abandoned attempts; pending attempts are reported
  separately. Only requests that reach the WebSocket upgrade handler are
  counted (not TLS, proxy or malformed HTTP handshake failures).
- Disconnect outcomes for admitted connections: peer close, receive
  error/EOF, replacement, peer loss, policy/lease termination, explicit
  peer request, idle timeout, write failure, protocol rejection, capacity
  or retirement, and other/aborted work. These are server-observed reasons,
  not a diagnosis of the client's network.
- Renewal commands, acknowledged renewals and failed/interrupted renewals,
  and admission/renewal success percentages over completed outcomes.
  Pending work is excluded from the denominator; no completed outcome
  yields null. This is **not** a client reconnect success rate: the server
  intentionally does not correlate identities across attempts.
- Received and successfully written WebSocket binary message counts and
  bytes, plus write timeouts/errors. These include protocol and control
  message bytes, exclude WebSocket/TLS/TCP overhead and ping/pong/close
  frames, and count ingress and egress separately. A successful write
  does not prove remote application delivery. Sampled bytes/messages per
  second use the actual monotonic interval between observations; the first
  sample has no rate. Counters reset on process restart and are not written
  into the database.
- Fresh, unavailable, disabled, stale, stopped and configuration-mismatch
  observations. A missing or more-than-15-second-old record is never
  reported as zero active connections. A graceful stop marks the record
  stopped; after a crash the last observation expires.

Each directory has an exclusive OS writer lock. The record is scoped to
the storage driver and loopback bind, and to the canonical SQLite file
path for SQLite. PostgreSQL deployments must use a separate dedicated
directory per server/database; the report does not contain the database
URL or its hash. Choose a new directory when changing storage or bind
configuration. The status record is an observation, not an authorization
decision or proof of end-to-end availability. The public health endpoint
is unchanged; there is no new diagnostics HTTP route.

The current reader can open earlier v1 records without transport counters
and reports their transport section as null. When downgrading to an older
binary that does not recognize the newer optional transport field, use a
new dedicated diagnostics directory rather than modifying the old record.

### Optional local history and alert dashboard

History is disabled by default, even when live diagnostics are enabled. Set
`ALERA_PRIVATE_HISTORY_SAMPLES=1440` in the private server environment (or
in .env.private when using the diagnostics Compose overlay). The supported
range is 4 to 1440 samples; 0 disables sampling. Each sample is collected
approximately once per minute. The latest 1440 samples cover about one
day under uninterrupted operation; gaps and restarts are preserved, so
this is a sample-count limit, not a guaranteed time-to-live. The dedicated
history.json record is atomically replaced, capped at 2 MiB, and shares
the existing exclusive writer lock and configuration scope. No manual
files or another configuration's history are overwritten.

Set optional alert thresholds before starting the server:

| Environment variable | Default | Range |
| --- | ---: | --- |
| ALERA_PRIVATE_ALERT_SOCKET_PERCENT | 80 | 0 to 100 |
| ALERA_PRIVATE_ALERT_QUEUE_PERCENT | 80 | 0 to 100 |
| ALERA_PRIVATE_ALERT_REJECTED_PER_MINUTE | 10 | 0 to 1000000 |
| ALERA_PRIVATE_ALERT_WRITE_FAILURES_PER_MINUTE | 3 | 0 to 1000000 |
| ALERA_PRIVATE_ALERT_RENEWAL_FAILURES_PER_MINUTE | 3 | 0 to 1000000 |

Zero disables the individual rule. An active alert requires three
consecutive qualifying observations (capacity) or completed intervals
(failure rate). Missing samples, process changes, counter resets and
stale live status do not produce invented rates or active failure alerts.
Rates use actual monotonic sample intervals. Existing history can still
be inspected after the process stops; alert state then becomes unknown.
Alerts are local report states, not push, email or webhook notifications.

On a native installation, with the same driver, bind and diagnostics
directory as the server:

```sh
alera-cloud private history
alera-cloud private dashboard /srv/alera/diagnostics/relay-report.html
```

The interactive `private manage` menu also has a History and alerts
summary. The JSON command and HTML export read only the protected local
observations; they do not open or migrate the database. The HTML snapshot
contains current aggregate counts, eight history charts and alert states.
Open it locally in a browser. It has no scripts, external assets, network
requests, or administrative actions. Re-export to a new filename to
refresh; existing files are never overwritten. The output parent must be
an existing private directory (0700 on Unix, restricted ACL on Windows).
Do not serve the exported snapshot through a web server.

For Docker, enable history in .env.private and recreate the server and
proxy with your deployment's Compose files (including the diagnostics
overlay). Then use the same files to run, for example:

```sh
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private-diagnostics.yml exec -T cloud alera-cloud private history
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private-diagnostics.yml exec -T cloud alera-cloud private dashboard /var/lib/alera-diagnostics/relay-report.html
```

The snapshot is then in the protected host private-diagnostics directory.
Use local administrator access to review it; never relax the directory
permissions to make a report publicly readable.

Use `alera-cloud private watch` for a local interactive terminal view
that redraws every five seconds; Ctrl+C exits. It reads the same protected
files and never opens a database or starts an HTTP listener. Use an
ANSI-capable terminal. HTML exports remain offline, immutable snapshots.
Both views include aggregate completed backup count, last completion,
retained bytes and whether the completion time is past the configured
interval. These are inventory observations, not fresh verification,
backup failure detection or proof that the scheduler is running.
SQLite storage usage reports file lengths for the database, WAL and SHM
(a missing optional sidecar counts as zero); these are not disk allocation,
free space or process memory. PostgreSQL-specific storage is not measured.

The history record also retains the most recent 256 alert transitions
independent of the sample retention count. `private history` returns
`alertEvents` newest first. The HTML dashboard displays the last 20,
the live view the last five, and the management summary the last ten.
Events distinguish activated, cleared, interrupted and configurationChanged.
Changing the history/threshold policy requires a new qualifying streak;
an observed restart, gap or missing counter interval interrupts an active
rule rather than asserting recovery. An interruption is recorded at the
next valid sample, not at an inferred failure time. Stopping the server
immediately makes current alerts unknown, but does not fabricate events.
Earlier history records remain readable; no old events are backfilled.
When downgrading to a binary that does not recognize these history fields,
use a new dedicated diagnostics directory.

### Process resources and backup scheduler health

Live diagnostics also sample the Relay server process and configured storage
volumes every five seconds. On Windows and Linux the CPU value represents
process CPU time divided by elapsed monotonic time (100% = one fully busy
logical core; multicore values can exceed 100%). It is not the host CPU
utilization or the percentage of a container CPU quota. Resident memory
is the current Windows working set or Linux VmRSS, not peak usage or the
container's total memory. On other Unix systems resident memory is unknown.
Filesystem free space is available to the caller on the database, backup
and diagnostics volumes; a configured path may be on the same volume as
another. PostgreSQL server process and storage metrics are not collected.
No extra subprocesses, database queries or external network calls are used.

| Environment variable | Default | Range |
| --- | ---: | --- |
| ALERA_PRIVATE_ALERT_CPU_PERCENT | 200 | 0 to 100000 |
| ALERA_PRIVATE_ALERT_RESIDENT_MIB | 512 | 0 to 1048576 |
| ALERA_PRIVATE_ALERT_DISK_FREE_MIB | 512 | 0 to 1048576 |

Zero disables a rule, not sampling. Three consecutive observations at or
above CPU/memory thresholds or at or below the free-space threshold
activate a resource alert. Unknown samples or a sampling gap reset the
streak. The first CPU sample has no rate; failed or unsupported metrics
remain unknown. Stale/stopped diagnostics never report active resource
alarms. When history is enabled, each minute sample includes the latest
resource observation and its alert state; the dashboard graphs CPU,
resident memory, and available space on the configured storage volumes.

The actual scheduled SQLite backup task reports starting, checking,
waiting or retrying, its most recent successful and failed check, number
of consecutive failures and estimated next attempt. Any backup,
verification or retention failure activates the backup alert; starting
a retry does not clear it. Only a complete successful check clears the
alert. A successful check may verify a recent snapshot instead of
creating a new one. This state resets with the server process and is
available only with fresh live diagnostics. It is separate from retained
backup inventory. Resource and backup state appears in `private status`,
`private watch` and HTML exports. With history enabled, the minute samples
also retain scheduler counters and graph consecutive failed checks. The
shared 256-event journal records observed resource and backup alert
transitions at minute boundaries. A missing observation, sampling gap or
restart interrupts an active alert rather than claiming recovery; a
changed resource threshold ends the previous alert configuration. Short
transitions between minute samples may not be retained. These are not
an exhaustive audit log or a second alert threshold detector. Earlier
samples without these fields remain unknown. The history retention and
2 MiB file cap are unchanged. Old records remain readable; use a fresh
diagnostics directory if downgrading to a reader without these fields.

## Stop, upgrade, backup

### Upgrade that adds account administrators

SQLite migration `0011` and private PostgreSQL migration `0005` add the column `accounts.is_admin`, false for every account, and the table `account_admin_audit`. Build the cloud image **and the proxy image** again: the two new paths are in `alera-api.caddy`, and an old proxy answers 404 to them.

1. With the **old** binary, create and verify a backup as described below.
2. Stop the service and any Web Admin, replace all of them, and start again.
3. `GET /health` answers, the schema version is `11` (SQLite) or `5` (PostgreSQL), and `GET /v1/account/admin/accounts` without a token answers 401 instead of 404.

Going back needs the backup of step 1, because the old binary refuses a database with a migration it does not know. Restoring it loses everything that changed afterwards, including removed accounts coming back, and devices have to sign in and be approved again.

### Upgrade that adds the synchronized Bots

SQLite migration `0008` and private PostgreSQL migration `0002` add one empty table, `bots_configuration_revisions`. Nothing that exists is changed, and clients that were not updated keep synchronizing their settings.

1. With the **old** binary, create and verify a backup as described below. A backup can only be verified and restored by a binary with the same schema.
2. Stop the service and any Web Admin, replace the image or binary of all of them, and start again. The migration runs when the service opens the database.
3. `GET /health` answers, the overview shows the schema version `8` (SQLite) or `2` (PostgreSQL), and `GET /v1/configuration/bots` without a token answers 401 instead of 404.

Going back needs the old binary **and** the old schema, because it refuses a database with a migration it does not know. Either restore the backup from step 1, which loses later changes and asks every device to sign in and be approved again, or keep all other data and remove only what was added. Stop every process first and make a backup of the current state. This deletes all synchronized Bots from the server, but nothing from the computers:

```sql
BEGIN;
DROP TABLE bots_configuration_revisions;
DELETE FROM _sqlx_migrations WHERE version = 8; -- 2 on PostgreSQL, in the schema alera_private
COMMIT;
```

### Consistent SQLite backup and verified restore

The private operator CLI can create a standalone SQLite snapshot while the server is running on the same local filesystem. It uses SQLite's `VACUUM INTO` to capture committed data, including committed WAL changes. It never copies the live DB file by itself, modifies the source schema, or overwrites an existing output. The destination directory must already exist, be protected from other users, and support hard links. On Unix the output is created with mode 0600; on Windows use a directory with restricted ACLs. Keep backups outside Git, synchronized source directories, and the live SQLite volume, and encrypt them at rest.

For a native deployment, set the paths to your own protected directories and use the same binary version as the database:

```sh
export ALERA_DEPLOYMENT_MODE=private DATABASE_DRIVER=sqlite
unset DATABASE_URL
export ALERA_SQLITE_PATH=/srv/alera/data/private.sqlite
umask 077
backup="/srv/alera/backups/$(date -u +%Y%m%dT%H%M%SZ).sqlite"
alera-cloud private backup-sqlite "$backup"
alera-cloud private verify-sqlite-backup "$backup"
```

The destination is published only after checking the exact current migration history, schema objects, SQLite integrity and foreign keys. The JSON report contains counts, size and schema version, not account details, settings contents or credentials. A failure does not overwrite another file. A crash can leave a protected temporary directory named `.alera-sqlite-*`; inspect and remove abandoned temporary snapshots only when no backup or restore operation is running. Schedule the two commands using the operator's existing scheduler and alert on failure; choose unique names and keep encrypted, independently stored copies. No automatic retention/deletion policy is enabled by these commands.

For Docker, execute the same commands with an explicit, separately mounted protected backup directory accessible to the nonroot cloud UID. The existing offline volume archive procedure below remains available when no separate backup mount has been configured.

To restore, stop the old service, preserve its database and secrets, and point the operator command at a **new, nonexistent** database file. Never restore over a live file or its WAL/SHM sidecars.

```sh
alera-cloud private verify-sqlite-backup "$backup"
ALERA_SQLITE_PATH=/srv/alera/data/restored.sqlite \
  alera-cloud private restore-sqlite "$backup" confirm-offline
```

Restore preserves accounts, local credential hashes, OAuth links, device identities and configuration revisions, but removes all previous login families, refresh tokens, pending sign-in/pairing records and issued/used relay grants. Every client must sign in again, and every device's Relay/MCP policy is disabled until explicitly reapproved. Account revocations, credential changes and settings made after the snapshot cannot be reconstructed. Review all account identities, revocations and password changes, rotate the server signing key as part of the controlled cutover, and review device approvals before exposing the restored service. Do not run the original and restored server simultaneously. Verify the new DB and update the service configuration only after that review. The restore command never changes the configured running server or deletes the original backup.

### Optional scheduled SQLite backups

Automatic backups are disabled unless the private SQLite server starts with `ALERA_SQLITE_BACKUP_DIR` set to an existing, protected directory. The operator can enable them on a native deployment with the following settings:

| Environment variable | Default | Accepted range |
| --- | ---: | --- |
| `ALERA_SQLITE_BACKUP_DIR` | disabled | Existing private directory (0700 on Unix; restricted ACL on Windows) |
| `ALERA_SQLITE_BACKUP_INTERVAL_HOURS` | 24 | 1-168 hours |
| `ALERA_SQLITE_BACKUP_KEEP` | 7 | 1-365 completed snapshots |
| `ALERA_SQLITE_BACKUP_MAX_AGE_DAYS` | 30 | 1-3650 days |
| `ALERA_SQLITE_BACKUP_MAX_MIB` | 2048 | 1-1048576 MiB of completed database files |

For Docker SQLite, use the optional `docker-compose.private-backups.yml` overlay together with the same base and proxy files used by your deployment. On ordinary Linux Docker with no UID remapping, prepare the backup directory from `cloud/`:

```sh
mkdir -p private-backups
sudo chown 65532:65532 private-backups
sudo chmod 700 private-backups
docker compose --env-file .env.private -f docker-compose.private.yml -f docker-compose.private-backups.yml up -d --build --wait
```

With rootless/user-namespace remapping, use the mapped UID/GID and verify directory access. For other proxy configurations include their existing Compose overlays as well. Keep the backup directory on protected local storage and copy encrypted verified backups to independent storage; this directory is excluded from Git and the image build context. Do not use the SQLite backup overlay with the PostgreSQL driver. Optional retention variables can be set in `.env.private` before recreating the cloud service.

The first snapshot is immediate if no recent verified backup exists. Restarts reuse the latest completed snapshot's timestamp; an invalid recent snapshot is replaced. Each source path has a dedicated managed subdirectory with an exclusive OS lock and completion records. A new snapshot is verified before retention removes the oldest completed managed backups. At least one verified snapshot is retained even if it exceeds the configured limits. Manual backups and unrelated files outside or inside the backup directory are not automatically deleted; reserve the managed namespace for the scheduler and do not edit its completion records. If creation or retention fails, the server remains available and retries after 5 minutes, doubling to at most 1 hour. Logs report completion counts, retained bytes, or the retry delay without database contents. Graceful shutdown waits for the current snapshot to finish.

The capacity limit applies to completed managed SQLite database files, not the entire filesystem, manual backups, or temporary staging files. Allow enough free disk for one additional snapshot and SQLite working space. A new snapshot larger than the limit is rejected without deleting older backups. Unexpected, incomplete or interrupted snapshot directories are not automatically removed. Investigate warnings, monitor free disk, and verify independent copies before manually removing abandoned files. To restore a scheduled snapshot, use its `backup.sqlite` with the previously described offline restore workflow. Copy it to protected staging first so retention cannot remove it during restore.

### Optional PostgreSQL logical backups

PostgreSQL backups are opt-in. On a native installation provision a private
absolute `ALERA_POSTGRES_BACKUP_DIR` and an absolute
`ALERA_POSTGRES_BACKUP_BIN_DIR` containing trusted `pg_dump` and `pg_restore`
clients at least as new as the PostgreSQL server. Use an explicit password-
authenticated `postgresql://role:...@host:port/database` URL in the existing
protected `DATABASE_URL_FILE`; automatic backups accept simple role/database
names and optional `sslmode` only. More complex connection configurations
remain operator-managed. No URL or password is passed on the command line.
The subprocess receives a temporary protected passfile, fixed schema and
connection parameters. Protect the entire backup root with 0700 (or a
restrictive Windows ACL), including any crash-left staging directories.

On Compose, add `docker-compose.private.postgres-backups.yml` after the
PostgreSQL override; when using Web Admin also add
`docker-compose.private.admin.postgres-backups.yml` last. Create
`private-postgres-backups/` owned by UID/GID 65532 with mode 0700 before
building. The opt-in `private-postgres-backup` target includes official
PostgreSQL 17 dump/restore clients; use a compatible client for newer servers.
The existing SQLite and hosted targets are unchanged. Both Relay and Admin
use the same dedicated writable backup root and cross-process operation lock.

Policy defaults are enabled, every 24 hours, keep 7 archives, maximum age
30 days, maximum total archive size 2048 MiB. Configure
`ALERA_POSTGRES_BACKUP_ENABLED`, `ALERA_POSTGRES_BACKUP_INTERVAL_HOURS`,
`ALERA_POSTGRES_BACKUP_KEEP`, `ALERA_POSTGRES_BACKUP_MAX_AGE_DAYS`, and
`ALERA_POSTGRES_BACKUP_MAX_MIB` (or save them in Web Admin and restart).
The backup list is scoped to the database locator. Scheduled and manual
archives share retention; the newest successfully verified archive is never
pruned to satisfy the policy. Preserve additional recovery points offline.

```sh
alera-cloud private backups
alera-cloud private backup-postgres
alera-cloud private verify-postgres-backup postgres:<snapshot-uuid>
```

The archive contains the complete `alera_private` schema, including sensitive
credential and transient session rows; this is not a cluster-wide physical
backup. Every published archive has a completion record, SHA-256 checksum
and a successful full `pg_restore` decode to discarded SQL. The verification
does not execute the SQL or prove a production restore is possible. The backup
page supports creation and verification only; it never writes an archive into
a live database. PostgreSQL archive restoration is available through the
separate, explicitly authorized offline maintenance workflow described below.
The independent backup confirmation is still required.

### PostgreSQL offline restore candidate and native cutover

Provision a separate, dedicated PostgreSQL database with a different database
name from the source. It must be genuinely blank (including the public schema,
apart from the default empty schema), not initialized with `private init`.
Restrict external access and exclude all other writers throughout preparation
and activation. Supply its URL in a protected, absolute file through
`ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE`. Do not modify or reuse a URL file
referenced by an existing active supervisor profile. The target is restricted
to the same simple password-authenticated connection options as logical backups.

Enable the cooperative maintenance fence, configure the PostgreSQL backup
repository and tools, and provide the target URL file to both the Web Admin and
the local executor (or the native supervisor parent). For a Compose installation,
the PostgreSQL Admin overlay passes the same configured URL-file path to both
the Web Admin and the one-shot maintenance helper. For example, place the
protected target file in `private-admin-secrets/restore-postgres-url` and set
`ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE=/run/secrets/alera-admin/restore-postgres-url`.
The existing admin secret directory is mounted read-only. The Web
Admin Database page exposes a restore request only when configured. Queue a
specific verified archive by ID; the operator must still confirm independent
backups before authorizing the task. The selected archive checksum, source
identity and target locator are bound to the queued task. A pruned or changed
archive fails closed rather than selecting another backup.

The executor holds the exclusive offline fence, checks the target again, writes
an independent verified source recovery archive under the maintenance output
directory (outside normal retention), and restores the selected archive using
one PostgreSQL transaction without `--clean` or `--create`. It checks the
canonical migration ledger, clears temporary authentication and relay grants,
disables all restored device permissions, and rechecks persistent row counts.
The candidate still needs account review: changes made after the snapshot,
including account revocations and password changes, are not reconstructed.
Protect the source recovery archive and allow disk space for it independently
of the normal retention policy. Both databases must remain isolated from other
writers; the local fence cannot prevent unrelated PostgreSQL clients from
connecting.

Use `supervisor-maintain` to prepare and hold offline, or
`supervisor-switch <generation-uuid> <job-uuid> confirm-cutover-backed-up` for
the explicitly authorized native automatic cutover. The latter publishes the
verified candidate locator and starts both services with health checks. If
startup fails after publication, the supervisor keeps the target locator and
requires offline review; it does not automatically reopen the old database.
For separate Compose services, stop both services and perform the offline job
and reviewed configuration change manually. Direct Web Admin restore and
automatic post-write rollback remain unsupported.

Reproduce the real isolated HTTPS backup, retention and restore test:

```sh
python tool/testing/private_postgres_backup_container_smoke.py <cloud-image> <proxy-image>
python tool/testing/private_postgres_restore_container_smoke.py <cloud-image> <proxy-image>
python tool/testing/private_postgres_restore_container_smoke.py <cloud-image> <proxy-image> --failure
python tool/testing/private_postgres_recovery_container_smoke.py <cloud-image> <proxy-image>
```

#### Native Windows PostgreSQL acceptance

Use trusted Windows `pg_dump.exe` and `pg_restore.exe` from a PostgreSQL
client installation or a verified PostgreSQL Windows binary archive, at least
as new as the PostgreSQL server. The PostgreSQL Windows download page links to
EDB's standalone binary archives; verify the published SHA-256 before
extracting or executing them. Keep the executables and their required DLLs
together in a protected directory; point `ALERA_POSTGRES_BACKUP_BIN_DIR` at
that directory. No global PATH change or local PostgreSQL server installation
is necessary.

With an isolated `postgres:17-alpine` image available through Docker or WSLC,
run the native Windows acceptance from the repository root:

```powershell
python tool/testing/private_postgres_native_smoke.py <alera-cloud.exe> <postgres-bin-dir>
```

The test uses a disposable loopback PostgreSQL container and randomly generated
credentials, not an existing database. It exercises scheduled/manual archives,
password-file escaping, full archive decoding, retention, checksum rejection,
transactional restoration into an independent blank database, authorization
sanitization, source recovery backup, native Supervisor cutover and restart,
and reviewed recovery after parent-process failure without losing new target writes.
It removes its own container and temporary fixture data. The caller supplies
and manages the trusted client tools separately.

### Offline volume archive

Use the selected Compose files with `stop` or `down` (no `-v`). Never use
`down -v` on real data. Back up the SQLite volume while the server is stopped,
including all DB/WAL sidecars, rather than copying only a live database.
Store the signing seed and OAuth secret files separately in encrypted backup
storage. Losing or rotating the seed invalidates existing signed sessions
and grants; do not rotate it without planning a coordinated sign-in.

Example offline database backup (Option A):

```sh
docker compose --env-file .env.private -f docker-compose.private.yml stop
mkdir -p -m 700 private-backups
(
  umask 077
  set -C
  docker compose --env-file .env.private -f docker-compose.private.yml run --rm --no-deps -T --entrypoint tar cloud -C /var/lib/alera-cloud -czf - . > "private-backups/$(date -u +%Y%m%dT%H%M%SZ).tar.gz"
)
# Inspect the archive and verify its integrity before resuming service.
docker compose --env-file .env.private -f docker-compose.private.yml up -d --wait
```

Restore to a new, empty private volume and validate it before switching
services; never overwrite the only copy. Preserve the UID/GID and protected
directory permissions. Before upgrades, take a verified backup. Build a
new image with the locked dependencies, then recreate Cloud and proxy
together. SQLite migrations are applied during the next private server
startup. Do not run multiple replicas against the same SQLite file or
load-balance independent in-memory relay registries.

## Verification

### Private service resource limits

The single-instance Rust API uses fixed, process-local token buckets and
immediate concurrency admission before JSON extraction, OAuth, signature
checks or SQLite work. Forwarding headers, runtime IDs and query strings do not
create new budgets. The one thing read before admission is the signature of a
bearer token, which needs no database. Callers are counted in two classes that
never use up each other's budget:

- Without proof, a request is limited by its source address: half the burst and refill of the table below, and the in-flight number of the table. All strangers together are also bounded, by ten times the burst and refill and four times the in-flight number.
- With a valid account, relay or external access token, a request is limited by its account (or external grant) with the numbers of the table. A source that showed a valid credential within the last 24 hours keeps its own source limit but draws on the same shared budget as tokens, so a flood from strangers does not stop its refresh or sign-in. This memory is lost on restart.

One IPv6 /48 can hold at most 64 of the 4096 source entries. The fixed defaults are deliberately sized for personal/small-team use:

| Operation | Burst | Refill per minute | In-flight HTTP |
| --- | ---: | ---: | ---: |
| Health / JWKS | 64 | 600 | 4 |
| OAuth transaction | 16 | 120 | 2 |
| OAuth exchange | 8 | 60 | 2 |
| Local password login | 6 | 12 | 2 |
| Enrollment redemption | 16 | 120 | 2 |
| Refresh | 64 | 240 | 4 |
| Revoke | 32 | 120 | 2 |
| Relay grants / renewal grants | 128 | 600 | 8 |
| WebSocket handshake | 64 | 240 | 4 |
| Other private API | 64 | 600 | 4 |

Rate exhaustion returns HTTP 429; concurrency or relay capacity exhaustion
returns 503, with `Retry-After`. HTTP admission does not queue waiting
requests. There are at most 64 simultaneous relay WebSockets, including
pending upgrades and sockets being retired. A capacity rejection does not
consume the signed lease. At full capacity an old socket may have to close
before a replacement can connect. The existing per-runtime 8-mobile limit,
1 MiB frame limit and 64 MiB shared mobile relay queue budget still apply.
Renewal on an existing socket does not take another socket slot.

An indexed SQLite maintenance pass runs at startup and every 60 seconds.
It deletes at most 256 rows per expired transaction, enrollment, issued
grant and consumed grant table per pass. Inactive/expired/revoked login
families are marked permanently retired; after 30 days of retirement the
refresh-token rows are removed in batches of 256, followed by empty family
records. Used tokens in live families remain intact so replay continues to
revoke that family. Accounts, identity mappings, device keys, approval and
revocation records are not removed. SQLite reuses freed pages; this is not
an automatic file-shrinking VACUUM. Keep ordinary backups and disk monitoring.

The backend also limits accepted TCP connections to 128, including idle
keepalive and upgraded connections. Admission occurs before starting the
HTTP connection task. The operating system's listen backlog can still
contain pending connections. The Caddy gateway caps request headers at
32 KiB, header/body reads at 10 seconds each, and request bodies at 64 KiB
except POST /v1/configuration (544 KiB including request metadata).
Rust independently buffers POST bodies to the same route-specific limit
with an 8-second upload deadline, returning 408 or 413 before invoking a
state-changing handler. Configuration documents are limited to 512 KiB.
The upload deadline is not a timeout on credential consumption, SQLite
commit, or an upgraded WebSocket.

### Private configuration synchronization

Both private database drivers retain the latest 100 configuration revisions
per account and use the same head, history, revision and publish protocol,
optimistic revision checks, and idempotent operation IDs within retained
history. Configuration reads and writes have independent per-account limits
(120 and 20 per minute).

In the desktop account settings, select and explicitly enable your private
HTTPS server, then sign in. Classic supports a local account created by
the administrator; GPUI's native local password dialog is Windows-only
(use Classic on other platforms). Mobile uses the existing device pairing
and approval flow. Use each client's configuration review to choose changes,
apply locally, or apply and upload. Synchronization is manual, not automatic.
The clients only share typed display, editor, interaction, notification and
supported mobile dictation preferences. Commands, prompts, profile catalogs,
provider URLs, credentials and device permissions remain local. The cloud
operator can read stored preferences: storage is not end-to-end encrypted.
Older broad snapshots must be reviewed separately before private preference
sync can use them. Pending uploads belong to the reviewed private origin;
changing account or origin invalidates an existing review. New uploads never
silently replace unresolved choices or bypass revision checks.

The disposable cross-process integration fixture exercises real SQLite
storage, the Runtime desktop settings and native review RPCs, and the
Flutter phone client. It verifies three consecutive desktop/phone/desktop
revisions without overwriting the other client's preferences. This does not
by itself validate the native Windows dialog or external TLS/VPN deployment.

Source budgets are half the burst and refill of each corresponding global
operation. The table contains at most 1024 source keys; IPv4-mapped IPv6
addresses are normalized to IPv4 and other IPv6 addresses share a /64.
When the table is full, only entries inactive for at least five minutes may
be evicted. These are in-memory limits, not identity authentication.

### Source address trust with Caddy

Native private servers default to `ALERA_PRIVATE_PROXY_SOURCE=direct`
and ignore forwarded headers. The Compose service explicitly uses
`local` mode. The Rust API is reachable only over the shared namespace's
loopback. Caddy overwrites `X-Alera-Client-IP` on the upstream request
using its resolved client IP, not a header supplied by the remote client.
Rust accepts exactly one parseable IP from a loopback peer in this mode;
missing, duplicate or malformed source headers fail closed on private
API routes. Direct local health/JWKS probes may omit the header.

The base and standalone HTTPS gateway trust no incoming forwarding
headers. When a second Caddy sits in front of the base gateway, all
clients may share that immediate proxy's source budget. To distinguish
them, optionally use `docker-compose.private.forwarded.yml` with the
base Compose file (not with the HTTPS override). Set
`ALERA_PRIVATE_TRUSTED_PROXY_IP` to the exact observed immediate proxy
IP address, not a subnet, private_ranges, or a public address range.
The external HTTPS proxy must overwrite its dedicated forwarding header:

```caddyfile
reverse_proxy 127.0.0.1:16769 {
    header_up X-Alera-Forwarded-IP {remote_host}
}
```

Keep your existing HTTPS source allowlist around this proxy. The
forwarded-mode sidecar rejects other immediate peers except its local
health probe. It uses Caddy's strict trusted-proxy parsing of only the
dedicated forwarding header. Never use this mode when Docker NAT or
another forwarding layer collapses trusted and untrusted clients into
the same source address. If the configured source is the host gateway,
all processes able to originate requests through that gateway are trusted;
prefer an isolated proxy network and a stable proxy address. Test the
source and header trust boundary from both permitted and denied clients.

These limits are not a public Internet DDoS defense or a per-account
storage quota. Reverse-proxy TCP handshakes/TLS, the OS backlog and
the budget all strangers share can still be exhausted from many addresses, and
every limit by source is void when a proxy in front makes all clients look alike. Use trusted VPN
or source firewall/allowlist controls. Do not expose unrestricted
public access based on these safeguards alone.

### SQLite migration line endings across builds

Private SQLite startup, status, backup verification and offline storage
migration accept the original exact SHA-384 checksum for each applied
migration. For the seven reviewed historical scripts only, the binary
also recognizes the exact LF and CRLF representations of their immutable
SQL. This handles databases initialized from Windows checkouts or Git
archives with different line endings. It does not ignore checksums or
rewrite the migration ledger. New migrations use the canonical LF bytes;
arbitrary SQL edits, dirty rows, missing versions and future versions are
rejected. Backup verification recreates the schema with the exact recorded
representations, rather than normalizing or ignoring stored schema SQL.
The cloud-local Git attributes also keep SQL files at LF when archiving
only the cloud subtree. This compatibility change is for private SQLite;
the PostgreSQL migration checksum rules are unchanged. Older binaries
may still reject a different line-ending representation, so validate a
rollback using an untouched pre-upgrade backup and the original binary.

### Local Windows validation with WSLC

WSLC 3.0.5 can build and run these Linux images without a separate WSL
Linux distribution or Docker Compose. A Windows checkout may contain
a target-directory junction that the WSLC build-context sender cannot
read, even when target is ignored. Build from a clean committed-source
archive instead of modifying the build-storage junction. From the
repository root in PowerShell:

```powershell
$qa = Join-Path (Get-Location) ('.worktrees/wslc-qa-' + [Guid]::NewGuid().ToString('N'))
$context = Join-Path $qa 'source'
New-Item -ItemType Directory -Path $context | Out-Null
$archive = Join-Path $qa 'cloud.tar'
git archive --format=tar --output=$archive HEAD:cloud
tar.exe -xf $archive -C $context
wslc build --target private --tag alera-cloud-private:wslc-qa $context
wslc build -f (Join-Path $context 'Dockerfile.private-proxy') --tag alera-cloud-private-proxy:wslc-qa $context
./cloud/deploy/private/smoke-wslc.ps1 -CloudImage alera-cloud-private:wslc-qa -ProxyImage alera-cloud-private-proxy:wslc-qa
```

The script uses the actual Cloud and Caddy images, unique disposable volumes,
a random signing seed, a fixture local account without OAuth, and a loopback
port. It verifies shared container networking, nonroot operation, secret
separation, all three Caddy configuration variants, a 70 KiB configuration
roundtrip, oversized-body rejection, and persistence after recreation.
It also checks native Linux process/volume metrics, history and protected
HTML export, scheduled and manual verified backups, restart continuity,
and restoration into a separate database with session and device access
state cleared. The fixture deliberately retains the same signing key to
test session rejection independently of key rotation; a real restore
still requires rotating the signing key before cutover.
Pass `-PreviousCloudImage <locally-cached-old-tag>` to initialize and
populate the database with an earlier compatible release before upgrading.
The WSLC fixture also runs `smoke-wslc-relay.ps1` through the actual Caddy
WebSocket endpoint using real login, enrollment, explicit local approval
and signed grants. It checks offline/online discovery, one-use pairing,
two simultaneous mobile peers, 64 exact binary deliveries in both
directions, in-place runtime and mobile grant renewal, replacement close
codes, stale connection-ID isolation, abrupt runtime transport loss,
fresh reconnect handshakes, live device revocation, and aggregate
admission/renewal counters. The reported fixture recovery duration
includes a five-second server observation polling interval and is not
a native client's automatic reconnect benchmark. The fixture uses
opaque test public keys and binary payloads, not an implementation of
the native clients' encrypted application protocol. Actual native
client encryption, automatic backoff, external TLS/VPN, and physical
phone connectivity remain separate acceptance checks.
The cross-process native fixture is driven by
`tool/testing/private_relay_integration.mjs` with the exact compiled
Cloud library test executable, Runtime CLI test executable and Flutter
SDK. Its private SQLite Cloud uses a test-only loopback TCP proxy with
the Flutter test emitting a ready marker after compilation, before Cloud
and Runtime start. This avoids spending enrollment deadlines compiling
the mobile test on a slow build machine. The proxy preserves
the same signed/advertised origin throughout the run. After real
Flutter/Rust encrypted authentication, a three-second transport outage
closes both clients' TCP streams. The native Runtime worker and the
production Flutter Host connection controller must recover without a
manual reconnect, complete a fresh authenticated RPC, and retain the
same account and configuration revision. Local mobile gateway access
is enabled through a disposable loopback listener rather than removing
the production prerequisite. Use the optional 125-second renewal phase
to cross the real grant lifetime and check server renewal acknowledgements.
The test substitutes only the OAuth provider exchange and local platform
repositories; it does not validate a physical phone, Internet TLS,
terminal PTY restoration or an entire Runtime process restart.
The script removes only its unique fixture containers and volumes,
retaining the built images. A failed startup retains its container log
until cleanup, so the migration or configuration error remains visible.
WSLC lacks Compose and some Compose hardening flags (including read-only
rootfs and security-opt); this does not replace full Linux Compose validation,
forwarded-source boundary tests, or external HTTPS/VPN/ARM64 acceptance.

### Linux Docker Compose validation

`cargo test --locked --lib` covers SQLite and file-secret behavior. On a
Docker-enabled Linux test host, run `bash deploy/private/smoke.sh` from
`cloud/` before deployment. The script uses a unique Compose project,
disposable DB and key, unique image tags and a randomly allocated loopback
port, checks both Compose models and Caddy configurations, and verifies
nonroot execution, secret mount isolation, route rejection, and persistence
after recreating both containers. It checks all packaged Caddy files are
readable but not writable by UID 65532, and no Compose mode bind-mounts
host Caddy files. It cleans up only its own fixture.
No real OAuth identity, external TLS certificate
or physical phone is used by the smoke test.
