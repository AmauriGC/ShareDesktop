# 005b - Núcleo de la aplicación

- Estado: pendiente
- Rama: `feat/nucleo-app`
- Depende de: 004 parte B integrada. No depende de la 005a

## Objetivo

Tener lista y probada la parte de la aplicación que no se ve: configuración, temas, funciones en prueba y control del host y del receptor. La interfaz (005c) se construirá encima.

Leer antes `docs/APLICACION.md`, sobre todo "Crecer sin romper", y `docs/diseno/`.

## Alcance

### `crates/settings`

- Archivo TOML con `version` en la carpeta de configuración de cada sistema. Nunca contiene claves ni códigos.
- Opciones de la primera versión: calidad (Rápida, Equilibrada, Nítida, Personalizada), Mbps, frecuencia, resolución, pantalla completa al conectar, y sus cambios por equipo conocido.
- Migraciones paso a paso, con copia previa. Un archivo dañado se aparta y se empieza con los valores por defecto, avisando.
- Se conservan las claves desconocidas. Si es de una versión más nueva, no se sobrescribe.
- Escritura que no deja medio archivo.

### Temas

- Los siete del prototipo, con `mono` como inicial, y todas las opciones de `LOOK`.
- Un tema del usuario guarda solo sus diferencias con la base.
- Exportar, importar y validar: es solo datos, sin rutas ni direcciones.
- Color del texto calculado y aviso de contraste, como en el prototipo.

### Módulos y funciones en prueba

- Un registro único con nombre, estado (normal o en prueba) y sistemas donde existe. Lo que está en prueba empieza apagado.

### Control de los programas

- `--control` en host y receptor: eventos por la salida estándar y órdenes por la entrada, una línea JSON cada una, con versión.
- Eventos: listo, código de emparejamiento, emparejado, conectado, estado cada segundo, aviso, error y fin. Órdenes: parar y cambiar calidad.
- La interfaz los ejecutará como procesos aparte: un fallo del video no cierra la aplicación, y no se mezclan los bucles de ventana.
- Si quien controla desaparece, el programa termina. **No debe quedar una pantalla compartida sin nadie que la controle.**
- Un tipo en Rust para lanzarlos y hablar con ellos, sin interfaz, probado con los programas reales.

## Fuera de alcance

Cualquier ventana o interfaz, instaladores, monitor virtual, inicio con el sistema y búsqueda de equipos.

## Consideraciones

- El código de emparejamiento solo sale por ese canal cuando se usa `--control`, nunca a un registro.
- Resolución y frecuencia: lo que aún no se pueda aplicar en marcha se dice en el evento de respuesta, no se finge.
- Cambiar los Mbps sin desconectar, si el codificador lo permite; si no, reiniciar solo el video.
- Dejar en las pruebas un archivo de configuración de ejemplo de la versión 1, para comprobar siempre que se sigue abriendo.
- Pocas dependencias, y su licencia en el plan.

## Criterios de aceptación

- [ ] Pruebas de migración, archivo dañado, versión más nueva, claves desconocidas y corte al escribir.
- [ ] Tema antiguo con una opción nueva: usa el valor de la base.
- [ ] Temas importados con datos absurdos se rechazan sin fallar.
- [ ] Con `--control` se empareja, conecta, cambia la calidad y para, en `127.0.0.1` y con los programas reales.
- [ ] Al morir quien controla, host y receptor terminan en pocos segundos.
- [ ] La consola sigue funcionando igual sin `--control`.
- [ ] fmt, clippy y test sin errores en Windows y en el CI de Linux.

## Informe

_Lo completa el implementador: qué se hizo, cambios, complicaciones, verificaciones y dudas._
