# 001 - Plan

## Ronda 1

`main` (`cf6e497`) pasa fmt, clippy y test con Rust 1.101.0 MSVC.

### Dependencias

| Crate | Uso | Licencia |
|---|---|---|
| `serde` 1.0.230 (`derive`) | Mensajes de control | MIT o Apache-2.0 |
| `postcard` 1.2.0 (sin valores por defecto, `use-std`) | Mensajes de control | MIT o Apache-2.0 |
| `proptest` 1.12.0 (sin valores por defecto, `std`) | Solo pruebas | MIT o Apache-2.0 |

Las transitivas también admiten MIT o Apache-2.0. `unicode-ident` añade Unicode-3.0, que es permisiva, y solo se usa al compilar.

### Archivos, tipos y funciones

**`crates/protocol`**

- `message.rs`: `enum Message` con `Hello`, `Welcome`, `Reject`, `VideoFrame`, `RequestKeyframe`, `Ping`, `Pong` y `Bye`; `struct DisplayMode { width, height, hz }`, con `u16` en los tres campos.
- `codec.rs`: `Header { kind: u8, len: u32 }`, `Header::parse(&[u8; 5])`, `encode(&Message, &mut Vec<u8>)` y `decode(kind, &[u8])`. `Header::parse` rechaza tipos desconocidos y longitudes excesivas, antes de que nadie reserve memoria.
- `error.rs`: `enum ProtocolError`, escrito a mano, sin dependencia adicional.
- Límites: 64 KiB para control y 8 MiB para video, contando todo el contenido del mensaje. Además: nombre y motivo de 256 bytes como máximo, dimensiones de 1 a 16384, Hz de 1 a 1000 y ningún byte sobrante.
- `VideoFrame` a mano: secuencia `u64`, marca de tiempo `u64` en microsegundos, indicadores `u8` y datos.

**`crates/transport`**

- `trait Transport { fn send(&mut self, &Message); fn recv(&mut self) -> Message; fn try_clone(&self) -> Box<dyn Transport>; fn close(&self) }`, con errores en `TransportError`. `try_clone` permite un hilo de lectura y otro de escritura; solo uno escribe.
- `tcp.rs`: `TcpTransport` con `TCP_NODELAY`, y `connect(addr, timeout)`.
- `handshake.rs`: `client_handshake` y `server_handshake`, con un límite total de 5 s para todo el saludo, no por lectura.
- Después del saludo, 5 s sin poder leer o escribir cierran la conexión con error. Ambos lados envían `Ping` cada segundo, así que una conexión sana nunca llega a ese límite.

**`apps/host`** (`lib.rs` y `main.rs`)

- `serve(listener, options)` escucha solo en `127.0.0.1:7420`, atiende un receptor a la vez y vuelve a esperar cuando se va.
- `FrameSource` genera los cuadros ficticios: 40 KB, y 200 KB cada 60 o cuando llega `RequestKeyframe`.
- El ritmo se calcula sobre instantes absolutos para no acumular deriva. Si el envío se atrasa, se omiten cuadros **antes** de generarlos y se cuentan; la secuencia solo avanza con cuadros generados.

**`apps/receiver`** (`lib.rs` y `main.rs`)

- `run(addr, options)` y `Stats`: cada segundo muestra cuadros, saltos, Mbps y latencia p50/p99.
- Tras un salto de secuencia, ignora cuadros hasta el próximo cuadro clave y envía `RequestKeyframe`.
- Opción `--segundos N`: cierra con `Bye` y muestra un resumen de toda la sesión.

**Documentos**

- Regla de descarte en `CLAUDE.md` y en la decisión 5 de `docs/ARQUITECTURA.md`.
- Tabla Equipos: Ubuntu en HP 15-fd0xxx, GNOME en Wayland, Intel UHD (Alder Lake-N); Arch con Wayfire en otra fila, por confirmar.
- Los cambios pendientes de `docs/tareas/README.md`, tal como están.

### Pruebas

- `protocol`: ida y vuelta de todos los mensajes, mensaje truncado en cada posición, longitud excesiva, tipo desconocido y bytes aleatorios con `proptest`.
- `transport`: `Reject` por versión distinta, saludo que no termina a tiempo y longitud excesiva por TCP.
- Integración con `host` y `receiver` reales en un puerto libre: saludo, 120 cuadros y cierre limpio; cierre brusco de cada lado.
- Medición de 60 s con los dos programas en `--release`. Linux se comprueba solo en el CI.

### Dudas

1. **Versión en `Hello`.** Propongo escribirla al inicio en formato fijo (`u16` big-endian), fuera de `postcard`, y dejar estable el formato de `Reject`. Si no, un cambio futuro en `Hello` impediría leer la versión y responder con un motivo claro. ¿De acuerdo?
2. **Ctrl+C.** `std` no permite capturarlo, así que contaría como cierre brusco y el otro lado mostraría un mensaje entendible. Capturarlo exige otra dependencia (`ctrlc`). Propongo no agregarla ahora.
3. **Hz enteros.** Una pantalla de 59,94 Hz se anunciaría como 60. Propongo aceptarlo en esta versión del protocolo.
