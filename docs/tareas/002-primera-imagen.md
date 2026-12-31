# 002 - Primera imagen en pantalla

- Estado: terminada
- Rama: `feat/primera-imagen`
- Depende de: 001 terminada

## Objetivo

Que `receiver` abra una ventana y muestre un patrón animado que `host` genera, comprime en H.264 y envía por `127.0.0.1`. Es el primer recorrido completo con video real y la base para comparar después la GPU.

## Alcance

### `video`

- Tipo para un cuadro sin comprimir en formato I420.
- Traits `Encoder` y `Decoder`. El codificador puede recibir la petición de un cuadro clave.
- Primera implementación por software con el crate `openh264`.

### `host`

- Sustituir los datos ficticios por un patrón: barras de color, un bloque en movimiento y el número de cuadro visible.
- Opción `--resolucion ANCHOxALTO`; por defecto 1280x720. Debe admitir 1920x1080.
- El turno se decide antes de generar y codificar, como ahora con `Pacer`.

### `receiver`

- Ventana con `winit` y dibujo con `softbuffer`.
- Imagen centrada con su proporción original y bordes negros. `F11` alterna pantalla completa y `Esc` cierra con `Bye`.
- Conservar un modo sin ventana para pruebas y mediciones.

### `protocol`

- Subir a la versión 2: `Welcome` incluye el códec (`1` = H.264, Annex B). Un códec desconocido da error.

## Fuera de alcance

Captura de pantalla, monitor virtual, GPU, red local, TLS, audio, entrada y Android.

## Consideraciones

- **Por qué OpenH264 y no FFmpeg todavía**: `openh264` compila su código con el proyecto, así que no hay que instalar nada y el CI funciona igual en Windows y Linux. FFmpeg y Quick Sync llegan en la tarea siguiente, detrás de los mismos traits. Anotarlo en la decisión 4 de `docs/ARQUITECTURA.md`.
- **Licencias**: `openh264` es BSD-2-Clause, `winit` Apache-2.0 y `softbuffer` MIT o Apache-2.0. Las patentes de H.264 son un asunto distinto de la licencia del código: anotarlo en Riesgos, a revisar antes de distribuir binarios.
- Comprobar en la documentación de cada crate su versión estable y su API actual antes de escribir el plan.
- Ajustes de codificación: sin cuadros B, tiempo real, 10 Mbps a 720p y 20 Mbps a 1080p. Que el codificador no omita cuadros por su cuenta; si lo hace, no debe enviarse un cuadro vacío ni romper la secuencia.
- **Hilos del receptor**: la ventana va en el hilo principal. Otro hilo lee y decodifica todos los cuadros en orden. Solo la imagen **ya decodificada** se puede reemplazar por una más nueva si la ventana va atrasada.
- Un error al decodificar no cierra el programa: se ignora hasta el próximo cuadro clave y se pide uno.
- Validar que el tamaño decodificado coincide con el acordado, y limitarlo, antes de reservar memoria.
- Reutilizar los búferes de imagen entre cuadros.
- Definir los colores una vez (BT.709, rango limitado) y usarlos igual al generar y al mostrar.
- Los crates de C se compilan optimizados también en modo de desarrollo si sin eso no se alcanzan 60 cuadros por segundo. Las mediciones, siempre en `--release`.

## Medición

Por cada etapa, p50 y p99: generar, codificar, transportar, decodificar, convertir y dibujar. También el total desde que se genera hasta que se entrega a la ventana, y el uso de CPU de ambos programas. No incluye el tiempo físico de la pantalla.

Medir 60 s a 1280x720 y 60 s a 1920x1080. Si 1080p no llega a 60 cuadros por segundo por software, no es un fallo: anotar cuántos alcanza. Es el dato que justificará la GPU.

## Criterios de aceptación

- [x] La ventana muestra el patrón con movimiento fluido y colores correctos.
- [x] 720p a 60 cuadros por segundo durante 60 s, sin saltos ni errores de decodificación.
- [x] 1080p medido, con el resultado anotado.
- [x] Tabla de tiempos por etapa y uso de CPU en el Informe.
- [x] Prueba automática: codificar y decodificar varios cuadros conserva el tamaño y se parece al original dentro de una tolerancia.
- [x] Prueba automática: tras perder un cuadro, la imagen se recupera con el siguiente cuadro clave.
- [x] Datos de video dañados o aleatorios no causan `panic` ni cierran el receptor.
- [x] Redimensionar, minimizar, `F11` y `Esc` funcionan.
- [x] Las pruebas no necesitan una pantalla, para que funcionen en el CI.
- [x] fmt, clippy y test sin errores.
- [x] El usuario vio la ventana y confirmó que se ve bien.

## Informe

### Qué se hizo

- `protocol` versión 2: `Welcome` lleva el códec y `VideoFrame`, la hora de envío (`sent_us`).
- `video`: imagen I420, traits `Encoder` y `Decoder`, OpenH264 y conversión de color BT.709 en un solo sitio. Sin `unsafe` propio.
- `host`: patrón con barras, degradado gris, bloque en movimiento y número de cuadro. Opción `--resolucion`.
- `receiver`: ventana con `F11` y `Esc`, decodificación en el hilo de lectura y reemplazo solo de imágenes ya decodificadas. Opción `--sin-ventana`.
- `docs/ARQUITECTURA.md` (decisión 4 y Riesgos) y `CONTRIBUTING.md` (NASM).

