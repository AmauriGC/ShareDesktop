# 005a - Plan

## Ronda 1

El usuario pidió seguir este plan sin esperar respuesta, porque respeta la tarea. Se escribió después de una prueba corta con la GPU de este equipo, que cambió dos decisiones: el perfil y el temporizador.

### Dependencias

Ninguna nueva. Solo más funciones del crate `windows`, que ya se usa (MIT o Apache-2.0).

### Archivos, tipos y funciones

**`crates/video`**

- `EncoderSettings`: tamaño, frecuencia, Mbps y cuadros entre dos cuadros clave.
- `KEYFRAME_INTERVAL` pasa de 60 a 3600 cuadros, un minuto, en los dos codificadores.

**`crates/platform-windows`**

- `encoder.rs`: `HardwareEncoder`, que implementa `Encoder`. Media Foundation corre en un hilo propio. Quien codifica espera 500 ms como máximo, y 3 s al empezar. Si el controlador se atasca, ese hilo se abandona y no se crean más hasta que termine.
- `media.rs`: las llamadas a Media Foundation, con todo su `unsafe`. Un cuadro en curso como mucho, y se comprueba que la hora del resultado es la del cuadro enviado.
- `sps.rs`: añade BT.709 a la información del video, porque Intel solo indica el rango.

**`apps/host`**

- `encoder.rs`: `VideoEncoder` usa la GPU mientras funcione. Si falla, crea OpenH264 y codifica **la misma imagen**, que sale como cuadro clave: el receptor no nota ningún salto.
- `--codificador auto|gpu|cpu`. El resumen dice cuál se usó y por qué se cambió.
- `Options::hardware` permite a las pruebas poner una GPU falsa.

### Ajustes del codificador

| Ajuste | Valor | Por qué |
|---|---|---|
| Perfil | Baseline | Con Main y High, OpenH264 retiene la imagen al decodificar |
| Control de Mbps | VBR con pico | Con CBR gasta casi 20 Mbps aunque la pantalla esté quieta |
| QP mínimo | 24 | Sin él, un cuadro clave con texto pesa cerca de 1 MB |
| Velocidad | La máxima | Tarda 1,4 ms menos; pierde de 0 a 2 dB según la escena |

### Pruebas

- Con GPU real, y saltadas con un mensaje si no hay: cada cuadro en su llamada comprobado por contenido, 1080 con recorte, cuadro clave a petición, negro e información de color.
- Con GPU falsa: no arranca, falla a mitad de sesión y no responde.
- `comparar_codificadores`: texto y animación generados en memoria. No captura la pantalla.

### Dudas

Ninguna que impida avanzar.
