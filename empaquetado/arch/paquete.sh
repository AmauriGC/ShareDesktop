#!/usr/bin/env bash
# Compila, empaqueta y prueba en un contenedor de Arch desechable.
#
#   paquete.sh VERSIÓN COMMIT
#
# Espera el repositorio en /repo, los avisos en /licencias y deja el resultado en /salida.
set -euo pipefail
version=$1 commit=$2
nombre=${version//-/}

pacman -Syu --noconfirm --needed git nasm rustup webkit2gtk-4.1 gtk3 libpipewire clang pkgconf libxcursor libxi libxkbcommon-x11
useradd -m obrero
git config --system --add safe.directory '*'
suma=$(sha256sum /licencias/LICENCIAS.txt | cut -d' ' -f1)

rellenar() {
  sed -e "s|@VERSION@|$1|" -e "s|@ORIGEN@|$2|" -e "s|@LICENCIAS@|$3|" -e "s|@SUMA@|$suma|" /repo/empaquetado/arch/PKGBUILD
}
github=https://github.com/AmauriGC/ShareDesktop
# El que se reparte apunta a la etiqueta y al release: sirve cuando se publiquen.
rellenar "$version" "git+$github.git#tag=v\$_version" \
  "LICENCIAS.txt::$github/releases/download/v\$_version/LICENCIAS.txt" > /salida/PKGBUILD

# Para compilar aquí, el mismo archivo con el commit que se está probando.
obra=/home/obrero/obra
install -d -o obrero "$obra" "$obra/anterior"
rellenar "$version" "git+file:///repo#commit=$commit" LICENCIAS.txt > "$obra/PKGBUILD"
cp /licencias/LICENCIAS.txt "$obra/"
chown -R obrero "$obra"
como_obrero() { runuser -u obrero -- bash -euo pipefail -c "cd $obra && $1"; }

como_obrero "cd /repo && rustup toolchain install"
como_obrero "PKGDEST=/home/obrero/obra makepkg --noconfirm"
# La "versión anterior" lleva lo mismo con otro número: no hay ninguna publicada.
como_obrero "sed -i 's|^_version=.*|_version=0.0.1|' PKGBUILD && PKGDEST=$obra/anterior makepkg --noconfirm --repackage"

como_obrero "cd src/sharedesktop && CARGO_TARGET_DIR=target cargo build --release --locked -p sharedesktop-host --example probar_paquete"
compilado=$obra/src/sharedesktop/target/release
objeto=$(find "$compilado/build" -name satd_sad.o | head -n 1)
[ -n "$objeto" ] || { echo "OpenH264 se compiló sin NASM" >&2; exit 1; }

# `makepkg` impone su nombre; el que se reparte dice para qué sistema es.
final=ShareDesktop-$version-arch-x86_64.pkg.tar.zst
cp "$obra/sharedesktop-$nombre-1-x86_64.pkg.tar.zst" "/salida/$final"
bash /repo/empaquetado/linux/probar.sh arch "$obra/anterior/sharedesktop-0.0.1-1-x86_64.pkg.tar.zst" \
  "/salida/$final" "$compilado/examples/probar_paquete" "$objeto"
