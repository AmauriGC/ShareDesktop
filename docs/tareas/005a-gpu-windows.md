# 005a - Codificación por GPU en Windows

- Estado: en revisión
- Rama: `feat/gpu-windows`
- Depende de: 004 parte B integrada

## Objetivo

Codificar H.264 con la GPU Intel del host Windows, sin instalar nada, para dejar de omitir cuadros por codificar y liberar el procesador.

## Alcance

- `Encoder` nuevo en `crates/platform-windows` con **Media Foundation**, usando el codificador por hardware que ya trae el controlador. No usar FFmpeg ni oneVPL: exigirían instalar o distribuir bibliotecas.
- Opción del host `--codificador auto|gpu|cpu`. `auto` usa la GPU si funciona y OpenH264 si no.
- Si la GPU falla al empezar o en plena sesión, continuar con OpenH264 desde un cuadro clave, sin cortar.
- Cuadros clave periódicos mucho más espaciados en los dos codificadores. TCP no pierde cuadros y el receptor ya pide uno cuando lo necesita.
- El resumen dice qué codificador se usó.

## Fuera de alcance

Codificación en Linux, decodificación por GPU, HEVC, AV1 y capturar sin pasar por la CPU. Esto último solo se propone si las medidas lo justifican.

## Consideraciones

- Baja latencia, sin cuadros B y sin retener imágenes: lo que sale de cada llamada corresponde al cuadro que entró. Comprobarlo por contenido, como en la 002.
- El codificador por hardware suele ser asíncrono. No bloquear para siempre si no responde: plazo y paso a OpenH264.
- Annex B, con SPS y PPS en cada cuadro clave. OpenH264 debe poder decodificarlo, porque es lo que usan los receptores.
- Colores BT.709 de rango limitado, también en la información del video.
- Alturas que no son múltiplo de 16, como 1080: comprobar el recorte.
- Comparar la nitidez del texto, no solo la velocidad: la GPU no tiene el modo pantalla de OpenH264 y puede necesitar más Mbps.
- El `unsafe` se queda en `platform-windows`, con sus comentarios.
- Los equipos del CI no tienen esa GPU: esas pruebas se saltan con un mensaje y las de paso a OpenH264 usan un codificador falso.
- Usar el códec del sistema ayuda también con las patentes de H.264. Anotarlo en `docs/HOJA-DE-RUTA.md`.

## Medición

Mismos cuadros para los dos, a 1920x1200, con texto a varias velocidades y animación: codificar p50 y p99, Mbps, PSNR p1 y p50, y CPU. Medir con imágenes generadas en memoria: **la pantalla puede estar apagada o bloqueada**. Con pantalla real solo si está disponible, y decirlo.

## Criterios de aceptación

- [ ] La GPU codifica y el receptor muestra el video correctamente.
- [x] Codificar p99 por debajo de 16,7 ms a 1920x1200 con texto y con animación, o explicación de por qué no.
- [x] Tabla comparativa con la nitidez del texto.
- [x] Cada cuadro sale en su misma llamada.
- [x] Un fallo de la GPU, al empezar o a mitad, pasa a OpenH264 sin cortar la sesión.
- [x] Cuadro clave a petición y negro por bloqueo siguen funcionando.
- [x] Efecto de espaciar los cuadros clave, medido con `red_simulada`.
- [ ] fmt, clippy y test sin errores; compila en Linux.
- [ ] El usuario confirmó que se ve bien en la otra laptop.

## Informe

### Qué se hizo

- `HardwareEncoder` con Media Foundation y el codificador Quick Sync de Intel, sin instalar nada.
- `--codificador auto|gpu|cpu`, con `auto` por defecto en el programa. El resumen dice cuál se usó.
- Si la GPU falla al empezar, a mitad o deja de responder, se sigue con OpenH264 desde un cuadro clave y con la misma imagen.
- Cuadros clave periódicos: de uno por segundo a uno por minuto, en los dos codificadores.
- El detalle está en `005a-plan.md`.

### Comparación

1920x1200, mismas 180 imágenes generadas en memoria, a ritmo de 60 por segundo. **No se midió con la pantalla real**, porque el usuario pidió no capturarla. Orden: OpenH264 / GPU.

