# 004 - Plan

## Ronda 1

Se consultaron los RFC 9382 (SPAKE2) y 9266 (enlace con el canal TLS), la documentación de `rustls`, `spake2` y del cortafuegos de Windows, y el código publicado de los crates. Las dependencias se compilaron en una carpeta temporal. No se ha escrito código en el repositorio.

### Dos PR

| PR | Rama | Contenido |
|---|---|---|
| A | `feat/red-local` | Identidad, TLS, emparejamiento, `--red`, protocolo 3 y límites |
| B | `feat/control-retraso` | Confirmación de cuadros, límite en vuelo, red lenta simulada y mediciones |

A ya permite ver la pantalla en la otra laptop, pero con mala red puede acumular retraso. La tarea termina con B. El formato del protocolo 3 queda completo en A, para no cambiarlo dos veces.

### Dependencias

| Crate | Uso | Licencia | Estado |
|---|---|---|---|
| `rustls` 0.23.49 | TLS 1.3 | Apache-2.0, ISC o MIT | Publicado en diciembre de 2026 |
| `ring` 0.17.14 | Criptografía de `rustls`, claves, HMAC, HKDF y azar | Apache-2.0 e ISC | Marzo de 2025. Muy usado |
| `spake2` 0.4.0 | Código de emparejamiento | MIT o Apache-2.0 | Julio de 2023. **Sin auditoría** |
| `serde_json` | Archivo de equipos conocidos | MIT o Apache-2.0 | Muy usado |

- Las transitivas tienen licencias permisivas; dos usan BSD-3-Clause.
- Se usa `ring` y no el valor por defecto de `rustls` (`aws-lc-rs`), que pide CMake para compilar.
- La base OSV no devolvió avisos para `rustls`, `ring` ni `spake2` en estas versiones. Sí hay uno para `curve25519-dalek` 4.1.3 (RUSTSEC-2026-0620), dependencia de `spake2`. Se resuelve a la 4.1.4, y el archivo `Cargo.lock` la fija.

### Qué PAKE usar

Un PAKE permite que dos equipos comprueben que conocen el mismo código sin revelarlo. Quien intercepte la conexión solo puede probar un código por intento.

| Opción | A favor | En contra |
|---|---|---|
| **`spake2` 0.4.0** | El más usado de los dos (1,7 millones de descargas en 90 días). Su documentación dice qué no garantiza | Sin auditoría. «Probablemente» no resiste ataques por tiempo. Última versión estable de 2023. No declara compatibilidad con el RFC 9382 |
| `pake-cpace` 0.1.8 | Publicado en diciembre de 2026. Admite datos extra para ligar el canal | No menciona ninguna auditoría. Mucho menos usado. Se basa en un borrador |
| `opaque-ke` 4.0.1 | Actual y usado | Pensado para contraseñas guardadas en un servidor, no para un código de un solo uso |

**Se elige `spake2`.** Ninguno declara una auditoría en lo consultado. Su debilidad ante mediciones de tiempo pesa menos aquí, porque el código es aleatorio, dura 2 minutos y se anula tras 3 fallos. Queda detrás de un módulo pequeño, así que cambiarlo no afecta al resto. La falta de auditoría se anota en Riesgos.

### Identidad

- Una clave Ed25519 por equipo, creada la primera vez. TLS usa **claves públicas directas** (RFC 7250) en lugar de certificados: no hay fechas de caducidad ni hace falta otro crate para generarlos. `rustls` 0.23 lo admite; se comprobó en su código.
- La huella es el SHA-256 de la clave pública. Las comprobaciones comparan la huella completa; en pantalla se muestra resumida.
- Carpeta: `%LOCALAPPDATA%\ShareDesktop` en Windows y `~/.local/share/sharedesktop` en Linux, respetando `XDG_DATA_HOME`.
- Permisos: en Linux, 0700 y 0600, y el programa se niega a usar una clave que otros puedan leer. En Windows se usan los permisos heredados del perfil del usuario (ver Dudas).
- `equipos.json` lleva `version` y, por equipo: huella, nombre, última dirección, fecha y permiso. Los permisos son separados: «puede ver mi pantalla» y «puedo ver la suya». Se escribe en un archivo temporal que luego reemplaza al anterior.
- Un archivo dañado detiene el programa con un mensaje. Nunca se crea otra identidad en silencio.

### Conexión TLS

