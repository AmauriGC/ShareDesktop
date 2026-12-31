# 005a - Codificación por GPU en Windows

- Estado: pendiente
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
- [ ] Codificar p99 por debajo de 16,7 ms a 1920x1200 con texto y con animación, o explicación de por qué no.
- [ ] Tabla comparativa con la nitidez del texto.
- [ ] Cada cuadro sale en su misma llamada.
- [ ] Un fallo de la GPU, al empezar o a mitad, pasa a OpenH264 sin cortar la sesión.
- [ ] Cuadro clave a petición y negro por bloqueo siguen funcionando.
- [ ] Efecto de espaciar los cuadros clave, medido con `red_simulada`.
- [ ] fmt, clippy y test sin errores; compila en Linux.
- [ ] El usuario confirmó que se ve bien en la otra laptop.

## Informe

_Lo completa el implementador: qué se hizo, cambios, complicaciones, verificaciones, recomendación para `auto`, y dudas._
