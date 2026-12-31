#!/usr/bin/env bash
# Crea un borrador con los archivos de una carpeta.
#
#   borrador.sh ETIQUETA TÍTULO COMMIT PRELIMINAR NOTAS CARPETA
#
# Si algo falla, borra el borrador que creó esta ejecución, por su número, y ningún otro.
set -euo pipefail

etiqueta=$1 titulo=$2 commit=$3 preliminar=$4 notas=$5 carpeta=$6
api="repos/$GITHUB_REPOSITORY/releases"

if gh api --paginate "$api" --jq '.[].tag_name' | grep -Fxq -- "$etiqueta"; then
  echo "Ya existe una versión o un borrador con la etiqueta $etiqueta. No se toca." >&2
  exit 1
fi

id=$(gh api --method POST "$api" -f tag_name="$etiqueta" -f name="$titulo" \
  -f target_commitish="$commit" -F body=@"$notas" -F draft=true -F prerelease="$preliminar" --jq .id)
deshacer() {
  echo "Algo falló: se borra el borrador $id, creado por esta ejecución" >&2
  gh api --method DELETE "$api/$id"
}
trap deshacer ERR

for archivo in "$carpeta"/*; do
  nombre=$(basename "$archivo")
  estado=$(gh api --method POST -H 'Content-Type: application/octet-stream' --input "$archivo" \
    "https://uploads.github.com/$api/$id/assets?name=$nombre" --jq .state)
  [ "$estado" = uploaded ]
  echo "Subido: $nombre"
done
[ "$(gh api "$api/$id" --jq '.assets | length')" = "$(find "$carpeta" -type f | wc -l)" ]
[ "$(gh api "$api/$id" --jq .draft)" = true ]
echo "Borrador $id listo: $titulo"
