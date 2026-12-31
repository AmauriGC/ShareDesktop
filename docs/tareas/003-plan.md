# 003 - Plan

## Ronda 1

Se consultó la documentación de Microsoft, del portal ScreenCast y de PipeWire, y el código publicado de `windows` y `openh264`. No se ha escrito código ni se ha medido nada. Lo que no está documentado se marca como «por comprobar».

### API: DXGI Desktop Duplication

| Aspecto | Desktop Duplication (DDA) | Windows.Graphics.Capture (WGC) |
|---|---|---|
| Borde visible | La documentación no menciona ninguno | Borde amarillo. Quitarlo exige permiso del usuario y declarar una capacidad en el manifiesto del paquete |
| Elegir pantalla | Por programa, enumerando salidas | La guía solo muestra el selector del sistema. Existe `CreateForMonitor` para hacerlo por programa |
| Puntero | Posición y forma aparte; lo dibujamos nosotros | Lo incluye el sistema (`IsCursorCaptureEnabled`) |
| Formato | Siempre `B8G8R8A8_UNORM` | BGRA por defecto; puede variar con HDR |
| Pantalla quieta | Tiempo de espera agotado, y contador de cambios | Entrega por eventos |
| Dos GPU | El dispositivo debe crearse en el adaptador de la salida | No lo dice |
| Latencia | No la documenta | No la documenta |
| Límites | 4 programas a la vez por sesión; uno por salida en cada proceso | No los dice |

**Se elige DDA**: sin borde ni avisos, elige la pantalla por programa y permite saber si cambió la imagen o solo el puntero. A cambio hay que dibujar el puntero y recuperar la captura cuando se pierde. Como queda detrás de un trait, WGC puede añadirse después.

- **Monitor virtual**: se espera que aparezca como una salida más, pero Microsoft no lo confirma en estas páginas. Se comprobará en la tarea 006.
- **Dos GPU**: se enumera cada adaptador con sus salidas y el dispositivo se crea en el suyo. Este equipo solo tiene una GPU con pantalla activa, así que no se podrá probar.

### Dependencias

| Crate | Uso | Licencia |
|---|---|---|
| `windows` 0.101.0 | DXGI, Direct3D 11, reloj de alta precisión y escala de pantalla | MIT o Apache-2.0 |

Solo se añade al compilar para Windows. Sus transitivas usan las mismas licencias, y `unicode-ident`, que ya estaba, añade Unicode-3.0.

### Archivos, tipos y funciones

**`crates/video`** (sin tipos de Windows)

- `source.rs`: el trait común, descrito en la sección siguiente.
- `color.rs`: `bgra_to_i420` por región, con los mismos coeficientes BT.709 y la media de cada bloque de 2x2 para el color. Acepta filas con relleno y recorta el píxel sobrante de los lados impares.
- `pointer.rs`: mezcla del puntero sobre la imagen, en memoria normal y sin `unsafe`. Cada píxel se funde con transparencia o se combina con XOR. En Linux servirá si se recibe el puntero aparte.
- `openh264.rs`: `enum Content { Camera, Screen }` para elegir el modo.

**`crates/platform-windows`** (vacío fuera de Windows)

- `capture.rs`: `WindowsCapture`, que implementa `ScreenCapture`.
- `duplication.rs`: `DuplicationSource`, que implementa `FrameSource`. Copia la imagen a una textura legible por la CPU y suelta el cuadro enseguida.
- `cursor.rs`: traduce las tres formas de puntero de Windows (monocroma, color y color con máscara) al tipo común. Las páginas consultadas no explican la mezcla de las dos primeras: se comprobarán con punteros reales.
- `unsafe` se permite solo en este crate. Clippy exigirá el comentario con `undocumented_unsafe_blocks`.
- Declara el proceso consciente de la escala de cada monitor, para que tamaños y posiciones sean píxeles físicos.

**`apps/host`**

- `Pattern` implementa `FrameSource`. `--listar-pantallas` y `--pantalla N`; `--resolucion` y `--pantalla` juntas dan error.
- Un solo módulo, `platform.rs`, elige la implementación con `cfg` y devuelve `Box<dyn ScreenCapture>`. El resto del host solo conoce los traits. En Linux, por ahora, responde que la captura todavía no está disponible.
- `server_handshake` podrá rechazar por decisión del host, con `Reject` y el motivo; por ejemplo, si la pantalla está girada.

