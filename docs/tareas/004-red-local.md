# 004 - Red local con cifrado y emparejamiento

- Estado: en revisión
- Rama: `feat/red-local`
- Depende de: 003 terminada

## Objetivo

Ver el escritorio de la laptop Windows en la laptop Ubuntu por la red local, con la conexión cifrada y solo entre equipos emparejados.

Es una tarea grande. El plan puede dividirla en dos PR: primero seguridad y conexión, después control del retraso.

## Alcance

### Identidad y cifrado

- Cada equipo crea una identidad propia la primera vez y la guarda en la carpeta de datos del usuario, legible solo por él.
- Todo va por TLS 1.3 con `rustls`. Cada lado comprueba la identidad del otro contra la que guardó al emparejar. No se usan autoridades de certificación.

### Emparejamiento

- El host muestra un código de 6 dígitos y el usuario lo escribe en el receptor.
- El código debe impedir que un tercero en la red se haga pasar por uno de los dos. Enviarlo por una conexión sin autenticar no basta. Se propone un intercambio PAKE (SPAKE2) ligado a esa conexión TLS y a las dos identidades. Comparar opciones en el plan, con el estado de mantenimiento y auditoría de cada crate.
- El código dura 2 minutos, sirve una vez y se anula tras 3 intentos fallidos.
- Comandos para listar y olvidar equipos.

### Conexión

- Host: por defecto sigue solo en `127.0.0.1`. Con `--red` escucha en la red local y muestra la dirección a usar.
- Receptor: `--conectar DIRECCIÓN`.
- `127.0.0.1` también exige emparejamiento. Las pruebas automáticas usan identidades temporales, no una puerta sin protección.

### Protocolo, versión 3

- `Hello` y `Welcome` llevan una lista de capacidades. Las desconocidas se ignoran y una función solo se usa si ambos la anuncian. Ver "Crecer sin romper" en `docs/APLICACION.md`.
- Límites por dirección: el host solo acepta mensajes de control. Antes de emparejar, límites mucho menores.
- Un equipo que se conecta y no habla no impide que se conecten otros.

### Control del retraso

- El receptor confirma los cuadros mostrados. El host limita cuántos lleva sin confirmar y, si se llega al límite, omite **antes** de codificar.
- El retraso total se mide con el reloj del host (envío y confirmación), porque los relojes de dos equipos no coinciden.

## Fuera de alcance

Búsqueda automática de equipos, conexión por Internet, Android, monitor virtual, interfaz gráfica, QUIC y calidad adaptable.

## Consideraciones

- **Permiso del usuario**: al usar `--red`, Windows preguntará por el cortafuegos. Lo acepta el usuario, solo para redes privadas. El programa no cambia el cortafuegos por su cuenta.
- No aceptar conexiones de direcciones públicas.
- El Wi-Fi tiene pausas cortas aunque la media sea buena. Tras una pausa se vuelve a la imagen actual; no se reproduce lo atrasado.
- Algunas redes aíslan a los equipos entre sí. Si no hay respuesta, el mensaje debe mencionar esa posibilidad y el cortafuegos.
- Los códigos y las claves no aparecen en registros ni en mensajes de error.
- Si la identidad de un equipo conocido cambia, rechazarlo con un aviso claro; nunca aceptarlo en silencio.
- No inventar criptografía: usar crates conocidos.
- El receptor en Ubuntu es una laptop de bajo consumo. Medir cuánto tarda en decodificar y dibujar a 1920x1200.
- Con la ventana en otro equipo no se excluye de la captura.
- Escribir en `CONTRIBUTING.md` los pasos para compilar en Ubuntu.

## Medición

Red del usuario: **las dos laptops en el mismo Wi-Fi**. Cada cuadro cruza el aire dos veces, de una laptop al módem y del módem a la otra, así que la capacidad útil es aproximadamente la mitad. Diseñar y medir para ese caso, no para cable.

