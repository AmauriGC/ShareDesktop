# 002 - Plan

## Ronda 1

Las API y versiones se comprobaron en el código publicado de cada crate. No se ha escrito código ni se ha medido nada todavía.

### Decisión previa: NASM

`openh264` compila sin instalar nada, pero solo usa sus rutinas rápidas en ensamblador si encuentra el programa `nasm` al compilar. Si falta, no avisa. En este equipo no está.

Datos del README del crate, en un Ryzen 9 7950X3D y con un solo hilo:

| Operación a 1080p | Sin `nasm` | Con `nasm` |
|---|---|---|
| Codificar | 23,7 ms | 8,2 ms |
| Decodificar | 5,7 ms | 2,8 ms |

A 60 cuadros por segundo hay 16,7 ms por cuadro. En proporción, codificar 720p sin `nasm` costaría unos 10,5 ms en ese procesador de escritorio, y más en una laptop. **El criterio de 720p a 60 está en riesgo sin `nasm`**, y 1080p seguramente no llegará.

Propuesta: el primer paso es medir 720p sin `nasm`. Si no llega a 60, me detengo y pido permiso al usuario para instalar NASM (licencia BSD-2-Clause). Solo hace falta para compilar, no para ejecutar. El CI puede seguir sin él, porque ahí no se mide.

### Dependencias

| Crate | Uso | Licencia |
|---|---|---|
| `openh264` 0.9.10 | Codificar y decodificar | BSD-2-Clause |
| `winit` 0.30.13 | Ventana. La 0.31 todavía es beta | Apache-2.0 |
| `softbuffer` 0.4.8, sin `kms` | Dibujo por CPU | MIT o Apache-2.0 |

- Contando transitivas y herramientas de compilación, son unos 32 crates en Windows y 88 en Linux. Todas las licencias son permisivas: MIT, Apache-2.0, BSD-2, BSD-3, ISC, Zlib, Unlicense y Unicode-3.0.
- En Linux, X11 y Wayland se cargan al ejecutar, así que el CI no debería necesitar paquetes extra. Se confirmará en el CI.

### Archivos, tipos y funciones

**`crates/protocol`**, versión 2

- `enum Codec { H264 = 1 }` y `Welcome { version, codec, mode }`, con el códec en un byte fijo después de la versión. Uno desconocido da `ProtocolError::UnknownCodec`.
- `VideoFrame` añade `sent_us` (ver duda 1).
- Se actualizan las pruebas de bytes exactos y de versión distinta.

**`crates/video`**

- `frame.rs`: `I420Frame`, con dimensiones pares y de 3840x2160 como máximo, comprobadas antes de reservar memoria. Es el límite del codificador.
- `codec.rs`: `trait Encoder { fn encode(&mut self, &I420Frame, &mut Vec<u8>) -> Result<Encoded, VideoError>; fn request_keyframe(&mut self) }`, con `enum Encoded { Frame { keyframe: bool }, Skipped }`; y `trait Decoder { fn decode(&mut self, &[u8], &mut I420Frame) -> Result<bool, VideoError> }`, que devuelve `false` si aún no hay imagen.
- `openh264.rs`: `OpenH264Encoder` y `OpenH264Decoder`. Sin `unsafe` en nuestro código.
- `color.rs`: BT.709 de rango limitado en un solo sitio, de RGB a YUV y de YUV a `0RGB`. No se usan los conversores del crate, porque aplican BT.601 y los colores saldrían mal.

Ajustes del codificador: tasa fija de 10 o 20 Mbps, `skip_frames(false)`, perfil Baseline (sin cuadros B), un cuadro clave cada 60 y VUI BT.709. Si aun así devuelve un cuadro omitido o vacío, no se envía ni avanza la secuencia.

El crate codifica cada imagen en una sola porción (*slice*), así que no se espera que más hilos ayuden a llegar a 1080p60.

**`apps/host`**

- `pattern.rs` sustituye a `source.rs`: barras de color, bloque en movimiento y número de cuadro con dígitos propios de 5x7, sin fuentes externas. Dibuja directamente en I420 y reutiliza el búfer.
- `--resolucion ANCHOxALTO`: valores pares, de 64x64 a 3840x2160. Desde ahora la resolución la decide el host, no la que pide el receptor.
- `Pacer` decide el turno antes de generar y codificar. Al final de la sesión se muestran los tiempos de generar, codificar y enviar.

**`apps/receiver`**

- `decode.rs`: el hilo de lectura decodifica todos los cuadros en orden. Ante un error, recrea el decodificador, pide un solo cuadro clave e ignora los cuadros hasta que llegue.
- `latest.rs`: guarda solo la última imagen decodificada y recicla los búferes. Si la ventana va atrasada, la imagen nueva reemplaza a la anterior y se cuenta como reemplazada.
- `window.rs`: ventana en el hilo principal. El hilo de decodificación la avisa con `EventLoopProxy`. `F11` alterna pantalla completa sin bordes; `Esc` y el botón de cerrar envían `Bye`. Minimizada, no dibuja, pero sigue decodificando.
- `scale.rs`: calcula el rectángulo centrado con bordes negros, y convierte y escala en un solo paso. Usa el píxel más cercano, exacto a tamaño 1:1. Suavizar queda como idea para la GPU.
- `--sin-ventana` conserva el modo actual, con decodificación. `--segundos N` funciona en ambos modos.

**Otros**

- `Cargo.toml`: `opt-level = 3` en desarrollo para `openh264-sys2`, y para `sharedesktop-video` solo si hace falta.
- `docs/ARQUITECTURA.md`: OpenH264 como primer paso en la decisión 4. En Riesgos, las patentes de H.264 y que el decodificador es C++: Rust no protege frente a datos dañados dentro de él.

### Pruebas (sin pantalla)

- `video`: codificar y decodificar varios cuadros conserva el tamaño y se parece al original, medido con PSNR; colores conocidos de ida y vuelta; dimensiones no válidas.
- Pérdida: se quita un cuadro codificado y la imagen se recupera con el siguiente cuadro clave.
- Datos dañados: cuadros alterados, cortados y aleatorios no causan `panic`, y el siguiente cuadro clave se decodifica bien.
- `receiver`: rectángulo de imagen con varias proporciones, ventana de tamaño 0 y reemplazo de la última imagen.
- Integración con los programas reales, sin ventana: 120 cuadros a 320x180, y un cuadro dañado que no cierra el receptor y pide un cuadro clave.

### Medición

- p50 y p99 de cada etapa. Generar y codificar los mide el host; transportar, decodificar, convertir y dibujar, el receptor. El total va desde que empieza la generación hasta que `present` termina.
- CPU: tiempo de procesador de cada programa durante los 60 s, leído desde fuera con PowerShell, sin otra dependencia. Se anota como porcentaje de un núcleo y del equipo.
- 60 s a 720p y 60 s a 1080p en `--release`, con la ventana abierta. Se anota si se usó `nasm`.

El usuario comprueba al final la fluidez, los colores, `F11`, `Esc`, redimensionar y minimizar. Esas casillas quedan vacías hasta entonces.

### Dudas

1. **Medir el transporte.** `VideoFrame` solo lleva la hora en que se generó el cuadro. Para separar codificar de transportar, propongo añadir `sent_us` (`u64`) aprovechando el paso a la versión 2. ¿De acuerdo?
2. **NASM.** ¿Conviene medir primero sin él, como propongo, o pedir ya al usuario que lo instale?
3. **Si la codificación no cabe en 16,7 ms ni con `nasm`**, propongo anotar el resultado y no repartir generar y codificar entre dos hilos en esta tarea. ¿De acuerdo?