### Trait de captura, común a Windows y Linux

```rust
/// Lo que ofrece cada sistema. Vive en `video`, sin tipos de ninguno.
pub trait ScreenCapture {
    /// `None` si el sistema no deja enumerarlas y elige el usuario.
    fn screens(&self) -> Result<Option<Vec<Screen>>, SourceError>;
    /// Sin número, decide el sistema: la principal en Windows, un diálogo en Linux.
    fn open(&mut self, screen: Option<u32>) -> Result<Box<dyn FrameSource>, SourceError>;
}

/// Una fuente abierta: patrón, Windows o Linux.
pub trait FrameSource {
    /// Tamaño del video, ya recortado a lados pares.
    fn size(&self) -> (usize, usize);
    /// Espera como máximo `timeout` y deja en `out` la imagen más nueva, con el puntero.
    /// `out` es siempre el mismo búfer: la fuente puede actualizar solo lo que cambió.
    fn next(&mut self, tick: u64, timeout: Duration, out: &mut I420Frame)
        -> Result<Captured, SourceError>;
}

pub enum Captured {
    New { captured: Instant, convert: Duration },
    Unchanged,
    Unavailable, // bloqueada o cambiando: se reintenta
    SizeChanged, // la fuente sigue abierta y `size()` ya da el nuevo
}

pub struct Screen { pub number: u32, pub name: String,
                    pub size: (u32, u32), pub position: (i32, i32) }
```

`SourceError` distingue `Unsupported` (girada o demasiado grande), `Denied` (el usuario canceló), `Ended` (el sistema cerró la captura) y `Failed`.

Cómo encaja cada sistema:

| Aspecto | Windows (DDA) | Linux (portal ScreenCast y PipeWire) |
|---|---|---|
| Elegir pantalla | `--pantalla N` | `open(None)`: el portal suele mostrar un diálogo y no ofrece una opción para indicar la salida. Su `restore_token`, de un solo uso, puede evitar repetirlo |
| Llegada de imágenes | `next` las pide con `AcquireNextFrame` | PipeWire avisa por cada búfer. La implementación guardará solo la última y `next` la esperará |
| Puntero | Se mezcla antes de devolver la imagen | Modo `Embedded`: ya viene dentro. Con `Metadata`, usará `pointer.rs` |
| Hora del cuadro | Entrega de `AcquireNextFrame` | Llegada del búfer: la documentación consultada no dice qué reloj usa `pts` |
| Cambio de tamaño | Se vuelve a crear la captura | Se espera por `param_changed`, por comprobar |
| Cierre externo | No aplica | El portal avisa con `Session::Closed`, que será `Ended` |
| Pantalla quieta | Tiempo agotado, `Unchanged` | Las páginas consultadas no lo dicen. Si repite imágenes iguales, habrá que detectarlo |
| Monitor virtual | Una salida más, por comprobar | Tipo de fuente `VIRTUAL` del mismo portal |

Consecuencias para el host, que valen para los dos:

- **La fuente se abre al arrancar, antes de escuchar**, y se conserva entre conexiones. El diálogo de Linux puede tardar más que los 5 s del saludo. Mientras no haya receptor, no se piden imágenes.
- Antes de cada saludo se llama a `next` con espera cero, para conocer el tamaño actual y tener la primera imagen.
- Los traits no exigen `Send`: la fuente se abre y se usa en el mismo hilo, como necesitan los objetos de Windows. En Linux, el hilo de PipeWire quedará dentro de la implementación.
- La conversión parte de píxeles de 32 bits con filas de cualquier longitud, así que servirá para BGRx. Otros órdenes de color y las imágenes en memoria de la GPU (DMA-BUF) se añadirán con Linux.
- Wayfire no usaría el portal sino `wlr-screencopy`. También debería encajar en `next`, por comprobar en la tarea 008.

En esta tarea no se escribe nada de Linux. Un `FrameSource` falso, alimentado desde otro hilo como hará PipeWire, comprobará en las pruebas que el trait sirve para ese modelo.

### Comportamiento

