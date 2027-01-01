#!/usr/bin/env bash
# Comprueba que un Ubuntu demasiado antiguo no instala el paquete. SOLO en un contenedor desechable.
#
#   rechazar.sh PAQUETE.deb
set -euo pipefail
paquete=$1

if [ ! -e /.dockerenv ] || [ "$(id -u)" != 0 ]; then
  echo "Este guion instala: solo se ejecuta en un contenedor" >&2
  exit 1
fi
export DEBIAN_FRONTEND=noninteractive LC_ALL=C
apt-get update -qq
if salida=$(apt-get install -y --no-install-recommends "$paquete" 2>&1); then
  echo "FALLO: se instaló en un Ubuntu que no se admite" >&2
  exit 1
fi
printf '%s\n' "$salida"
# Tiene que ser por las dependencias, y no por la red u otra cosa.
grep -q 'unmet dependencies' <<< "$salida" || { echo "FALLO: no se instaló, pero por otro motivo" >&2; exit 1; }
[ ! -e /usr/bin/sharedesktop ] || { echo "FALLO: quedaron archivos" >&2; exit 1; }
echo "Rechazado por sus dependencias"
