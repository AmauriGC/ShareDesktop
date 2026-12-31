# 005c - Respuesta

## Ronda 1: cambios de diseño pedidos por el usuario

El usuario vio la aplicación y pidió mejor acomodo, que se vea mejor con una imagen de fondo y que ningún control sea el que dibuja el navegador. **La 005c sigue abierta** hasta que vea el resultado.

`docs/diseno/interfaz-2.patch` trae los cambios de `apps/desktop/ui`, ya hechos y probados en Chrome con datos inventados. **No se probaron dentro de la aplicación.** Se parte de `a461093`.

### Qué trae

- **Acomodo**: menú y contenido ocupan la ventana; solo se desplaza el contenido. Las opciones van en tarjetas, en dos columnas si caben.
- **Imagen de fondo**: `cristal.js` mide la imagen y pone paneles oscuros o claros según ella. Baja la transparencia si el texto no llega a 4,5:1 y ajusta el color principal si no se distingue. El tema Contraste no se toca.
- **Controles propios** (`piezas.js`): lista, color, archivo, deslizador y barra de desplazamiento, con teclado.
- **Avisos** en una esquina; se van a los 8 segundos. Los errores se quedan.
- **Estado** vacío, con botones para empezar.

La medida de la imagen y su contraste se calculan en la página y no en Rust: es la única que abre la imagen. Se acepta como excepción; anotarla en `docs/ARQUITECTURA.md`.

### Lo que falta hacer

1. Aplicar el parche con `git apply docs/diseno/interfaz-2.patch`, borrarlo y no incluirlo en ningún commit.
2. En `crates/settings` y `apps/desktop`:
   - Opción nueva `fondo.tono`: `imagen` al inicio, o `tema`. En la vista, `tema.tono`. La página oculta la opción mientras no exista.
   - `MAX_TRANSPARENCY` pasa de 40 a 70, y se envía como `opciones.transparencia_maxima`. El límite de `view.rs` sigue sirviendo para el fondo de color y debe usar el mismo máximo.
   - `PICTURE_TRANSPARENCY` pasa de 15 a 45.
   - Pruebas: un tema antiguo sin `tono`, un valor no válido y un tema exportado que lo incluye.
3. Actualizar `examples/ejemplo.rs` con lo nuevo y un caso con foto generada, no descargada.
4. Repetir el recorrido en la aplicación real. Mirar en especial: abrir y soltar una imagen, la lista y el color con teclado, y que la política de contenido no bloquee nada.

### Qué comprobar

- [ ] Ningún control nativo a la vista. Son del sistema, y se aceptan, la ventana para buscar archivos y la barra de título.
- [ ] Con una imagen oscura, una clara y una con mucho detalle, el texto se lee en todas las secciones.
- [ ] Lo desplegado no se sale de la ventana y se cierra con Esc, devolviendo el foco.
- [ ] Mover la transparencia o el color va fluido con una imagen de fondo.
- [ ] A 520 píxeles de ancho no hay desplazamiento horizontal.
- [ ] El usuario lo vio y le gusta.

## Ronda 2: aprobada para integrar

El usuario la vio, la probó y le gusta. Los cambios de Rust de la ronda 1 se revisaron leyendo el código y están bien; el CI pasa en los dos sistemas. Integrar el PR 10 con squash.

Lo que quede sin comprobar entre las dos laptops se prueba con los instaladores de la 006 y no impide integrar.