- Solo TLS 1.3, con identidad obligatoria en los dos lados. Sin reanudación de sesiones ni datos anticipados.
- La firma del saludo se verifica **siempre**, también al emparejar, con las funciones de `rustls`. Inmediatamente después, y antes de leer ningún mensaje, se compara la huella con los equipos conocidos.
- ALPN, el campo de TLS que indica el protocolo, separa los dos usos: `sharedesktop/3` para sesiones y `sharedesktop-emparejar/1` para emparejar. Una conexión de un tipo nunca pasa al otro.
- `rustls` no permite leer y escribir a la vez desde dos hilos sin un bloqueo. La lectura del socket se hará fuera de él, y el orden de lo cifrado al enviar lo protegerá otro. Así, un envío lento no impide leer una despedida o una confirmación.

### Emparejamiento

1. El host muestra un código de 6 dígitos, con ceros a la izquierda si hacen falta.
2. El receptor se conecta por TLS. Todavía no confían entre sí.
3. Los dos ejecutan SPAKE2 con el código y las huellas que cada uno ve en su conexión.
4. Cada lado calcula una confirmación (HMAC) con la clave resultante, su papel, las dos huellas y un valor único de esa conexión TLS (`tls-exporter`, RFC 9266).
5. **El receptor confirma primero.** El host comprueba y solo entonces envía la suya.
6. Se intercambian los nombres, cada uno guarda la huella del otro y la conexión se cierra.

Por qué detiene a un intermediario: tendría dos conexiones TLS con huellas y valores distintos, así que las confirmaciones no coincidirían aunque los códigos fueran correctos.

- **Un intento se gasta al empezar el paso 3**, no al fallar. Si no, bastaría con cortar la conexión para seguir probando.
- Tras 3 intentos, 2 minutos o un éxito, el código deja de servir. Con 3 intentos, la probabilidad de acertar es de 3 en un millón.
- Alguien en la red puede gastar los intentos para molestar. No obtiene acceso; el usuario pide otro código.
- El código y las claves van en un tipo que no se puede imprimir y se borra al soltarse, hasta donde lo permiten los crates.

### Comandos

| Programa | Opción | Qué hace |
|---|---|---|
| Host | `--red [DIRECCIÓN]` | Escucha en la red local y muestra la dirección |
| Host | `--emparejar` | Muestra un código. Con `--pantalla N`, comparte al terminar |
| Receptor | `--conectar DIRECCIÓN` | Se conecta a ese host. Sin ella, a `127.0.0.1` |
| Receptor | `--emparejar` | Pide el código por teclado y termina |
| Ambos | `--listar-equipos`, `--olvidar HUELLA` | Gestiona los conocidos |

- El código se escribe por teclado y nunca como argumento, porque quedaría en el historial de la terminal.
- `--red` escucha solo en **una** dirección, la de la conexión principal, y no en todas. Se puede indicar otra si hay VPN. Se rechaza si no es privada o de enlace local, y también cualquier conexión entrante de una dirección pública.
- Si el host es el mismo equipo por su dirección de red, la ventana también se excluye de la captura.
- `127.0.0.1` exige emparejamiento. El receptor y el host del mismo equipo comparten identidad, y hay que emparejarlos una vez.

### Protocolo, versión 3

- `Hello` y `Welcome` llevan versión, versión mínima admitida, nombre y capacidades: hasta 64 textos de 32 bytes. Las desconocidas se ignoran, y también los campos añadidos al final. En los demás mensajes, los bytes sobrantes siguen siendo un error.
- `FrameShown { sequence, receiver_us }`: el receptor confirma hasta qué cuadro mostró y cuánto tardó desde que lo recibió. Es parte básica del protocolo, no una capacidad.
- `VideoFrame` deja de llevar horas: los relojes no coinciden.
- Mensajes propios del emparejamiento, que solo se aceptan en su conexión.
- Límites por dirección y momento, comprobados antes de reservar memoria:

| Quién recibe | Máximo |
|---|---|
| Cualquiera, antes de autorizar | 1 KiB por mensaje y 5 s en total |
| Host, en sesión | 4 KiB, solo mensajes de control |
| Receptor, en sesión | 64 KiB de control y 8 MiB de video |

### Varios equipos a la vez

- Un hilo acepta conexiones y otro, por conexión, hace el saludo: quien se conecta y no habla no bloquea a nadie. Máximo 8 saludos a la vez y 2 por dirección.
- La captura sigue en un solo hilo, que recibe las conexiones ya autorizadas. Si está ocupada, responde «el host ya está compartiendo con otro equipo». El mismo equipo sí reemplaza su sesión anterior, por ejemplo tras perder el Wi-Fi.

### Archivos

