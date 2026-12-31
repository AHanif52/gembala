#!/bin/sh
# FR-125 (TECH 68.8 step 1): the asset a host (VPS) gets. One static musl `gembala`, so it runs whatever the distro and
# its glibc age (the glibc binary from ubuntu-22.04 does not start on Debian 11). Not the .deb: that one is the Tauri
# app and pulls webkit2gtk, and a host has no UI.
# Run on Linux of the target architecture (needs rustup and musl-tools). Writes into <out-dir>, default target/host:
#   gembala-<version>-linux-<arch>.tar.gz          arch = `uname -m` of the host: x86_64, aarch64
#   gembala-<version>-linux-<arch>.tar.gz.sha256
# usage: scripts/host-linux.sh [out-dir]
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$root/target/host}
arch=$(uname -m)
target=$arch-unknown-linux-musl
v=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['version'])" "$root/ui/src-tauri/tauri.conf.json")
rustup target add "$target"
# the home folder (= account name) stays out of the binary's panic paths, same as scripts/rilis.sh
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
cargo build -q -p gembala --release --target "$target" --manifest-path "$root/Cargo.toml"
bin=$root/target/$target/release/gembala
[ "$("$bin" --version)" = "gembala $v" ] || { echo "host-linux: $("$bin" --version) != gembala $v (tauri.conf.json)" >&2; exit 1; }
# a dynamic binary here means a dependency started linking a system library: the asset would stop being portable
if ldd "$bin" 2>&1 | grep -q '=>'; then
  echo "host-linux: $bin is not static:" >&2
  ldd "$bin" >&2
  exit 1
fi
if grep -qF "$HOME" "$bin"; then echo "host-linux: $HOME is still in $bin" >&2; exit 1; fi
mkdir -p "$out"
name=gembala-$v-linux-$arch.tar.gz
tar -C "$(dirname "$bin")" --owner=0 --group=0 --numeric-owner -czf "$out/$name" gembala
(cd "$out" && sha256sum "$name" > "$name.sha256")
cat "$out/$name.sha256"
