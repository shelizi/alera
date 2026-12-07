#!/usr/bin/env bash
# Isolated Docker acceptance. Never use an existing project, secret, DB,
# published port, image tag, or real OAuth account.
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
context=$(docker context show)
endpoint=$(docker context inspect "$context" --format '{{.Endpoints.docker.Host}}')
case "$endpoint" in unix://*) ;; *) echo "Use a local Linux Docker context." >&2; exit 1;; esac
case "${DOCKER_HOST:-unix://local}" in unix://*) ;; *) echo "Remote DOCKER_HOST is not supported." >&2; exit 1;; esac
command -v openssl >/dev/null
command -v python3 >/dev/null
command -v curl >/dev/null
tmp=$(mktemp -d)
project="alera-private-smoke-$(date +%s)-$$"
# Disposable fixture values only. The parent directory is private; files
# are readable by the nonroot container even with UID remapping.
mkdir -m 755 "$tmp/secrets"
openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\r\n' > "$tmp/secrets/signing-seed"
chmod 444 "$tmp/secrets/"*
: > "$tmp/empty.env"
cat > "$tmp/fixture.yml" <<EOF
services:
  cloud:
    image: $project-cloud:test
    volumes:
      - type: bind
        source: $tmp/secrets
        target: /run/secrets/alera
        read_only: true
        bind:
          create_host_path: false
  proxy:
    image: $project-proxy:test
