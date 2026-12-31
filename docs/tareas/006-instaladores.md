# 006 - Instaladores

- Estado: pendiente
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

- [ ] El flujo deja en un borrador los paquetes de los tres sistemas y sus sumas.
- [ ] Un fallo en cualquier sistema impide crear o completar el borrador.
- [ ] En el flujo, cada paquete se instala, sus programas responden y se desinstala.
- [ ] El host de cada paquete codifica con las rutinas rápidas de NASM.
- [ ] Instalar encima de una versión anterior conserva configuración y emparejamientos.
- [ ] Los avisos de licencia van en los paquetes y se ven en Ajustes.
- [ ] fmt, clippy y test sin errores en los dos sistemas.
- [ ] El usuario instaló en Windows y en Ubuntu, y compartió su pantalla entre las dos.

## Informe

_Lo completa el implementador: qué se hizo, tamaño de cada archivo, cambios, complicaciones, verificaciones, cómo descargar e instalar, y dudas._
