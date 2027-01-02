# ShareDesktop

Muestra en un equipo la pantalla de otro que está en la misma red. Las conexiones van cifradas y solo funcionan entre equipos que tú hayas emparejado. No usa Internet ni cuentas.

**Está en desarrollo**: todavía no hay ninguna versión publicada.

## Qué hace y qué no

| | Windows | Ubuntu | Arch (experimental) |
|---|---|---|---|
| Ver la pantalla de otro equipo | Sí | Sí | Sin probar en un equipo real |
| Compartir su pantalla | Sí | Sí, con GNOME en Wayland | Solo con GNOME en Wayland, sin probar |
| Añadir una pantalla nueva que se ve en el otro equipo | Todavía no | Sí, con GNOME en Wayland | Solo con GNOME en Wayland, sin probar |

Todavía no hace nada de esto:

- Añadir una pantalla nueva desde Windows: ahí, por ahora, copia la que ya tienes.
- Teclado, ratón, tacto, portapapeles o sonido del otro equipo.
- Android.
- Actualizarse solo, abrirse al iniciar el equipo o quedarse en la bandeja.

## Instalar

Los archivos están en [Releases](https://github.com/AmauriGC/ShareDesktop/releases), cuando haya una versión publicada.

### Windows 10 y 11

1. Descarga `ShareDesktop-…-windows-x64-setup.exe` y ábrelo. No pide permisos de administrador.
2. El instalador no está firmado, así que Windows puede avisar. Si lo descargaste de aquí, pulsa **Más información** y **Ejecutar de todas formas**.
3. Abre ShareDesktop desde el menú Inicio.

La primera vez que compartas en tu red, Windows preguntará por el cortafuegos. Permite el acceso en redes **privadas**.

### Ubuntu 24.04 o posterior

Descarga `ShareDesktop-…-ubuntu-amd64.deb` y, en la carpeta donde quedó:

```
sudo apt install ./ShareDesktop-*-ubuntu-amd64.deb
```

También se puede abrir el archivo con el Centro de aplicaciones. Después, ShareDesktop aparece en el menú de aplicaciones.

### Arch

Descarga `ShareDesktop-…-arch-x86_64.pkg.tar.zst` y:

```
sudo pacman -U ./ShareDesktop-*-arch-x86_64.pkg.tar.zst
```

Si no abre porque tus bibliotecas son más nuevas, usa el `PKGBUILD` con `makepkg -si`.

### Comprobar la descarga (opcional)

Compara el resultado con la línea de `SHA256SUMS`:

- Windows, en PowerShell: `Get-FileHash .\ShareDesktop-*-setup.exe`
- Linux: `sha256sum --check --ignore-missing SHA256SUMS`

## Emparejar dos equipos

Los dos deben estar en la misma red. Solo se hace una vez.

1. En el que comparte: **Inicio**, **Compartir mi escritorio**, elige la pantalla y **Mi red**, y pulsa **Empezar y emparejar otro equipo**. Aparecen una dirección y un código de 6 dígitos. En Ubuntu eliges **Copiar una pantalla** o **Pantalla nueva**, y el permiso se da en el diálogo del sistema, que sale al empezar; en un escritorio que no sea GNOME el botón es **Probar la conexión** y solo envía una imagen de prueba.
2. En el otro: **Inicio**, **Usar como pantalla**, escribe la dirección y después el código.

El código dura 2 minutos. Las siguientes veces basta con elegir el equipo en la lista. Para dejar de confiar en uno, olvídalo en esa misma lista.

Si no conecta, revisa que los dos estén en la misma red y que el cortafuegos permita ShareDesktop. Algunas redes Wi-Fi, sobre todo las de invitados, no dejan que los equipos se vean entre sí.

## Actualizar y desinstalar

Para actualizar, cierra ShareDesktop e instala la versión nueva encima. Se conservan la configuración y los emparejamientos.

- **Windows**: Configuración, Aplicaciones, ShareDesktop, Desinstalar.
- **Ubuntu**: `sudo apt remove sharedesktop`
- **Arch**: `sudo pacman -R sharedesktop`

Desinstalar **no** borra tus datos. Si también quieres borrarlos, elimina estas carpetas. Tendrás que emparejar los equipos otra vez.

| | Windows | Linux |
|---|---|---|
| Configuración | `%APPDATA%\ShareDesktop` | `~/.config/sharedesktop` |
| Claves y equipos emparejados | `%LOCALAPPDATA%\ShareDesktop` | `~/.local/share/sharedesktop` |
| Caché de la ventana | `%LOCALAPPDATA%\io.github.amaurigc.sharedesktop` | `~/.local/share/io.github.amaurigc.sharedesktop` y `~/.cache/io.github.amaurigc.sharedesktop` |

No compartas la carpeta de las claves ni la copies a otro equipo.

## Licencia

ShareDesktop es [MIT](LICENSE). Los avisos de lo que incluye están en **Ajustes**, **Licencias**.

Para compilarlo o colaborar: [CONTRIBUTING.md](CONTRIBUTING.md).