EOF
export ALERA_PRIVATE_DOMAIN=alera-smoke.invalid
export ALERA_PRIVATE_PROXY_PORT=0
export ALERA_SIGNING_KEY_ID=smoke-fixture
export ALERA_GOOGLE_CLIENT_ID= ALERA_GOOGLE_CLIENT_SECRET_FILE=
export ALERA_GITHUB_CLIENT_ID= ALERA_GITHUB_CLIENT_SECRET_FILE=
export ALERA_PRIVATE_LISTEN_IP=127.0.0.1
export ALERA_PRIVATE_ALLOWED_CIDRS='127.0.0.1/32 ::1/128'
export ALERA_PRIVATE_TRUSTED_PROXY_IP=192.0.2.1
dc() {
  docker compose --env-file "$tmp/empty.env" -p "$project" -f docker-compose.private.yml -f "$tmp/fixture.yml" "$@"
}
cleanup() {
  # The uniquely named project uses only disposable volumes and image tags.
  dc down --volumes --remove-orphans --rmi all >/dev/null 2>&1 || true
  rm -rf -- "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

dc config -q
dc config --format json > "$tmp/base.json"
docker compose --env-file "$tmp/empty.env" -p "$project" -f docker-compose.private.yml -f docker-compose.private.https.yml -f "$tmp/fixture.yml" config --format json > "$tmp/https.json"
docker compose --env-file "$tmp/empty.env" -p "$project" -f docker-compose.private.yml -f docker-compose.private.forwarded.yml -f "$tmp/fixture.yml" config --format json > "$tmp/forwarded.json"
python3 - "$tmp/base.json" "$tmp/https.json" "$tmp/forwarded.json" <<'PY'
import json, sys
base, https, forwarded = [json.load(open(p, encoding="utf-8")) for p in sys.argv[1:]]
for model in (base, https, forwarded):
    cloud, proxy = (model["services"][n] for n in ("cloud", "proxy"))
    assert set(model["services"]) == {"cloud", "proxy"}
    assert cloud["environment"]["ALERA_BIND"] == "127.0.0.1:6769"
    assert cloud["environment"]["ALERA_PRIVATE_PROXY_SOURCE"] == "local"
    assert proxy["network_mode"] == "service:cloud"
    assert "ports" not in proxy
    for service in (cloud, proxy):
        assert service["user"] == "65532:65532" and service["read_only"]
        assert "ALL" in service["cap_drop"]
    assert not any(m["target"].startswith("/run/secrets") for m in proxy["volumes"])
    assert not any(m["target"].startswith("/etc/caddy") for m in proxy["volumes"])
    assert all(p["host_ip"] == "127.0.0.1" for p in cloud["ports"])
assert [p["target"] for p in base["services"]["cloud"]["ports"]] == [8080]
assert sorted((int(p["published"]),p["target"]) for p in https["services"]["cloud"]["ports"]) == [(80,8080),(443,8443)]
assert [p["target"] for p in forwarded["services"]["cloud"]["ports"]] == [8080]
assert forwarded["services"]["proxy"]["environment"]["ALERA_PRIVATE_TRUSTED_PROXY_IP"] == "192.0.2.1"
for model, config in ((base, "Caddyfile"), (https, "Caddyfile.https"), (forwarded, "Caddyfile.forwarded")):
    assert model["services"]["proxy"]["command"] == ["run", "--config", "/etc/caddy/" + config, "--adapter", "caddyfile"]
print("Compose isolation, HTTPS replacement and explicit forwarded mode validated")
PY

dc build
dc run --rm --no-deps cloud private init
if dc run --rm --no-deps cloud private init; then
  echo "Unexpected second DB initialization" >&2
  exit 1
fi
# Exercise private-only local credentials with no configured OAuth provider.
# This password is a disposable test fixture, not a user credential.
printf '%s\n' 'disposable local fixture password' | dc run --rm --no-deps -T cloud private local-account-add fixture@example.test > "$tmp/account.json"
dc up -d --wait --wait-timeout 60
# Use Compose-assigned loopback port; never assume a production port.
address=$(dc port cloud 8080)
case "$address" in 127.0.0.1:*) ;; *) echo "Unexpected published address" >&2; exit 1;; esac
base="http://$address"
curl -fsS --max-time 5 "$base/health" > "$tmp/health.json"
curl -fsS --max-time 5 "$base/.well-known/jwks.json" > "$tmp/key.json"
python3 - "$tmp/health.json" "$tmp/key.json" <<'PY'
import json, sys
health, keys = [json.load(open(p, encoding="utf-8")) for p in sys.argv[1:]]
assert health == {"status":"ok", "storage":"sqlite"}
assert len(keys["keys"]) == 1 and keys["keys"][0]["kid"] == "smoke-fixture"
PY
test "$(curl -sS -o /dev/null -w '%{http_code}' --max-time 5 "$base/v1/mcp")" = 404
test "$(curl -sS -o /dev/null -w '%{http_code}' --max-time 5 "$base/v1/account")" = 401
test "$(dc exec -T cloud id -u)" = 65532
test "$(dc exec -T proxy id -u)" = 65532
dc exec -T cloud test -r /run/secrets/alera/signing-seed
dc exec -T proxy test ! -e /run/secrets/alera/signing-seed
for cfg in Caddyfile Caddyfile.https Caddyfile.forwarded alera-api.caddy; do
  test "$(dc exec -T proxy stat -c '%a' "/etc/caddy/$cfg")" = 444
  dc exec -T proxy test -r "/etc/caddy/$cfg"
  dc exec -T proxy test ! -w "/etc/caddy/$cfg"
done
dc exec -T proxy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
# Adapt/validate only; do not obtain certificates or open public ports.
dc exec -T -e "ALERA_PRIVATE_DOMAIN=$ALERA_PRIVATE_DOMAIN" -e "ALERA_PRIVATE_ALLOWED_CIDRS=$ALERA_PRIVATE_ALLOWED_CIDRS" proxy caddy validate --config /etc/caddy/Caddyfile.https --adapter caddyfile
dc exec -T -e "ALERA_PRIVATE_TRUSTED_PROXY_IP=$ALERA_PRIVATE_TRUSTED_PROXY_IP" proxy caddy validate --config /etc/caddy/Caddyfile.forwarded --adapter caddyfile

# A remote header cannot choose a new source bucket through the base Caddy
# listener. Sequential requests on a reused HTTP connection avoid confusing
# concurrency rejection with rate exhaustion. No OAuth request is valid.
python3 - "$address" <<'PY'
import http.client, json, sys
conn = http.client.HTTPConnection(sys.argv[1], timeout=3)
try:
    for attempt in range(32):
        conn.request("POST", "/v1/auth/transactions", body="{", headers={
            "Content-Type": "application/json",
            "X-Alera-Client-IP": f"192.0.2.{attempt+1}",
            "X-Alera-Forwarded-IP": f"198.51.100.{attempt+1}",
            "X-Forwarded-For": f"203.0.113.{attempt+1}",
        })
        response = conn.getresponse()
        body = response.read()
        if response.status == 429:
            assert json.loads(body)["error"]["code"] == "private_source_limited"
            assert response.getheader("Retry-After")
            print("Caddy overwrites spoofed client source headers")
            break
        assert response.status == 400, response.status
    else:
        raise AssertionError("source budget did not exhaust")
