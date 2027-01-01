# Hoja de ruta y distribución

Estado: propuesta, 30 de diciembre de 2026. Donde difiera de la sección Fases de `ARQUITECTURA.md`, vale este documento.

## Producto

Una sola aplicación, ShareDesktop, con dos papeles que se eligen al abrirla:

- **Compartir mi escritorio**: este equipo es el anfitrión y gana una pantalla.
- **Usar como pantalla**: este equipo es el receptor.

Windows y Linux tienen el mismo rango: ninguno es "el principal".

| Anfitrión | Receptor: Windows | Receptor: Ubuntu | Receptor: Arch | Receptor: Android 13 y 16 |
|---|---|---|---|---|
| Windows | Sí | Sí | Sí | Sí |
| Ubuntu (GNOME) | Sí | Sí | Sí | Sí |
| Arch (Wayfire) | Sí, por comprobar | Sí, por comprobar | Sí, por comprobar | Sí, por comprobar |
| Android | No previsto | No previsto | No previsto | No previsto |

El receptor no sabe ni le importa qué sistema usa el anfitrión: solo ve el protocolo. Cada combinación se logra haciendo un anfitrión por sistema, no una versión por pareja.

## Descargas

Al crear una etiqueta `vX.Y.Z`, GitHub Actions compila, prueba, empaqueta y deja los archivos en un **borrador** de GitHub Releases. Publicarlo es un paso aparte, a mano.

| Archivo | Para |
|---|---|
| `ShareDesktop-X.Y.Z-windows-x64-setup.exe` | Windows 10 y 11 |
| `ShareDesktop-X.Y.Z-ubuntu-amd64.deb` | Ubuntu 24.04 o posterior |
| `ShareDesktop-X.Y.Z-arch-x86_64.pkg.tar.zst` y su `PKGBUILD` | Arch |
| `ShareDesktop-X.Y.Z.apk` | Android 13 y 16, un solo archivo para ambos |
| `SHA256SUMS` | Comprobar las descargas |

- Las versiones con guion (`v0.1.0-alpha.1`) se marcan como preliminares.
- Un fallo en cualquier sistema impide publicar la versión.
- El `.deb` se compila en la versión de Ubuntu más antigua que se admite, la 24.04, y se prueba en 24.04 y 26.04.
- Un paquete sin probar en un equipo real se anuncia como experimental.

## Orden de trabajo

| Tarea | Resultado | Versión |
|---|---|---|
| 003 | Captura en Windows | |
| 004 | Red local con TLS y emparejamiento | |
| 005a | Codificación por GPU en Windows | |
| 005b | Núcleo de la aplicación: configuración, temas y control | |
| 005c | Interfaz gráfica con el diseño aprobado y video suavizado | |
| 006 | Releases e instaladores de Windows, Ubuntu y Arch | `v0.1.0` |
| 007 | Compartir desde Ubuntu con GNOME: copiar o añadir una pantalla | `v0.2.0` |
| 008 | Monitor virtual en Windows | |
| 009 | Pantalla de acomodo, en Windows y en GNOME | `v0.3.0` |
| 010 | Anfitrión en Arch con Wayfire, con acomodo | `v0.4.0` |
| 011 | Receptor Android y APK | `v0.5.0` |
| Después | Comodidad y "Más adelante", una función por tarea | |

Entre 003 y 010 el trait de captura y el de monitor virtual deben servir para los dos sistemas. No se aceptan tipos de Windows en `host`, `protocol` ni `video`.

## Obstáculos para distribuir

### Licencia del proyecto

Decidida: MIT, en el archivo `LICENSE`. Los instaladores deben incluir también los avisos de licencia de las dependencias; se resuelve en la tarea 006.

### Patentes de H.264

Cisco cubre las regalías solo de los binarios de OpenH264 que distribuye Cisco, no de los compilados por nosotros. Opciones antes de publicar instaladores:

1. Descargar el binario de Cisco en el equipo del usuario y cargarlo (el crate `openh264` tiene la función `libloading`), respetando sus condiciones.
2. Usar los códecs del sistema o de la GPU: Media Foundation en Windows, VA-API en Linux y `MediaCodec` en Android.

El host en Windows ya usa la segunda opción cuando hay GPU (tarea 005a). OpenH264 sigue como alternativa y como decodificador del receptor, así que el problema no desaparece.

**Decidido por el usuario**: la opción 1, en una tarea propia y antes de publicar, conservando la GPU en Windows. Las opciones comparadas están en `docs/tareas/006-plan.md`.

Compilar en casa para desarrollar puede seguir igual.

### Firma en Windows

Sin firma, Windows muestra un aviso al instalar. El monitor virtual necesita además un controlador firmado: se usará [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver) (MIT, firmado) hasta resolver la firma del propio.

### Android

Google está ampliando la verificación de desarrolladores a las apps instaladas fuera de su tienda, con extensión mundial prevista para 2027. Instalar por ADB queda exento y hay una cuenta gratuita de distribución limitada, hasta 20 dispositivos. Ver la [guía oficial](https://developer.android.com/developer-verification/guides).

### Llaves de firma

La llave de la APK no va en el repositorio. Si se pierde, los usuarios no pueden actualizar sin desinstalar. Se guarda como secreto de GitHub y con copia aparte.
