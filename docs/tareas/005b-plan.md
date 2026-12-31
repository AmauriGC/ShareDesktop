# 005b - Plan

## Ronda 1

El usuario pidió seguir este plan sin esperar respuesta, porque respeta la tarea. La 004 parte B está en revisión y sin integrar, así que la rama sale de `feat/control-retraso`.

### Dependencias

Una nueva: `toml` (MIT o Apache-2.0), con la opción que conserva el orden de las claves. Trae `toml_parser`, `toml_writer`, `toml_datetime`, `serde_spanned`, `winnow` e `indexmap`, todos MIT o Apache-2.0, y varios ya estaban en el proyecto. Los eventos usan `serde_json`, que ya se usa.

### `crates/settings`

- `Settings`: imagen, pantalla completa, tema, funciones y cambios por equipo, este último por su huella.
- `SettingsFile`: abre, migra y guarda. Conserva la tabla que leyó y escribe encima, así no se pierde lo desconocido. Un valor suelto que no vale se avisa y se sustituye; el resto se respeta.
- `Theme` (base y diferencias), `Look` (el tema completo, con el color del texto y el contraste) y `Palette`.
- `FEATURES`: el registro único. Además de normal y en prueba admite "pendiente", con su motivo, para lo que la interfaz mostrará desactivado.
- Carpetas: `%APPDATA%\ShareDesktop` y `~/.config/sharedesktop`. Las claves siguen aparte, donde ya estaban.

### `crates/control`

- `Event` y `Command`, una línea JSON cada uno, con `"v":1`. El código va en un tipo que no se puede imprimir al depurar.
- `Reporter`: decide si un mensaje va a la terminal como texto o a quien controla como evento.
- `Controls`: órdenes recibidas. Si la entrada se cierra equivale a parar, y si a los 3 segundos el programa sigue vivo, se corta.
- `Launch` y `Program`: lanzan el host o el receptor y hablan con ellos. Al soltar `Program`, termina.

### Host y receptor

- `--control` en los dos. Además, `--mbps` y `--hz` en el host y `--pantalla-completa` en el receptor, porque la interfaz los necesita al empezar.
- Mbps y frecuencia se cambian en marcha creando otro codificador: su primer cuadro es clave y del mismo tamaño, así que el receptor no nota el cambio ni se desconecta. Cambiar los Mbps del que ya existe exigiría otro `unsafe`, que no está autorizado.
- La resolución no se puede cambiar en marcha: la respuesta lo dice.
- El receptor responde que la calidad la decide el equipo que comparte.

### Pruebas

Configuración y temas, sin red. El control, con los programas reales en `127.0.0.1`, datos temporales, el patrón de prueba y sin ventana. Una de ellas mata a quien controla y comprueba que los dos terminan.

### Dudas

Ninguna que impida avanzar.
