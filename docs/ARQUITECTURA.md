# Arquitectura

Estado: propuesta inicial, 30 de diciembre de 2026. Los objetivos de latencia todavía no están medidos.

## Objetivo

Usar laptops (Windows, Ubuntu, Arch) y teléfonos Android como monitores **extendidos** de un equipo principal, no solo como espejo.

- **Host**: el equipo que gana pantallas. Se empieza por Windows.
- **Receptor**: el dispositivo que muestra la imagen.

## Flujo

```
HOST                                              RECEPTOR
monitor virtual -> captura -> codificador  ==>  decodificador -> pantalla completa
                              H.264 por GPU     por hardware
        <== control: resolución, pedir cuadro clave, entrada táctil/ratón
```

Solo el host necesita un controlador de pantalla. El receptor es una aplicación normal.

## Equipos

| Equipo | Papel | Datos conocidos |
|---|---|---|
| Laptop Windows 11 | Host principal y desarrollo | Intel(R) Graphics integrada, controlador 32.0.101.8132 |
| Laptop Ubuntu, HP 15-fd0xxx | Receptor y desarrollo; host desde la tarea 007 | GNOME en Wayland. Intel UHD (Alder Lake-N) |
| Equipo con Arch | Receptor y desarrollo; host desde la tarea 010 | Wayfire y GPU, por confirmar |
| Teléfono 1 | Receptor | Android 13 |
| Teléfono 2 | Receptor | Android 16 |

La GPU integrada comparte memoria con el sistema y atenderá todas las pantallas a la vez. Se mide primero con un receptor y después se agregan más.

## Conexiones

| Medio | Uso | Decisión |
|---|---|---|
| USB-C al teléfono | Android | Principal, mediante túnel `adb reverse` |
| Red local por cable | Laptops | Recomendada |
| Wi-Fi 5/6 GHz | Laptops y Android | Compatible, con latencia más variable |
| HDMI entre laptops | Ninguno | Descartado: el puerto HDMI de una laptop normalmente es solo de salida. Haría falta una capturadora HDMI-USB |

No se necesita Internet, solo la misma red local. 1080p a 60 Hz sin comprimir ocupa unos 3 Gbps y USB 2.0 ofrece 480 Mbps teóricos; por eso el video se comprime.

## Decisiones

### 1. Rust para host, protocolo y receptor de PC

Aporta seguridad de memoria y control sin recolector de basura. La latencia, sin embargo, depende sobre todo del codificador, la red, el decodificador y la pantalla. La app Android usa una capa Kotlin para la interfaz y `MediaCodec`, y comparte el protocolo en Rust.

### 2. Monitor virtual en Windows: primero uno existente, después el propio

Windows exige un Indirect Display Driver (IddCx), que se ejecuta en modo usuario.

