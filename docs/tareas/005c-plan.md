# 005c - Plan

## Ronda 1

El usuario pidió seguir este plan sin esperar respuesta, porque respeta la tarea. Antes se comprobó que Tauri compila en este Windows sin instalar nada.

### Dependencias

| Crate | Licencia | Para qué |
|---|---|---|
| `tauri` 2.13 y `tauri-build` 2.6 | MIT o Apache-2.0 | Ventana y comunicación con la página. Sin bandeja ni complementos |
| `base64` 0.22 | MIT o Apache-2.0 | Imagen de fondo. Tauri ya la trae |

En Windows usa WebView2, que ya está. En el CI de Linux se instala `libwebkit2gtk-4.1-dev`. Tauri 3 todavía es una versión preliminar y no se usa.

Letras Figtree, Atkinson Hyperlegible, Space Grotesk y JetBrains Mono: licencia SIL OFL 1.1, que permite incluirlas con su aviso. Van en `apps/desktop/ui/letras`, con sus licencias.

### `apps/desktop`

- `app.rs`: qué está en marcha, qué se pide y qué cambia. Sin ventanas: se prueba con los programas reales.
- `view.rs`: lo que la página debe mostrar, en un solo objeto. La página no decide nada.
- `photo.rs`: valida la imagen de fondo: tipo, medidas y tamaño.
- `main.rs`: la ventana. Tres órdenes en total: conectar, pedir y leer la imagen de fondo.
- `ui/`: HTML, CSS y JavaScript. Todo texto se inserta con `textContent`.
- `examples/ejemplo.rs`: prepara una copia de la página con datos inventados, para verla en un navegador.

La página no tiene ningún permiso de Tauri salvo esas tres órdenes. Política de contenido: solo archivos propios, sin nada de Internet ni estilos o código en línea.

### Cómo se usa

- **Compartir y ver son independientes**, así que en un solo equipo se puede probar todo. El host y el receptor son procesos aparte.
- Compartir ofrece las pantallas y una **imagen de prueba**, para probar la conexión sin enseñar el escritorio.
- "Mi red" o "Solo este equipo" deciden si se usa `--red`.
- La calidad se puede cambiar para todos o para un equipo concreto. El host dice quién se conectó con su huella, y la aplicación le aplica lo suyo.

### Video

- Al reducir se promedia todo lo que cae en cada píxel, y al ampliar se mezclan los vecinos. A tamaño real no cambia nada. Ya medido: de 0,1 a 1,3 ms más por cuadro.
- La ventana ocupa como mucho el 90 % del ancho y el 85 % del alto.

### Pruebas

- Lógica con los programas reales en `127.0.0.1`, con la imagen de prueba y sin ventana de video.
- Capturas de la página con Edge sin ventana y datos inventados, fuera del repositorio.
- Un recorrido en la aplicación real, pulsando sus botones, con datos temporales.

### Dudas

Ninguna que impida avanzar.
