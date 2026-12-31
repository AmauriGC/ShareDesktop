# 003 - Captura de la pantalla en Windows

- Estado: en revisión
- Rama: `feat/captura-windows`
- Depende de: 002 terminada

## Objetivo

Que `host` envíe la imagen real de un monitor de Windows en lugar del patrón, todavía por `127.0.0.1`. El mismo código servirá después para capturar el monitor virtual.

## Alcance

- Crate `crates/platform-windows`, que solo se compila en Windows. Es el primero donde se permite `unsafe`, siempre con su comentario `// SAFETY:`.
- Trait para una fuente de imágenes, con dos implementaciones: el patrón actual y la captura.
- Conversión de BGRA a I420 con los colores que ya usa el proyecto (BT.709 limitado).
- El puntero del ratón aparece en la imagen.
- Opciones del host: `--listar-pantallas` (número, nombre, tamaño y posición) y `--pantalla N`. Sin opciones se sigue usando el patrón.
- El video tiene el tamaño de la pantalla capturada.

## Fuera de alcance

Monitor virtual, GPU para codificar, red local, captura en Linux, audio, HDR y entrada.

## Consideraciones

- **API**: se propone DXGI Desktop Duplication. Compararla en el plan con Windows.Graphics.Capture: puntero, borde visible, avisos al usuario, latencia, monitores virtuales y equipos con dos GPU. Elegir con motivos y con la documentación de Microsoft.
- Usar el crate `windows`, solo con las partes necesarias.
- **Pantalla quieta**: la captura no entrega imágenes si nada cambia. No codificar de más, pero conservar la última para responder a `RequestKeyframe` y al conectarse. Comprobar que el texto queda nítido después de moverse y no se queda en baja calidad.
- **Tiempos**: el cuadro cuenta desde que Windows entrega la imagen. El `Pacer` sigue limitando a 60 por segundo; si hay varias pendientes, se usa la más nueva.
- **Pérdida de acceso**: al bloquear la sesión, aparecer un aviso de administrador, cambiar la resolución o suspender, la captura falla. Debe reintentarse sin cerrar el host. Si cambia el tamaño, terminar la sesión con un `Bye` claro; cambiarlo en marcha queda para después.
- Pantallas giradas: rotar bien la imagen o rechazarlas con un mensaje claro.
- Lados impares: recortar un píxel.
- Comparar los modos `CameraVideoRealTime` y `ScreenContentRealTime` de OpenH264 con contenido real, en tiempo, bits y nitidez del texto.
- **Privacidad**: no guardar capturas de la pantalla en disco ni en los registros, ni subirlas al repositorio.
- La ventana del receptor en la pantalla capturada produce un efecto de espejo infinito. Es normal; con un solo monitor, medir también con `--sin-ventana`.

## Medición

En `--release`, a la resolución de la pantalla, 60 s por caso:

1. Escritorio quieto.
2. Desplazamiento continuo de una página con texto.
3. Video a pantalla completa.

Anotar p50 y p99 por etapa (capturar, convertir, codificar, transportar, decodificar), total, Mbps, cuadros omitidos y CPU de ambos programas. Con esos datos, recomendar en el Informe si la GPU hace falta ya o puede esperar.

## Criterios de aceptación

- [x] `--listar-pantallas` muestra las pantallas conectadas.
- [x] La ventana del receptor muestra el escritorio real con el puntero.
- [x] Texto legible y colores iguales a los originales a tamaño real.
- [x] Con la pantalla quieta, la conexión sigue viva y el uso de CPU baja.
- [x] Bloquear y desbloquear la sesión no cierra el host y la imagen vuelve.
- [x] Cambiar la resolución termina la sesión con un mensaje claro.
- [x] Los tres casos medidos y anotados, con la recomendación sobre la GPU.
- [x] Pruebas automáticas de la conversión de color, el recorte y la repetición de la última imagen, sin pantalla real.
- [ ] El patrón sigue funcionando y el proyecto compila en Linux.
- [x] fmt, clippy y test sin errores.
- [x] El usuario vio su escritorio en la ventana y confirmó que se ve bien.