- `crates/security` (nuevo, sin `unsafe`): `identity.rs`, `known.rs`, `pairing.rs`, `tls.rs`.
- `crates/protocol`: mensajes, capacidades y límites. `crates/transport`: `tls.rs` con `TlsTransport`; `TcpTransport` queda solo para pruebas.
- `apps/host`: `accept.rs` (hilos y límites), `network.rs` (direcciones) y, en el PR B, `flow.rs` (cuadros en vuelo).
- `apps/receiver`: opciones, petición del código y confirmaciones.
- `docs/ARQUITECTURA.md` (decisión 5 y Riesgos) y `CONTRIBUTING.md` (pasos en Ubuntu).

### Control del retraso (PR B)

- El host guarda cuándo capturó cada cuadro enviado y sin confirmar. **Deja de codificar si hay 6 en vuelo o si el más antiguo pasa de 150 ms.** Son valores iniciales: se ajustarán con las medidas del Wi-Fi.
- Al llegar una confirmación toma la imagen más nueva. Lo de en medio cuenta como omitido y nunca se codificó.
- La espera termina en cuanto llega la confirmación, sin sondeo.
- El retraso total va de la captura a la confirmación, con el reloj del host. Incluye el viaje de vuelta, así que es un poco mayor que el real; se informa también del tiempo de ida y vuelta. Sin ventana, se confirma al decodificar.
- **Wi-Fi compartido**: 20 Mbps ocupan unos 40 Mbps de aire. Si la red no da para tanto, bajarán los cuadros por segundo, no subirá el retraso. Adaptar la calidad está fuera de alcance.

### Pruebas

- **Emparejamiento**: código correcto, equivocado, vencido y usado; anulación al tercer intento; cortar la conexión a mitad gasta un intento.
- **Intermediario**: un proxy con otra identidad y dos conexiones TLS no logra emparejarse, ni siquiera reenviando los mensajes de SPAKE2, ni conectarse después.
- **Acceso**: un equipo desconocido, olvidado o sin ese permiso recibe un rechazo y ningún cuadro. Una identidad cambiada da un aviso claro.
- **Protocolo**: capacidades y campos desconocidos, límites por dirección y datos aleatorios antes de autorizar.
- **Conexiones**: llenar los saludos con clientes en silencio no impide que entre uno legítimo, ni desde la misma dirección ni desde otra. Para eso, al llegar a un máximo se descarta el saludo más antiguo sin autorizar.
- **Sin `--red`** solo se escucha en `127.0.0.1`. Clasificación de direcciones privadas y públicas, IPv4 e IPv6.
- **Secretos**: ni el código ni las claves aparecen en `Debug` ni en los errores.
- **Red lenta (PR B)**: un proxy local limita la velocidad y hace pausas de 300 ms. El retraso debe quedar acotado y volver a la normalidad tras cada pausa.
- Todas usan identidades temporales y puertos libres de `127.0.0.1`.

### Medición (PR B)

Primero, el coste del cifrado en `127.0.0.1` frente a los datos de la 003. Después, entre las dos laptops, 60 s con texto y con animación. En Ubuntu, el usuario ejecutará los comandos que le daré y me pasará el resumen.

### Lo que tendrá que hacer el usuario

- Aceptar el aviso del cortafuegos **solo para redes privadas**. Según Microsoft, si se cancela, Windows crea reglas de bloqueo y no vuelve a preguntar hasta borrarlas. Lo mismo ocurre si la cuenta no es administradora, elija lo que elija. El programa explicará esto si nadie logra conectarse.
- Comprobar que Windows marca el Wi-Fi como red privada.
- Instalar en Ubuntu Rust, un compilador de C++ y NASM. Los comandos exactos irán en `CONTRIBUTING.md`; los probará el usuario, porque no tengo acceso a ese equipo.

### Dudas

1. **Clave privada en Windows.** La carpeta heredada la pueden leer el usuario, el sistema y los administradores. Cifrarla con DPAPI añadiría protección si alguien copia el disco, no frente a otros programas del usuario. Propongo dejar los permisos heredados y anotar DPAPI para más adelante. ¿De acuerdo?
2. **Cuadros en vuelo.** ¿Es razonable empezar con 6 cuadros o 150 ms y ajustarlo midiendo?
3. **`--emparejar` y compartir a la vez.** Propongo que el host no comparta mientras muestra un código. Es más simple y deja una sola cosa abierta a la vez. ¿De acuerdo?
4. **Dos ramas.** ¿Se acepta el PR A en `main` antes de tener el control del retraso? `--red` no se activa por defecto.
