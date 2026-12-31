# 006 - Plan

## Ronda 1

Rama `feat/instaladores`, desde `main` con la 005c. Solo es el plan: no hay nada implementado.

### Lo que hay que decidir

| Duda | Quién | Propuesta |
|---|---|---|
| 1. Pasar los paquetes cifrados de un trabajo a otro | Planificador | Sí, con un secreto del repositorio |
| 2. Crear ese secreto en GitHub | Usuario | Lo creo yo con `gh`, al azar y sin mostrarlo |
| 3. Inno Setup en vez del empaquetador de Tauri | Planificador | Sí |
| 4. Procedencia firmada mientras no se publica | Usuario | Solo con etiqueta, no en las pruebas a mano |
| 5. H.264 | Usuario | Opción A, en una tarea propia y antes de publicar |

El detalle de cada una está abajo.

### Archivos

| Archivo | Para qué |
|---|---|
| `.github/workflows/paquetes.yml` | El flujo |
| `empaquetado/windows/sharedesktop.iss` | Instalador de Inno Setup |
| `empaquetado/linux/deb.sh`, `sharedesktop.desktop` | `.deb` y acceso en el menú |
| `empaquetado/arch/PKGBUILD` | Paquete de Arch |
| `empaquetado/licencias/` | Configuración y plantilla de `cargo-about`, y avisos que no vienen de un crate |
| `empaquetado/probar.sh`, `probar.ps1` | Instalar, comprobar, actualizar y desinstalar en el flujo |
| `apps/host/tests/paquete.rs` | Sesión real con los programas instalados |
| `apps/desktop` | Licencias en Ajustes, aviso de actualización y versión única |
| `README.md`, `CONTRIBUTING.md`, `docs/ARQUITECTURA.md`, `docs/HOJA-DE-RUTA.md` | Uso, cómo crear una versión y decisiones |

### El flujo

Se inicia con una etiqueta `v*` o a mano.

| Trabajo | Sistema | Qué hace |
|---|---|---|
| `version` | Ubuntu | Lee `Cargo.toml`. Con etiqueta, falla si no coinciden |
| `verificar` | Windows y Ubuntu | fmt, clippy y test, como el CI |
| `licencias` | Ubuntu | Genera los avisos |
| `windows` | `windows-2025` | Compila, empaqueta y prueba |
| `ubuntu` | `ubuntu-22.04` | Compila, empaqueta y prueba |
| `arch` | Contenedor de Arch | Compila, empaqueta y prueba |
| `borrador` | Ubuntu | Espera a todos, crea las sumas, firma la procedencia y crea el borrador |

- Permisos: `contents: read` en general. Solo `borrador` tiene `contents: write`, `id-token: write` y `attestations: write`.
- Solo se usan acciones de GitHub (`actions/*`), también fijadas por commit. El contenedor de Arch, por su huella.
- `borrador` necesita que los demás terminen bien, así que un fallo impide crearlo. Si falla al subir un archivo, borra el borrador que él mismo creó, y ningún otro.
- Si ya hay una versión publicada con esa etiqueta, falla. Las versiones con guion se marcan como preliminares.
- A mano, el borrador se titula "Prueba" con el número de ejecución y el commit.
- GitHub no deja iniciar a mano un flujo que aún no está en `main`. Durante la tarea se activa también al subir a `feat/instaladores`, y se quita antes de integrar.

### Cómo pasan los paquetes al borrador (dudas 1 y 2)

Cada sistema compila en su propia máquina y algo tiene que llevar los archivos hasta `borrador`:

| Vía | Problema |
|---|---|
| Artefactos sin cifrar | Los baja cualquiera con cuenta. Descartada por la tarea |
| Caché de Actions | Un PR desde una copia del repositorio puede leer la de `main` |
| Que cada trabajo suba al borrador | Los tres necesitarían permiso de escritura, y un fallo lo deja a medias |
| **Artefactos cifrados** | Exige un secreto |

Propuesta: cifrar con `gpg` (AES-256) y una clave aleatoria de 256 bits, guardada como secreto `CLAVE_PAQUETES`. Los artefactos caducan en un día. La SHA-256 de cada paquete viaja aparte, como salida del trabajo, y `borrador` la comprueba al descifrar. Los PR de otras personas no reciben el secreto.