60 s con texto y con animación. Anotar la banda (2,4, 5 o 6 GHz), la velocidad de enlace de cada laptop, retraso total p50 y p99, Mbps, cuadros omitidos y CPU de cada equipo. Repetir una vez en `127.0.0.1` para conocer el coste del cifrado.

## Criterios de aceptación

- [x] El escritorio de Windows se ve en la ventana de la laptop Ubuntu.
- [x] Emparejar con código funciona, y después se conecta sin pedirlo otra vez.
- [x] Un código equivocado, vencido o usado se rechaza; al tercer fallo se anula.
- [x] Pruebas: un intermediario con otra identidad no logra emparejarse ni conectarse.
- [x] Un equipo olvidado o desconocido no puede ver la pantalla.
- [x] Sin `--red`, el host no es accesible desde otro equipo.
- [x] Capacidades desconocidas se ignoran; hay una prueba.
- [x] Con una red lenta simulada, el retraso se mantiene acotado y no crece.
- [x] Desconectar el Wi-Fi termina la sesión con un mensaje claro en ambos lados.
- [ ] Mediciones entre los dos equipos anotadas.
- [ ] fmt, clippy y test sin errores en Windows y Linux. (Parte A, comprobado; parte B, falta Linux)
- [x] El usuario lo probó entre sus dos laptops.

## Informe

Parte A, integrada: identidad, TLS, emparejamiento, `--red`, protocolo 3 y límites. Parte B, en revisión: control del retraso, en `feat/control-retraso`. Su Informe está al final. Faltan las mediciones entre las dos laptops, que hace el usuario.

### Qué se hizo

- **`crates/security`** (nuevo): identidad Ed25519, lista de equipos, código e intercambio SPAKE2, y configuración de TLS 1.3 con claves públicas directas.
- **`crates/transport`**: `TlsTransport`, con un hilo que lee y otro que escribe; diálogo de emparejamiento; direcciones locales y elección de la red. `TcpTransport`, sin cifrar, queda solo para pruebas.
- **`crates/protocol`**, versión 3: capacidades, versión mínima, `FrameDone` y límites por lado (host 4 KiB; receptor 64 KiB y 8 MiB de video; al emparejar, 1 KiB).
- **Host**: hasta 8 saludos a la vez y 2 por dirección; al llenarse se corta el más antiguo. Un solo receptor, salvo que vuelva el mismo equipo, que reemplaza su sesión. Opciones `--red`, `--emparejar`, `--listar-equipos` y `--olvidar`.
- **Receptor**: `--conectar`, `--emparejar`, `--listar-equipos` y `--olvidar`. Avisa si en la dirección de un host conocido responde otra identidad.
- **Confirmaciones**: se confirma todo cuadro procesado, como pidió la respuesta: mostrado, reemplazado, ignorado o dañado. Si la ventana no dibuja en 100 ms (minimizada, por ejemplo), se confirma como no mostrado.
- `docs/ARQUITECTURA.md` y `CONTRIBUTING.md`, con los pasos para Ubuntu.

### Cambios respecto al plan y por qué

- `FrameDone` ya se envía y el host mide el retraso total con él. **Todavía no limita nada**: eso es la parte B.
- Dependencia directa más: `zeroize` (Apache-2.0 o MIT), que borra el código de la memoria. Ya venía incluida con las otras.
- Los mensajes de emparejamiento van en el protocolo, y su diálogo en `transport`.
- La limpieza de memoria no es completa: `spake2` guarda copias internas que no borra.
- En Linux, `--red` usa la ruta principal del sistema y no distingue una VPN que ocupe ese lugar. Muestra la dirección elegida. En Windows sí se distingue.
- El límite de 1 KiB antes de autorizar vale para nuestros mensajes. El saludo TLS lo limita `rustls`, además del plazo de 5 s.

### Complicaciones

