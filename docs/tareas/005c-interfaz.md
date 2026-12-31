# 005c - Interfaz gráfica

- Estado: terminada
- Rama: `feat/interfaz`
- Depende de: 005b. Si todavía no está integrada, la rama sale de `feat/nucleo-app` y el PR apunta a ella

## Objetivo

Que ShareDesktop se use con ventanas y botones, sin terminal, con el diseño aprobado de `docs/diseno/`.

## Alcance

### Aplicación (`apps/desktop`, con Tauri)

- HTML, CSS y JavaScript sencillos, sin Node ni empaquetador, incluidos en el programa.
- Toda la lógica está en Rust, en el núcleo de la 005b. La interfaz solo muestra y pide.
- Lanza el host y el receptor como procesos aparte con `--control`.

### Secciones que funcionan de verdad

- **Inicio**: compartir mi escritorio, elegir pantalla, usar como pantalla, equipos conocidos, conectar, olvidar y detener.
- **Emparejar**: mostrar el código con su cuenta atrás en el host; dirección y código en el receptor. Mensajes claros si falla.
- **Imagen**: calidad, Mbps, frecuencia y resolución, según lo que admita el núcleo.
- **Apariencia**: todo lo del prototipo: temas, color, fondo, imagen propia, transparencia, desenfoque, letra, tamaño, espaciado, esquinas, menú, animaciones, exportar, importar y restablecer.
- **Ajustes**: los que ya se puedan cumplir y las funciones en prueba.
- **Estado**: retraso, cuadros por segundo, Mbps y errores, en vivo.

### Lo que todavía no existe

- **Pantallas** (acomodo) necesita el monitor virtual. Se muestra con el diseño, pero desactivada y con el motivo.
- Lo mismo para cualquier opción del prototipo sin función detrás. **Nada debe parecer que funciona si no lo hace.**

### Video

- Suavizar al reducir o ampliar la imagen en la ventana del receptor. Ahora el texto se ve dentado.
- La ventana de video se abre más pequeña que la pantalla, o completa si el usuario lo eligió.

## Fuera de alcance

Instaladores, bandeja, inicio con el sistema, búsqueda automática de equipos y monitor virtual.

## Consideraciones

- **Seguridad**: política de contenido estricta, sin contenido de Internet y con los permisos mínimos de Tauri. Los nombres de otros equipos y los temas importados se insertan como texto, nunca como HTML. La imagen de fondo se valida y se limita en tamaño.
- Letras del prototipo incluidas en el programa si su licencia lo permite, con su aviso. Si no, la del sistema.
- Cerrar la ventana detiene lo que se esté compartiendo. Mientras no haya bandeja, no debe quedar nada en segundo plano.
- Mientras se comparte, se ve siempre un aviso claro con el botón para detener.
- Accesible con teclado, con foco visible, y sin animaciones si el sistema lo pide.
- Si la transparencia hace ilegible algo, manda la legibilidad.
- Tauri y WebKitGTK en Linux: el CI puede instalar los paquetes que necesite para compilar. En el equipo del usuario no se instala nada.
- Si Tauri exige instalar algo en Windows, detenerse, anotarlo y no buscar un rodeo.

## Cómo comprobarla sin el usuario

- La lógica de la interfaz separada del dibujo, con pruebas.
- Capturas de **la propia interfaz con datos de ejemplo**, por ejemplo con Edge sin ventana, a varios tamaños y con todos los temas. Compararlas con el prototipo. No capturar el escritorio ni subir capturas al repositorio.
- Recorrido completo en `127.0.0.1` con los programas reales: emparejar, conectar, cambiar calidad y detener.

## Criterios de aceptación

- [x] La aplicación abre en Windows con el tema Mono y sin terminal.
- [x] Emparejar, compartir, ver y detener funcionan desde la interfaz, en `127.0.0.1`.
- [x] Todas las opciones de Apariencia se aplican al momento y se conservan al cerrar.
- [x] Lo que no existe todavía aparece desactivado, con su motivo.
- [x] Cerrar o matar la aplicación no deja ningún programa compartiendo.
- [x] Un nombre de equipo o un tema con HTML dentro se muestra como texto.
- [x] El texto reducido en la ventana de video se ve suavizado, con su coste medido.
- [x] Se puede usar entera con teclado.
- [x] Compila en Windows y en el CI de Linux; fmt, clippy y test sin errores.
- [x] El usuario la vio y le gusta.
- [x] El usuario la usó entre sus dos laptops.

