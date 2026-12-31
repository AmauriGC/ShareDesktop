# 005b - Núcleo de la aplicación

- Estado: terminada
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

- [x] Pruebas de migración, archivo dañado, versión más nueva, claves desconocidas y corte al escribir.
- [x] Tema antiguo con una opción nueva: usa el valor de la base.
- [x] Temas importados con datos absurdos se rechazan sin fallar.
- [x] Con `--control` se empareja, conecta, cambia la calidad y para, en `127.0.0.1` y con los programas reales.
- [x] Al morir quien controla, host y receptor terminan en pocos segundos.
- [x] La consola sigue funcionando igual sin `--control`.
- [x] fmt, clippy y test sin errores en Windows y en el CI de Linux.

## Informe

En `feat/nucleo-app`, que salió de `feat/control-retraso` y ya está unida con la 004 y la 005a.

### Qué se hizo

- **`crates/settings`** (nuevo): configuración, los siete temas y el registro de funciones. Un valor suelto que no vale se avisa y se sustituye; los demás se respetan.
- **`crates/control`** (nuevo): eventos, órdenes y `Program`, el tipo que lanza al host y al receptor. Al soltarlo, terminan.
- **Host**: `--control`, `--mbps` y `--hz`. Los Mbps y la frecuencia se cambian sin desconectar.
- **Receptor**: `--control` y `--pantalla-completa`.
- Pruebas con los programas reales en `127.0.0.1`, con el patrón y sin ventana, en `apps/host/tests/control.rs` y `apps/receiver/tests/control.rs`.

### Cambios respecto al plan y por qué

- El registro admite un tercer estado, **pendiente**, con su motivo. No estaba en la tarea: sirve para que la interfaz muestre desactivado lo que aún no existe.
- Hay un evento más, `falta_codigo`, y una orden más, `codigo`: el receptor necesita que alguien escriba el código. También `desconectado`, porque el host sigue esperando al siguiente.
- La resolución se guarda en la configuración, pero **todavía no tiene efecto al compartir una pantalla real**, que va a su tamaño. Falta escalar en el host.

### Complicaciones

- Cambiar los Mbps del codificador en marcha exige `unsafe`, que solo está autorizado para los avisos. Por eso se crea otro codificador, con un cuadro clave por cada cambio.
- Una prueba descubrió que volver a los valores iniciales dejaba en el archivo las funciones activadas antes. Corregido.
- **OpenH264 no siempre respeta los Mbps**. Con ruido suave a 1280x720, al pedir 5, 20 y 60 da 5, 20 y 61 en modo cámara, y 5, 19 y 31 en modo pantalla. Con texto falso muy denso que se mueve entero, en modo pantalla pasa de 130 pida lo que se pida. Ya era así antes de esta tarea: el límite de cuadros en vuelo evita que se acumule retraso, a costa de omitir cuadros.

### Verificaciones (comando y resultado)

| Comprobación | Resultado |
|---|---|
| `cargo fmt --check` y `cargo clippy --locked --all-targets -- -D warnings` | Sin errores en Windows |
| Todas las pruebas de `cargo test --locked` | 190 pasan en Windows, ya con la 005a |
| Matar a quien controla, 3 veces | Host y receptor terminan en 0,2 s |
| Cambiar a 5 Mbps y 30 Hz con el receptor conectado | Sigue conectado, a unos 30 cuadros por segundo, sin saltos ni errores |
| Consola sin `--control`, comparada con la versión anterior: ayuda, emparejar bien y mal, y ver 3 s | Mismos textos y códigos de salida. Solo cambia la ayuda, por las opciones nuevas |
| CI | Pasa en Ubuntu y Windows |

No se usó `--red` ni se capturó la pantalla. Los datos de las pruebas son temporales.

### Unión con la 005a

| Punto de la respuesta | Cómo quedó | Prueba, con la GPU falsa |
|---|---|---|
| Mensajes por `Reporter` | `encoder.rs` y `stream.rs` ya no escriben por su cuenta. Con `--control` hay un evento nuevo, `codificador`, con el nombre, si es la GPU y por qué no lo es | `con_control_solo_salen_eventos`: lee toda la salida de un host aparte y exige JSON en cada línea |
| Mbps al cambiar a OpenH264 | Usa los pedidos | `si_la_gpu_falla_se_conservan_los_mbps` |
| GPU que ya falló | Se olvida hasta la próxima sesión, también si no llegó a arrancar | `una_gpu_que_fallo_no_se_vuelve_a_intentar`, `una_gpu_que_no_arranca_tampoco` |
| Cuadros clave | Intervalo de 3600 siempre, también al cambiar la calidad | `una_gpu_sana_recibe_los_cambios` |

### Dudas y sugerencias

- Las pruebas de control usan el puerto normal, 7420. Si hay un host abierto en el equipo, fallan.
