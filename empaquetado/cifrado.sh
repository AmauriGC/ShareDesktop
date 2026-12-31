#!/usr/bin/env bash
# Cifra o descifra un archivo con la clave de la variable CLAVE_PAQUETES.
#
#   cifrado.sh cifrar|descifrar ORIGEN DESTINO
#
# La clave solo va por la entrada estándar: ni en los argumentos ni en archivos.
set -euo pipefail

if [ "${#CLAVE_PAQUETES}" -lt 32 ]; then
  echo "Falta el secreto CLAVE_PAQUETES" >&2
  exit 1
fi
case "$1" in
  cifrar) orden=(--symmetric --cipher-algo AES256) ;;
  descifrar) orden=(--decrypt) ;;
  *) echo "Orden desconocida: $1" >&2; exit 2 ;;
esac
printf '%s' "$CLAVE_PAQUETES" \
  | gpg --batch --quiet --no-symkey-cache --pinentry-mode loopback --passphrase-fd 0 \
    --output "$3" "${orden[@]}" "$2"
