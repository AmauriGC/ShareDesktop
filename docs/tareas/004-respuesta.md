# 004 - Respuesta

## Plan, ronda 1

Aprobado con los ajustes de abajo. No hace falta otra ronda. Dos PR: sí.

### Dudas

1. **Clave privada en Windows**: de acuerdo. Permisos heredados y DPAPI anotado para más adelante, en Riesgos.
2. **Cuadros en vuelo**: de acuerdo, 6 cuadros o 150 ms para empezar. Medir también con 3 y 4: a 60 por segundo, 6 cuadros ya son 100 ms.
3. **Emparejar y compartir**: de acuerdo, nunca a la vez.
4. **PR A antes que B**: de acuerdo. No se publica ninguna versión hasta tener B.

### Ajustes al protocolo, para el PR A

**Confirmar todo cuadro procesado, no solo los mostrados.** Con `FrameShown` tal como está, el video puede quedar parado para siempre:

- Tras un error, el receptor ignora los cuadros hasta el próximo clave. Ninguno se muestra, se llega a 6 en vuelo y el host deja de codificar, también el cuadro clave que se le pide.
- Minimizada, la ventana no dibuja y tampoco confirma.

Se propone `FrameDone { sequence, shown, receiver_us }`: confirma hasta ese cuadro, tanto si se mostró como si se reemplazó, se ignoró o la ventana está minimizada. Solo los que llevan `shown` cuentan para medir el retraso. Además, para el PR B:

- Un `RequestKeyframe` permite enviar ese cuadro clave aunque se haya llegado al límite.
- **El cuadro negro por bloqueo también se salta el límite.** La privacidad no espera a la red.
- Pruebas: error de decodificación con el límite lleno, ventana minimizada y bloqueo con el límite lleno.

### Ajustes de seguridad y red

- **IPv4 privada por defecto con `--red`.** Al menos una de las laptops tiene también direcciones IPv6 públicas. Una IPv6 solo se usa si el usuario la indica y es local (`fe80::/10` o `fc00::/7`). El rango `100.64.0.0/10` se trata como no privado.
- **TLS con dos hilos**: al leer, `rustls` puede dejar datos por enviar (por ejemplo, una renovación de claves o una alerta). Comprobar que alguien los envía aunque no haya video.
- **Red pública en Windows**: Windows suele marcar los Wi-Fi nuevos como públicos. Si se puede consultar sin permisos especiales, avisar al usar `--red`; si no, explicarlo en el mensaje.
- Los registros y los documentos del repositorio no llevan direcciones, huellas completas ni nombres de red del usuario.

### Datos de la laptop Ubuntu

El usuario probó `main` en Ubuntu con GNOME en Wayland: patrón a 1920x1080, host y receptor en esa laptop, unos 19 s. El CI nunca había abierto la ventana en Linux.

| Etapa | p50 | p99 |
|---|---|---|
| Codificar (host) | 5,5 ms | 11,7 ms |
| Decodificar | 2,3 ms | 5,8 ms |
| Convertir | 4,3 ms | 7,1 ms |
| Total | 13,7 ms | 30,9 ms |

- 60 cuadros por segundo, 0 saltos, 0 errores y 22 reemplazados de 1166. Dos picos aislados de unos 125 y 141 ms, sin explicación todavía.
- La ventana quedó en 1920x1013, así que se midió con escalado.
- El patrón es un caso fácil; falta medir contenido real.
- Las dos laptops están en Wi-Fi de 5 GHz y en el mismo canal. La de Windows tiene un enlace de 433 Mbps.

### Red comprobada por el usuario

- La laptop Windows llega a la de Ubuntu: 4 de 4 respuestas, de 2 a 12 ms, media de 5 ms. La red no aísla a los equipos.
- Windows tiene el Wi-Fi marcado como red privada.
- **Windows tiene además Tailscale**, una VPN con otra interfaz también "privada". `--red` debe elegir la dirección del Wi-Fi y mostrar cuál eligió. Agregar una prueba de la elección con varias interfaces. Usar Tailscale queda fuera de esta tarea.