- **Ritmo**: cumplido el turno del `Pacer`, se espera la siguiente imagen y se envía en cuanto llega, sin aguardar a otro turno. DDA acumula los cambios, así que siempre se toma la más nueva. Tras una pausa por pantalla quieta, el `Pacer` se reinicia y no cuenta esos turnos como omitidos.
- **Pantalla quieta**: no se codifica. El bucle despierta cada 50 ms para atender avisos y enviar el `Ping` de cada segundo. La última imagen se conserva para responder a `RequestKeyframe`.
- **Nitidez al detenerse**: al parar el movimiento se repite la última imagen hasta 30 cuadros, para que el códec la afine. Se medirá con PSNR; si no basta, se envía un cuadro clave a los 300 ms.
- **Puntero**: si solo se mueve el puntero, se reconvierten únicamente las zonas anterior y nueva.
- **Tiempos**: el cuadro cuenta desde que `AcquireNextFrame` lo entrega. La espera entre que Windows lo presentó y esa entrega se anota aparte, sin sumarla al total.
- **Pérdida de acceso** (`Unavailable`): se libera todo y se vuelve a crear cada 250 ms, sin cerrar la sesión; el receptor conserva la última imagen. Se avisa una vez al perderla y otra al recuperarla. La pantalla se busca por su nombre, no por su número.
- **Cambio de resolución**: `Bye` con «la pantalla cambió de resolución». La fuente sigue abierta y la siguiente conexión usa el tamaño nuevo.
- **Captura cerrada por el sistema** (`Ended`): `Bye` con el motivo y el host termina, porque para seguir haría falta otro permiso.
- **Pantalla girada**: si ya lo está al arrancar, el host no empieza y explica por qué. Si se gira después, `Bye`, y `Reject` a las conexiones siguientes. Rotar imagen y puntero queda como idea.
- **Primera imagen**: por comprobar si la primera entrega puede venir solo con el puntero. No se envía nada hasta tener una imagen completa.

### Modo del códec

Un ejemplo del host, `comparar_modos`, captura la pantalla durante 10 s y codifica los mismos cuadros con los dos modos. Muestra ms, Mbps y PSNR, también después de detenerse. Todo queda en memoria. El mejor será el que use la captura; el patrón sigue igual.

### Pruebas (sin pantalla)

- Conversión: colores conocidos, ida y vuelta, filas con relleno, recorte impar y conversión parcial igual a la completa.
- Puntero: las tres formas, recorte en los bordes y restauración de la zona anterior.
- Con un `FrameSource` falso: pantalla quieta sin cuadros de más, repetición tras `RequestKeyframe`, pérdida y recuperación de acceso, cambio de tamaño con `Bye`, cierre por el sistema e imágenes que llegan desde otro hilo.
- `Pacer`: una pausa no cuenta como omisión.
- Las del patrón siguen pasando. Linux se comprueba en el CI.

### Medición y privacidad

- 60 s por caso a 1920x1200, el tamaño de esta pantalla. Se medirá con `--sin-ventana`, porque solo hay un monitor activo, y una vez más con ventana.
- La conversión parte de 9 MB por imagen y será el mayor coste nuevo. Si pasa de 5 ms, se optimiza con medición antes y después.
- **No haré capturas de tu pantalla para comprobar el resultado**, a diferencia de la 002, donde capturé solo la ventana con el patrón. Usaré cifras calculadas en memoria (PSNR) y tu confirmación.
- El video protegido (DRM) puede verse negro: Windows lo oculta en la captura.

El usuario tendrá que bloquear y desbloquear la sesión, cambiar la resolución y confirmar cómo se ve. Esas casillas quedan vacías hasta entonces.

### Dudas

1. **Contenido para medir.** Para el desplazamiento propongo una página local con texto generado que se mueve sola. Para el video a pantalla completa, ¿lo pone el usuario, o uso una animación local, repetible pero menos realista? Propongo la animación para comparar y un video del usuario como dato extra.
2. **Pantalla perdida mucho tiempo.** Propongo reintentar sin límite mientras el receptor siga conectado, porque una sesión puede estar bloqueada horas. ¿De acuerdo?
3. **Tasa de bits.** A 1920x1200 se usarían los 20 Mbps de 1080p. ¿Se mantiene?
4. **Captura abierta sin receptor.** Abrir al arrancar simplifica Linux, pero su indicador de pantalla compartida podría verse desde entonces, y en Windows ocupa uno de los 4 usos simultáneos. ¿Es aceptable?
