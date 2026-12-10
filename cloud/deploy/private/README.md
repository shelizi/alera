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
  and upgrades WebSockets; no public MCP or remote admin endpoint is added.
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

## Account / device approval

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
2. Verify and approve the Runtime's key fingerprint; reconnect it.
3. Mobile Accounts / Cloud Server: set the same HTTPS origin and restart
   the app. Sign in or redeem the direct-pairing enrollment. Verify and
   approve the phone's registered key, then refresh discovery.
4. Confirm actual encrypted mobile connection, disconnection and renewal.
   The previous loopback integration runner exercises those paths but not
   this Docker or real OAuth environment.

Use `device-policy ... off` to disable access without permanent revocation,
or `device-revoke` to revoke the existing device identity. Do not choose
staged MCP policy read/full for normal remote access.

## Local operator console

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
checks or SQLite work. These are shared per operation, not per source IP;
forwarding headers, runtime IDs and query strings do not create new budgets.
The fixed defaults are deliberately sized for personal/small-team use:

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
shared source/global budgets can still be exhausted. Use trusted VPN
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
