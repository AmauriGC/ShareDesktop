#!/usr/bin/env bash
# Muestra la versión de Cargo.toml. Con una etiqueta (refs/tags/…), falla si no coincide.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(awk -F'"' '/^\[/ { dentro = ($0 == "[workspace.package]") } dentro && /^version *=/ { print $2; exit }' Cargo.toml)
if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$'; then
  echo "La versión de Cargo.toml no es válida: '$version'" >&2
  exit 1
fi
case "${1:-}" in
  refs/tags/*)
    if [ "$1" != "refs/tags/v$version" ]; then
      echo "La etiqueta ${1#refs/tags/} no coincide con la versión $version de Cargo.toml" >&2
      exit 1
    fi
    ;;
esac
echo "$version"
