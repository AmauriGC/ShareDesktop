#!/usr/bin/env bash
# Instala, prueba, actualiza y desinstala un paquete. SOLO en un contenedor desechable.
#
#   probar.sh deb|arch ANTERIOR NUEVO PROBADOR OBJETO_DE_NASM
set -euo pipefail
sistema=$1 anterior=$2 nuevo=$3 probador=$4 objeto=$5
repo=$(dirname "$0")/../..

if [ ! -e /.dockerenv ] || [ "$(id -u)" != 0 ]; then
  echo "Este guion instala y desinstala: solo se ejecuta en un contenedor" >&2
  exit 1
fi
paso() { printf '\n== %s\n' "$1"; }
fallo() { echo "FALLO: $1" >&2; exit 1; }

export DEBIAN_FRONTEND=noninteractive
case $sistema in
  deb)
    apt-get update -qq
    instalar() { apt-get install -y -qq --no-install-recommends "$@" > /dev/null; }
    quitar() { apt-get purge -y -qq sharedesktop > /dev/null; }
    version() { dpkg-query -W -f '${Version}' sharedesktop; }
    herramientas="xvfb xauth x11-utils"
    ;;
  arch)
    instalar() { if [ -e "$1" ]; then pacman -U --noconfirm "$1" > /dev/null; else pacman -S --noconfirm --needed "$@" > /dev/null; fi; }
    quitar() { pacman -Rn --noconfirm sharedesktop > /dev/null; }
    version() { pacman -Q sharedesktop | cut -d' ' -f2; }
    herramientas="xorg-server-xvfb xorg-xauth xorg-xwininfo"
    ;;
  *) fallo "sistema desconocido: $sistema" ;;
esac

# La persona inventada no puede leer la carpeta de quien compiló.
install -m755 "$probador" /usr/local/bin/probar_paquete
probador=/usr/local/bin/probar_paquete

paso "Instalar la versión anterior"
instalar "$anterior"
antes=$(version)

paso "Las dependencias declaradas bastan"
for programa in sharedesktop sharedesktop-host sharedesktop-receiver; do
  if ldd "/usr/bin/$programa" | grep "not found"; then fallo "a $programa le falta una biblioteca"; fi
done
ldconfig
for biblioteca in libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libXcursor.so.1 libXi.so.6 libxkbcommon.so.0 libxkbcommon-x11.so.0 libwayland-client.so.0; do
  ldconfig -p | grep -Fq "$biblioteca" || fallo "falta $biblioteca"
done
for archivo in /usr/share/applications/sharedesktop.desktop /usr/share/icons/hicolor/256x256/apps/sharedesktop.png /usr/share/sharedesktop/LICENCIAS.txt; do
  [ -s "$archivo" ] || fallo "falta $archivo"
done

paso "Rutinas de NASM en los programas instalados"
"$probador" nasm /usr/bin/sharedesktop-host "$objeto"
# `satd_sad` es del codificador. El receptor solo decodifica, y usa otras.
"$probador" nasm /usr/bin/sharedesktop-receiver "$(dirname "$objeto")/mc_luma.o"

# Una persona inventada, con todo dentro de una carpeta temporal.
useradd -m -d /tmp/persona persona
datos=/tmp/persona/.local/share
como() { runuser -u persona -- env HOME=/tmp/persona "$@"; }
como mkdir -p /tmp/persona/.config/sharedesktop
como cp "$repo/crates/settings/tests/muestras/v1.toml" /tmp/persona/.config/sharedesktop/configuracion.toml

paso "Emparejar y ver, con los programas instalados"
como "$probador" emparejar /usr/bin "$datos"

paso "Ventanas"
# shellcheck disable=SC2086
instalar $herramientas
cat > /tmp/ventanas.sh <<'FIN'
set -euo pipefail
"$1" reconectar /usr/bin "$2" --ventana &
prueba=$!
titulo='"Imagen de prueba de .*": ("sharedesktop" "sharedesktop")'
visto=
while kill -0 "$prueba" 2> /dev/null; do
  if xwininfo -root -tree 2> /dev/null | grep -q "$titulo"; then visto=si; fi
  sleep 0.2
done
wait "$prueba"
[ -n "$visto" ] || { echo "La ventana del receptor no dice que es una imagen de prueba" >&2; exit 1; }
echo "La ventana del receptor dice qué muestra"
sharedesktop &
aplicacion=$!
for _ in $(seq 60); do
  if xwininfo -root -tree | grep -q '"ShareDesktop"' && pgrep -f WebKitWebProcess > /dev/null; then
    sleep 3
    kill -0 "$aplicacion"
    echo "La aplicación abre su ventana"
    kill "$aplicacion"
    exit 0
  fi
  sleep 1
done
echo "La aplicación no abrió su ventana" >&2
exit 1
FIN
como xvfb-run -a -s "-screen 0 1280x900x24" bash /tmp/ventanas.sh "$probador" "$datos"

huellas() { find /tmp/persona/.config/sharedesktop "$datos" -type f \( -name '*.toml' -o -name '*.key' -o -name '*.json' \) -exec sha256sum {} + | sort; }
guardado=$(huellas)
[ "$(printf '%s\n' "$guardado" | wc -l)" -ge 5 ] || fallo "no se crearon los datos de prueba: $guardado"

paso "Actualizar encima"
instalar "$nuevo"
[ "$(version)" != "$antes" ] || fallo "no cambió la versión"
echo "De $antes a $(version)"
[ "$(huellas)" = "$guardado" ] || fallo "cambiaron los datos al actualizar"
como "$probador" reconectar /usr/bin "$datos"

paso "Desinstalar"
quitar
for resto in /usr/bin/sharedesktop /usr/bin/sharedesktop-host /usr/bin/sharedesktop-receiver /usr/share/sharedesktop /usr/share/applications/sharedesktop.desktop; do
  [ ! -e "$resto" ] || fallo "quedó $resto"
done
[ "$(huellas | cut -d' ' -f3 | wc -l)" = "$(printf '%s\n' "$guardado" | wc -l)" ] || fallo "se borraron datos"
paso "Todo bien"
