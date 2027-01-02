# 007 - Compartir desde Ubuntu

- Estado: en revisión
- Rama: `feat/host-ubuntu` la A, ya en `main`; `feat/pantalla-ubuntu` la B
- Depende de: 006

## Objetivo

Que Ubuntu con GNOME comparta su escritorio de verdad, de dos formas: **copiar** una pantalla o **añadir una pantalla nueva** que se ve en el otro equipo.

Se adelanta al monitor virtual de Windows porque GNOME ya sabe crear pantallas virtuales: no hace falta instalar ningún controlador.

## Cómo

Portal ScreenCast de escritorio (`org.freedesktop.portal.ScreenCast`) y PipeWire, en un crate nuevo `crates/platform-linux`, detrás de los traits `ScreenCapture` y `FrameSource`, que ya se pensaron para esto.

| Modo | Fuente del portal |
|---|---|
| Copiar | `1`, MONITOR |
| Pantalla nueva | `4`, VIRTUAL |

No usar `org.gnome.Mutter.ScreenCast`: es interna de GNOME y sin compatibilidad prometida.

## Partes

- **A. Copiar.** Permiso, captura, conversión a I420, cursor, cambios de tamaño, bloqueo de sesión y permiso revocado.
- **B. Pantalla nueva.** Del tamaño exacto de la pantalla receptora, para que no haya que reducir la imagen. Aparece al compartir y desaparece al detener.
- **C. GPU.** Solo medir y proponer: VA-API en tarea aparte si OpenH264 no alcanza en este equipo (Alder Lake-N).

Cada parte, en su PR. La B no empieza hasta que el usuario pruebe la A.

## Fuera de alcance

Acomodo desde la aplicación (se usa Ajustes de GNOME), Wayfire, KDE, X11, teclado y ratón, audio y HDR.

## Consideraciones