finally:
    conn.close()
PY

# Exercise the actual route-specific request body limit through Caddy:
# >64 KiB configuration succeeds, a too-large non-configuration upload
# and a >544 KiB configuration upload are rejected. Tokens stay in memory.
python3 - "$address" <<'PY'
import http.client, json, sys, uuid
def request(method, path, value=None, token=None):
    conn = http.client.HTTPConnection(sys.argv[1], timeout=10)
    try:
        headers = {"Content-Type": "application/json"}
        if token:
            headers["Authorization"] = "Bearer " + token
        body = None if value is None else json.dumps(value, separators=(",", ":")).encode()
        conn.request(method, path, body=body, headers=headers)
        response = conn.getresponse()
        data = response.read()
        return response.status, data
    finally:
        conn.close()

login = {
    "login": "fixture@example.test",
    "password": "disposable local fixture password",
    "clientId": "docker-smoke-runtime",
    "clientKind": "runtime",
    "deviceName": "Docker smoke"
}
status, data = request("POST", "/v1/auth/local/login", login)
assert status == 200, status
token = json.loads(data)["accessToken"]
doc = {"schemaVersion": 1, "shared": {}, "desktop": {"settings": {
    "general": {"fixture": "a" * (70 * 1024)}
}}, "mobile": {}}
publish = {"operationId": str(uuid.uuid4()), "expectedRevision": None,
           "document": doc, "deviceName": "Docker smoke", "summary": "Disposable proxy fixture"}
status, data = request("POST", "/v1/configuration", publish, token)
assert status == 200, status
assert json.loads(data)["document"] == doc
assert json.loads(data)["revision"] == 1
status, data = request("GET", "/v1/configuration", token=token)
assert status == 200 and json.loads(data)["head"]["document"] == doc
# The backend rejects oversized documents; the proxy must not treat this
# endpoint as an unlimited-body exception.
too_large = dict(publish, operationId=str(uuid.uuid4()), expectedRevision=1,
                 document={"schemaVersion": 1, "shared": {}, "desktop": {
                     "settings": {"general": {"fixture": "b" * (560 * 1024)}}
                 }, "mobile": {}})
status, _ = request("POST", "/v1/configuration", too_large, token)
assert status == 413, status
# Keep auth routes on the original 64 KiB budget. Use the same auth endpoint
# with an intentionally invalid oversized login; do not send a real password.
status, _ = request("POST", "/v1/auth/local/login", dict(login, login="x" * (70 * 1024)))
assert status == 413, status
print("PRIVATE_DOCKER_CONFIG_OK: local login without OAuth, 70 KiB roundtrip, oversize rejected")
PY

dc up -d --force-recreate --wait --wait-timeout 60
address=$(dc port cloud 8080)
case "$address" in 127.0.0.1:*) ;; *) exit 1;; esac
curl -fsS --max-time 5 "http://$address/health" > "$tmp/health-after.json"
curl -fsS --max-time 5 "http://$address/.well-known/jwks.json" > "$tmp/key-after.json"
dc exec -T cloud alera-cloud private accounts > "$tmp/accounts-after.json"
python3 - "$tmp" <<'PY'
import json, sys
from pathlib import Path
p=Path(sys.argv[1])
read=lambda n: json.loads((p/n).read_text(encoding="utf-8"))
assert read("health.json") == read("health-after.json")
assert read("key.json") == read("key-after.json")
accounts=read("accounts-after.json")
assert len(accounts)==1 and accounts[0]["id"]==read("account.json")["accountId"]
print("PRIVATE_DOCKER_SMOKE_OK: nonroot, file secrets, Caddy routes, local credentials, SQLite persistence, stable JWKS")
PY
