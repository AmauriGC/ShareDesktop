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
| Laptop Ubuntu, HP 15-fd0xxx | Receptor y desarrollo; host en la fase 4 | GNOME en Wayland. Intel UHD (Alder Lake-N) |
| Equipo con Arch | Receptor y desarrollo; host en la fase 4 | Wayfire y GPU, por confirmar |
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
- PC, después: FFmpeg y la GPU, detrás de los mismos traits.
- Color: BT.709 de rango limitado en todo el recorrido.
- Host Windows: Intel Quick Sync (`h264_qsv`) con `async_depth=1` y sin cuadros B. Comparar su latencia con `libx264` en modo `ultrafast` y `zerolatency` antes de fijarlo.
- Android: `MediaCodec`, con modo de baja latencia desde Android 11 cuando el equipo lo admite.
- HEVC y AV1 se evalúan después de medir.

### 5. Transporte: TCP primero, QUIC si la medición lo justifica

`adb reverse` solo transporta TCP. Se usa TCP con `TCP_NODELAY` en ambos casos. Si hay retraso, los cuadros se descartan antes de codificarlos: en H.264 no se puede tirar uno ya codificado sin dañar los siguientes. Si se pierde uno codificado, el receptor ignora los demás hasta el próximo cuadro clave y envía `RequestKeyframe`. Si las pérdidas en Wi-Fi causan tirones, se agrega QUIC detrás del trait `Transport`.

En la red local: TLS y emparejamiento con código.

## Estructura prevista

```
crates/
  protocol/          mensajes y versiones, sin dependencias de plataforma
  transport/         TCP/TLS y túnel adb
  video/             traits de codificación y decodificación
  platform-windows/  monitor virtual y captura
  platform-linux/    portal, Hyprland, EVDI
apps/
  host/              programa del equipo principal
  receiver/          receptor para Windows y Linux
  android/           app Kotlin + núcleo Rust
drivers/
  windows-idd/       controlador propio (fase 5)
```

## Fases

| Fase | Resultado | Terminada cuando |
|---|---|---|
| 0 | Reglas y workspace con CI | `main` compila en Windows y Linux |
| 1 | Protocolo y receptor con video de prueba en `127.0.0.1` | Se ve un patrón a 60 fps y se mide la latencia |
| 2 | Host Windows a laptop Windows/Linux por red | Se arrastra una ventana a la otra laptop, con TLS y emparejamiento |
| 3 | Android por USB-C | Los dos teléfonos funcionan a la vez como monitores |
| 4 | Linux como host | GNOME y Wayfire verificados |
| 5 | Controlador IddCx propio | Sustituye al externo sin cambiar el host |

Objetivo de latencia de extremo a extremo a 1080p60: menos de 50 ms por cable y menos de 80 ms por Wi-Fi.

## Riesgos

- **GPU**: el codificador disponible depende del modelo. Hace falta alternativa por CPU.
- **Red**: algunas redes Wi-Fi aíslan a los clientes entre sí.
- **Android**: requiere activar la depuración USB.
- **Patentes de H.264**: son independientes de la licencia del código (OpenH264 es BSD-2-Clause). Hay que revisarlas antes de distribuir binarios.
- **Decodificador en C++**: Rust no protege de un fallo de OpenH264 ante datos dañados. Además, puede reservar memoria según lo que declare el video, antes de que el receptor compruebe el tamaño. Es aceptable en `127.0.0.1`; hay que revisarlo antes de abrir la red local.
- **Licencias**: [XDisplay](https://github.com/HyntixHQ/XDisplay) hace algo parecido con Rust y EVDI, pero es AGPLv3. Sirve de referencia; copiar su código obligaría a respetar esa licencia.

## Pendiente de decidir

- Licencia del proyecto.
- GPU y entorno de escritorio del equipo con Arch.
- Modelos de los teléfonos.
