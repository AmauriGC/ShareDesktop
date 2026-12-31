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
