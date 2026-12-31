# La aplicación: configuración y funciones

Estado: propuesta, 30 de diciembre de 2026. Es la lista de lo que tendrá la aplicación y en qué orden. No autoriza a implementar nada: cada parte llega con su tarea.

## Idea

Una sola aplicación gráfica para Windows y Linux. La consola sigue existiendo para pruebas. Android tendrá su propia interfaz, con las opciones de receptor.

## Pantallas de la aplicación

1. **Inicio**: "Compartir mi escritorio" o "Usar como pantalla", y los equipos conocidos.
2. **Conectar**: equipos encontrados en la red, código de emparejamiento y conexión por USB.
3. **Pantallas**: dibujo de los monitores que se arrastran para acomodarlos.
4. **Imagen**: resolución, frecuencia y calidad de cada pantalla.
5. **Ajustes**: inicio automático, atajos, equipos de confianza, idioma y red.
6. **Estado**: retraso, cuadros por segundo, Mbps y errores.

## Funciones

### Básicas (primera versión)

| Función | Opciones |
|---|---|
| Resolución | Automática (la del receptor) o de una lista |
| Frecuencia | 30 o 60 Hz; más cuando esté medido y el receptor lo admita |
| Calidad | Rápida, Equilibrada, Nítida o Personalizada (Mbps) |
| Pantalla completa | Al conectar, y con `F11` |
| Equipos conocidos | Recordar la configuración de cada uno |
| Estado | Retraso, cuadros por segundo y Mbps |

### Con el monitor virtual

| Función | Opciones |
|---|---|
| Modo | Extender, duplicar o usar solo la otra pantalla |
| Posición | Arrastrar: izquierda, derecha, arriba, abajo o con desplazamiento |
| Pantalla principal | Elegir cuál |
| Escala | 100 a 200 % |
| Orientación | Horizontal o vertical |
| Varias pantallas | Más de un receptor a la vez |
| Al desconectar | Quitar el monitor y devolver las ventanas, o conservarlo unos segundos |

### Comodidad

- Icono en la bandeja, inicio con el sistema y reconexión automática.
- Atajos de teclado configurables.
- Perfiles: por ejemplo Trabajo, Video y Ahorro de batería.
- Calidad adaptable cuando la red empeora.
- Bajar el consumo con batería.
- Español e inglés.

### Más adelante

- Usar el ratón, el teclado o el toque del receptor.
- Portapapeles y archivos compartidos.
- Audio.
- Brillo y color por pantalla, HDR.
- Actualización desde la aplicación.

## Cómo se construye

- **Un núcleo, varias caras**: la consola y la interfaz usan las mismas funciones. La interfaz no contiene lógica de video ni de red.
- **Configuración en un archivo** (TOML) en la carpeta estándar de cada sistema, con número de versión y valores validados. Un archivo dañado no impide abrir la aplicación: se conserva una copia y se usan los valores por defecto.
- **Claves de emparejamiento aparte**, en el almacén seguro del sistema, nunca en ese archivo.
- **Cambios en marcha**: calidad y frecuencia se aplican sin desconectar. Resolución y orientación reinician el video, no la conexión. Hará falta un mensaje nuevo en el protocolo.
- **El sistema manda en el acomodo**: el monitor virtual es uno más para Windows o Linux y también se acomoda desde sus ajustes. La aplicación lee y cambia ese acomodo; no guarda uno distinto. Si el usuario lo cambia fuera, la aplicación lo refleja.
- **Red de seguridad**: todo cambio de acomodo o de pantalla principal se deshace solo a los 15 segundos si el usuario no lo confirma, para que nadie se quede sin imagen.
- **Capacidades**: cada sistema informa de lo que permite y la interfaz desactiva lo demás, con una explicación.

| Acomodo | Vía prevista, por comprobar |
|---|---|
| Windows | `SetDisplayConfig` |
| GNOME | Servicio D-Bus `org.gnome.Mutter.DisplayConfig` |
| Wayfire | Protocolo `wlr-output-management` |

## Apariencia personalizable

El prototipo aprobado está en [`docs/diseno/`](diseno/README.md). Es la guía de aspecto y opciones.

