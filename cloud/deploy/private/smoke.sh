#!/usr/bin/env bash
# Isolated Docker acceptance. Never use an existing project, secret, DB,
# published port, image tag, or real OAuth account.
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
root=$PWD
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
printf '%s\n' 'disposable-fixture-secret' > "$tmp/secrets/github-client-secret"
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
    volumes:
      - type: bind
        source: $root/deploy/private/Caddyfile.https
        target: /etc/caddy/Caddyfile.https
        read_only: true
EOF
export ALERA_PRIVATE_DOMAIN=alera-smoke.invalid
export ALERA_PRIVATE_PROXY_PORT=0
export ALERA_SIGNING_KEY_ID=smoke-fixture
export ALERA_GOOGLE_CLIENT_ID= ALERA_GOOGLE_CLIENT_SECRET_FILE=
export ALERA_GITHUB_CLIENT_ID=fixture-client
export ALERA_GITHUB_CLIENT_SECRET_FILE=/run/secrets/alera/github-client-secret
export ALERA_PRIVATE_LISTEN_IP=127.0.0.1
export ALERA_PRIVATE_ALLOWED_CIDRS='127.0.0.1/32 ::1/128'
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
python3 - "$tmp/base.json" "$tmp/https.json" <<'PY'
import json, sys
base, https = [json.load(open(p, encoding="utf-8")) for p in sys.argv[1:]]
for model in (base, https):
    cloud, proxy = (model["services"][n] for n in ("cloud", "proxy"))
    assert set(model["services"]) == {"cloud", "proxy"}
    assert cloud["environment"]["ALERA_BIND"] == "127.0.0.1:6769"
    assert proxy["network_mode"] == "service:cloud"
    assert "ports" not in proxy
    for service in (cloud, proxy):
        assert service["user"] == "65532:65532" and service["read_only"]
        assert "ALL" in service["cap_drop"]
    assert not any(m["target"].startswith("/run/secrets") for m in proxy["volumes"])
    assert all(p["host_ip"] == "127.0.0.1" for p in cloud["ports"])
assert [p["target"] for p in base["services"]["cloud"]["ports"]] == [8080]
assert sorted((int(p["published"]),p["target"]) for p in https["services"]["cloud"]["ports"]) == [(80,8080),(443,8443)]
print("Compose isolation and HTTPS replacement validated")
PY

dc build
dc run --rm --no-deps cloud private init
if dc run --rm --no-deps cloud private init; then
  echo "Unexpected second DB initialization" >&2
  exit 1
fi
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
dc exec -T proxy caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
# Adapt/validate only; do not obtain certificates or open public ports.
dc exec -T -e "ALERA_PRIVATE_DOMAIN=$ALERA_PRIVATE_DOMAIN" -e "ALERA_PRIVATE_ALLOWED_CIDRS=$ALERA_PRIVATE_ALLOWED_CIDRS" proxy caddy validate --config /etc/caddy/Caddyfile.https --adapter caddyfile

dc exec -T cloud alera-cloud private account-add fixture@example.test github fixture-subject > "$tmp/account.json"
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
print("PRIVATE_DOCKER_SMOKE_OK: nonroot, file secrets, Caddy routes, SQLite persistence, stable JWKS")
PY
