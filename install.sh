#!/usr/bin/env bash
# install.sh — installs the latest bonito release and the kuna it pins into
# ${BONITO_INSTALL_DIR:-$HOME/.local/bin}, each verified against its own release's sha256 sums.
# Needs curl and tar. Run with --selftest to check the parsing logic without network access.
set -euo pipefail

repo=atirelli3/bonito
kuna_repo=Noelo-Lab/kuna
install_dir=${BONITO_INSTALL_DIR:-$HOME/.local/bin}

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

# Sets target (bonito's release-asset triple) and kuna_platform (kuna.sh's platform name) for
# $1-$2 (uname -s, uname -m), or returns 1 if the platform has no release.
detect_platform() {
  case "$1-$2" in
    Linux-x86_64) target=x86_64-unknown-linux-gnu kuna_platform=linux-x86_64 ;;
    Linux-aarch64) target=aarch64-unknown-linux-gnu kuna_platform=linux-arm64 ;;
    Darwin-arm64) target=aarch64-apple-darwin kuna_platform=macos-arm64 ;;
    Darwin-x86_64) target=x86_64-apple-darwin kuna_platform=macos-x86_64 ;;
    *) return 1 ;;
  esac
}

# Sets kuna_sha, kuna_asset and kuna_version from one "SHA  kuna-vVERSION-PLATFORM.EXT" line of
# kuna.sha256 ($1), or returns 1 if the line doesn't look like that.
parse_kuna_line() {
  kuna_sha=$(awk '{print $1}' <<<"$1")
  kuna_asset=$(awk '{print $2}' <<<"$1")
  [[ $kuna_asset =~ ^kuna-v([0-9.]+)-.+$ ]] || return 1
  kuna_version=${BASH_REMATCH[1]}
}

selftest() {
  if ! detect_platform Linux x86_64 || [[ $target != x86_64-unknown-linux-gnu || $kuna_platform != linux-x86_64 ]]; then
    echo "selftest: detect_platform Linux x86_64 failed" >&2
    exit 1
  fi
  if ! detect_platform Darwin arm64 || [[ $target != aarch64-apple-darwin || $kuna_platform != macos-arm64 ]]; then
    echo "selftest: detect_platform Darwin arm64 failed" >&2
    exit 1
  fi
  if detect_platform Plan9 x86_64; then
    echo "selftest: detect_platform Plan9 x86_64 should have failed" >&2
    exit 1
  fi

  local line="cc9c8ac864e53d723c6f189739196c3a0ee84a3efa3714ab0886080699f16574  kuna-v1.1005-linux-arm64.tar.gz"
  if ! parse_kuna_line "$line" \
    || [[ $kuna_sha != cc9c8ac864e53d723c6f189739196c3a0ee84a3efa3714ab0886080699f16574 \
       || $kuna_asset != kuna-v1.1005-linux-arm64.tar.gz || $kuna_version != 1.1005 ]]; then
    echo "selftest: parse_kuna_line failed" >&2
    exit 1
  fi

  echo "install.sh: selftest ok"
}

if [[ ${1:-} == --selftest ]]; then
  selftest
  exit 0
fi

detect_platform "$(uname -s)" "$(uname -m)" || { echo "install.sh: unsupported platform $(uname -sm)" >&2; exit 1; }

mkdir -p "$install_dir"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

asset="bonito-$target.tar.gz"
sha_asset="bonito-$target.sha256"
curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$tmp/$asset" \
  "https://github.com/$repo/releases/latest/download/$asset"
curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$tmp/$sha_asset" \
  "https://github.com/$repo/releases/latest/download/$sha_asset"
expected=$(awk '{print $1}' "$tmp/$sha_asset")
[[ $(sha256 "$tmp/$asset") == "$expected" ]] || { echo "install.sh: $asset does not match its sha256" >&2; exit 1; }
tar -xzf "$tmp/$asset" -C "$tmp"
install -m 755 "$tmp/bonito" "$install_dir/bonito"
echo "install.sh: installed bonito -> $install_dir/bonito"

curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$tmp/kuna.sha256" \
  "https://github.com/$repo/releases/latest/download/kuna.sha256"
line=$(grep -F -- "-$kuna_platform." "$tmp/kuna.sha256") \
  || { echo "install.sh: no kuna sum for $kuna_platform in kuna.sha256" >&2; exit 1; }
parse_kuna_line "$line" || { echo "install.sh: could not parse kuna.sha256 line: $line" >&2; exit 1; }

installed_version=""
if [[ -x "$install_dir/kuna" ]]; then
  installed_version=$("$install_dir/kuna" --version 2>/dev/null || true)
fi
if [[ $installed_version == "kuna $kuna_version" ]]; then
  echo "install.sh: kuna $kuna_version already installed"
else
  curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$tmp/$kuna_asset" \
    "https://github.com/$kuna_repo/releases/download/v$kuna_version/$kuna_asset"
  [[ $(sha256 "$tmp/$kuna_asset") == "$kuna_sha" ]] \
    || { echo "install.sh: $kuna_asset does not match its pinned sha256" >&2; exit 1; }
  kuna_dir="$tmp/kuna"
  mkdir -p "$kuna_dir"
  tar -xf "$tmp/$kuna_asset" -C "$kuna_dir" --strip-components=1
  install -m 755 "$kuna_dir/kuna" "$install_dir/kuna"
  echo "install.sh: installed kuna $kuna_version -> $install_dir/kuna"
fi

case ":$PATH:" in
  *":$install_dir:"*) ;;
  *)
    echo
    echo "Add $install_dir to your PATH:"
    echo "  export PATH=\"$install_dir:\$PATH\""
    ;;
esac