## Informe

### Qué se hizo

- `video`: traits `ScreenCapture` y `FrameSource`, conversión de BGRA a I420 y mezcla del puntero. Sin tipos de Windows y sin `unsafe`.
- `platform-windows`: captura con Desktop Duplication, con reintentos y cambio de tamaño. Todo el `unsafe` está aquí y clippy exige su comentario.
- `host`: opciones `--listar-pantallas` y `--pantalla N`, con aviso al arrancar. El patrón es otra fuente más.
- **Privacidad**: negro como cuadro clave tras 1 segundo sin acceso, y la última imagen se olvida. Conectarse con la sesión bloqueada da negro. Al irse el receptor también se borra la imagen y se suelta la captura.
- La fuente guarda su imagen y la presta con `image()`, como se pidió. Las zonas del puntero se amplían a posiciones pares.
- Licencia MIT en `LICENSE`, el workspace y todos los crates. Riesgo de `127.0.0.1` y decisión 6 en `docs/ARQUITECTURA.md`.
- Dependencia nueva: `windows` 0.101.0 (MIT o Apache-2.0), solo en Windows.

### Cambios respecto al plan y por qué

- **Repeticiones al detenerse**: 4, o 15 después de un cuadro clave, en lugar de 30. Repetir solo mejora la imagen tras un cuadro clave.
- **No se fuerza un cuadro clave a los 300 ms**: la medición mostró que empeora el texto (de unos 47 a 33 dB) hasta que se recupera.
- **Se usa el modo cámara también para la pantalla.** La ronda 2 lo cambió al modo pantalla.
- `FrameSource` tiene además `discard()`, que olvida la imagen.
- El trait avisa de que, tras perder el acceso, la imagen no vuelve a ser válida hasta recibir una nueva.

### Complicaciones

- Una prueba encontró un error en el código nuevo: el puntero desaparecía para siempre después de ocultarse. Corregido.
- El puerto 7420 estaba ocupado por un host con el patrón que no abrió el implementador, y no se cerró. Las mediciones se hicieron con dos programas temporales, fuera del repositorio, que llaman a las mismas funciones `serve` y `run` en `127.0.0.1:7421`.

### Verificaciones (comando y resultado)

Equipo: Intel Core Ultra 5 225H (14 núcleos), Windows 11, una pantalla de 1920x1200 a 60 Hz.

- `cargo fmt --check` y `cargo clippy --locked --all-targets -- -D warnings`: sin errores.
- `cargo test --locked --workspace`: 72 pruebas, todas pasan sin usar la pantalla. Con una fuente falsa alimentada desde otro hilo se comprueban la pantalla quieta, la interrupción corta, el negro tras 1 segundo, conectarse sin acceso, el cambio de tamaño y el cierre por el sistema.
- `--listar-pantallas`: `1: \\.\DISPLAY1 | 1920x1200 | posición 0,0`. Un número que no existe da un mensaje claro.

**60 s por caso, `--release`, 1920x1200, sin ventana.** Página quieta, página con texto que se desplaza sola y animación WebGL a pantalla completa. La última columna repite el texto con la ventana abierta.

| Dato | Quieto | Texto | Animación | Texto con ventana |
|---|---|---|---|---|
| Cuadros recibidos | 16 | 3595 | 2815 | 3560 |
| Por segundo | 0,3 | 59,9 | 46,9 | 59,3 |
| Omitidos | 0 | 5 | **784** | 39 |
| Saltos y errores | 0 | 0 | 0 | 0 |
| Tasa (Mbps) | 0,0 | 20,0 | 15,6 | 19,0 |
| CPU del host, de un núcleo | 0,2 % | 69,4 % | 78,5 % | 76,4 % |
| CPU del receptor, de un núcleo | 0,2 % | 28,0 % | 28,9 % | 46,8 % |