### Permisos

Se puede programar y probar todo en `127.0.0.1`. El usuario es quien ejecuta `--red` y acepta el cortafuegos.

Plan 1: aprobado

## Revisión de la parte A, ronda 1

Revisada por lectura completa de `security`, TLS, emparejamiento, conexiones, elección de red y límites. El planificador no ejecutó las pruebas. No es una auditoría de seguridad.

- La identidad se demuestra en el saludo TLS y se compara con los equipos conocidos **antes** de leer ningún mensaje. El permiso también se comprueba ahí.
- El intento se gasta antes de responder, el receptor confirma primero y la confirmación incluye las dos huellas y el canal. Un intermediario no puede reutilizar mensajes.
- `--red` escucha en una sola dirección privada y rechaza las públicas, tanto al escuchar como al aceptar.
- Los límites se comprueban antes de reservar memoria y dependen de quién recibe.
- Exigir Wi-Fi o cable **con** puerta de enlace fue un acierto: la opción sencilla habría elegido Tailscale.
- No se encontró nada que impida la prueba entre los dos equipos.

### Decisiones

1. **`ring` por `aws-lc-rs`**: sí, en un PR propio **después** de integrar la parte A y antes de la B. El proveedor actual está marcado como obsoleto y conviene cambiarlo antes de publicar `v0.1.0`. Condiciones: compila en la laptop Ubuntu y en el CI sin instalar nada más, una identidad y unos equipos ya guardados siguen sirviendo sin emparejar de nuevo, y se quita el aviso silenciado.
2. **`workflow_dispatch`** en el CI: sí, en ese mismo PR.
3. **Olvidar un equipo conectado**: en la parte B, el host debe cortar la sesión en pocos segundos. Quien olvida un equipo espera que deje de ver la pantalla.

### Falta para integrar la parte A

- La prueba del usuario entre las dos laptops.
- `cargo test --locked` en Ubuntu y el CI en verde.

Revisión A1: aprobada para probar con `--red`

## Prueba del usuario entre las dos laptops

Windows como host y Ubuntu (GNOME, Wayland) como receptor, por Wi-Fi de 5 GHz, 1920x1200.

- Emparejar con código: funcionó a la primera. La segunda conexión no pidió código.
- El escritorio de Windows se vio en Ubuntu, con una página, terminales y un video de YouTube. El usuario dice que va fluido.
- Primera sesión, 166 s: 5124 cuadros, 0 saltos, 0 errores, 28 reemplazados y 1,3 Mbps de media. En el video, de 50 a 61 cuadros por segundo y normalmente entre 1 y 4 Mbps.

| En el receptor | p50 | p99 | Máximo |
|---|---|---|---|
| Decodificar | 3,1 ms | 9,9 ms | 24,0 ms |
| Convertir | 5,5 ms | 7,2 ms | 10,8 ms |
| Total en el receptor | 8,9 ms | 16,7 ms | 31,1 ms |

- Segunda sesión: 72 s casi sin cambios en la pantalla y la conexión siguió viva. Terminó con "el otro equipo no respondió a tiempo"; se supone que fue al apagar el Wi-Fi, pero el usuario no lo dijo.
- `cargo test --locked` en Ubuntu: lo pegado incluye las 32 pruebas de `host` superadas y ningún fallo, pero se corta antes de terminar `protocol`. El CI dará el resultado completo.
- El corte de red se notó en los dos lados con el mismo mensaje: "el otro equipo no respondió a tiempo".

Resumen del host, primera sesión:

| Etapa | p50 | p99 | Máximo |
|---|---|---|---|
| Capturar | 2,3 ms | 7,6 ms | 22,1 ms |
| Convertir | 2,0 ms | 5,0 ms | 7,4 ms |
| Codificar | 9,4 ms | 22,0 ms | 96,0 ms |
| Enviar | 0,1 ms | 0,3 ms | 36,7 ms |
| **Total, con el viaje de vuelta** | **34,8 ms** | **95,7 ms** | **208,0 ms** |

