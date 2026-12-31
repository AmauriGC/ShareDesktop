# 001 - Protocolo y conexión local

- Estado: pendiente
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

- [ ] Pruebas de ida y vuelta para todos los mensajes.
- [ ] Pruebas con mensaje truncado, longitud excesiva y tipo desconocido.
- [ ] Prueba con bytes aleatorios (`proptest`) sin `panic`.
- [ ] Una versión de protocolo distinta recibe `Reject` con motivo claro.
- [ ] Prueba de integración: conexión, saludo, 120 cuadros y cierre limpio.
- [ ] 60 segundos a 60 cuadros por segundo sin saltos de secuencia; anotar p50 y p99 en `--release`.
- [ ] Si un lado se cierra de golpe, el otro termina con un mensaje entendible.
- [ ] Regla de descarte corregida en ambos documentos.
- [ ] fmt, clippy y test sin errores.

## Informe

_Lo completa el implementador._

### Qué se hizo

### Cambios respecto al plan y por qué

### Complicaciones

### Verificaciones (comando y resultado)

### Pendientes, dudas e ideas

## Revisión

_La completa el planificador._
