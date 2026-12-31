# 006 - Instaladores

- Estado: en revisión
- Rama: `feat/instaladores`
- Depende de: 005c, integrada

## Objetivo

Instalar ShareDesktop en Windows, Ubuntu y Arch con un archivo, sin compilar ni usar la terminal para abrirlo.

## Alcance

- Flujo de GitHub Actions que, con una etiqueta `vX.Y.Z` o a mano, compila, prueba, empaqueta y adjunta los archivos a un release en **borrador**.
- **Windows**: instalador `setup.exe` para el usuario actual, sin pedir administrador. Acceso en el menú Inicio y desinstalador.
- **Ubuntu**: `.deb`, con sus dependencias declaradas y acceso en el menú de aplicaciones.
- **Arch**: `PKGBUILD` y paquete, compilado en un contenedor de Arch. Se anuncia como experimental hasta probarlo en un equipo real.
- `SHA256SUMS` y procedencia firmada por GitHub (attestations).
- Avisos de licencia de todas las dependencias y de las letras, incluidos en cada paquete y visibles en Ajustes.
- La versión sale de un solo sitio, `Cargo.toml`. Si no coincide con la etiqueta, el flujo falla.
- `README.md` para quien solo quiere usarlo: qué hace, qué no hace todavía, instalar, emparejar y desinstalar.

## Fuera de alcance

Publicar el release, actualización automática, firma de código de Windows, APK, monitor virtual, bandeja e inicio con el sistema.

## Consideraciones

- **No publicar.** El repositorio es público y falta decidir lo de las patentes de H.264 (`HOJA-DE-RUTA.md`). El borrador solo lo ve el dueño. No subir los paquetes como artefactos del flujo: en un repositorio público los puede bajar cualquiera con cuenta. El plan debe decir cómo pasan de un trabajo al borrador.
- El plan incluye qué costaría cada opción de H.264, con su efecto en la calidad y la velocidad, para que el usuario decida. No implementarla aún.
- Los tres programas van juntos: la aplicación busca al host y al receptor en su misma carpeta.
- Instalar NASM en el flujo y **comprobar que se usó**. Sin él, OpenH264 es unas 5 veces más lento y no avisa.
- Compilar el `.deb` en la versión de Ubuntu más antigua que admitan las dependencias.
- Actualizar encima y desinstalar **conservan** la configuración y los emparejamientos. El README dice dónde están para borrarlos.
- Si la aplicación está abierta al actualizar, avisar en vez de fallar a medias o cortar sin decirlo.
- Las rutas instaladas cambian: Windows volverá a preguntar por el cortafuegos. No crear reglas desde el instalador.
- Permisos mínimos en el flujo: solo el trabajo que crea el borrador puede escribir. Acciones de terceros fijadas por commit.
- En el equipo del usuario no se instala nada: las herramientas de empaquetado se ejecutan en GitHub.

## Criterios de aceptación

- [x] El flujo deja en un borrador los paquetes de los tres sistemas y sus sumas.
- [ ] Un fallo en cualquier sistema impide crear o completar el borrador.
- [x] En el flujo, cada paquete se instala, sus programas responden y se desinstala.
- [x] El host de cada paquete codifica con las rutinas rápidas de NASM.
- [x] Instalar encima de una versión anterior conserva configuración y emparejamientos.
- [x] Los avisos de licencia van en los paquetes y se ven en Ajustes.
- [x] fmt, clippy y test sin errores en los dos sistemas.
- [ ] El usuario instaló en Windows y en Ubuntu, y compartió su pantalla entre las dos.

## Informe

PR 11. El usuario autorizó integrarlo antes de instalar, porque GitHub solo deja iniciar el flujo a mano cuando está en `main`. La tarea sigue en revisión hasta que lo instale.

### Qué se hizo

