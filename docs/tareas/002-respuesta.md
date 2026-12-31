# 002 - Respuesta

## Plan, ronda 1

Aprobado con los ajustes de abajo. No hace falta otra ronda.

### Dudas

1. **`sent_us`**: de acuerdo. Se toma justo antes de escribir en la conexión, después de codificar.
2. **NASM**: usarlo desde el principio. Se pide al usuario que lo instale; si al empezar no está, avisarle y detenerse.
   - Si no está en el `PATH`, agregarlo solo para la sesión de compilación, sin cambiar la configuración del sistema.
   - Si `openh264-sys2` ya se había compilado sin él, limpiar ese crate y recompilar.
   - Como no avisa cuando falta, comprobar que de verdad se usó y anotar cómo se comprobó. Una medición corta de codificación con y sin NASM sirve como prueba.
   - `README.md` no existe todavía: anotar NASM como requisito recomendado en `CONTRIBUTING.md`, con lo que pasa si falta.
3. **Codificación por encima de 16,7 ms**: de acuerdo, anotar el resultado y no repartir en hilos.

### Ajustes

- **Sin retraso interno**: cada cuadro codificado debe producir su imagen en esa misma llamada, sin que el codificador o el decodificador retengan cuadros. Agregar una prueba que compruebe el número de cuadro o el contenido, no solo la cantidad.
- **Tamaño de la ventana**: crearla en píxeles físicos. Con el escalado de Windows al 125 % o 150 %, una ventana en píxeles lógicos agrandaría la imagen y falsearía la prueba 1:1. Si no cabe en la pantalla, reducirla.
- **Decodificación lenta**: el hilo que lee también decodifica. Si tarda más de un turno, se acumula retraso en TCP. Anotar el total por segundo y señalar si crece durante la sesión, sobre todo a 1080p.
- **Seguridad**: el decodificador C++ puede reservar memoria según lo que diga el video antes de que comprobemos el tamaño. Anotarlo en Riesgos junto a lo previsto. En `127.0.0.1` es aceptable.

Plan 1: aprobado

## Revisión, ronda 1

Revisada por lectura del código, las pruebas y el Informe. El planificador no ejecutó nada; Linux queda por comprobar en el CI.

- Cumple la tarea y los ajustes. La suma de las medianas por etapa (2,97 ms a 720p y 7,18 ms a 1080p) concuerda con el total medido.
- La comparación con y sin NASM demuestra que se usó. Desactivar la detección de cambio de escena está justificado y probado.
- El Informe señala bien el límite principal: el patrón es un caso fácil. Falta medir contenido real.
- No hay cambios obligatorios en el código.
- **Condición para cerrar**: que el usuario confirme fluidez, colores y manejo de la ventana. Al confirmarlo, marcar esas tres casillas y anotar en el Informe lo que dijo.

### Cambio de orden

La tarea siguiente iba a ser la GPU. Con 2,5 ms de mediana para codificar 1080p no es lo urgente. Primero va la captura de la pantalla real, que además dará el contenido con el que decidir si la GPU hace falta.

Revisión 1: aprobada, con la condición anterior
