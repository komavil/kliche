#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Livrables de kliche dans dist/ : paquet .deb (architecture de la machine), installateur et zip portable Windows x64, SHA256SUMS.
# Usage : scripts/package.sh [linux|windows|all]
# Outils : Rust stable (cible x86_64-pc-windows-msvc), cargo-xwin, clang-cl, lld-link, llvm-rc, makensis, dpkg-deb,
# python3. BUILD_ENV=<fichier> : script sourcé avant la construction pour régler le PATH.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
# shellcheck disable=SC1090
[ -z "${BUILD_ENV:-}" ] || . "$BUILD_ENV"
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
R=$PWD
mkdir -p dist
# chemins de compilation neutralisés dans les livrables
REMAP="--remap-path-prefix=$R=/build/kliche --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=${RUSTUP_HOME:-$HOME/.rustup}=/rustup --remap-path-prefix=$HOME=/build"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=/build"

# Modèles OCR (CC-BY-SA-4.0) : téléchargés une fois, empreintes figées (les mêmes que dans crates/kliche-ocr).
M=target/modeles
mkdir -p "$M"
modele() {
  [ -f "$M/$1" ] || curl -fsSL -o "$M/$1" "https://ocrs-models.s3-accelerate.amazonaws.com/$1"
  echo "$2  $M/$1" | sha256sum -c --quiet
}
modele text-detection.onnx a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe
modele text-recognition.onnx 86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5

linux() {
  RUSTFLAGS="$REMAP" cargo build --release --locked -p kliche
  local DEBARCH; DEBARCH=$(dpkg --print-architecture)
  local D=target/deb t
  rm -rf "$D"
  install -Dm755 target/release/kliche "$D/usr/bin/kliche"
  install -Dm644 packaging/kliche.desktop "$D/usr/share/applications/kliche.desktop"
  install -Dm644 docs/logo/kliche-icone.svg "$D/usr/share/icons/hicolor/scalable/apps/kliche.svg"
  for t in 16 32 48 64 128 256 512; do
    install -Dm644 "docs/logo/png/kliche-$t.png" "$D/usr/share/icons/hicolor/${t}x${t}/apps/kliche.png"
  done
  for f in "$M"/*.onnx packaging/LICENSE-models.txt; do install -Dm644 "$f" "$D/usr/share/kliche/modeles/$(basename "$f")"; done
  install -Dm644 README.md "$D/usr/share/doc/kliche/README.md"
  install -Dm644 LICENSE "$D/usr/share/doc/kliche/LICENSE"
  cat > "$D/usr/share/doc/kliche/copyright" <<EOF
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: kliche
Source: https://github.com/komavil/kliche

Files: *
Copyright: 2026 Gregory Roche and Claude Code
License: AGPL-3.0-or-later
 Full text: /usr/share/doc/kliche/LICENSE
 or https://www.gnu.org/licenses/agpl-3.0.html

Files: usr/share/kliche/modeles/*.onnx
Copyright: Robert Knight (ocrs-models)
License: CC-BY-SA-4.0
 https://creativecommons.org/licenses/by-sa/4.0/
EOF
  mkdir -p "$D/DEBIAN"
  # version Debian : « ~ » trie la pré-version avant la version finale (0.0.1~alpha < 0.0.1)
  cat > "$D/DEBIAN/control" <<EOF
Package: kliche
Version: ${V/-/\~}
Architecture: $DEBARCH
Maintainer: Gregory Roche <114733630+gregoryrochevirt@users.noreply.github.com>
Homepage: https://github.com/komavil/kliche
Section: graphics
Priority: optional
Depends: libc6 (>= 2.36), libgl1, libegl1, libxkbcommon-x11-0, libxcursor1, libxi6, libxrandr2
Recommends: xdg-desktop-portal
Description: Fast screenshots with annotations and automatic masking
 One shortcut: area, window, screen or same area again, copied and saved
 without a dialog. Annotations, masking of addresses and secrets through local
 text recognition, searchable history, numbered procedures exported to
 Markdown or HTML. Nothing leaves the computer. In French or English.
EOF
  dpkg-deb --root-owner-group --build "$D" "dist/kliche_${V}_$DEBARCH.deb" >/dev/null
}

windows() {
  RUSTFLAGS="$REMAP -C target-feature=+crt-static" cargo xwin build --release --locked -p kliche --target x86_64-pc-windows-msvc
  local N="kliche-$V-windows-x64-portable"
  local S=target/portable/$N
  rm -rf target/portable && mkdir -p "$S/kliche-data"
  cp target/x86_64-pc-windows-msvc/release/kliche.exe README.md "$S/"
  cp LICENSE "$S/LICENSE.txt"
  echo "kliche portable mode: this folder holds all the data." > "$S/kliche-data/README.txt"
  mkdir -p "$S/modeles" && cp "$M"/*.onnx packaging/LICENSE-models.txt "$S/modeles/"
  rm -f "dist/$N.zip"
  python3 -I - "$PWD/target/portable" "$PWD/dist/$N.zip" <<'PY'
import sys, zipfile
from pathlib import Path
src, out = Path(sys.argv[1]), sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for p in sorted(src.rglob("*")):
        if p.is_file():
            z.write(p, p.relative_to(src).as_posix())
PY
  local ico
  ico=$PWD/docs/logo/kliche.ico
  makensis -WX -V2 -DVERSION="$V" -DVERSION4="${V%%-*}.0" -DSRC="$PWD/$S" -DICO="$ico" \
    -DOUT="$PWD/dist/kliche-$V-windows-x64-setup.exe" packaging/kliche.nsi
}

case "${1:-all}" in
  linux) linux ;;
  windows) windows ;;
  all) linux; windows ;;
  *) echo "usage : $0 [linux|windows|all]" >&2; exit 2 ;;
esac
( cd dist && sha256sum kliche[_-]"$V"* > SHA256SUMS && cat SHA256SUMS )
