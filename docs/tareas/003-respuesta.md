# 003 - Respuesta

## Plan, ronda 1

Aprobado con los ajustes de abajo. No hace falta otra ronda. Desktop Duplication está bien justificado y el trait encaja con PipeWire.

### Dudas

1. **Contenido**: de acuerdo. Animación local para comparar y un video del usuario como dato extra.
2. **Reintentar sin límite**: de acuerdo mientras el receptor siga conectado, con el ajuste de privacidad de abajo.
3. **Tasa de bits**: se mantienen los 20 Mbps. Anotar los Mbps reales y si el texto se degrada en movimiento.
4. **Captura abierta desde el arranque**: aceptable en la consola, porque el usuario pidió compartir esa pantalla. En la app gráfica se abrirá al pulsar "Compartir". Sin receptor no se piden imágenes, como dice el plan.

### Ajustes

- **Privacidad al bloquear**: no dejar el último escritorio visible en el receptor. Quien bloquea su equipo espera que deje de verse. Si la captura sigue sin acceso tras 1 segundo, enviar un cuadro negro; al recuperarla, enviar la imagen nueva como cuadro clave. Una interrupción más corta no se nota. Además:
  - Al enviar el cuadro negro, descartar la última imagen guardada, para que un `RequestKeyframe` no la devuelva.
  - Un receptor que se conecta con la sesión bloqueada recibe negro, no la imagen anterior.
  - Agregar pruebas de los tres casos con la fuente falsa.
- **Dueño de la imagen**: "`out` es siempre el mismo búfer" es una regla que el compilador no comprueba, y romperla mezclaría imágenes. Es preferible que la fuente guarde su `I420Frame` y lo preste con un método como `image(&self) -> &I420Frame`. Si hay una razón de rendimiento para no hacerlo, explicarla en el Informe.
- **Zonas parciales**: ampliar a posiciones pares las zonas que se reconvierten, porque el color se comparte entre bloques de 2x2.
- **Licencia**: el proyecto usa MIT. Incluir `LICENSE` en la rama y agregar `license = "MIT"` al workspace y a cada crate.

### Riesgo aceptado por ahora

Cualquier programa de este mismo equipo puede conectarse a `127.0.0.1:7420` y ver la pantalla mientras el host está abierto. Se resuelve con el emparejamiento de la tarea 004. Anotarlo en Riesgos y mostrar un aviso breve al arrancar con `--pantalla`.

Plan 1: aprobado

## Revisión, ronda 1

Revisada por lectura del código y el Informe. El planificador no ejecutó nada; Linux queda por comprobar en el CI. El usuario probó el programa y dice que todo salió bien, salvo `F11`.

- Captura, puntero, recuperación y privacidad cumplen lo pedido. Las decisiones que cambian el plan están medidas.
- El `unsafe` está limitado a su crate y explicado.

### Cambio 1: `F11`

Al maximizar o poner pantalla completa se ve un túnel de ventanas repetidas. Causa más probable: con host y receptor en la misma pantalla, el host captura la propia ventana del receptor. A pantalla completa solo se ve a sí misma y nunca aparece el escritorio.

- **Arreglo propuesto**: si el host es este mismo equipo (dirección de bucle local), crear la ventana excluida de la captura. `winit` lo ofrece como contenido protegido (`with_content_protected`); comprobar que usa `WDA_EXCLUDEFROMCAPTURE`. La ventana no aparece en la captura y se ve el escritorio que hay detrás. Existe desde Windows 10 2004.
- No hacerlo si el host es otro equipo: ahí no hay espejo e impediría al usuario tomar capturas de la ventana.
- Comprobar además que `F11` quita la barra de título y cubre los 1920x1200.
- **Posible bloqueo**: en una captura del usuario, la ventana tiene el marco gris antiguo de Windows y el puntero de espera. Puede ser solo la transición, pero Windows usa ese marco cuando una ventana deja de responder. Alternar `F11` 20 veces seguidas y comprobar que el hilo de la ventana no se detiene. Anotar el resultado.

### Cambio 2: hilos del códec

La recomendación sobre la GPU es correcta y puede esperar. Aplicar ahora los 4 hilos en OpenH264, porque la animación pierde el 22 % de los cuadros:

- Usar menos hilos si el equipo tiene menos de 4 núcleos.
- Repetir texto y animación, con PSNR y CPU antes y después. Si la nitidez del texto baja más de 1 dB en la mediana, no aplicarlo y explicarlo.
- Comprobar que el decodificador y las pruebas de pérdida siguen bien con varias porciones por cuadro.

Marcar como comprobado por el usuario: escritorio con puntero, texto y colores, bloqueo, cambio de resolución y confirmación general. Dejar `F11` pendiente hasta que lo repita.

Revisión 1: cambios

## Revisión, ronda 2

Revisada por lectura. El planificador no ejecutó nada; Linux queda por comprobar en el CI.

- **`F11`**: resuelto. La causa está demostrada y la ventana solo se excluye cuando el host es este equipo. El usuario lo repitió y dice que funciona bien.
- **Hilos**: bien hecho no aplicarlos. La primera comparación no incluía desplazamientos rápidos y corregirla cambió la conclusión.

### Decisión: modo pantalla con 4 hilos

Se acepta la recomendación. El límite de 1 dB comparaba con un modo que cae a 25 dB cuando el texto se mueve rápido y supera cuatro veces su objetivo de Mbps. Eso es peor en la red de la tarea 004 que perder 3 dB con texto lento.

- `Content::Screen` y 4 hilos para la captura; menos si `available_parallelism` da menos de 4.
- El patrón puede seguir igual.
- Las pruebas de pérdida, datos dañados, cuadro clave a petición y "cada cuadro sale en su misma llamada" deben ejecutarse también con el modo pantalla, que es el que se usará.
- Actualizar el comentario de `OpenH264Encoder::new`, la decisión 4 de `docs/ARQUITECTURA.md` y el Informe.
- El usuario mira el texto quieto y en movimiento **antes** del squash. Si lo ve peor, volver al modo cámara y dejar este cambio para la GPU.

Para más adelante: abrir la ventana más pequeña que la pantalla o a pantalla completa. Va en la tarea 005.

Revisión 2: aprobada, con el cambio anterior y la comprobación del usuario
