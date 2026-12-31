#!/usr/bin/env bash
# Reúne los avisos de licencia de todo lo que va en los paquetes. Necesita `cargo about`.
#
#   generar.sh DESTINO
set -euo pipefail
destino=$(realpath -m "$1")
cd "$(dirname "$0")/../.."

cargo fetch --locked
openh264=$(cargo metadata --locked --format-version 1 \
  | jq -r '.packages[] | select(.name == "openh264-sys2") | .manifest_path' | xargs dirname)
crates=$(mktemp)
cargo about generate --locked --workspace --fail --config empaquetado/licencias/about.toml \
  --output-file "$crates" empaquetado/licencias/about.hbs

parte() {
  printf '\n========================================================================\n%s\n\n' "$1"
}
{
  echo "ShareDesktop y los avisos de licencia de lo que incluye."
  parte "ShareDesktop"
  cat LICENSE
  parte "OpenH264, de Cisco Systems. Compilado desde su código: https://github.com/cisco/openh264"
  cat "$openh264/upstream/LICENSE"
  for letra in Figtree Atkinson SpaceGrotesk JetBrainsMono; do
    parte "Letra: $letra"
    cat "apps/desktop/ui/letras/OFL-$letra.txt"
  done
  parte "WebView2Loader, de Microsoft. Solo en Windows"
  cat empaquetado/licencias/webview2.txt
  parte "Biblioteca estándar de Rust: MIT o Apache-2.0. https://github.com/rust-lang/rust"
  echo "Los textos de esas dos licencias están más abajo."
  parte "Componentes en Rust. Cada uno lleva la dirección de su código fuente"
  cat "$crates"
} > "$destino"
rm "$crates"

# Si una herramienta cambiara de formato, mejor fallar que repartir un archivo a medias.
for texto in "Cisco Systems" "SIL OPEN FONT LICENSE" "Mozilla Public License" "- rustls " "- tauri " "- aws-lc-sys "; do
  grep -Fiq -- "$texto" "$destino" || { echo "Falta en los avisos: $texto" >&2; exit 1; }
done
