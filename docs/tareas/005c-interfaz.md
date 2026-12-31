# 005c - Interfaz gráfica

- Estado: pendiente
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

- [ ] La aplicación abre en Windows con el tema Mono y sin terminal.
- [ ] Emparejar, compartir, ver y detener funcionan desde la interfaz, en `127.0.0.1`.
- [ ] Todas las opciones de Apariencia se aplican al momento y se conservan al cerrar.
- [ ] Lo que no existe todavía aparece desactivado, con su motivo.
- [ ] Cerrar o matar la aplicación no deja ningún programa compartiendo.
- [ ] Un nombre de equipo o un tema con HTML dentro se muestra como texto.
- [ ] El texto reducido en la ventana de video se ve suavizado, con su coste medido.
- [ ] Se puede usar entera con teclado.
- [ ] Compila en Windows y en el CI de Linux; fmt, clippy y test sin errores.
- [ ] El usuario la vio y le gusta.
- [ ] El usuario la usó entre sus dos laptops.

## Informe

_Lo completa el implementador: qué se hizo, qué opciones quedaron desactivadas, cambios, complicaciones, verificaciones, cómo abrirla y dudas._
