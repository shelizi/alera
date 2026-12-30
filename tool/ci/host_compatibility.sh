#!/usr/bin/env bash
set -euo pipefail

# v0.49.0 is the latest stable release before agentProfileOrderingV1. It still
# speaks protocol 4 and supports the profile catalog and terminal launch flow.
readonly previous_tag="v0.49.0"
readonly previous_version="0.49.0"
readonly previous_commit="e60c96ec7522052e9af81ab15ae5d6da2443dac4"
readonly root="$(git rev-parse --show-toplevel)"
readonly stage="$(mktemp -d)"
readonly cache_root="${ALERA_PREVIOUS_HOST_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/alera/host-compatibility}"
readonly cached_binary="$cache_root/$previous_commit/alera"
trap 'rm -rf "$stage"' EXIT

# This historical fixture belongs to shelizi/alera. A developer's `origin`
# may instead point to leynier/alera, where this downstream tag is absent.
# Allow mirrors to override the source, but always pin the expected commit.
readonly release_source="${ALERA_PREVIOUS_HOST_REPO:-https://github.com/shelizi/alera.git}"
readonly release_repo="$stage/release-repo"
git init --quiet "$release_repo"
# Fetch into a disposable repository without changing the caller's tags or
# shallow checkout. If a remote has dropped the tag, its immutable commit can
# still be used as long as it matches the pinned compatibility fixture.
if ! git -C "$release_repo" fetch --quiet --depth=1 --no-tags \
  "$release_source" "refs/tags/$previous_tag"; then
  echo "$previous_tag is unavailable at $release_source; fetching pinned commit" >&2
  git -C "$release_repo" fetch --quiet --depth=1 --no-tags \
    "$release_source" "$previous_commit"
fi
resolved_commit="$(git -C "$release_repo" rev-parse 'FETCH_HEAD^{commit}')"
if [[ "$resolved_commit" != "$previous_commit" ]]; then
  echo "$previous_tag resolved to $resolved_commit, expected $previous_commit" >&2
  exit 1
fi

if [[ ! -x "$cached_binary" ]]; then
  mkdir -p "$stage/source" "$stage/bin" "$(dirname "$cached_binary")"
  git -C "$release_repo" archive "$resolved_commit" | tar -x -C "$stage/source"

  (
    cd "$stage/source/rust"
    ALERA_BUILD_VERSION="$previous_version" \
    ALERA_BUILD_COMMIT="$previous_commit" \
    CARGO_TARGET_DIR="$stage/target" \
      cargo build --locked -p alera-cli
  )
  cp "$stage/target/debug/alera" "$stage/bin/alera"
  chmod +x "$stage/bin/alera"
  readonly cached_binary_temp="$cache_root/$previous_commit/.alera.$$"
  cp "$stage/bin/alera" "$cached_binary_temp"
  chmod +x "$cached_binary_temp"
  mv -f "$cached_binary_temp" "$cached_binary"
fi

(
  cd "$root/rust"
  ALERA_PREVIOUS_HOST_BINARY="$cached_binary" \
  ALERA_PREVIOUS_HOST_VERSION="$previous_version" \
    cargo test \
      --locked \
      -p alera-cli \
      --test host_version_compatibility \
      v049_host_accepts_current_baseline_client \
      -- --exact --ignored
)