- **El permiso lo da la persona, en el diálogo del sistema.** Nunca se rodea. Recordarlo (`persist_mode` y `restore_token`) es opcional y visible, apagado al inicio, y se puede olvidar. El token es de un solo uso: se guarda el nuevo cada vez, con los mismos permisos de archivo que las claves.
- El usuario elige la pantalla en el diálogo, no en la aplicación: `screens()` devuelve `None`. Inicio lo explica en vez de decir que no hay pantallas.
- La aplicación deja elegir «Copiar una pantalla» o «Pantalla nueva» **solo si** el portal las ofrece en `AvailableSourceTypes`. Aplicarlo al host de Windows cuando exista su monitor virtual, sin rehacer la interfaz.
- El tamaño de la pantalla nueva se negocia con PipeWire. Comprobar que se respeta en la versión de GNOME del usuario; si no, decirlo. El tamaño del receptor ya llega en `Hello`; comprobar que es el de la pantalla y no el de la ventana.
- **Equipo del usuario, comprobado**: Ubuntu 26.04.1, GNOME Shell 50.1, Wayland, y `AvailableSourceTypes` = 7. El portal ofrece las dos formas.
- **Riesgo conocido en Ubuntu 26.04**: hay [un informe](https://discourse.gnome.org/t/ubuntu-26-04-virtual-desktops-no-longer-update-wthout-damage/34987), sin respuesta de GNOME, de que en una pantalla virtual mover solo el ratón no genera cuadros. No se sabe si 26.04.1 lo corrige ni si afecta a la copia.
  - Comprobarlo en la laptop **antes** de programar la parte B, con una prueba pequeña y los modos de cursor 2 (incluido en la imagen) y 4 (aparte, como metadatos). Si con el 4 llegan las posiciones, el host dibuja el cursor y se evita el problema.
  - El rodeo del informe, `MUTTER_DEBUG_DISABLE_HW_CURSORS=1`, cambia la sesión del usuario: no aplicarlo ni pedirlo sin explicarlo y sin su permiso.
- Búferes: aceptar memoria compartida (`MemFd`) primero. DMA-BUF solo si la medición lo pide. Comprobar formato, paso entre filas y tamaño antes de leer: vienen de otro proceso.
- Al bloquear la sesión: negro, como en Windows. Si GNOME termina la captura, avisar y parar.
- Si se comparte la pantalla donde está la ventana del receptor en el mismo equipo, evitar el túnel de espejos o avisar.
- Solo la dependencia de PipeWire y la del portal que justifique el plan, con licencia y qué exige para compilar. Declararlas en `.deb`, `PKGBUILD`, CI y Paquetes.
- `unsafe` solo dentro de `platform-linux`, con `// SAFETY:`.
- Nada de rutas de red nuevas: siguen TLS, emparejamiento y `--red` como hasta ahora.

## Cómo se prueba

GitHub y WSL no tienen un GNOME con sesión gráfica, así que lo importante se prueba en la laptop Ubuntu del usuario. El plan debe decir qué queda cubierto por pruebas automáticas (negociación, conversión, tamaños, cierre) y qué pasos cortos hace el usuario. Considerar trabajar esta tarea **con Claude Code en la propia laptop Ubuntu**.

## Criterios de aceptación

- [x] A: desde Ubuntu se comparte una pantalla y se ve en Windows, con cursor y colores correctos.
- [ ] A: cancelar el diálogo, retirar el permiso y bloquear la sesión se manejan con un mensaje claro.
- [ ] A: a 1920x1080 y 60 Hz, retraso y etapas medidos en la laptop Ubuntu, con texto y con video.
- [ ] B: aparece una pantalla nueva del tamaño del receptor y se puede arrastrar una ventana a ella.
- [ ] B: al detener, cerrar o morir el host, la pantalla nueva desaparece y las ventanas vuelven.
- [ ] B: a pantalla completa en el receptor, la imagen no se escala.
- [ ] Windows sigue igual. fmt, clippy y test sin errores en los dos sistemas.
- [x] Los paquetes instalan lo necesario en un Ubuntu limpio.

## Informe

**Parte A, copiar una pantalla: en `main`. Parte B, pantalla nueva: hecha, falta que el usuario la pruebe en su sesión.** La C no se ha empezado.

En la A, el usuario la vio en Windows con la Prueba 11: imagen, colores y cursor bien. Con la Prueba 13 confirmó en su sesión real el bloqueo y retirar el permiso. Falta cancelar el diálogo en su sesión y medir con texto y con video, así que los otros dos criterios de la A siguen sin marcar.

### Qué se hizo

- `crates/platform-linux`: portal ScreenCast y PipeWire, con memoria compartida, cursor incluido en la imagen, cambios de tamaño, bloqueo de sesión y fin del permiso.
- **Traits de `video`**: `ScreenCapture::kinds()` dice qué se puede compartir y `open` recibe qué pantalla. `FrameSource` dice si terminó y cuántas imágenes entregó el sistema. Windows solo cambia en esas firmas.
- **Permiso**: se pide al pulsar Empezar, antes de emparejar. Cancelar avisa y vuelve a Inicio. Recordarlo está apagado al inicio y se puede olvidar.
- **Aplicación**: en Ubuntu ofrece «Copiar una pantalla» si el portal la ofrece. Si no, sigue «Probar la conexión».
- **Estado y resumen del host** separan lo que entrega el sistema de lo que se envía, y la captura de la codificación.
- **Pantalla nueva**: mide lo que la del receptor, aparece al conectarse, sigue si se va y se quita al detener. Tras un bloqueo se crea otra vez, sin diálogo.
- El receptor lee su pantalla antes de conectarse y envía su tamaño y frecuencia reales. Un host que copia no usa el tamaño.
- Inicio ofrece «Copiar una pantalla» y «Pantalla nueva» con su explicación. Mientras la nueva exista, el aviso con **Detener** está siempre a la vista, también sin nadie conectado.
- Retirar el permiso da un solo aviso con el motivo.
- Receptor en el mismo equipo: avisa del túnel de espejos.
- Paquetes, `README.md`, `CONTRIBUTING.md` y `ARQUITECTURA.md` al día.

### Condiciones de la respuesta

| Condición | Cómo se cumple |
|---|---|
| Bloqueo | Avisos de logind y de GNOME. Negro al cortarse la captura y nada hasta desbloquear. Si no se puede saber, no se comparte. En el GNOME aislado, de 14 a 27 ms. El usuario lo vio en su sesión, sin medirlo: el host escribe «Negro enviado X ms después de ocultarse la pantalla» |
| Sin receptor no se guarda nada | La captura se cierra del todo; solo sigue el permiso |
| Cuándo se pide | Al pulsar Empezar. Tras un bloqueo se pide otra vez al desbloquear; el diálogo solo sale si GNOME no acepta el permiso anterior |
| Token | Con «Recordar», en la carpeta de las claves, con permisos 0600 y de un solo uso. Sin él, solo en memoria. No sale en registros ni mensajes |
| Windows | CI en verde. Falta la prueba con pantalla real |

### Cambios respecto al plan y por qué

- **Sin receptor se cierra la captura**, en vez de dejarla abierta e ignorarla. Gasta menos y al reabrir GNOME manda la pantalla entera.
- **El fin se vigila por dos vías**, el portal y el nodo de PipeWire: el estado del flujo no lo avisa.
- El permiso de la pantalla nueva y el de copiar se guardan por separado: el de una forma no sirve para la otra. «Olvidar» borra los dos.

### Complicaciones

- **Prueba 11: bloquear terminaba la sesión.** GNOME cierra la captura al bloquear, igual que al retirar el permiso. Ahora se distinguen, el receptor sigue en negro y la imagen vuelve al desbloquear. [Detalle](007-plan.md#bloqueo-de-la-sesión).
- **Con dos pantallas, a veces no llega ninguna imagen**, por un fallo de GNOME 50.1 al copiar con el cursor aparte. Ahora el cursor viene incluido en la imagen. [Detalle](007-plan.md#avisos-de-cursor-sin-ratón).

Las demás están en [el plan](007-plan.md), con los fallos que salieron contra un GNOME aislado y sus arreglos.

### Verificaciones

| Comprobación | Resultado |
|---|---|
| fmt, clippy y pruebas en la laptop Ubuntu | Sin errores: 233 pasan y 2 omitidas |
| CI, Windows y Ubuntu | En verde en el commit `ef9f660` |
| Paquetes | En verde en `ef9f660`, con el borrador privado «Prueba 14». Antes de la Prueba 13 un intento falló en Windows por una prueba intermitente: su receptor cerraba sin esperar al host. Se corrigió la prueba; la causa encaja, pero no se pudo reproducir en Linux. Se instala y se usa en Ubuntu 24.04 y 26.04 limpios y en Arch; Ubuntu 22.04 lo rechaza |
| Captura, cursor, reconexión, bloqueo, permiso retirado y diálogo, con GNOME 50.1 aislado | Bien. Cifras en el plan |
| Dos pantallas con el cursor incluido, con GNOME 50.1 aislado | 12 arranques de 12 con imagen |
| Bloquear y retirar el permiso, en la sesión real del usuario y con Windows | Bien, con la Prueba 13 |
| Pantalla nueva con GNOME 50.1 aislado: tamaño, bloqueo, reconexión, cursor, detener, matar el host y retirar | Bien. [Detalle](007-plan.md#parte-b-comprobaciones-contra-un-gnome-aislado) |
| Líneas de un píxel a pantalla completa | Enteras, también en pantallas de lados impares. Prueba automática de lo que dibuja el receptor |
| `AvailableSourceTypes` en la sesión real | Ofrece las dos formas |

**Los 60 Hz no se cumplen al copiar**: 40 a 44 imágenes por segundo, medidas por el usuario. Aceptado por ahora por el planificador. En el GNOME aislado salieron 40, sin códec ni red.

«Windows sigue igual» queda sin marcar hasta probarlo con una pantalla real.

### Sin comprobar

- En la sesión real: cancelar, recordar y los milisegundos del negro al bloquear.
- Texto y video en Windows, con las etapas completas a 1920x1080.
- Cambiar la resolución mientras se comparte: solo con pruebas automáticas y eligiendo otra pantalla en el GNOME aislado.
- La pantalla nueva en la sesión real y con Windows: crearla, arrastrar una ventana, bloquear, detener y verla a pantalla completa. Hasta ahora, solo en el GNOME aislado con el receptor en el mismo equipo.
- Arch, y GNOME 46 de Ubuntu 24.04. Ahí el paquete se instala, pero no hay sesión gráfica donde compartir.

### Pendientes, dudas e ideas

- Falta la tabla COMPARACIÓN completa en el plan: solo llegaron las cifras de la decisión.
- Parte C: revisar si el limitador de Mutter descarta cuadros, antes de culpar a la lectura de la GPU.
- Tras un bloqueo, las ventanas que estaban en la pantalla nueva se quedan en la principal.
- DMA-BUF y VA-API se valoran juntos en la parte C.