| Etapa (p50 / p99, en ms) | Quieto | Texto | Animación | Texto con ventana |
|---|---|---|---|---|
| Capturar | 2,2 / 2,2 | 3,9 / 5,5 | 2,5 / 13,9 | 3,0 / 7,2 |
| Convertir | 2,0 / 2,0 | 1,9 / 2,6 | 2,2 / 4,4 | 2,0 / 4,0 |
| Codificar | 2,9 / 12,4 | 8,4 / 18,8 | **13,5 / 21,0** | 10,6 / 19,5 |
| Transportar | 0,1 / 0,2 | 0,2 / 0,7 | 0,2 / 0,7 | 0,2 / 0,6 |
| Decodificar | 1,3 / 9,7 | 5,2 / 12,7 | 6,2 / 9,6 | 4,3 / 9,4 |
| **Total** | 4,3 / 23,7 | **20,0 / 38,2** | **26,0 / 40,7** | 23,9 / 37,9 |

- El caso quieto son 16 cuadros al conectarse y ninguno después: sus percentiles valen poco. La conexión siguió viva los 60 s.
- El total no crece durante la sesión en ningún caso. Con ventana incluye convertir y dibujar en el receptor (2,3 y 0,8 ms de p50).
- Aparte del total, entre que Windows presenta la imagen y la entrega pasan 0,4 ms de p50 con texto y 11,7 ms con la animación, porque el host llega tarde a recogerla.
- La conversión queda por debajo de los 5 ms previstos, así que no se optimizó.

**Modos e hilos del códec.** Ver la ronda 2: la primera comparación era incompleta, porque no incluía desplazamientos rápidos, y se sustituyó.

### Comprobado por el usuario

El usuario probó el programa y confirmó que salió bien: escritorio con puntero, texto, colores, bloqueo y desbloqueo, cambio de resolución y un video real. Falló `F11`; tras el arreglo lo repitió y funciona bien.

### Ronda 2: cambio 1, `F11` (aplicado)

- La ventana se excluye de la captura solo si la dirección del host es de bucle local. `winit` 0.30.13 usa `WDA_EXCLUDEFROMCAPTURE`, visto en su código y confirmado en la ventana abierta (afinidad `0x11`).
- **Causa confirmada.** Con `F11` y una página en movimiento detrás, se compararon en memoria dos capturas separadas 4 segundos. Sin la exclusión cambió el 0,02 % de los píxeles, porque la ventana solo se veía a sí misma. Con ella cambió el 27,8 %: se ve el escritorio de detrás.
- `F11` quita la barra de título y la ventana ocupa de 0,0 a 1920,1200, con ese mismo interior.
- **Bloqueo: no se reprodujo.** Con una página en movimiento, 20 cambios cada 0,4 s dieron 20 cambios reales de la barra de título, y otros 20 se enviaron cada 30 ms. La ventana tardó como máximo 8,4 ms en responder y Windows nunca la marcó como colgada. La prueba se hizo con la exclusión puesta y órdenes enviadas por un script, no con el teclado.

### Ronda 2: cambio 2, 4 hilos en modo cámara (medido y no aplicado)

**No se aplicó porque el texto que se desplaza rápido pierde más de 1 dB**, el límite que puso la revisión.

`comparar_modos` ahora pasa las mismas 180 imágenes, reunidas a 60 por segundo, por cada variante. El salto indica cuántas veces más rápido es el movimiento. PSNR mediana, en dB:

| Contenido | Cámara, 1 hilo (antes) | Cámara, 4 hilos | Pantalla, 1 hilo | Pantalla, 4 hilos |
|---|---|---|---|---|
| Texto, salto 1 | 42,8 | 43,3 | 39,0 | 39,5 |
| Texto, salto 3 | 42,6 | **39,4** | 39,7 | 39,8 |
| Texto, salto 4 | 30,7 | **28,3** | 39,1 | 39,3 |
| Texto, salto 8 | 25,5 | 25,5 | 39,1 | 38,7 |
| Animación | 42,5 | 42,4 | 42,3 | 42,4 |

