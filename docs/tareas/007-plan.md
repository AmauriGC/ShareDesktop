# 007 - Plan

## Ronda 1

Leí el código de Mutter 50.1, la versión de la laptop, y la documentación del portal. **No probé nada en un GNOME real**: lo que sigue sale del código, y cada parte empieza por comprobarlo en la laptop.

### Lo que cambia respecto a lo que se pensaba

| Hallazgo | Consecuencia |
|---|---|
| **Cursor**: en una pantalla virtual con el cursor incluido (modo 2), Mutter no pide un cuadro al mover el ratón. Con el cursor aparte (modo 4), sí. Al copiar una pantalla, los dos modos lo hacen | Explica el informe de Ubuntu 26.04. Se usa el **modo 4** en la pantalla nueva y el host dibuja el cursor, como en Windows. Al copiar, el **modo 2**: ver [Avisos de cursor sin ratón](#avisos-de-cursor-sin-ratón). No hace falta `MUTTER_DEBUG_DISABLE_HW_CURSORS` |
| **Tamaño**: el portal no tiene ninguna opción para elegirlo. Mutter crea la pantalla con el tamaño y la frecuencia que se negocian con PipeWire, y la cambia si se renegocian | Se pide un tamaño fijo, no un rango. Con un rango, GNOME podría usar otro |
| **`Hello` no lleva el tamaño de la pantalla receptora**: siempre dice 1920x1080 a 60 Hz (`apps/receiver/src/session.rs`) | Hay que corregirlo en la B. No cambia el protocolo |
| **Retirar el permiso** desde la barra de GNOME puede no avisar por el portal ([informe](https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/issues/64)) | Se vigilan dos señales: `Session::Closed` y el estado del flujo de PipeWire |
| Los avisos de solo cursor llegan en un búfer **sin imagen**, marcado como dañado | No se leen sus píxeles; solo se usa la posición |

### Dependencias

| Dependencia | Para | Licencia | Para compilar |
|---|---|---|---|
| `ashpd` 0.14.3, solo `screencast` y `tokio` | Portal | MIT | Nada más. Trae `zbus`. `tokio` ya está por Tauri |
| `pipewire` 0.10.1 (y `libspa`) | Recibir los cuadros | MIT | `libpipewire-0.3-dev`, `pkg-config` y `libclang-dev` |

- Solo en Linux, dentro de `platform-linux`. La biblioteca `libpipewire` también es MIT y se enlaza en ejecución.
- `.deb`: `dpkg-shlibdeps` la declara solo. Arch: `libpipewire`. En los dos se añade el portal como recomendado, `xdg-desktop-portal`, porque el receptor no lo necesita.
- **Sin comprobar**: que `pipewire` 0.10 compile con la 0.3.48 de Ubuntu 22.04, donde se crea el `.deb`. Es lo primero que se prueba, en GitHub. Si no compila, vuelvo a preguntar antes de cambiar de versión de Ubuntu.

### Traits

`ScreenCapture` hoy solo sabe abrir una pantalla por número. Cambia así, para los dos sistemas:

```rust
pub enum Kind { Copy, Extend }

pub enum Wanted {
    /// Por número: Windows.
    Screen(u32),
    /// La elige el sistema o la persona en su diálogo.
    Chosen,
    /// Pantalla nueva.
    New,
}

fn kinds(&self) -> Result<Vec<Kind>, SourceError>;   // Windows: solo Copy, por ahora
fn open(&mut self, wanted: Wanted) -> Result<Box<dyn FrameSource>, SourceError>;
```

`FrameSource` gana `fn fit(&mut self, mode: DisplayMode)`, que no hace nada salvo en una pantalla nueva. El host la llama al recibir `Hello`, antes de `Welcome`. `kinds()` solo consulta `AvailableSourceTypes`: nunca abre el diálogo.

### `crates/platform-linux`

| Archivo | Contenido |
|---|---|
| `portal.rs` | Sesión, permiso y aviso de cierre, en un hilo propio con `tokio` |
| `stream.rs` | Hilo de PipeWire. Guarda solo el cuadro más nuevo: no hay cola |
| `format.rs` | Negociación y comprobación de formato, tamaño y paso entre filas. Sin `unsafe` y con pruebas |
| `cursor.rs` | Convierte el cursor de PipeWire en `Pointer` |
| `source.rs` | `PortalSource`, con el `Compositor` que ya usa Windows |

- **Formatos**: BGRx y BGRA, que `bgra_to_i420` ya convierte. Solo `MemFd`: al no ofrecer modificadores, Mutter no envía DMA-BUF.
- **Validación antes de leer**: tamaño de 64 a 16384, paso no menor que `ancho × 4`, y desplazamiento más longitud dentro de lo mapeado. Si no cuadra, se descarta el cuadro.
- **`unsafe`**: el acceso a los búferes y al cursor, cada uno con su `// SAFETY:`.

### Parte A: copiar

1. **Prueba previa** en la laptop: `cargo run -p sharedesktop-platform-linux --example ver_portal`. Abre el diálogo y muestra formato, tamaño, cuadros y posiciones del cursor. No guarda imágenes ni usa la red. Prueba las dos formas, así que también despeja la duda de la B.
2. Captura completa, con `--pantalla elegir` en el host. Los números siguen igual en Windows.
3. Inicio ofrece «Copiar una pantalla» y «Imagen de prueba», y explica que la pantalla se elige en el diálogo. Desaparece «Probar la conexión» donde `kinds()` devuelva algo.
4. Casos que terminan o cambian:

| Caso | Qué pasa |
|---|---|
| Cancelar el diálogo | «No se dio permiso para compartir». No es un error rojo |
| Retirar el permiso | El receptor recibe el motivo y el host termina |
| Bloquear la sesión | GNOME corta la captura. Negro al momento, el receptor sigue conectado y la captura se pide otra vez al desbloquear. Ver [Bloqueo de la sesión](#bloqueo-de-la-sesión) |
| Cambia el tamaño | La sesión termina con el aviso actual, y se puede reconectar sin otro diálogo |
| Receptor en el mismo equipo | Se avisa: en Linux no se puede ocultar su ventana de la captura |

5. **Recordar el permiso**: apagado, con interruptor y botón «Olvidar». `persist_mode` 2. El token es de un solo uso: se guarda el nuevo en la carpeta de las claves, con sus mismos permisos, antes de empezar a compartir.
6. Medición con texto y con video, a 1920x1080 y 60 Hz.

### Parte B: pantalla nueva

Empieza cuando el usuario haya probado la A.

1. El receptor lee el tamaño y la frecuencia de su pantalla **antes** de conectarse, y los envía en `Hello`. Hoy la ventana se crea después; hay que cambiar ese orden.
2. El permiso se pide al pulsar Empezar. La pantalla aparece cuando se conecta el receptor, porque antes no se sabe su tamaño.
3. Si el receptor se va, la pantalla **se queda** hasta detener. Así no hay otro diálogo al reconectar ni se mueven las ventanas por un corte de Wi-Fi. Si vuelve otro de distinto tamaño, se renegocia.
4. Al detener, cerrar o morir el host desaparece sola: el portal cierra la sesión de quien se desconecta.
   - **Al bloquear también desaparece**, y hay que crearla de nuevo al desbloquear. [Comprobado](#parte-b-comprobaciones-contra-un-gnome-aislado).
5. Lados impares se reducen un píxel, porque I420 los exige pares. La frecuencia no pasa de 60.
6. Prueba de que no se escala: una imagen con líneas de un píxel, comparada con lo que dibuja `Scaler` a tamaño 1:1.

### Parte C: GPU

Sin código nuevo. Con las mediciones de la A: si codificar supera 16 ms de mediana con video, o el retraso total 80 ms, propongo VA-API en otra tarea, con los datos.

### Pruebas

| Automáticas, en GitHub | En la laptop |
|---|---|
| Formato, tamaños y paso entre filas, con datos absurdos (`proptest`) | El diálogo y sus dos formas |
| Conversión del cursor y búferes sin imagen | Cursor y colores |
| Una fuente falsa: cierre, permiso retirado, cambio de tamaño y `fit` | Bloquear y retirar el permiso |
| Receptor que envía su tamaño real, y host de Windows que lo ignora | Pantalla nueva: arrastrar una ventana, detener y matar el host |
| Los paquetes se instalan y abren en un Ubuntu limpio | Retraso y etapas |

GitHub no tiene GNOME con sesión gráfica: ahí no se prueba la captura.

### Entregas

Una rama y un PR por parte: `feat/host-ubuntu` para la A y `feat/pantalla-ubuntu` para la B. Si la A no cabe en dos días, entra en `main` por partes y apagada.

### Dudas

| | Pregunta | Propongo |
|---|---|---|
| 1 | ¿Se trabaja con Claude Code en la laptop Ubuntu? | **Sí**. Sin ella, cada fallo cuesta una vuelta de compilar, enviar y probar |
| 2 | Para compilar ahí hay que instalar `libpipewire-0.3-dev`, `libclang-dev` y `pkg-config`, además de lo que pide `CONTRIBUTING.md` | Lo decide y lo instala el usuario |
| 3 | ¿Está bien que la pantalla nueva siga ahí si el receptor se desconecta? | Sí, hasta detener |
| 4 | ¿Cursor siempre aparte (modo 4)? | Sí. Cambiado después: al copiar, incluido (modo 2) |

## Ronda 2

**`pipewire` no compila en Ubuntu 22.04.** Comprobado en GitHub con el trabajo «PipeWire en Ubuntu 22.04» ([ejecución](https://github.com/AmauriGC/ShareDesktop/actions/runs/53068436566)). Falla `libspa`, que usa campos y funciones que la 0.3.48 no tiene. Según la condición 5, el trabajo se detiene aquí: `ver_portal` no se ha ejecutado.

| `pipewire` | Ubuntu 22.04 (0.3.48) | Ubuntu 24.04 (1.0.5) | Ubuntu 26.04 (1.6.2) |
|---|---|---|---|
| 0.10.1 | No compila | Compila | Compila, se enlaza y crea un bucle |
| 0.9.2 | No compila | Sin probar | Sin probar |
| 0.8.0 | No compila | Sin probar | Sin probar |

La columna de 24.04 y las versiones 0.8 y 0.9 se comprobaron con `cargo check` en la laptop, usando las cabeceras de esos paquetes sin instalarlas. Falta confirmarlas en GitHub.

### Opciones

| | Opción | A favor | En contra |
|---|---|---|---|
| 1 | Crear el `.deb` en Ubuntu 24.04 | Sin código extra | El paquete deja de servir en 22.04, también para recibir |
| 2 | Dos `.deb`: el de 22.04 solo recibe | 22.04 sigue como receptor | Dos paquetes que crear, probar y explicar |
| 3 | Usar solo `pipewire-sys` y `libspa-sys` | Un solo paquete | Mucho más `unsafe` propio, y falta comprobar que alcance |

Propongo la **1**: el soporte normal de 22.04 termina en abril de 2027 y la laptop usa 26.04. El trabajo de CI pasaría a 24.04.

### Decisión

El usuario eligió la **1**: el mínimo pasa a ser **Ubuntu 24.04**.

- **Motivo**: `pipewire` no compila con la versión que trae la 22.04, a la que le quedan cuatro meses de soporte normal, y los equipos del proyecto no la usan. Mantenerla pedía otro paquete o más `unsafe`.
- El `.deb` se compila en 24.04 y se prueba en 24.04 y 26.04.
- Sus dependencias salen de las bibliotecas enlazadas (`dpkg-shlibdeps`). En 24.04 incluyen `libgtk-3-0t64`, que no existe en 22.04: ahí `apt` se niega a instalarlo. El flujo Paquetes lo comprueba con `rechazar.sh`.
- **Comprobado** en [Paquetes](https://github.com/AmauriGC/ShareDesktop/actions/runs/53071826166): funciona en 24.04 y 26.04, y 22.04 lo rechaza por `libc6 (>= 2.39)`, `libglib2.0-0t64` y `libgtk-3-0t64`.

## Resultado de `ver_portal`

Ejecutada por el usuario en la laptop: Ubuntu 26.04, GNOME 50.1, pantalla de 1920x1080 a 60 Hz.

**El modo 4 queda confirmado en las dos formas**: al mover solo el ratón llegan sus posiciones. Pantalla nueva, segunda ejecución:

| Paso | Imágenes | Solo cursor | Posiciones |
|---|---|---|---|
| Preparar (12 s) | 78 | 115 | 29 |
| Quieto (6 s) | 29 | 19 | 1 |
| Solo ratón (8 s) | 37 | 205 | 184 |
| Ventana (15 s) | 261 | 490 | 485 |

Ningún búfer inválido, 1600x900 respetado y memoria `MemFd`.

### Fluidez: ¿los avisos de cursor quitan turnos a las imágenes?

Al arrastrar llegaron unos 50 búferes por segundo, pero solo 17 con imagen. En el código de Mutter 50.1 las dos formas son distintas:

| | Copiar | Pantalla nueva |
|---|---|---|
| Qué hace `maxFramerate` | Descarta lo que llega antes de 1/máximo desde el **último búfer, también si era solo cursor** (`maybe_record_frame_with_timestamp`) | No descarta nada: es la **frecuencia de la pantalla** que se crea (`create_mode_info`) |
| ¿El cursor quita turnos? | **Sí, puede.** Lo atenúa que no se envía un aviso si ya hay un dibujo pendiente | No directamente: cada turno lleva imagen si algo cambió, y solo cursor si no |
| Pedir un máximo mayor | No pasa de la frecuencia de la pantalla: GNOME ofrece de 1 a 60 | Crea una pantalla más rápida |
| No pedir ninguno | Igual: queda la frecuencia de la pantalla | Queda el valor de GNOME, 60 |

- En una pantalla nueva no se pide 0/1: se crearía con 0 Hz.
- Al copiar hay otra causa posible, aun sin ratón: el mínimo entre búferes es casi igual al intervalo de la pantalla, así que un cuadro que llega un poco antes se salta. Con memoria compartida la hora se toma al copiar, que varía más que con DMA-BUF.
- Los 17 por segundo también pueden deberse a que la ventana no cambiara en cada turno: el paso incluía ir a buscarla.

Esto sale del código. `ver_portal -- fluidez` lo mide: una animación que se mueve sola, con el ratón quieto y en movimiento, con 60/1, 120/1 y sin límite.

### COMPARACIÓN

Ejecutada por el usuario en la laptop. **Aquí solo están las cifras que llegaron con la decisión**: la tabla completa no venía en el mensaje y falta copiarla.

| Forma | Límite pedido | Acordado | Imágenes por segundo |
|---|---|---|---|
| Pantalla nueva | Sin límite | 60/1 | 54 y 56 |
| Copiar | Los tres | | 40 a 44, también con el ratón quieto |

Decisión del planificador:

- **Pantalla nueva**: recibe casi todo lo que GNOME dibuja. Se usa «sin límite». Es una sola medición, no un resultado definitivo.
- **Copiar**: 40 a 44 de 60 se acepta por ahora. Que la causa sea leer la imagen de la GPU con `MemFd` es una sospecha, no un hecho. Con el ratón quieto también ocurre, pero eso **no** descarta los avisos de cursor, como se creyó: ver [Avisos de cursor sin ratón](#avisos-de-cursor-sin-ratón).
- **DMA-BUF pasa a la parte C**, junto con VA-API, para valorar los dos a la vez y no bajar la imagen a memoria. Ninguno se hace en la A.
- El host separa la captura de la codificación, para saber cuál limita.

## Parte A: comprobaciones contra un GNOME aislado

El diálogo solo lo puede responder el usuario. Todo lo demás se probó en la laptop con un GNOME 50.1 **sin pantalla**, con sus propios buses, carpetas y PipeWire, sin tocar la sesión real. La pantalla virtual se le pidió directamente a ese Mutter; el producto no usa esa interfaz.

| Qué | Resultado |
|---|---|
| Abrir, soltar y reanudar la captura | La primera imagen llega de 11 a 58 ms después. También tras 20 s sin receptor |
| Cursor | Dibujado en su sitio, también tras reanudar sin que GNOME repita su dibujo |
| Aviso de bloqueo | La imagen se olvida unos 2 ms después. Con un servicio **simulado**, que no cerraba la captura: por eso no se vio el fallo de la Prueba 11 |
| Sin servicio de bloqueo | Se niega a compartir |
| El ayudante que avisa se reinicia | Negro, se vuelve a preguntar y sigue |
| GNOME deja de compartir | Se nota con la captura abierta y cerrada |

Ritmo a 1920x1080 con el ratón en marcha, en la versión optimizada: 40 imágenes y 40 avisos de cursor por segundo. Mediana de cada una:

| Entrega de GNOME | Copiar | Convertir |
|---|---|---|
| 9 ms | 1,1 ms | 2,5 ms |

El ritmo se parece al que midió el usuario y en esa prueba no hay códec ni red. **No se cumplen los 60 Hz.**

Fallos que salieron ahí y se corrigieron:

- Cuando GNOME corta, el flujo de PipeWire solo se queda quieto. Ahora se vigila que su nodo desaparezca.
- Quien avisa del bloqueo es un proceso ayudante: que se reiniciara habría terminado la sesión.
- El reloj del flujo de PipeWire no avanza con Mutter, y la espera salía vacía. Se lee el reloj monótono.

## Bloqueo de la sesión

**Fallo de la Prueba 11**: con Super+L la sesión terminó con «se retiró el permiso para compartir la pantalla» y no volvió.

**Causa, confirmada en el código de GNOME Shell y Mutter 50.1**: al bloquear, GNOME Shell llama a `inhibit_remote_access()` y Mutter cierra todas las capturas y no admite nuevas hasta desbloquear. El portal manda el mismo `Closed` que al retirar el permiso.

Los avisos, medidos con la pantalla de bloqueo real en un GNOME aislado:

| Aviso | Cuándo llega tras el corte |
|---|---|
| `LockedHint` de logind | 0 a 2 ms |
| `ActiveChanged` de `org.gnome.ScreenSaver` | 853 a 862 ms, y en cerca de la mitad de los bloqueos no llegó |

### Qué se hace

1. Si la captura termina, por el portal o por PipeWire, se envía negro al momento.
2. Se espera el aviso de bloqueo: 500 ms el de logind y 1500 ms el de GNOME. Pueden llegar antes o después del corte.
3. **Fue un bloqueo**: el receptor sigue conectado, en negro. No se pide nada hasta desbloquear.
4. **Al desbloquear** se pide la captura con el permiso anterior (`restore_token`). Sin «Recordar» se usa `persist_mode` 1 y solo está en memoria. Si no sirve, sale el diálogo; cancelarlo termina.
5. **No fue un bloqueo**: termina con «se retiró el permiso…» y no se reabre.
6. Detener o cerrar durante el bloqueo lo cancela todo.

Un aviso más tardío que esos plazos significa que primero se retiró el permiso. Límite conocido: retirarlo y bloquear en menos de medio segundo se toma por un bloqueo.

### Pruebas

Automáticas, con un portal falso: los dos órdenes de aviso, el corte visto solo por PipeWire, varios bloqueos seguidos, permiso retirado, detener durante el bloqueo y diálogo cancelado.

Con GNOME 50.1 aislado, su portal, su diálogo y su pantalla de bloqueo, y el receptor en el mismo equipo. Ese GNOME no corta las capturas al bloquear por no tener pantalla: una extensión de prueba hace la misma llamada.

| Caso | Resultado |
|---|---|
| Varios bloqueos seguidos | La misma conexión y sin diálogo. La imagen vuelve unos 0,3 s después de desbloquear |
| Negro tras el corte | De 14 a 27 ms |
| Retirar el permiso desde el indicador de GNOME | Negro a los 14 a 19 ms, termina 1,5 s después y no se reabre |
| Retirarlo y bloquear 0,8 s después | Termina |
| Detener durante el bloqueo | Termina y no se reabre al desbloquear |
| Permiso guardado borrado durante el bloqueo | Sale el diálogo. Aceptar recupera la imagen; cancelar termina |
| Bloquear con el diálogo abierto | Se cierra y se pide otra vez al desbloquear |
| Elegir otra pantalla de distinto tamaño | «La pantalla compartida cambió de tamaño, de 1280x720 a 1920x1080; vuelve a conectarte». El host sigue |

Desbloquear en menos de 0,85 s puede dejar a GNOME diciendo que sigue bloqueado. Entonces sigue el negro hasta que haya actividad.

**Comprobado por el usuario en su sesión real** con la Prueba 13 y Windows conectado: al bloquear queda en negro sin cerrarse y la imagen vuelve sola al desbloquear. Al retirar el permiso desde el icono de GNOME se detiene, lo explica y no se reabre. No midió los milisegundos del negro.

## Avisos de cursor sin ratón

Salió al probar con dos pantallas: a veces, al copiar, no llega **ninguna** imagen y la captura falla a los 10 s. Si pasa al reconectar o al desbloquear, el receptor ve negro.

**Causa, en Mutter 50.1**: al copiar con el cursor aparte (modo 4), GNOME manda avisos de cursor aunque no se haya movido, porque a esa fuente le falta la función `is_cursor_metadata_valid`, que la pantalla nueva sí tiene. Cada aviso cuenta para el límite de frecuencia, y la imagen que viene detrás se descarta por llegar «demasiado pronto».

Con dos pantallas, en el GNOME aislado y una prueba de cada opción:

| Opción | ¿Llega imagen? |
|---|---|
| Como ahora | No: 0 imágenes y 148 avisos de cursor |
| `maxFramerate` 30 | No |
| `maxFramerate` 50 | No |
| Reabrir el flujo de PipeWire | No |
| Cursor incluido en la imagen (modo 2) | Sí, unas 49 por segundo y 5 descartadas |

Con una sola pantalla no se ha visto el fallo.

### Medido en la sesión real

Por el usuario, al copiar a 1920x1080 con una animación a 60. Imágenes por segundo, con el ratón quieto / en marcha. La pausa máxima habitual fue de 37 ms.

| Límite pedido | Modo 4 | Modo 2 |
|---|---|---|
| 60/1 | 40,4 / 40,7 | 39,8 / 41,4 |
| 120/1 | 42,1 / 38,8 | 40,4 / 39,1 |
| Sin límite | 39,4 / 39,1 | 40,6 / 41,2 |

**Los avisos de cursor no explican los 40**: los dos modos dan lo mismo.

### Decisión del planificador

- **Copiar pasa al modo 2**, por el fallo con dos pantallas. La pantalla nueva sigue en el 4. Mover el ratón obliga a codificar otra imagen.
- **Parte C**: 40 es 2/3 de 60. Antes de suponer que es la lectura de la GPU, revisar si el limitador de Mutter descarta cuadros por llegar antes de tiempo.

### Repetición con el modo 2

GNOME 50.1 aislado con dos pantallas, de 1920x1080 y 1280x720: 12 arranques en tres sesiones, 6 en cada pantalla, y **los 12 recibieron imagen al momento**. También bloquear, elegir la otra pantalla y reconectar, que antes salía en negro.

## Parte B: comprobaciones contra un GNOME aislado

GNOME 50.1 aislado, con una pantalla de 1920x1080, su portal, su diálogo y el receptor en el mismo equipo. Como en la A, una extensión de prueba hace la llamada que corta las capturas al bloquear.

**Al bloquear, GNOME quita la pantalla nueva** y sus ventanas pasan a la principal. Al desbloquear no vuelve sola: la crea otra vez el host, con el permiso anterior.

| Caso | Resultado |
|---|---|
| Sin receptor todavía | No hay pantalla |
| Se conecta uno de 1366x768 | Aparece una de 1366x768 |
| Bloquear y desbloquear con el receptor conectado | Vuelve del mismo tamaño, sin diálogo y sin desconectar |
| Se va el receptor | La pantalla y su ventana siguen ahí, con la captura cerrada |
| Vuelve otro de 1600x900 | La misma pantalla cambia a 1600x900 y conserva su ventana |
| Bloquear y desbloquear sin receptor | Vuelve igual, sin diálogo |
| Detener, matar el host o retirar el permiso | Desaparece y la ventana pasa a la principal |
| Cursor | Se ve en el receptor solo si está en la pantalla nueva |
| «Recordar» | La siguiente vez no pregunta. Su permiso no se mezcla con el de copiar |

**Las ventanas no vuelven solas tras desbloquear**: en los dos bloqueos probados se quedaron en la principal y hay que arrastrarlas otra vez. GNOME da a cada pantalla creada un número de serie distinto, así que no la reconoce como la anterior. Falta verlo en la sesión real.

Sin receptor, al desbloquear se abre la captura solo hasta que llega una imagen, que no se guarda: es la única forma de crear la pantalla.