## Informe

En `feat/interfaz`, ya unida con `main`, que incluye la 005a y la 005b.

### Cómo abrirla

```
cargo build --release
target\release\sharedesktop.exe
```

El host y el receptor deben estar en la misma carpeta que la aplicación. Ese comando compila los tres.

### Qué se hizo

- **`apps/desktop`**: la aplicación, con las secciones Inicio, Pantallas, Imagen, Apariencia, Ajustes y Estado. Emparejar aparece en Inicio cuando hace falta.
- Compartir ofrece las pantallas y una **imagen de prueba**, y elegir entre "Mi red" y "Solo este equipo".
- Mientras se comparte, un aviso con el botón Detener está siempre arriba, en todas las secciones.
- **Video**: la imagen se suaviza al reducir y al ampliar, y la ventana ocupa como mucho el 90 % del ancho y el 85 % del alto.
- Ctrl+Alt+0 restablece la apariencia, por si un tema deja la aplicación ilegible.

### Cambios pedidos en `005b-respuesta.md`

- **GPU**: es una opción de Imagen para todos los equipos, activada al inicio. Activada usa `auto` y desactivada, `cpu`. Se aplica al empezar a compartir, y la nota lo dice. En Linux aparece desactivada, con su motivo.
- **Estado** muestra con qué se comprime y, si no es la GPU, por qué.
- **Abrir dos veces** con los mismos datos: la segunda muestra un aviso y se cierra sola a los 8 segundos, sin tocar la configuración. No necesitó ninguna dependencia: usa un archivo bloqueado con la biblioteca estándar, que el sistema libera aunque la aplicación muera.

### Ronda 1 (`005c-respuesta.md`)

- Aplicado el rediseño: tarjetas en dos columnas, paneles claros u oscuros según la imagen, controles propios y avisos en una esquina.
- **`fondo.tono`** (`imagen` al inicio, o `tema`) se guarda y se exporta. Un tema antiguo sin él se abre igual.
- La transparencia llega a 70 %, y al elegir una imagen empieza en 45 %. El máximo está solo en `crates/settings`; la vista y la página lo leen de ahí.
- `examples/ejemplo.rs` tiene un caso con foto, dibujada por el propio ejemplo: `?tema=mono-foto&foto=oscura`, `clara` o `detalle`.
- La medida de la imagen en la página está anotada como excepción en `docs/ARQUITECTURA.md`.

Cambios sobre el parche:

- A 520 píxeles, el dibujo de las pantallas se cortaba. Ahora se reduce con la ventana.
- A 380 píxeles, los botones de Inicio y la zona de archivos se salían. Ya caben.
- Al cambiar de imagen muy rápido, una anterior podía llegar tarde y sustituir a la nueva. Ahora se ignora.

| Qué comprobar, en la aplicación real | Resultado |
|---|---|
| Controles nativos | Ninguno en las seis secciones ni en los paneles que se abren |
| Texto legible con imagen oscura, clara y muy detallada | Los siete temas, en las seis secciones, más tres con "Los del tema". Medido sobre los píxeles que quedan detrás de cada texto activo: el peor llega a 4,52:1 |
| Lista y color con teclado | Flechas, letras, Inicio/Fin, Intro, espacio, Tab y Esc |
| Lo desplegado | Cabe en la ventana en 36 casos, de 1180x820 a 380x480. Esc lo cierra y devuelve el foco |
| Fluidez con la imagen más detallada | Al arrastrar transparencia, desenfoque y color: p50 16,7 ms, p95 17,3 ms, peor cuadro 17,5 ms |
| 520 píxeles de ancho | Sin desplazamiento horizontal ni nada cortado, tampoco a 380 |
| Elegir y soltar una imagen | Funciona. Un archivo que no es imagen se explica, y soltar fuera de la zona no hace nada |
| Avisos | Se van a los 8 segundos; los errores se quedan |
| Política de contenido | No bloqueó nada |