| Grupo | Opciones |
|---|---|
| Tema | **Mono, el inicial**: blanco, negro y grises, profesional y minimalista. También Mono noche, Grafito, Claro, Bosque, Ciruela, Alto contraste y los del usuario; opción de seguir al sistema |
| Color | Principal y, más adelante, cada color del tema |
| Fondo | Color, imagen incluida o imagen propia |
| Transparencia | De los paneles, con desenfoque |
| Texto | Letra y tamaño |
| Forma | Espaciado y esquinas |
| Menú lateral | Abierto, compacto (solo iconos) o abrir al pasar el ratón; a la izquierda o a la derecha |
| Animaciones | Ninguna, Suaves o Vivas |
| Compartir | Exportar e importar temas como archivo |

- **Nada de colores ni medidas sueltos en las pantallas.** Todo sale del tema por su nombre (`color.principal`, `forma.espaciado`). Así, una pantalla nueva respeta los temas viejos sin tocarlos.
- **Un tema guarda solo lo que cambia** respecto a su tema base. Lo que falte se toma de la base, así que una opción nueva no rompe un tema antiguo.
- **Siempre legible**: el color del texto sobre el color principal se calcula, la transparencia tiene un tope y se avisa si un color se distingue poco. Un atajo de teclado restablece la apariencia aunque no se lea nada.
- **Iconos**: un solo juego de línea, en SVG dentro de la aplicación, que toma el color del texto. Acompañan al texto y nunca lo sustituyen, salvo en el menú compacto, donde el nombre aparece al pasar el ratón o con el teclado y siempre lo leen los lectores de pantalla.
- **Animaciones**: su duración sale del tema. Si el sistema pide reducir el movimiento, se apagan aunque el tema diga otra cosa. Nunca retrasan una acción ni consumen recursos con la ventana oculta, y no compiten con el video.
- Un tema es solo datos: no ejecuta código ni carga nada de Internet. Las imágenes importadas se validan y se limitan en tamaño.
- La transparencia que deja ver el escritorio detrás de la ventana depende del sistema y queda para después. La primera versión usa paneles transparentes sobre el fondo de la aplicación.

## Crecer sin romper

### Módulos

Cada función grande (acomodo, imagen, portapapeles, audio) es un módulo con su configuración, su pantalla y sus pruebas. Se registra en un solo lugar y puede apagarse sin afectar a los demás. No se aceptan complementos de terceros por ahora: ejecutarían código ajeno con acceso a la pantalla.

### Funciones en prueba

Lo nuevo llega apagado, en "Funciones en prueba". Pasa a normal cuando se probó en Windows y Linux. Si falla al arrancar, la aplicación abre sin ella y lo avisa.

### Configuración

- El archivo lleva `version`. Al abrir uno anterior se migra paso a paso (1 a 2, 2 a 3) y se guarda antes una copia.
- Cada versión publicada deja un archivo de ejemplo en las pruebas. El CI comprueba que todos se siguen abriendo.
- Las claves desconocidas se conservan, para poder volver a la versión anterior sin perder datos.
- Si el archivo es de una versión más nueva, se abre con lo que se entienda y no se sobrescribe sin avisar.

### Protocolo entre equipos

Los equipos no se actualizarán a la vez. A partir de `v0.1.0`:

- El saludo incluye una lista de capacidades. Una función se usa solo si ambos la anuncian.
- La versión del protocolo cambia únicamente cuando no hay forma compatible de hacerlo.
- Cada versión funciona con la anterior; si no es posible, el mensaje dice qué equipo hay que actualizar.
- El CI prueba la versión actual contra la última publicada.

Esto debe quedar preparado en la tarea 004, que ya modifica el saludo.

### Versiones

- Un `CHANGELOG.md` con lo nuevo, lo corregido y lo que cambia para el usuario.
- Antes de cada versión: instalar encima de la anterior, abrir la configuración antigua y conectar con un equipo sin actualizar.

## Tecnología de la interfaz: Tauri, por confirmar en el plan de la 005c

El diseño aprobado ya está hecho con HTML y CSS, y se apoya en transparencias, desenfoque, animaciones y temas que cambian en marcha. Con Tauri se aprovecha casi tal cual, su licencia es MIT o Apache-2.0 y prepara instaladores para Windows y Linux. Con egui o Slint habría que rehacerlo.

- Sin Node ni empaquetador: HTML, CSS y JavaScript sencillos, incluidos en el programa.
- Nada se carga de Internet, tampoco las letras. Política de contenido estricta y permisos mínimos.
- El video va en su ventana nativa y en otro proceso.
- En contra: en Linux necesita WebKitGTK, que se instala con el paquete. Hay que probarlo en la laptop Ubuntu y en Wayfire.

## Orden de trabajo

Está en la [hoja de ruta](HOJA-DE-RUTA.md).
