#!/bin/sh
# Gera dist/folego_<versão>_<arch>.deb e dist/folego-<versão>-<arch>-linux.tar.gz
# a partir de target/release (rode `cargo build --release` antes).
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH_DEB=$(dpkg --print-architecture 2>/dev/null || echo amd64)
ARCH=$(uname -m)
BIN=target/release
[ -x "$BIN/folego" ] && [ -x "$BIN/folego-helper" ] || { echo "rode cargo build --release" >&2; exit 1; }
rm -rf dist && mkdir -p dist

# --- .deb
ROOT=dist/deb
install -Dm755 "$BIN/folego" "$ROOT/usr/bin/folego"
install -Dm755 "$BIN/folego-helper" "$ROOT/usr/libexec/folego/folego-helper"
install -Dm644 packaging/io.github.olhy_services.folego.policy "$ROOT/usr/share/polkit-1/actions/io.github.olhy_services.folego.policy"
install -Dm644 packaging/io.github.olhy_services.folego.desktop "$ROOT/usr/share/applications/io.github.olhy_services.folego.desktop"
install -Dm644 packaging/io.github.olhy_services.folego.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/io.github.olhy_services.folego.svg"
install -Dm644 LICENSE "$ROOT/usr/share/doc/folego/copyright"
install -Dm644 crates/app/assets/fonts/OFL.txt "$ROOT/usr/share/doc/folego/fonts-OFL.txt"
SIZE=$(du -sk "$ROOT/usr" | cut -f1)
mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<CTRL
Package: folego
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH_DEB
Installed-Size: $SIZE
Depends: libc6, pkexec | policykit-1, libgl1, libxkbcommon0
Recommends: zram-tools
Suggests: docker.io
Maintainer: Olhy Tecnologia <noreply@users.noreply.github.com>
Homepage: https://github.com/olhy-services/folego
Description: monitor de sistema para notebooks que rodam IA local
 Mostra RAM, swap por dispositivo (zram com compressão real), quem grava no
 SSD, temperatura, GPU, Docker e caches; explica em português simples e
 ajusta zram/swapfile/sysctl via polkit, com backup e reversão.
CTRL
dpkg-deb --root-owner-group --build "$ROOT" "dist/folego_${VERSION}_${ARCH_DEB}.deb" >/dev/null
rm -rf "$ROOT"

# --- tarball
T="dist/folego-${VERSION}-${ARCH}-linux"
mkdir -p "$T"
cp "$BIN/folego" "$BIN/folego-helper" packaging/install.sh packaging/io.github.olhy_services.folego.* LICENSE README.md crates/app/assets/fonts/OFL.txt "$T/"
tar -C dist -czf "$T.tar.gz" "$(basename "$T")"
rm -rf "$T"
(cd dist && sha256sum ./* > SHA256SUMS)
ls -la dist