| Contenido | Codificar p50 (ms) | Codificar p99 (ms) | Mbps | PSNR p1 (dB) | PSNR p50 (dB) | CPU por cuadro (ms) |
|---|---|---|---|---|---|---|
| Texto, 1 píxel por cuadro | 8,1 / 9,5 | 10,0 / 11,8 | **7,6 / 19,8** | 39,0 / 43,1 | 40,0 / 43,4 | 13,4 / 2,9 |
| Texto, 8 píxeles | 7,7 / 9,5 | 10,1 / 11,7 | 3,2 / 3,4 | 38,4 / 42,2 | 39,1 / 42,6 | 11,0 / 2,7 |
| Texto, 40 píxeles | 10,3 / 9,8 | 12,9 / 12,5 | 7,1 / 8,9 | 36,9 / 41,9 | 39,1 / 42,1 | 14,2 / 3,0 |
| Texto que se escribe | 3,5 / 9,8 | 5,0 / 12,8 | 1,3 / 1,8 | 39,2 / 43,2 | 39,2 / 43,3 | 7,4 / 2,7 |
| Animación | 4,6 / 9,6 | 11,3 / 12,0 | 7,9 / 10,1 | 45,1 / 46,1 | 45,6 / 46,2 | 14,4 / 2,5 |

- **La GPU no es más rápida por cuadro con el equipo libre.** Lo que aporta es gastar entre 3 y 6 veces menos procesador, tardar casi siempre lo mismo y dar unos 3 dB más de nitidez con texto.
- La mejora frente a lo omitido por codificar, que ocurría con el navegador ocupando el procesador, **queda por confirmar con la pantalla real**.
- Lo peor de la GPU: con texto que se desplaza muy despacio usa 2,6 veces más Mbps, y su primer cuadro con texto pesa 617 KiB frente a 443.

### Cuadros clave espaciados

`red_simulada`, OpenH264, 6 en vuelo, 7 s por caso. Retraso total p99:

| Red | Uno por segundo | Uno por minuto |
|---|---|---|
| Buena, 100 Mbps | 41 ms | **29 ms** |
| Con pausas de 80 ms | 101 ms | 101 ms |
| Lenta, 8 Mbps | 467 ms | **390 ms** |

`red_simulada` ahora tiene un fondo detallado, para que los cuadros clave pesen como los de una pantalla con texto. Sus números no se comparan con los de la 004.

### Cambios respecto al plan y por qué

- Ninguno importante. `--codificador gpu` solo se distingue de `auto` en que avisa como error si la GPU no se puede usar; los dos continúan con OpenH264, como pide la tarea.

### Complicaciones

- **Temporizador de Windows**: el codificador de Intel espera con pausas cortas. Con la precisión normal, el p99 era de 27 ms; pidiendo 1 ms, baja a 12. Solo se pide mientras se comparte y solo afecta a este programa.
- **Perfiles Main y High**: OpenH264 no entrega la imagen en la misma llamada. Se usa Baseline.
- **BT.709**: Intel indica el rango limitado, pero no los colores, y rechaza los ajustes para pedirlo. Se corrige el SPS a mano.
- La integración de la 004 (PR 7) quedó pendiente: el sistema de permisos del asistente no la dejó ejecutar. Esta rama sale de `feat/control-retraso`, no de `main`.

### Verificaciones (comando y resultado)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` | Sin errores en Windows |
| Linux | Lo comprueba el CI del PR |
| Sesión completa por TLS en `127.0.0.1` con la GPU real | 0 saltos y 0 errores de decodificación |
| GPU falsa que falla en el cuadro 20 | 0 saltos, 0 errores y un solo cuadro clave más |
| `red_simulada 6 6 gpu` | Red buena: total p50 22 ms, p99 61 ms (la muestra incluye el arranque) |

### Recomendación para `auto`

**Usar la GPU, como queda ahora.** Libera el procesador, que es lo que faltaba en el uso real, y el texto se ve mejor. Conviene revisarlo si el Wi-Fi sufre al desplazar texto despacio: ahí OpenH264 envía mucho menos.

### Pendientes, dudas e ideas

- Sin marcar: el usuario tiene que ver el video de la GPU en la otra laptop. Las pruebas automáticas ya comprueban la imagen decodificada.
- Medir con la pantalla real y el navegador abierto: `--codificador cpu` frente a `gpu`, mirando «omitidos por codificar».
- Idea: probar un QP mínimo de 26 para acercar los Mbps a los de OpenH264, a cambio de algo de nitidez.
- Idea: capturar sin pasar por la CPU. Con 2,7 ms de CPU por cuadro no parece urgente.
