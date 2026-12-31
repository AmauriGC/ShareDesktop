# 007 - Compartir desde Ubuntu

- Estado: pendiente
- Rama: `feat/host-ubuntu`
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

- [ ] A: desde Ubuntu se comparte una pantalla y se ve en Windows, con cursor y colores correctos.
- [ ] A: cancelar el diálogo, retirar el permiso y bloquear la sesión se manejan con un mensaje claro.
- [ ] A: a 1920x1080 y 60 Hz, retraso y etapas medidos en la laptop Ubuntu, con texto y con video.
- [ ] B: aparece una pantalla nueva del tamaño del receptor y se puede arrastrar una ventana a ella.
- [ ] B: al detener, cerrar o morir el host, la pantalla nueva desaparece y las ventanas vuelven.
- [ ] B: a pantalla completa en el receptor, la imagen no se escala.
- [ ] Windows sigue igual. fmt, clippy y test sin errores en los dos sistemas.
- [ ] Los paquetes instalan lo necesario en un Ubuntu limpio.

## Informe

_Lo completa el implementador._