- **Flujo `Paquetes`** (`.github/workflows/paquetes.yml`): verifica, compila, empaqueta, prueba y deja un borrador. Nunca publica.
- **Windows**: Inno Setup, para el usuario actual y en español. Si ShareDesktop está abierto, avisa y no toca nada.
- **Ubuntu**: `.deb` compilado en 22.04.
- **Arch**: `PKGBUILD` y paquete. Experimental.
- **Licencias**: `LICENCIAS.txt` en cada paquete, y botón "Licencias" en Ajustes. Una licencia nueva hace fallar el flujo.
- **Versión** solo en `Cargo.toml`.
- **Actualizar en Linux con la aplicación abierta**: pide cerrarla y volver a abrirla antes de lanzar programas de otra versión.
- `README.md` para quien solo quiere usarlo.
- Pruebas del usuario anotadas en la 004, 005a y 005c.

### Revisión, ronda 1

Rama `fix/instaladores-claros`. El usuario instaló el borrador "Prueba 6" en Windows y en Ubuntu, y las dos aplicaciones se conectan.

| Pedido | Qué se hizo |
|---|---|
| Nombres claros | `…-windows-x64-setup.exe`, `…-ubuntu-amd64.deb` y `…-arch-x86_64.pkg.tar.zst`, con una etiqueta visible en cada archivo. Uno sin etiqueta conocida hace fallar el borrador |
| No ofrecer lo que no existe | En Linux, el botón de Inicio dice "Probar la conexión", no se elige qué compartir y Pantallas dice que llega en la próxima versión |
| Título de la ventana | "Imagen de prueba de EQUIPO" o "Pantalla de EQUIPO" |
| Icono | El de ShareDesktop en Windows y X11. En Wayland sale del acceso instalado en el menú, así que sin instalar sigue el genérico |
| Dirección | En Inicio solo aparece el nombre, también al conectar. La dirección sale al pasar por encima de "Conectar" o al llegar con el teclado |

- **El protocolo sí lo distingue, sin cambiar de versión**: el host anuncia `imagen-de-prueba` en la lista de funciones de `Welcome`, y quien no la conoce la ignora. Un host de "Prueba 6" no la anuncia: su imagen de prueba se titularía "Pantalla de…".
- `png` pasa a ser dependencia directa del receptor, para leer el icono. Ya estaba en `Cargo.lock` por Tauri. MIT o Apache-2.0.
- Los paquetes de Linux comprueban en el flujo el título de la ventana y el nombre con el que Wayland y X11 la relacionan con su icono.

Criterios que siguen sin marcar:

- **Un fallo impide el borrador**: el trabajo depende de todos los demás, pero ningún fallo ha ocurrido en una ejecución que fuera a crearlo.
- **Compartir entre las dos**: consta que se instalaron y se conectan, y que Ubuntu envió la imagen de prueba. No consta si con lo instalado se vio en Ubuntu el escritorio de Windows. Ubuntu no comparte el suyo hasta la 007.

Arch queda sin probar en un equipo real.

Idea: la aplicación sigue diciendo "Viendo la pantalla de EQUIPO" con la imagen de prueba. Para distinguirlo ahí hay que añadir un dato a los eventos del receptor.

### Tamaño de cada archivo

Medidos en "Prueba 6", con los nombres de entonces.

| Archivo | Tamaño |
|---|---|
| `ShareDesktop-0.1.0-windows-x64-setup.exe` | 5,8 MB |
| `sharedesktop_0.1.0_amd64.deb` | 5,6 MB |
| `sharedesktop-0.1.0-1-x86_64.pkg.tar.zst` | 8,2 MB |
| `LICENCIAS.txt` | 0,35 MB |
| `PKGBUILD` y `SHA256SUMS` | Menos de 2 KB cada uno |

### Cambios respecto al plan y por qué