- 532 cuadros omitidos (9 % de lo previsto) y 586 repetidos.
- La mediana cumple el objetivo de menos de 80 ms por Wi-Fi. El 1 % peor no: es el trabajo de la parte B.
- Las medianas de captura, conversión, codificación y receptor suman unos 23 ms. Los otros 12, aproximadamente, son la red de ida y vuelta y las esperas.
- **Codificar tarda más que en la 003** (3,4 ms de mediana con animación y 8,3 con texto, en 25 s). Con este uso mixto, el 1 % peor pasa de los 16,7 ms de un turno y explica parte de lo omitido. En la parte B, separar cuánto se omite por codificar y cuánto por la red. Con ese dato se decide si la GPU va antes que la aplicación gráfica.

### Observado, para después

- **Texto dentado al reducir la imagen**: a 1468x918 el texto se lee mal por usar el píxel más cercano. Es lo que más se nota. Va en la tarea 005, con dibujo por GPU y filtrado; medir también lo que ahorra en "convertir".
- **Avisos de OpenH264 en la consola**: cinco por sesión, y asustan al usuario. Silenciarlos en la parte B y dejarlos solo en un modo de diagnóstico.
- Uno de esos avisos dice que el modo pantalla **activa por su cuenta la detección de cambio de escena**, que se había desactivado para evitar cuadros clave imprevistos. Comprobar en la parte B si aparecen y cuánto pesan por Wi-Fi.
- Las barras negras laterales con `F11` son correctas: una pantalla es 16:10 y la otra 16:9.

Revisión A2: aprobada para integrar con el CI en verde

## Revisión del cambio a `aws-lc-rs`

Aprobado por lectura. Es el mínimo necesario, quita el aviso silenciado, tiene una prueba con una clave guardada en el formato anterior y el CI está en verde en Windows y Linux. Se integra cuando el usuario confirme que en Ubuntu compila sin instalar nada y que se conecta sin repetir el emparejamiento.

## Alcance final de la parte B

Lo del plan, más lo decidido después de la prueba:

- Límite de cuadros en vuelo, con las tres excepciones ya acordadas: cuadro clave pedido, negro por bloqueo y confirmación de todo cuadro procesado.
- Probar 3, 4 y 6 cuadros en vuelo.
- Separar en el resumen lo omitido **por codificar** y **por la red**.
- Olvidar un equipo corta su sesión en pocos segundos.
- Avisos de OpenH264 solo en un modo de diagnóstico.
- Comprobar si el modo pantalla inserta cuadros clave por su cuenta y cuánto pesan.
- Recomendar con datos si la codificación por GPU debe ir antes que la aplicación gráfica.

## Revisión de la parte B, ronda 1

Revisada por lectura del control del retraso, los cortes, el códec y el Informe. El planificador no ejecutó las pruebas.

- El límite no puede dejar parado el video: el cuadro clave y el negro lo saltan, y todo cuadro procesado se confirma.
- Mientras espera a la red se sigue vigilando la pantalla, así que un bloqueo no queda oculto por un Wi-Fi lento. Buen detalle.
- La prueba de red lenta demuestra lo que importa: con límite, 292 ms como máximo; sin él, 3877 ms.
- No hay cambios obligatorios.

### Decisiones

1. **`unsafe` en `crates/video`**: el usuario lo autorizó, solo para esa llamada que silencia los avisos de OpenH264, con `// SAFETY:`. Anotar la excepción en `CLAUDE.md`.
2. **Integrar antes de medir en el Wi-Fi**: sí. Es mejor que lo que hay en `main`, y el valor de 6 se ajusta después con `--en-vuelo`. La 004 sigue "en revisión" hasta tener las mediciones, que hará el usuario.
3. **GPU antes que la interfaz**: sí. En el equipo del usuario casi todo lo omitido es por codificar. Ver la tarea 005a.
4. **Cuadros clave periódicos**: espaciarlos es buena idea. Va en la 005a, porque afecta a los dos codificadores.

Revisión B1: aprobada para integrar con el CI en verde