- **Al inicio**: [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), con licencia MIT y firmado. Se instala aparte.
- **Después**: controlador propio, partiendo del [ejemplo IddCx de Microsoft](https://github.com/microsoft/Windows-driver-samples/tree/master/video/IndirectDisplay). El ejemplo es C++. Antes de elegir Rust hay que comprobar los bindings de IddCx.

El resto del sistema usa el trait `VirtualDisplay`, así que cambiar de controlador no afecta a lo demás. Distribuir el propio a terceros requiere resolver la firma.

### 3. Monitor virtual en Linux: depende del entorno

| Entorno | Vía |
|---|---|
| GNOME y KDE en Wayland | Portal ScreenCast, fuente `VIRTUAL`, vía PipeWire |
| Wayfire (wlroots) | Salida `headless` y captura con `wlr-screencopy`. Falta comprobar cómo crear la salida en ejecución |
| Hyprland | Salida `headless` |
| X11 u otros | EVDI (módulo de kernel) |

Hay que consultar `AvailableSourceTypes` en ejecución. KDE tiene un [reporte](https://bugs.kde.org/show_bug.cgi?id=512620) de monitores virtuales limitados a 1920x1080.

### 4. Video: H.264 por hardware

- Sin cuadros B, con ajustes de baja latencia y cuadros clave a petición.
- PC, primer paso: OpenH264 por software, detrás de los traits `Encoder` y `Decoder`. Se compila con el proyecto, sin instalar bibliotecas, y funciona igual en el CI de Windows y Linux.
- Captura de pantalla: modo pantalla de OpenH264 con hasta 4 hilos. El texto se mantiene estable a cualquier velocidad y ocupa la mitad o menos que con el modo cámara, a cambio de unos 3 dB menos con texto lento. El patrón usa el modo cámara con un hilo. Mediciones en la [tarea 003](tareas/003-captura-windows.md).
- Host Windows con GPU: Media Foundation y el codificador del controlador, sin instalar nada. Perfil Baseline, porque con los otros OpenH264 retiene la imagen al decodificar. Corre en un hilo propio con plazo: si falla o no responde, se sigue con OpenH264. Mediciones en la [tarea 005a](tareas/005a-gpu-windows.md).
- Cuadros clave periódicos: uno por minuto. TCP no pierde cuadros y el receptor pide uno cuando lo necesita.
- Linux, después: la GPU, detrás de los mismos traits.
- Color: BT.709 de rango limitado en todo el recorrido.
- Android: `MediaCodec`, con modo de baja latencia desde Android 11 cuando el equipo lo admite.
- HEVC y AV1 se evalúan después de medir.

### 5. Transporte: TCP primero, QUIC si la medición lo justifica

`adb reverse` solo transporta TCP. Se usa TCP con `TCP_NODELAY` en ambos casos. Si hay retraso, los cuadros se descartan antes de codificarlos: en H.264 no se puede tirar uno ya codificado sin dañar los siguientes. Si se pierde uno codificado, el receptor ignora los demás hasta el próximo cuadro clave y envía `RequestKeyframe`. Si las pérdidas en Wi-Fi causan tirones, se agrega QUIC detrás del trait `Transport`.

Todas las conexiones, también en `127.0.0.1`, van por TLS 1.3 entre equipos emparejados:

- Cada equipo tiene una clave Ed25519 propia, en su carpeta de datos. TLS usa claves públicas directas (RFC 7250), sin certificados ni autoridades. La huella es el SHA-256 de la clave pública.
- **Emparejar**: el host muestra un código de 6 dígitos y el receptor lo escribe. SPAKE2 lo comprueba sin revelarlo, y la confirmación incluye las dos huellas y un valor único de la conexión TLS (RFC 9266). Con alguien en medio, no coincide. El código dura 2 minutos, vale una vez y admite 3 intentos.
- La criptografía la pone `aws-lc-rs`, el proveedor por defecto de `rustls`. El intercambio de claves es híbrido y resiste también a un ordenador cuántico (X25519MLKEM768).
- El campo ALPN separa emparejar y ver la pantalla. Los permisos «puede ver mi pantalla» y «puedo ver la suya» son independientes.
- Sin `--red` solo se escucha en `127.0.0.1`. Con ella, en **una** dirección privada: la del Wi-Fi o el cable, no la de una VPN. Las direcciones públicas y `100.64.0.0/10` se rechazan.
- Un hilo lee y otro escribe. Ninguno espera a la red con el estado de TLS bloqueado.
- El retraso total lo mide el host con su reloj, desde que captura hasta que el receptor confirma.
- **Límite en vuelo**: el host deja de codificar con 6 cuadros sin confirmar, o si el más antiguo lleva 150 ms. Al llegar una confirmación envía la imagen más nueva. Se saltan el límite el cuadro clave que pide el receptor y el negro por bloqueo.
- Olvidar un equipo corta su sesión: el host comprueba la lista cada segundo.

### 6. Captura: un trait para todos los sistemas

`ScreenCapture` dice qué se puede compartir, enumera las pantallas y abre una, y `FrameSource` entrega imágenes I420 con el puntero dibujado. Viven en `video`, sin tipos de ningún sistema, y sirven tanto para pedir imágenes (Windows) como para recibirlas (PipeWire).

- Windows: [DXGI Desktop Duplication](https://learn.microsoft.com/windows/win32/direct3ddxgi/desktop-dup-api), sin borde ni avisos. Se descartó Windows.Graphics.Capture porque dibuja un borde amarillo y quitarlo exige permiso del usuario.
- Tras 1 segundo sin acceso, por ejemplo con la sesión bloqueada, se envía negro y se olvida la última imagen.
- Ubuntu: portal ScreenCast y PipeWire, solo con GNOME.
  - La pantalla la elige la persona en el diálogo del sistema, al empezar. El permiso se puede recordar, apagado al inicio: se guarda en la carpeta de las claves, con sus permisos, y es de un solo uso.
  - **La captura solo está abierta con un receptor y la sesión desbloqueada.** El resto del tiempo se cierra, aunque el permiso siga. Al abrirla otra vez, GNOME entrega la pantalla completa.
  - **Al bloquear, GNOME cierra la captura** con el mismo aviso que al retirar el permiso. Se envía negro en ese momento y se espera hasta 1,5 s para saber cuál de los dos fue.
  - El bloqueo se sabe por dos avisos: `LockedHint` de logind, que GNOME cambia al cortar, y `org.gnome.ScreenSaver`, que llega al final de la animación y a veces no llega. Basta uno para ocultar. Si alguno no se puede consultar, no se comparte.
  - Si fue un bloqueo, el receptor sigue conectado en negro y la captura se pide otra vez al desbloquear, con un permiso que solo vive en memoria si no se eligió recordarlo. Si se retiró el permiso, termina y no se reabre.
  - Al copiar, el cursor ya viene dibujado en la imagen. Aparte, GNOME 50 avisa de él sin parar y con dos pantallas puede no llegar ninguna imagen.
  - **Pantalla nueva**: mide lo que la pantalla del receptor, que la dice en `Hello` antes de abrir su ventana, así que a pantalla completa no se escala. Los lados impares pierden un píxel, porque I420 los exige pares. GNOME la crea al abrir la primera captura y la mantiene con la captura cerrada, hasta que termina el permiso. Al bloquear la quita: al desbloquear se crea otra vez, aunque no haya receptor.
  - En la pantalla nueva el cursor llega aparte y lo dibuja el host: incluido en la imagen, mover solo el ratón no la actualiza.
  - Solo memoria compartida, sin DMA-BUF. Al copiar llegan de 40 a 44 imágenes por segundo de 60: se acepta por ahora ([tarea 007](tareas/007-plan.md)).
  - El fin del permiso se nota por dos vías: el portal cierra la sesión o el nodo de PipeWire desaparece.

### 7. La aplicación maneja al host y al receptor como programas aparte

- Con `--control` escriben eventos y leen órdenes: una línea JSON cada una, con versión. Un fallo del video no cierra la aplicación, y cada ventana tiene su propio proceso.
- Si la entrada se cierra, quien controlaba murió: el programa se despide y termina. Si a los 3 segundos no ha podido, se corta. Una pantalla compartida nunca queda sin nadie que la controle.
- El código de emparejamiento solo sale por ese canal.
- **Mbps y frecuencia** se cambian en marcha creando otro codificador. Su primer cuadro es clave y del mismo tamaño, y la conexión sigue. Si la GPU falló en esa sesión, ya no se vuelve a intentar.
- La configuración es un archivo TOML con versión, en `%APPDATA%\ShareDesktop` o `~/.config/sharedesktop`. Las claves están aparte.

### 8. La interfaz es una página dentro de Tauri

- HTML, CSS y JavaScript sin herramientas de compilación, incluidos en el programa. Usa WebView2 en Windows y WebKitGTK en Linux.
- La página solo muestra un estado y pide cambios. Las reglas y los límites están en Rust (`apps/desktop/src/app.rs`), que no sabe de ventanas y se prueba con los programas reales.
- La página puede hacer cuatro cosas: recibir el estado, pedir un cambio, leer la imagen de fondo y leer los avisos de licencia. No tiene acceso a archivos, a programas ni a Internet, y lo que viene de fuera se inserta como texto.
- **Excepción**: los colores de los paneles sobre una imagen se calculan en la página (`ui/cristal.js`), porque es la única que la abre. Mide lo claro y lo oscuro que tiene y baja la transparencia hasta que el texto llegue a 4,5:1. Con un fondo de color, el límite sigue en `view.rs`.

### 9. Instaladores: se crean y se prueban en GitHub

- Windows usa Inno Setup y va en `%LOCALAPPDATA%\Programs\ShareDesktop`. El empaquetador de Tauri instalaría en `%LOCALAPPDATA%\ShareDesktop`, donde están las claves. Ubuntu usa `dpkg-deb` y Arch, un `PKGBUILD`.
- El mínimo es Ubuntu 24.04: la biblioteca `pipewire` no compila con la versión que trae la 22.04. El `.deb` se compila en 24.04 y declara las bibliotecas de esa versión, así que `apt` lo rechaza en 22.04.
- En Windows la biblioteca de C++ de Microsoft va dentro de los programas (`.cargo/config.toml`): no todos los equipos tienen `vcruntime140.dll`.
- Cada paquete se instala, se usa, se actualiza y se desinstala antes de llegar al borrador. NASM se comprueba buscando su código dentro de los programas instalados.
- Los paquetes pasan cifrados de un trabajo a otro, porque los artefactos de un repositorio público los puede bajar cualquiera con cuenta. Solo el trabajo que crea el borrador puede escribir.
- En Windows el instalador no sigue si la aplicación está abierta. En Linux el paquete se cambia igual, y la aplicación abierta pide reiniciarse antes de lanzar programas de otra versión.
- **Nada se publica solo.** El flujo deja un borrador y publicarlo lo decide el usuario.

## Estructura prevista

```
crates/
  protocol/          mensajes y versiones, sin dependencias de plataforma
  transport/         TCP/TLS y túnel adb
  security/          identidad, emparejamiento y equipos conocidos
  settings/          configuración, temas y funciones en prueba
  control/           eventos y órdenes entre la aplicación y los programas
  video/             traits de captura, códec e imagen común
  platform-windows/  monitor virtual y captura
  platform-linux/    portal de GNOME y PipeWire; después, Hyprland y EVDI
apps/
  desktop/           aplicación con ventana, que maneja a los otros dos
  host/              programa del equipo principal
  receiver/          receptor para Windows y Linux
  android/           app Kotlin + núcleo Rust
empaquetado/         instaladores, avisos de licencia y sus pruebas
drivers/
  windows-idd/       controlador propio (más adelante)
```

## Fases

El orden de trabajo, las versiones y la distribución están en la [hoja de ruta](HOJA-DE-RUTA.md).

Objetivo de latencia de extremo a extremo a 1080p60: menos de 50 ms por cable y menos de 80 ms por Wi-Fi.

## Riesgos

- **GPU**: el codificador disponible depende del modelo. Solo se probó con Intel; la alternativa por CPU está siempre.
- **Red**: algunas redes Wi-Fi aíslan a los clientes entre sí.
- **Android**: requiere activar la depuración USB.
- **Patentes de H.264**: son independientes de la licencia del código (OpenH264 es BSD-2-Clause). Hay que revisarlas antes de distribuir binarios.
- **`spake2` no tiene auditoría** y su documentación avisa de que probablemente no resiste ataques por tiempo. Las alternativas revisadas tampoco declaran una. Lo compensa que el código es aleatorio, de un solo uso y con 3 intentos.
- **Clave privada en Windows**: se guarda en un archivo con los permisos del perfil del usuario. Pueden leerla sus otros programas, los administradores y quien copie el disco. Más adelante, cifrarla con DPAPI.
- **Decodificador en C++**: Rust no protege de un fallo de OpenH264 ante datos dañados, y puede reservar memoria según lo que declare el video, antes de que el receptor compruebe el tamaño. El video solo llega de un host emparejado y TLS impide alterarlo por el camino, así que el riesgo se limita a un host propio comprometido.
- **Licencias**: [XDisplay](https://github.com/HyntixHQ/XDisplay) hace algo parecido con Rust y EVDI, pero es AGPLv3. Sirve de referencia; copiar su código obligaría a respetar esa licencia.

## Pendiente de decidir

- GPU y entorno de escritorio del equipo con Arch.
- Modelos de los teléfonos.
