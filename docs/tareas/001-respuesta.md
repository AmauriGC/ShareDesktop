# 001 - Respuesta

## Plan, ronda 1

Aprobado con los ajustes de abajo. No hace falta otra ronda.

**Modo de trabajo**: el usuario prefiere el ciclo manual. Al terminar, dejar `Estado: en revisión` y avisarle, sin commit, push ni PR. No esperar respuestas en segundo plano.

### Dudas

1. **Versión en `Hello`**: de acuerdo. `u16` big-endian fijo al inicio y formato de `Reject` estable, con una prueba que fije los bytes exactos de ambos.
2. **Ctrl+C**: de acuerdo, sin `ctrlc` por ahora.
3. **Hz**: usar milihercios, `refresh_mhz: u32`, de 1 000 a 1 000 000. Cuesta lo mismo ahora y evita cambiar el protocolo cuando haya pantallas de 59,94 Hz.

### Ajustes

- **Un solo escritor**: el hilo de lectura no responde `Pong` ni envía `RequestKeyframe` directamente. Pasa el aviso al hilo que escribe, por un canal acotado.
- **`RequestKeyframe`**: uno por salto, no uno por cada cuadro ignorado.
- **Copias**: reutilizar el mismo búfer de envío entre cuadros.
- **Reloj**: si el reloj del sistema retrocede, la latencia se cuenta como 0; nunca desborda.

### Límite conocido, para anotar en el Informe

TCP y el sistema guardan datos antes de que `send` se bloquee. Con una red lenta se acumularía retraso sin que el host lo note, aunque omita cuadros antes de generarlos. En `127.0.0.1` no afecta. Se resolverá en la fase 2, limitando los cuadros enviados sin confirmar. No implementarlo ahora.

Plan 1: aprobado

## Revisión, ronda 1

Revisada por lectura completa del código y las pruebas. El planificador no ejecutó nada: las mediciones son las del Informe y Linux queda por comprobar en el CI.

- Cumple la tarea y los ajustes. `Connection` es un buen añadido: un solo escritor, canal acotado y cierre ordenado sin bloqueos.
- Las longitudes se validan antes de reservar memoria, el plazo cubre el mensaje completo y las pruebas cubren los casos importantes.
- No hay cambios obligatorios.

### Para la fase 2, no hacer ahora

- **Límite según quién envía**: hoy un receptor sin saludar puede anunciar un `VideoFrame` y hacer que el host reserve 8 MiB. Antes de abrir la red local, el host solo debe aceptar mensajes de control, con su límite de 64 KiB.
- **Un receptor a la vez**: uno que se conecte y no hable ocupa el host hasta 5 s.

Revisión 1: aprobada
