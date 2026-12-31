#!/usr/bin/env bash
# Coloca los programas y lo demás en una carpeta que hace de raíz. Igual en Ubuntu y Arch.
#
#   colocar.sh PROGRAMAS LICENCIAS RAÍZ
set -euo pipefail
programas=$1 licencias=$2 raiz=$3
repo=$(dirname "$0")/../..

for programa in sharedesktop sharedesktop-host sharedesktop-receiver; do
  install -Dm755 -s "$programas/$programa" "$raiz/usr/bin/$programa"
done
install -Dm644 "$licencias" "$raiz/usr/share/sharedesktop/LICENCIAS.txt"
install -Dm644 "$repo/empaquetado/linux/sharedesktop.desktop" "$raiz/usr/share/applications/sharedesktop.desktop"
install -Dm644 "$repo/apps/desktop/icons/icon.png" "$raiz/usr/share/icons/hicolor/256x256/apps/sharedesktop.png"