La ventana de buscar archivos del sistema no se abrió: el archivo se entregó directamente al control.

### Qué quedó desactivado, con su motivo a la vista

- **Pantallas**: extender, solo la otra, mover, principal, orientación y escala. Necesitan el monitor virtual. Muestra las pantallas reales, sin poder moverlas.
- **Imagen**: resolución, 120 Hz y bajar la calidad si la red empeora.
- **Ajustes**: abrir al iniciar, bandeja, reconectar y ahorrar batería.
- **En prueba**: tocar, portapapeles y audio.
- "Poner en negro al bloquear" se ve siempre activo: ya funciona así y no se puede apagar.

### Cambios respecto al plan y por qué

- El evento `conectado` lleva ahora la huella del otro equipo, para aplicar la calidad de ese equipo aunque dos se llamen igual.
- El CI tiene un límite de 30 minutos en vez de 15, porque Tauri añade bastante compilación.

### Complicaciones

- Con el fondo de paisaje o una imagen, mucha transparencia impedía leer. Se limita sola según lo que haya detrás, y Apariencia avisa cuando lo hace.
- WebView2 guarda su caché en `%LOCALAPPDATA%\io.github.amaurigc.sharedesktop`, aparte de los datos de ShareDesktop.

### Coste de suavizar

Por cuadro, en un hilo y compilado con `--release`, con `cargo run --release -p sharedesktop-receiver --example comparar_escalado`:

| De | A | Antes (p50) | Ahora (p50) |
|---|---|---|---|
| 1920x1080 | 1280x720 | 2,43 ms | 2,55 ms |
| 1920x1080 | 1728x972 | 3,84 ms | 4,37 ms |
| 1920x1200 | 1632x1020 | 3,89 ms | 4,43 ms |
| 1920x1200 | 2560x1440 | 7,49 ms (p99 9,27) | 8,74 ms (p99 11,59) |

A tamaño real no se toca la imagen.

### Verificaciones (comando y resultado)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check` y `cargo clippy --locked --all-targets -- -D warnings` | Sin errores en Windows |
| Todas las pruebas de `cargo test --locked` | 204 pasan en Windows |
| Recorrido automático en la aplicación real, con dos copias, datos temporales, imagen de prueba y solo `127.0.0.1` | Emparejar, conectar, ver el estado, cambiar calidad y frecuencia, detener y volver a conectar sin código. Sin errores en la consola |
| Cerrar la ventana y matar el proceso mientras se comparte | No queda ningún programa |
| Abrir la aplicación por segunda vez, y otra después de cerrar | Avisa y se cierra; la primera sigue igual. Después se abre con normalidad |
| Teclado, en las seis secciones | Tab llega a todos los controles activos y el foco siempre se ve |
| Cambiar los temas y las opciones de Apariencia, cerrar y volver a abrir | Se aplican al momento y se conservan |
| HTML en un nombre de equipo (página de ejemplo) y en un tema importado (aplicación real) | Se muestra o se rechaza como texto |
| Capturas de la página con datos inventados, con los siete temas y a 1180 y 520 píxeles de ancho | Siguen el prototipo |
| CI | Pasa en Ubuntu y Windows |

No se usó `--red`, no se instaló nada en el equipo ni se capturó el escritorio.

### Prueba del usuario

- Probó la aplicación en Windows y le gusta.
- Conectó Windows con Ubuntu y se ve bien.
- Después usó la aplicación con ventana en las dos laptops, de Windows a Ubuntu por Wi-Fi. Conecta y se ve bien. Con esto la 005c queda completa.
- Nota algo menos de resolución y calidad en Ubuntu. Se está averiguando aparte.

### Dudas y sugerencias

- **Sin comprobar por el implementador**: compartir una pantalla real desde la interfaz, "Mi red" entre dos equipos y la ventana en Linux, que en el CI solo se compila. Lo que probó el usuario está arriba.
- En Linux compartir el escritorio todavía no existe: solo se ofrece la imagen de prueba.
- Los instaladores deberán incluir los tres programas y los avisos de las letras, que están en `apps/desktop/ui/letras`.
