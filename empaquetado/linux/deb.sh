#!/usr/bin/env bash
# Crea el paquete de Ubuntu.
#
#   deb.sh VERSIÓN PROGRAMAS LICENCIAS DESTINO.deb
set -euo pipefail
version=${1/-/\~} programas=$2 licencias=$3 destino=$4
aqui=$(dirname "$0")

obra=$(mktemp -d)
trap 'rm -rf "$obra"' EXIT
raiz=$obra/raiz
mkdir -p "$raiz/DEBIAN" "$obra/debian"
# `mktemp` la crea privada, y sus permisos pasarían a la raíz del equipo.
chmod 755 "$raiz"
bash "$aqui/colocar.sh" "$programas" "$licencias" "$raiz"
install -Dm644 "$aqui/copyright" "$raiz/usr/share/doc/sharedesktop/copyright"

printf 'Source: sharedesktop\n\nPackage: sharedesktop\nArchitecture: amd64\n' > "$obra/debian/control"
enlazadas=$(cd "$obra" && dpkg-shlibdeps -O raiz/usr/bin/* | sed -n 's/^shlibs:Depends=//p')
[ -n "$enlazadas" ]
# La ventana de video las carga al abrirse, así que no aparecen enlazadas.
al_abrir="libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0"

cat > "$raiz/DEBIAN/control" <<FIN
Package: sharedesktop
Version: $version
Architecture: amd64
Maintainer: AmauriGC <AmauriGC@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$raiz" | cut -f1)
Depends: $enlazadas, $al_abrir
Recommends: xdg-desktop-portal
Section: net
Priority: optional
Homepage: https://github.com/AmauriGC/ShareDesktop
Description: Comparte tu pantalla o usa este equipo como pantalla
 Muestra en un equipo la pantalla de otro de la misma red, con las conexiones
 cifradas y solo entre equipos emparejados.
FIN
dpkg-deb --root-owner-group --build "$raiz" "$destino"