- **NASM**: el plan leía las capacidades del procesador en los mensajes de OpenH264, pero el códec las escribe antes de que se puedan activar. En su lugar se busca en el programa instalado el código que generó NASM. Con NASM aparecen 288 trozos de 321 en Windows; compilado sin él, 0.
- La prueba con los programas instalados es un ejemplo, `apps/host/examples/probar_paquete.rs`, y no una prueba de Cargo. Así se ejecuta en un Ubuntu limpio, sin Rust.
- `crt-static` está en `.cargo/config.toml`, así que también vale al compilar en casa: se prueba lo mismo que se reparte.
- Los avisos van en `/usr/share/sharedesktop`, no en `/usr/share/doc`, porque algunos sistemas no instalan esa carpeta.
- Se añade `LICENCIAS.txt` al borrador: el `PKGBUILD` lo descarga de ahí.

### Complicaciones

- En GitHub todo se ejecuta como administrador, y ahí WebView2 ignora la variable que abre su puerto de pruebas. Se usa la directiva del sistema, solo en esa máquina desechable.
- Arch ya no instala `gcc-libs` de base: se declaran `libgcc` y `libstdc++`.
- En Linux el receptor no lleva las rutinas del codificador, porque no las usa. Se comprueban las de decodificar.

### Verificaciones

En el equipo del usuario, con carpetas temporales y sin instalar nada:

| Comprobación | Resultado |
|---|---|
| fmt, clippy y `cargo test --locked` | Sin errores |
| `vcruntime140.dll` y `msvcp140.dll` | Ningún programa las pide |
| Emparejar y ver en `127.0.0.1` con la **GPU real** y `crt-static` | 60 cuadros por segundo con Intel Quick Sync, también con ventana |
| Abrir la aplicación con `crt-static` | Abre, dibuja su página y muestra las licencias |
| Comparar etiqueta y versión, con valores escritos a mano | Acepta `v0.1.0` y rechaza `v0.2.0` |
| Descifrar con otra clave | Falla |

En el flujo, con cada paquete:

| Comprobación | Windows | Ubuntu 22.04, 24.04 y 26.04 | Arch |
|---|---|---|---|
| Instalar en un sistema limpio, sin que falte ninguna biblioteca | Sí | Sí | Sí |
| Rutinas de NASM en los programas instalados | Sí | Sí | Sí |
| Emparejar, ver y reconectar sin código | Sí | Sí | Sí |
| La aplicación abre su ventana | Sí, y dibuja la página y las licencias | Sí | Sí |
| Actualizar encima: datos idénticos y reconecta | Sí | Sí | Sí |
| Con la aplicación abierta, se niega a actualizar y a desinstalar | Sí | No aplica | No aplica |
| Desinstalar: no queda nada instalado y los datos siguen | Sí | Sí | Sí |

La "versión anterior" es el mismo contenido con el número 0.0.1, porque no hay ninguna publicada. Las máquinas de GitHub no tienen GPU: ahí se usó OpenH264. En Linux las ventanas se abrieron con X11.

### Sin probar

- **Lo que depende de una etiqueta**: iniciar el flujo con ella, la procedencia firmada, el título de una versión y la marca de preliminar. No se creó ninguna.
- El `PKGBUILD` descargado: apunta a la etiqueta y al release, que no existen. El flujo compila con el mismo archivo, pero con el código del commit.
- Borrar el borrador cuando falla una subida.
- En Linux, el aviso de actualización con la aplicación abierta tiene una prueba de su lógica, no de una actualización real.
- Lo que solo se ve en un equipo real: Wayland, el cortafuegos y el aviso de Windows por no estar firmado.

### Cómo descargar e instalar

Los borradores solo se ven con la sesión de GitHub del dueño: [Releases](https://github.com/AmauriGC/ShareDesktop/releases), el que se titula "Prueba". Los pasos de instalación están en el `README.md`.

### Dudas e ideas

- Falta la tarea de H.264 con el binario de Cisco, que va **antes** de publicar.
- Algunas dependencias no incluyen su aviso, y en su lugar aparece el texto general de la licencia, sin nombre ni año.
- Ubuntu 22.04 sale del soporte estándar en abril de 2027.
