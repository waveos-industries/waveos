#!/bin/sh
set -eu

main() {
  repo="waveos-industries/waveos"
  bin_dir="${WAVE_INSTALL_DIR:-$HOME/.local/bin}"
  if [ -n "${WAVE_VERSION:-}" ]; then
    base="https://github.com/$repo/releases/download/v${WAVE_VERSION#v}"
  else
    base="https://github.com/$repo/releases/latest/download"
  fi
  base="${WAVE_BASE_URL:-$base}"

  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") target="aarch64-apple-darwin" ;;
    "Linux x86_64") target="x86_64-unknown-linux-gnu" ;;
    *) fail "unsupported platform $(uname -s) $(uname -m); only macOS arm64 and Linux x86_64 are released" ;;
  esac

  work="$(mktemp -d)"
  stage=""
  trap 'rm -rf "$work" ${stage:+"$stage"}' EXIT

  curl -fsSL "$base/SHA256SUMS.txt" -o "$work/SHA256SUMS.txt"
  line="$(grep -- "-$target\.tar\.gz\$" "$work/SHA256SUMS.txt")" || fail "no release archive for $target"
  expected="${line%% *}"
  archive="${line##* }"
  curl -fsSL "$base/$archive" -o "$work/$archive"
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$work/$archive")"
  else
    actual="$(shasum -a 256 "$work/$archive")"
  fi
  [ "${actual%% *}" = "$expected" ] || fail "checksum mismatch for $archive"

  mkdir -p "$bin_dir"
  stage="$(mktemp -d "$bin_dir/.wave-install.XXXXXX")"
  tar -xzf "$work/$archive" -C "$stage" wave wave-daemon
  for name in wave wave-daemon; do
    chmod 755 "$stage/$name"
    "$stage/$name" --version >/dev/null ||
      fail "the downloaded $name does not run here; nothing was installed (Linux needs glibc 2.34 or newer, musl is not supported)"
  done
  for name in wave wave-daemon; do
    mv -f "$stage/$name" "$bin_dir/$name"
  done

  echo "Installed $("$bin_dir/wave" --version) in $bin_dir"
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "Add $bin_dir to your PATH to run wave." ;;
  esac
}

fail() {
  echo "install: $1" >&2
  exit 1
}

main "$@"
