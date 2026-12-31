# 001 - Protocolo y conexión local

- Estado: terminada
- Rama: `feat/protocolo-base`
- Depende de: 000 terminada

## Objetivo

Que `host` y `receiver` se conecten por TCP en `127.0.0.1`, se pongan de acuerdo y envíen cuadros ficticios con medición de tiempos. Todavía sin video real.

## Alcance

### `protocol`

Cabecera de cada mensaje: tipo (`u8`) y longitud del contenido (`u32`, big-endian).

| Mensaje | Dirección | Contenido |
|---|---|---|
| `Hello` | receptor a host | versión de protocolo, nombre, resolución y Hz de su pantalla |
| `Welcome` | host a receptor | versión, resolución y Hz elegidos |
| `Reject` | host a receptor | motivo |
| `VideoFrame` | host a receptor | secuencia, marca de tiempo, si es cuadro clave, datos |
| `RequestKeyframe` | receptor a host | vacío |
| `Ping` / `Pong` | ambas | marca de tiempo |
| `Bye` | ambas | motivo |

### `transport`

- Trait `Transport` e implementación TCP con `TCP_NODELAY`.
- Tiempo límite para conectar y completar el saludo.

### Apps

- `host`: escucha en `127.0.0.1:7420` y envía cuadros ficticios a 60 por segundo.
- `receiver`: se conecta, cuenta los cuadros y muestra cada segundo cuadros recibidos, saltos de secuencia, Mbps y latencia p50/p99.

## Fuera de alcance

Códecs, ventana, TLS, red local, Android y descubrimiento de equipos.

## Consideraciones

- **Límites antes de reservar memoria**: 64 KiB para mensajes de control y 8 MiB para video. Una longitud mayor cierra la conexión con error.
- Un tipo desconocido o un mensaje truncado devuelve error, nunca `panic`.
- El host escucha solo en `127.0.0.1`. No agregar opción para `0.0.0.0` hasta tener TLS y emparejamiento.
- Usar hilos y `std::net`. Si se prefiere un entorno asíncrono, justificarlo en el Informe antes de cambiarlo.
- `serde` con `postcard` para los mensajes de control. `VideoFrame` se codifica a mano para no copiar los datos de más.
- Tamaño ficticio: unos 40 KB por cuadro y 200 KB cada 60, como cuadro clave. Equivale a unos 20 Mbps.
- En el mismo equipo ambos procesos pueden comparar el reloj del sistema. Entre equipos distintos no: ahí hará falta `Ping`/`Pong`.
- **Corrección de una regla**: en H.264 no se puede tirar un cuadro ya codificado sin dañar los siguientes. Se descarta **antes** de codificar; si se pierde uno codificado, se ignoran los demás hasta el próximo cuadro clave y se envía `RequestKeyframe`. Actualizar así la regla de `CLAUDE.md` y la decisión 5 de `docs/ARQUITECTURA.md`.

## Criterios de aceptación

- [x] Pruebas de ida y vuelta para todos los mensajes.
- [x] Pruebas con mensaje truncado, longitud excesiva y tipo desconocido.
- [x] Prueba con bytes aleatorios (`proptest`) sin `panic`.
- [x] Una versión de protocolo distinta recibe `Reject` con motivo claro.
- [x] Prueba de integración: conexión, saludo, 120 cuadros y cierre limpio.
- [x] 60 segundos a 60 cuadros por segundo sin saltos de secuencia; anotar p50 y p99 en `--release`.
- [x] Si un lado se cierra de golpe, el otro termina con un mensaje entendible.
- [x] Regla de descarte corregida en ambos documentos.
- [x] fmt, clippy y test sin errores.

## Informe

### Qué se hizo

- `protocol`: los ocho mensajes, con límites comprobados antes de reservar memoria y errores propios.
- `transport`: trait `Transport`, `TcpTransport`, saludo con plazo total de 5 s y `Connection`, que lee en un hilo y escribe solo desde el dueño.
- `host` y `receiver`: envío a 60 cuadros por segundo, estadísticas cada segundo y `receiver --segundos N` para medir.
- Ajustes de `001-respuesta.md`: `refresh_mhz`, bytes exactos de `Hello` y `Reject` en una prueba, un solo escritor con canal acotado de 16 avisos, una petición de cuadro clave por salto, búfer de envío reutilizado y latencia 0 si el reloj retrocede.
- Regla de descarte corregida en `CLAUDE.md` y `docs/ARQUITECTURA.md`, tabla Equipos actualizada y ciclo manual en `docs/tareas/README.md`.

### Cambios respecto al plan y por qué

- `Connection` no estaba en el plan. Reúne la lógica de hilos y cierre que `host` y `receiver` repetirían.
- `Welcome` también lleva la versión en formato fijo al inicio, igual que `Hello`.
- El plazo de 5 s cubre cada mensaje completo, no cada lectura, para que enviar un byte de vez en cuando no retenga la conexión.
- Quien envía `Bye` espera hasta 2 s a que el otro cierre. Cerrar con datos sin leer puede hacer que el `Bye` se pierda.
- Los archivos de `tests/` llevan `#![allow(clippy::unwrap_used)]`: `clippy.toml` solo exime las funciones `#[test]`, no sus auxiliares.

### Complicaciones

Ninguna que afecte al resultado.

### Verificaciones (comando y resultado)

En Windows 11 con Rust 1.101.0 (MSVC):

- `cargo fmt --check` y `cargo clippy --locked --all-targets -- -D warnings`: sin errores.
- `cargo test --locked`: 31 pruebas, todas pasan. La de bytes aleatorios usa 2000 casos.
- 60 s en `--release`, con `sharedesktop-host` y `sharedesktop-receiver --segundos 60`:

| Dato | Resultado |
|---|---|
| Cuadros | 3601 enviados y recibidos, 0 omitidos |
| Saltos de secuencia | 0 |
| Tasa | 20,5 Mbps |
| Latencia p50 | 0,168 ms |
| Latencia p99 | 0,379 ms |
| Latencia máxima | 0,561 ms |

- La latencia va desde que se genera el cuadro hasta que se recibe entero, dentro del mismo equipo. No incluye captura, códec, red ni pantalla.
- Cierre de golpe, matando cada proceso: el otro muestra "el otro equipo cerró la conexión sin despedirse". El host sigue y atiende al siguiente receptor.
- `netstat` muestra el host solo en `127.0.0.1:7420`.
- CI en Windows y Linux: [ejecución en verde](https://github.com/AmauriGC/ShareDesktop/actions/runs/52905615591).

### Pendientes, dudas e ideas

- **Límite conocido**: TCP y el sistema guardan datos antes de que `send` se bloquee. Con una red lenta se acumularía retraso sin que el host lo note, aunque omita cuadros antes de generarlos. En `127.0.0.1` no afecta. Se resolverá en la fase 2, limitando los cuadros enviados sin confirmar.
- El host atiende los avisos una vez por cuadro, así que un `Pong` puede tardar hasta 17 ms a 60 Hz. Habrá que tenerlo en cuenta al usar `Ping` y `Pong` para comparar relojes.
- Ctrl+C cuenta como cierre brusco, como se acordó.

## Revisión

_La completa el planificador._
