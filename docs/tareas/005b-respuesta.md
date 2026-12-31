# 005b - Respuesta

## Revisión, ronda 1

**Aprobada. Falta unirla con la 005a antes de integrar.** Revisada leyendo el código; no se ejecutó.

Bien resueltos: el archivo de configuración con copia antes de migrar, el código que no aparece en registros, y que host y receptor terminen si desaparece quien los controla. El estado «pendiente» y los eventos nuevos se aceptan.

### Obligatorio al unirla con la 005a

1. **Mensajes por `Reporter`.** La 005a usa `println!` y `eprintln!` en `stream.rs` y `encoder.rs`. Con `--control`, el primero rompe el canal de líneas JSON y el segundo se pierde. Deben pasar por `Reporter`.
2. **Mbps al cambiar a OpenH264.** `software()` ignora `settings.bitrate`: si la GPU falla, se perdería la velocidad elegida. Debe usar `with_bitrate`.
3. **GPU que ya falló.** Al cambiar la calidad se crea otro codificador. Si la GPU falló en esa sesión, seguir con el procesador en vez de volver a intentarlo en cada cambio.
4. **Cuadros clave.** Se queda el intervalo de la 005a, 3600, también al cambiar la calidad.

Con una prueba para los puntos 1, 2 y 3, usando la GPU falsa.

### Al integrar

Primero la 005a. Después, en esta rama, `git merge -s ours 878dd0d`, como explica `005a-respuesta.md`, y luego `git merge origin/main` con los conflictos reales, que son los de la 005a. Base del PR: `main`.

## Sobre la 005c

La lectura no encontró nada que impida probarla: la página solo tiene tres órdenes, no usa Internet y muestra los textos de otros equipos como texto. **No se integra hasta que el usuario la vea.**

- Al unirla con la 005b: la GPU deja de estar «pendiente». Pasa a ser una opción de Imagen, activada al inicio: activada es `auto`, desactivada es `cpu`. Se aplica al empezar a compartir, y la nota lo dice.
- Mostrar en Estado qué codificador se usa.
- Impedir abrir la aplicación dos veces con los mismos datos: la segunda avisa y se cierra. Si exige una dependencia nueva, decir cuál y su licencia en el Informe.