### Cambios respecto al plan y por qué

- **Detección de cambio de escena desactivada.** Una prueba mostró que OpenH264 insertaba cuadros clave por su cuenta. Ahora solo hay uno cada 60 o a petición.
- El histograma de tiempos pasó a `transport`, porque lo usan los dos programas. Cubre hasta 60 s, para no ocultar retrasos largos.
- `sharedesktop-video` no necesitó `opt-level = 3` en desarrollo; `openh264-sys2` sí lo lleva.
- Se agregó el ejemplo `medir_codec`, que sirve para comprobar NASM.
- El usuario pidió agregar NASM al `PATH` de forma permanente. Se agregó al `PATH` de su usuario, no al del sistema.

### Complicaciones

- NASM 3.02 estaba instalado, pero fuera del `PATH`.
- OpenH264 avisa al empezar que, sin omitir cuadros, no garantiza la tasa de bits. Es la consecuencia esperada de `skip_frames(false)`: 10 y 20 Mbps son un objetivo, no un límite.

### Verificaciones (comando y resultado)

Equipo: Intel Core Ultra 5 225H (14 núcleos), Windows 11, corriente alterna, plan Equilibrado, pantalla de 1920x1200 al 100 %. Rust 1.101.0 MSVC.

- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: sin errores.
- `cargo test --locked`: 54 pruebas, todas pasan. Ninguna abre una ventana.
- `cada_cuadro_sale_en_su_misma_llamada_y_se_parece` comprueba en 130 cuadros que la imagen devuelta es la que se acaba de codificar, no la anterior.

**NASM.** Mismo ejemplo compilado con `nasm` y con `OPENH264_NO_ASM=1`. La diferencia demuestra que se usó (p50):

| Operación | Sin NASM | Con NASM |
|---|---|---|
| Codificar 720p | 9,49 ms | 1,88 ms |
| Codificar 1080p | 21,95 ms | 4,54 ms |
| Decodificar 720p | 0,65 ms | 0,62 ms |
| Decodificar 1080p | 1,57 ms | 1,59 ms |

**60 s en `--release`, con la ventana abierta a tamaño real:**

| Dato | 1280x720 | 1920x1080 |
|---|---|---|
| Cuadros recibidos | 3601 | 3600 |
| Omitidos, saltos y errores | 0 | 0 |
| Reemplazados antes de mostrarse | 3 | 2 |
| Tasa | 0,1 Mbps | 0,2 Mbps |
| CPU del host, de un núcleo | 7,5 % | 18,1 % |
| CPU del receptor, de un núcleo | 13,0 % | 29,2 % |
| CPU de ambos, del equipo | 1,5 % | 3,4 % |

| Etapa (p50 / p99, en ms) | 1280x720 | 1920x1080 |
|---|---|---|
| Generar | 0,146 / 0,241 | 0,295 / 0,438 |
| Codificar | 0,957 / 3,528 | 2,481 / 7,552 |
| Transportar | 0,121 / 0,256 | 0,153 / 0,376 |
| Decodificar | 0,587 / 1,294 | 1,598 / 2,798 |
| Convertir | 0,887 / 1,607 | 2,013 / 2,855 |
| Dibujar | 0,270 / 2,699 | 0,635 / 0,945 |
| **Total** | **3,169 / 6,816** | **7,464 / 13,555** |

- El total no crece durante la sesión: de 3,2 a 3,8 ms a 720p y de 7,7 a 7,3 ms a 1080p (media de los 10 primeros y 10 últimos segundos). El receptor avisa con "SE ACUMULA RETRASO" si ocurre.
- El total no incluye el tiempo físico de la pantalla.
- **El patrón es un caso fácil**: casi todo está quieto y ocupa muy poco. Con una textura en movimiento en toda la imagen (`medir_codec`), codificar 1080p sube a 4,36 ms de p50 y 12,94 ms de p99, y aun así son solo 2,8 Mbps. Falta medir contenido real de escritorio y tasas cercanas a 20 Mbps.
- Ventana comprobada con órdenes enviadas por un script y capturas de su contenido: colores, bordes negros en una ventana casi cuadrada, minimizar y restaurar, `F11` de ida y vuelta, y `Esc` con cierre en 74 ms y `Bye`.
- CI en Windows y Linux: [ejecución en verde](https://github.com/AmauriGC/ShareDesktop/actions/runs/52908306349).
- El usuario vio la ventana y confirmó que la fluidez, los colores, redimensionar, minimizar, `F11` y `Esc` funcionan bien.

### Pendientes, dudas e ideas

- En Linux, la ventana solo se compila en el CI: todavía no se ha abierto ahí.
- 1080p a 60 funciona por software en este equipo con contenido fácil. La GPU se justificaría por el contenido real, el consumo y varias pantallas a la vez, no por este dato.
- Al ampliar se usa el píxel más cercano, así que la imagen se ve algo dentada. Suavizar queda para la GPU.