Los borradores solo se listan a quien puede escribir en el repositorio, según la [documentación de GitHub](https://docs.github.com/en/rest/releases/releases).

### Procedencia (duda 4)

En un repositorio público, GitHub anota la procedencia en un [registro público que no se puede borrar](https://docs.github.com/en/actions/concepts/security/artifact-attestations). Revela el nombre y la huella de cada paquete, no su contenido. Por eso propongo crearla solo con etiqueta: las pruebas a mano llevan sumas, pero no procedencia.

### Windows (duda 3)

Inno Setup 6.7.1 ya viene en `windows-2025`. Su licencia permite distribuir los instaladores que genera. El empaquetador de Tauri se descarta por dos motivos comprobados en su código:

- Instala en `%LOCALAPPDATA%\ShareDesktop`, **la carpeta donde están las claves y los emparejamientos**.
- Solo busca abierto el programa principal, no el host ni el receptor.

Con Inno Setup:

- Instala en `%LOCALAPPDATA%\Programs\ShareDesktop`, sin administrador, en español, con acceso en Inicio y desinstalador.
- Si alguno de los tres programas está en uso, avisa y ofrece reintentar o cancelar **antes** de tocar nada, tanto al instalar como al desinstalar. No cierra nada por su cuenta. En modo silencioso, termina con error.
- Si falta WebView2, lo dice y ofrece abrir la página de Microsoft. Windows 11 ya lo trae.
- No crea reglas de cortafuegos ni borra datos.

**Problema encontrado**: el host y el receptor compilados ahora piden `vcruntime140.dll`, que no está en todos los equipos. Sin ella no abren. Se compilará con `-C target-feature=+crt-static`, y el flujo comprobará que ninguno la pide.

### Ubuntu

- Se compila en 22.04, la más antigua con `libwebkit2gtk-4.1` en sus repositorios. Se prueba la instalación en 22.04, 24.04 y 26.04.
- Se arma con `dpkg-deb`, sin herramientas nuevas. `dpkg-shlibdeps` calcula las dependencias enlazadas. Las que la ventana de video carga al abrirse no las detecta y se declaran a mano: X11, XCB, Xcursor, Xi, xkbcommon y Wayland.
- Los tres programas van en `/usr/bin`; el icono y el acceso, en `/usr/share`.
- 22.04 sale del soporte estándar en abril de 2027. Entonces se pasa a 24.04.

### Arch

- El `PKGBUILD` que se adjunta compila desde la etiqueta. El flujo usa el mismo archivo con el código del commit que se está probando.
- `makepkg` se ejecuta con un usuario sin privilegios, y sin LTO, porque el códec es C++ enlazado dentro de Rust.
- Se anuncia como experimental en el README y en el borrador.

### Actualizar con la aplicación abierta en Linux

`dpkg` y `pacman` cambian los archivos sin problema, pero la aplicación abierta es la antigua y lanzaría un host nuevo. Hacer fallar el paquete estropearía la actualización de todo el sistema. En su lugar, la aplicación comprueba antes de lanzar un programa si su propio archivo fue sustituido y, si es así, pide cerrarla y volver a abrirla. Lo que ya se esté compartiendo sigue.

### NASM

El flujo lo instala y lo comprueba dos veces:

1. Al compilar, falla si `openh264-sys2` escribió que no usó el ensamblador.
2. **En el paquete instalado**: el host con `--codificador cpu --diagnostico` muestra las capacidades del procesador que usa OpenH264. Sin NASM el código devuelve siempre `0x0`. No depende de medir tiempos en una máquina compartida.

### Licencias

- `cargo-about` 0.9.3 (MIT o Apache-2.0) genera `LICENCIAS.txt`. Se descarga ya compilado, con su SHA-256 fijada, y solo en el flujo.
- Lista cerrada de licencias admitidas: una nueva hace fallar el flujo hasta revisarla. Hoy casi todo es MIT, Apache-2.0, BSD, ISC, Zlib o Unicode. Hay 5 crates MPL-2.0, que obligan a decir dónde está su código.
- Se añaden a mano OpenH264, las cuatro letras y la licencia propia.
- Ajustes gana el botón "Licencias". Rust lee el archivo instalado, con límite de tamaño, y la página lo muestra como texto. Es una orden nueva, `licencias`, con su permiso. Al compilar en casa el archivo no existe, y se dice.

### Versión

Se quita `version` de `tauri.conf.json`: Tauri usa entonces la de `Cargo.toml`. Los nombres se adaptan a cada sistema: `0.1.0-alpha.1` es `0.1.0~alpha.1` en Ubuntu y `0.1.0alpha.1` en Arch.

### Pruebas en el flujo, por paquete

1. Instalar una versión anterior: el mismo contenido con un número menor, porque no hay ninguna publicada.
2. Crear configuración, emparejar por `127.0.0.1` con los programas instalados y ver el patrón con el receptor `--sin-ventana`.
3. Comprobar NASM, que la aplicación abre su ventana (con Xvfb en Linux) y que los avisos están.
4. Instalar encima y comprobar que configuración y claves son idénticas y que reconecta sin código.
5. En Windows, intentar actualizar con la aplicación abierta: debe negarse sin cambiar nada.
6. Desinstalar: no quedan programas ni accesos, y los datos siguen.

Además, pruebas normales de la lectura de licencias y del aviso de actualización.

**No lo cubre el flujo**: la ventana en un escritorio real, el cortafuegos, el aviso de Windows por no estar firmado y dos equipos en red. Eso lo prueba el usuario con el borrador, incluida la aplicación con ventana en Ubuntu, que quedó pendiente de la 005c.

### Dependencias

Ninguna nueva en los programas. En el flujo: Inno Setup, `cargo-about`, NASM (BSD-2-Clause) y las herramientas de cada sistema.

### H.264: qué costaría cada opción (duda 5)

No es asesoría legal. Lo de Cisco sale de su [licencia](https://www.openh264.org/BINARY_LICENSE.txt) y sus [preguntas frecuentes](https://www.openh264.org/faq.html); las tarifas, de [Via LA](https://www.via-la.com/licensing-2/avc-h-264/).

| Opción | Dinero | Trabajo | Calidad y velocidad |
|---|---|---|---|
| **A. Binario de Cisco**, descargado en el equipo del usuario | Cisco cubre su binario si se cumplen sus condiciones | Medio | Es el mismo códec: se espera lo mismo, falta medirlo |
| **B. Códecs del sistema y de la GPU** | Sin confirmar que cubran este uso | Alto | Mejor con GPU; sin ella, depende del equipo |
| **C. Seguir como ahora, con licencia de Via LA** | Las primeras 100 000 unidades al año figuran a 0 USD; después, 0,20 USD cada una | Ninguno en el código; trámite legal | Sin cambios |
| **D. No publicar paquetes** | 0 | Ninguno | Sin cambios, pero cada quien compila |

**A.** Hay que descargarlo aparte, poder activarlo y desactivarlo, y mostrar "OpenH264 Video Codec provided by Cisco Systems, Inc." y su licencia. El crate ya sabe cargarlo y trae las huellas de las versiones 2.6.0 y 2.7.0; las descargas de la 2.7.0 para Windows y Linux pesan 0,46 y 0,63 MB. Falta descargarlo, comprobarlo y ofrecerlo en la interfaz. Necesita Internet la primera vez. Cisco solo cubre ese grupo de patentes, no otras reclamaciones.

**B.** En Windows el host ya codifica así. Según la 005a, frente a OpenH264 gana unos 3 dB con texto y baja la CPU por cuadro de 13,4 a 2,9 ms, pero con texto que se desplaza despacio usa 19,8 Mbps en vez de 7,6. Falta decodificar en Windows y todo en Linux, con más `unsafe` y más diferencias entre equipos. Sin GPU no queda alternativa propia.

**C.** La página no aclara si un programa gratuito cuenta igual ni qué hay que firmar. Habría que preguntarles.

**Recomendación**: A como base, conservando la GPU que ya se usa en Windows. Quita del paquete el códec compilado por nosotros y es lo que menos cambia. Hasta decidirlo, los borradores no se publican.

### Riesgos

- El paquete de Arch se compila contra bibliotecas que cambian cada semana. El `PKGBUILD` permite rehacerlo.
- Los servidores de Windows y Ubuntu no tienen la GPU del usuario: allí solo se prueba la CPU.
- Sin firma de código, Windows mostrará un aviso al instalar. El README lo explica.
