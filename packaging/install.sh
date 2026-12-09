#!/bin/sh
# Instala o folego a partir dos binários deste diretório (tarball do release
# ou target/release). Uso: sudo ./install.sh  |  sudo ./install.sh --uninstall
set -eu
PREFIX=${PREFIX:-/usr}
if [ "$(id -u)" -ne 0 ]; then
  echo "Rode com sudo: sudo $0 $*" >&2
  exit 1
fi
HERE=$(cd "$(dirname "$0")" && pwd)
if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$PREFIX/bin/folego" "$PREFIX/libexec/folego/folego-helper" \
        /usr/share/polkit-1/actions/io.github.olhy_services.folego.policy \
        "$PREFIX/share/applications/io.github.olhy_services.folego.desktop" \
        "$PREFIX/share/icons/hicolor/scalable/apps/io.github.olhy_services.folego.svg"
  rmdir "$PREFIX/libexec/folego" 2>/dev/null || true
  echo "folego removido. Backups continuam em /var/lib/folego."
  exit 0
fi
find_bin() {
  for d in "$HERE" "$HERE/bin" "$HERE/../target/release"; do
    [ -x "$d/$1" ] && { echo "$d/$1"; return; }
  done
  echo "não achei o binário $1 (rode cargo build --release)" >&2; exit 1
}
find_file() {
  for d in "$HERE" "$HERE/packaging" "$HERE/share"; do
    [ -f "$d/$1" ] && { echo "$d/$1"; return; }
  done
  echo "não achei $1" >&2; exit 1
}
install -Dm755 "$(find_bin folego)" "$PREFIX/bin/folego"
install -Dm755 "$(find_bin folego-helper)" "$PREFIX/libexec/folego/folego-helper"
install -Dm644 "$(find_file io.github.olhy_services.folego.policy)" /usr/share/polkit-1/actions/io.github.olhy_services.folego.policy
install -Dm644 "$(find_file io.github.olhy_services.folego.desktop)" "$PREFIX/share/applications/io.github.olhy_services.folego.desktop"
install -Dm644 "$(find_file io.github.olhy_services.folego.svg)" "$PREFIX/share/icons/hicolor/scalable/apps/io.github.olhy_services.folego.svg"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$PREFIX/share/icons/hicolor" || true
echo "folego instalado. Abra pelo menu de aplicativos ou rode: folego"
