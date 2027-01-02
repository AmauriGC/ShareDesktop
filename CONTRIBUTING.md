# Cómo trabajar en este repositorio

## Preparación (una vez por clon)

```
git config core.hooksPath .githooks
```

Esto activa el hook que rechaza coautores, firmas de herramientas y mensajes con formato incorrecto.

### NASM (recomendado)

El códec OpenH264 usa sus rutinas rápidas solo si el programa [`nasm`](https://www.nasm.us) está en el `PATH` **al compilar**. Si falta, compila igual y no avisa, pero codificar tarda unas 5 veces más. No hace falta para ejecutar los programas.

Si instalas NASM después de haber compilado, recompila el códec:

```
cargo clean -p openh264-sys2
cargo clean -p openh264-sys2 --release
```

Para comprobarlo, mide el códec y compara con el Informe de `docs/tareas/002-primera-imagen.md`:

```
cargo run --release -p sharedesktop-video --example medir_codec
```

### Ubuntu

Hacen falta un compilador de C y C++, NASM, git y Rust:

```
sudo apt update
sudo apt install build-essential nasm git curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
```

El host necesita además `libpipewire-0.3-dev`, `libclang-dev` y `pkg-config`, y la aplicación con ventana, `libwebkit2gtk-4.1-dev`. Solo sirve Ubuntu 24.04 o posterior.

La versión de Rust la indica `rust-toolchain.toml` y se descarga sola. Para compilar solo el receptor:

```
cargo build --release -p sharedesktop-receiver
```

## Abrir la aplicación

```
cargo build --release
target/release/sharedesktop
```

Hay que compilarlo todo, no solo la aplicación: busca el host y el receptor en su misma carpeta. En Windows usa WebView2, que viene con Windows 11.

La página está en `apps/desktop/ui`. Para verla en un navegador con datos inventados, sin compartir nada:

```
cargo run -p sharedesktop --example ejemplo -- CARPETA
```

Deja una copia en `CARPETA/index.html`. Admite, por ejemplo, `?tema=bosque-paisaje&caso=activo#estado`.

## Probar entre dos equipos

Con la aplicación, se hace desde Inicio. Por terminal, con los dos en la misma red. En el host, la primera vez:

```
sharedesktop-host --red --emparejar --pantalla 1
```

En Ubuntu hay dos formas, y las dos piden permiso en el diálogo del sistema. Con `--recordar-permiso` no vuelven a preguntar:

- `--pantalla elegir` copia la pantalla que marques ahí.
- `--pantalla nueva` añade una del tamaño de la del receptor. Aparece cuando se conecta y se quita al terminar el host. Para probar otros tamaños, `sharedesktop-receiver --medida 1366x768`.

Muestra un código y el comando exacto para el receptor, que será como este:

```
sharedesktop-receiver --conectar DIRECCIÓN:7420 --emparejar
sharedesktop-receiver --conectar DIRECCIÓN:7420
```

Al terminar la sesión, el host resume el retraso y separa lo omitido **por codificar** (capturar, convertir y codificar) de lo omitido **por la red**. En Ubuntu dice también cuántas imágenes entregó el sistema: si son tantas como los cuadros enviados y menos de las pedidas, limita GNOME y no el códec. La etapa `(previo)` es lo que tarda GNOME en entregar cada una. `--codificador auto|gpu|cpu` elige con qué se codifica, `--en-vuelo N` cambia cuántos cuadros sin confirmar se admiten y `--diagnostico` muestra los mensajes internos del códec. Para comparar límites con redes simuladas, sin salir de este equipo:

```
cargo run --release -p sharedesktop-host --example red_simulada
```

`--mbps N` y `--hz 30|60` fijan la calidad del host. `--control` es para que otro programa maneje al host o al receptor; a mano no hace falta.

Para comparar la GPU con OpenH264 en Windows, con imágenes generadas en memoria:

```
cargo run --release -p sharedesktop-platform-windows --example comparar_codificadores
```

Las siguientes veces no hace falta `--emparejar`. Los dos programas tienen `--listar-equipos` y `--olvidar HUELLA`. Las claves están en `%LOCALAPPDATA%\ShareDesktop` en Windows y en `~/.local/share/sharedesktop` en Linux: no las copies entre equipos ni las subas al repositorio.

## Flujo diario

1. Actualiza: `git switch main` y `git pull --ff-only`.
2. Crea una rama corta: `git switch -c feat/captura-windows`.
3. Haz cambios pequeños y ejecuta las verificaciones.
4. Sube la rama, abre un PR e intégralo con **squash** el mismo día.
5. Borra la rama.

Los cambios triviales (documentación, erratas) pueden ir directo a `main`.

**Al hacer squash en GitHub**, revisa el mensaje final: GitHub puede agregar `Co-authored-by` por su cuenta y el hook local no lo ve.

## Tipos de commit

| Tipo | Uso |
|---|---|
| `feat` | Función nueva |
| `fix` | Corrección de un error |
| `perf` | Mejora de rendimiento, con medición |
| `refactor` | Cambio interno sin alterar el comportamiento |
| `test` | Pruebas |
| `docs` | Documentación |
| `build` | Dependencias o compilación |
| `ci` | Integración continua |
| `chore` | Mantenimiento |

Ámbitos sugeridos: `protocolo`, `transporte`, `seguridad`, `video`, `windows`, `linux`, `android`, `host`, `receptor`.

## Verificaciones

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Feature flags

- Un flag por función incompleta, apagado por defecto.
- Cargo features para lo que cambia dependencias; configuración para lo que cambia comportamiento.
- El flag se elimina cuando la función queda estable.

## Versiones

Se etiquetan desde `main` con SemVer: `v0.1.0`. Una corrección urgente se hace en `main` y se publica una etiqueta nueva.

El número está solo en `Cargo.toml`. Si la etiqueta no coincide, el flujo falla.

## Instaladores

El flujo [Paquetes](.github/workflows/paquetes.yml) los crea y los prueba. No hace falta instalar ninguna herramienta.

- **A mano**, desde Actions o con `gh workflow run paquetes.yml`: deja un borrador titulado "Prueba".
- **Con una etiqueta `v*`**: deja el borrador de esa versión, con su procedencia firmada. Esa firma queda en un registro público que no se puede borrar.

Nunca publica. Los borradores solo los ve quien puede escribir en el repositorio.

Necesita el secreto `CLAVE_PAQUETES`, que cifra los paquetes mientras pasan de un trabajo a otro. Se puede cambiar cuando no haya ninguna ejecución en marcha, sin que aparezca en la terminal:

```
openssl rand -hex 32 | tr -d '\n' | gh secret set CLAVE_PAQUETES
```

Si se agrega una dependencia con una licencia nueva, el flujo falla hasta aceptarla en `empaquetado/licencias/about.toml`.