- **`rustls` marca como obsoleto su proveedor `ring`** desde la 0.23.48, por no tener cifrado poscuántico. No es un fallo de seguridad actual. Se mantiene `ring`, que es lo aprobado, y el aviso se silencia en una sola línea con su motivo. Comprobado: `aws-lc-rs` compila en este Windows **sin** CMake, que era la razón para descartarlo. Falta probarlo en Ubuntu.
- **En Windows, cerrar un socket no despierta al hilo que lo está leyendo.** Al reconectarse el mismo equipo, el cambio tardaba 4,9 s. Ahora la sesión reemplazada recibe una señal propia: 25 ms. Lo encontró una prueba.
- **La elección de red sencilla habría fallado aquí**: Tailscale tiene preferencia sobre el Wi-Fi (5 frente a 35), y WSL aparece como cable con dirección privada. Se exige Wi-Fi o cable, puerta de enlace y dirección privada.

### Verificaciones (comando y resultado)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` | Sin errores en Windows |
| `cargo test --locked` | 118 pasan en Windows |
| `cargo clippy` para `x86_64-unknown-linux-gnu`, desde Windows | Sin errores. Solo comprueba el Rust: ni enlaza ni ejecuta pruebas |
| Programas reales en `127.0.0.1:7421`, con datos temporales | Sin emparejar, rechazado; tras emparejar, video; al olvidar, rechazado |
| Puerto sin `--red` | Solo `127.0.0.1:7420` |
| Elección de red en este equipo, sin abrir puertos | Wi-Fi, y Windows la trata como privada |
| Código en los archivos guardados | No aparece |

Hay pruebas del intermediario que reenvía mensajes correctos, un byte alterado, cortar la conexión a mitad, 20 clientes mudos, cambios de clave en plena transmisión y red cortada sin aviso (los dos lados informan en menos de 8 s).

Retraso total medido por el host, 1920x1200 en `127.0.0.1`, versión final:

| Caso | p50 | p99 |
|---|---|---|
| Sin ventana, 15 s, pantalla casi quieta | 10,9 ms | 16,1 ms |
| Con ventana, 6 s | 18,0 ms | 24,6 ms |

Son muestras cortas y no se comparan con las de la 003, que medían otro contenido y hasta otro punto. El coste del cifrado se mide en la parte B.

### Prueba del usuario entre las dos laptops

Windows como host y Ubuntu (GNOME, Wayland) como receptor, por Wi-Fi de 5 GHz, a 1920x1200. Funcionaron el emparejamiento, ver el escritorio, reconectar sin código y el corte de red, que avisó en los dos lados. El usuario lo ve fluido.

En 166 s de uso mixto: 5124 cuadros, 0 saltos, 0 errores y 1,3 Mbps de media.

| Retraso | p50 | p99 | Máximo |
|---|---|---|---|
| Total, con el viaje de vuelta | 34,8 ms | 95,7 ms | 208,0 ms |
| Codificar, en Windows | 9,4 ms | 22,0 ms | 96,0 ms |
| En el receptor, en Ubuntu | 8,9 ms | 16,7 ms | 31,1 ms |

La mediana cumple el objetivo de menos de 80 ms por Wi-Fi; el p99 no, y es el trabajo de la parte B. Se omitieron 532 cuadros. El detalle está en `004-respuesta.md`.

### Cambio de `ring` por `aws-lc-rs`

En un PR propio, después de integrar la parte A.

- `aws-lc-rs` 1.20.0 sustituye a `ring` en `rustls` y en `crates/security`. Ya no hay ningún aviso silenciado. Licencias permisivas: ISC, Apache-2.0, MIT y BSD-3-Clause.
- El intercambio de claves pasa a ser X25519MLKEM768; hay una prueba.
- **Lo guardado sigue sirviendo**: se emparejó con los programas anteriores y se conectó con los nuevos sin repetirlo, también con un lado nuevo y otro anterior. Las claves no cambiaron. Queda una prueba automática con una clave de ejemplo del RFC 8032.
- 120 pruebas pasan en Windows.
- `ring` sigue escrito en `Cargo.lock` porque es una dependencia opcional de otros crates, pero no se compila: `cargo tree -i ring` no encuentra nada.
- **Comprobado por el usuario en la laptop Ubuntu**: compiló sin instalar nada más, las pruebas pasaron y se conectó con Windows sin emparejar de nuevo.
- El CI admite `workflow_dispatch`. GitHub solo lo ofrece cuando el cambio está en `main`.