- Otra ejecución con saltos 3 y 4 dio pérdidas mayores al usar 4 hilos en modo cámara: 4,3 y 7,6 dB. Limitar las porciones a 20 000 o 200 000 bytes dio casi lo mismo.
- En el salto 8, el modo cámara sube a 82 Mbps con 1 hilo y a 94 con 4, porque no respeta el objetivo de 20. El modo pantalla se queda en 16.

De extremo a extremo, 25 s por caso y sin ventana (CPU en % de un núcleo):

| Contenido | Variante | Cuadros por segundo | Codificar p50 / p99 (ms) | Total p50 / p99 (ms) | Mbps | CPU host / receptor |
|---|---|---|---|---|---|---|
| Texto | Cámara, 1 hilo | 60,0 | 9,7 / 18,6 | 16,8 / 35,2 | 19,9 | 67 / 24 |
| Texto | Cámara, 4 hilos | 59,9 | 2,9 / 5,6 | 9,5 / 21,4 | 19,6 | 67 / 18 |
| Texto | Pantalla, 4 hilos | 59,8 | 8,3 / 12,3 | 17,0 / 23,7 | 9,7 | 97 / 19 |
| Animación | Cámara, 1 hilo | **51,6** | 13,2 / 20,3 | 24,6 / 39,4 | 17,2 | 83 / 30 |
| Animación | Cámara, 4 hilos | 59,7 | 4,6 / 7,9 | 16,2 / 26,0 | 19,7 | 96 / 31 |
| Animación | Pantalla, 4 hilos | 59,8 | 3,4 / 9,9 | 14,5 / 24,7 | 3,5 | 83 / 16 |

- Con 4 hilos, el primer cuadro tarda de 80 a 105 ms, frente a unos 25 ms. Solo ocurre al conectarse.
- Las pruebas del códec se ejecutan ahora con 4 hilos y varias porciones por cuadro: pérdida de un cuadro, datos dañados y cuadros clave siguen bien. Se añadió ruido a los tamaños límite, hasta 3840x2160.
- `cargo fmt --check` y clippy sin errores; `cargo test --locked --workspace`: 74 pruebas, todas pasan.

### Ronda 2: decisión aplicada, modo pantalla con 4 hilos

La revisión aceptó la recomendación, y la captura usa ya el modo pantalla con 4 hilos, o menos si el equipo tiene menos núcleos. El patrón sigue en modo cámara con 1 hilo.

- A favor: 60 cuadros por segundo en los dos casos, la mitad de Mbps o menos, y texto estable cerca de 39 dB a cualquier velocidad, donde el modo cámara cae hasta 25 dB.
- En contra: el texto quieto o lento pierde unos 3 dB y el host usa más CPU con texto.
- Las pruebas del códec se ejecutan con los dos modos, y las del host con fuente falsa, con el modo pantalla.
- El modo pantalla activa por su cuenta la detección de cambio de escena: si cambia casi toda la imagen, inserta un cuadro clave. Dos pruebas suponían lo contrario y se ajustaron.
- Falta que el usuario mire el texto quieto y en movimiento antes de integrar.

### Recomendación sobre la GPU

**Puede esperar a después de la 004.** El modo pantalla con 4 hilos llega a 60 por segundo en los casos medidos; con el modo cámara y 1 hilo, la animación perdía entre el 14 y el 22 % de los cuadros. La GPU seguirá siendo útil por consumo y para varias pantallas a la vez.

### Pendientes, dudas e ideas

Casilla vacía y por qué:

- Compilar en Linux: lo comprobará el CI. El patrón sí pasa sus pruebas en Windows.

Otros:

- El usuario probó un video real y salió bien, pero no hay cifras de esa prueba.
- Con `F11`, algunos navegadores podrían dejar de actualizar la página que queda totalmente tapada. No se comprobó.
- La ventana normal mide 1920x1200 por dentro y no cabe entera en una pantalla de ese tamaño. Idea: abrirla más pequeña o a pantalla completa. Irá en la tarea 005.
- No se probaron una pantalla girada, dos monitores ni un equipo con dos GPU.
- Un aviso de administrador que dure más de 1 segundo también muestra negro.