### Pendientes, dudas e ideas

- **Pruebas en Linux**: el CI del PR 5 las pasó completas en Ubuntu y en Windows.
- **Mediciones entre los dos equipos**: las de arriba son de uso normal. Faltan los 60 s con texto y con animación, y la CPU de cada equipo. Van en la parte B.
- Olvidar un equipo no cortaba una sesión ya abierta. Resuelto en la parte B.

## Informe de la parte B

### Qué se hizo

- **Límite en vuelo** (`flow.rs`): el host deja de codificar con 6 cuadros sin confirmar, o si el más antiguo lleva 150 ms. La confirmación lo despierta al momento y envía la imagen más nueva.
- **Excepciones**: el cuadro clave pedido y el negro por bloqueo se envían aunque el límite esté lleno. Mientras espera, el host sigue vigilando la pantalla cada 50 ms para detectar el bloqueo.
- **Omitidos por codificar y por la red**, separados en el resumen. «Por codificar» incluye capturar y convertir.
- Nueva etapa **red**: enviar, viajar y volver, sin lo que tarda el receptor.
- **Peso de los cuadros** en el resumen: normales, clave pedidos, periódicos y por cambio de escena.
- **Olvidar un equipo** corta su sesión con un motivo claro. La lista se consulta cada segundo; si no se puede leer tres veces seguidas, también se corta.
- Opciones `--en-vuelo N` y `--diagnostico`, y el ejemplo `red_simulada`.

### Cambios respecto al plan y por qué

- **Avisos de OpenH264: ya no sale ninguno**, salvo con `--diagnostico`. Tres se quitaron ajustando la configuración, y el video resultante es idéntico byte a byte. Los otros dos salían al iniciarse y necesitan una llamada `unsafe` en `crates/video`, que el usuario autorizó como única excepción. Está anotada en `CLAUDE.md`. Añade `openh264-sys2` como dependencia directa (BSD-2-Clause), que ya venía con `openh264`.
- Los 150 ms cuentan desde que el cuadro sale del códec, no desde la captura: así miden solo la red y el receptor.
- «Por la red» puede contar de más: si la pantalla cambió una sola vez durante la espera, cuenta todos los turnos perdidos.

### Verificaciones (comando y resultado)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check` y `cargo clippy --locked --all-targets -- -D warnings` | Sin errores en Windows |
| Linux | **Sin comprobar**: ese objetivo no está instalado en este equipo. Lo hará el CI |
| `cargo test --locked` | 134 pasan en Windows |
| Red lenta simulada, 6 s | Retraso máximo de 292 ms. Quitando el límite a propósito, 3877 ms y la prueba falla |
| Pausas simuladas de 300 ms | Mediana de 15 ms y máximo de 311 ms: tras cada pausa se vuelve a la imagen actual |
| Programas reales en `127.0.0.1:7420`, con datos temporales | Emparejar, ver la pantalla y olvidar durante la sesión: cortada en 0,1 s |

Hay pruebas del límite lleno con un cuadro clave pedido, con bloqueo, con bloqueo breve y con la ventana sin dibujar.

**3, 4 y 6 en vuelo**, 1920x1200, 5 s por caso, red simulada con 3 ms por sentido (`red_simulada`). Total en ms, p50 / p99:

| Red | 3 | 4 | 6 |
|---|---|---|---|
| Buena, 100 Mbps | 17 / 26 | 18 / 26 | 17 / 28 |
| Con pausas de 80 ms cada segundo | 18 / 99 | 18 / 98 | 18 / 98 |
| Omitidos con esas pausas | 10 | 5 | 0 |
| Lenta, 8 Mbps | **127 / 169** | 167 / 214 | 179 / 285 |
| Cuadros por segundo a 8 Mbps | 24 | 24 | 23 |

Con una red lenta, 3 da menos retraso y los mismos cuadros. A cambio, omite algo más en las pausas cortas. Se deja 6 hasta medir en el Wi-Fi real.

**Pantalla real**, 1920x1200, 9 s por caso, sin ventana, con host, receptor y navegador en este equipo:

| Dato | Texto | Animación | Cambios de escena |
|---|---|---|---|
| Omitidos por codificar | **92** | **41** | 5 |
| Omitidos por la red | 1 | 2 | 0 |
| Codificar p50 / p99 (ms) | 12,7 / 35,4 | 12,8 / 17,0 | 7,9 / 13,6 |
| Total p50 / p99 (ms) | 21,8 / 54,0 | 23,4 / 31,4 | 10,5 / 30,6 |
| Mbps | 5,1 | 15,0 | 4,2 |
| CPU del host, de un núcleo | 113 % | 163 % | 20 % |

Son muestras cortas y con otras páginas que las de la 003, así que no se comparan con ella. El coste del cifrado es pequeño: enviar, que incluye cifrar, tarda unos 0,15 ms de mediana y 0,6 ms de p99.

### Cuadros clave

**El modo pantalla sí los inserta por su cuenta**, pero solo cuando cambia casi toda la imagen: 7 en 9 s alternando dos páginas distintas y ninguno con texto o animación.

| Tipo | Peso medio | A 50 Mbps ocupa |
|---|---|---|
| Por cambio de escena | 356 KiB | 58 ms |
| Periódico, con texto (uno cada 60 cuadros) | 178 KiB | 29 ms |
| Normal, con texto | 9 KiB | 1,5 ms |

- Los de cambio de escena son inevitables: la imagen es nueva y habría que enviarla igual.
- **Los periódicos son un candidato para bajar el p99 por Wi-Fi.** Con texto son casi una cuarta parte de los datos. TCP no pierde cuadros y el receptor ya pide uno si lo necesita, así que podrían espaciarse mucho. No se cambió porque está fuera del alcance; habría que medirlo.

### Recomendación sobre la GPU

**Sí: la codificación por GPU debería ir antes que la aplicación gráfica**, con la medición por Wi-Fi pendiente de confirmarlo. En este equipo casi todo lo omitido es por codificar (92 de 93 cuadros con texto, el 17 % de los turnos), el p99 de codificar supera los 16,7 ms de un turno y el host gasta más de un núcleo. Si en el Wi-Fi domina «por la red», convendría empezar por los cuadros clave periódicos y el límite en vuelo.

### Pendientes, dudas e ideas

- **Mediciones entre las dos laptops**: 60 s con texto y 60 s con animación, con la CPU de cada equipo. Las ejecuta el usuario.
- Elegir 3, 4 o 6 con los datos del Wi-Fi.
- Si la red está atascada del todo, el negro o el corte por olvido pueden tardar hasta 5 s más: es el plazo para enviar un mensaje.

### Lectura con la GPU, por Wi-Fi

De Windows a Ubuntu, con la aplicación. Es una lectura puntual de Estado, **no una medición completa**: la casilla de las mediciones sigue vacía.

| Dato | Valor |
|---|---|
| Retraso | 42,0 ms |
| Los más lentos | 52,6 ms |
| Cuadros por segundo | 58 |
| Mbps | 3,7 |
| Omitidos por el equipo / por la red | 89 / 85 |

Medianas por etapa: capturar 2,9 ms, convertir 1,9, codificar 11,4, enviar 0,1 y red 11,8. En ese momento cumple el objetivo de menos de 80 ms.
