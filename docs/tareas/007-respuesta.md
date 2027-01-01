# 007 - Respuesta

## Plan, ronda 1: aprobado con condiciones

Excelente lo del cursor: explica el informe de Ubuntu 26.04 y evita el rodeo.

| Duda | Decisión |
|---|---|
| 1. Claude Code en la laptop Ubuntu | Sí |
| 2. Instalar lo necesario para compilar | Lo instala el usuario |
| 3. La pantalla nueva sigue si el receptor se va | Sí, hasta detener. La aplicación lo muestra siempre, con su botón |
| 4. Cursor aparte, modo 4 | Sí |

### Condiciones

1. **Bloqueo de sesión.** No deducirlo de que dejen de llegar cuadros: la captura podría seguir y enviar la pantalla de bloqueo. Detectarlo con una señal del sistema, enviar negro en cuanto llegue y no volver a enviar imagen hasta el desbloqueo. Si no se puede saber si está bloqueada, no compartir. El plan dice 1 segundo: medir cuánto tarda de verdad.
2. **Sin receptor no se guarda ninguna imagen**, como en Windows, aunque el flujo de PipeWire siga abierto.
3. El permiso se pide solo cuando el usuario pulsa Empezar. Nunca al abrir la aplicación ni al conectarse alguien.
4. El token de permiso no aparece en registros, mensajes ni archivos del repositorio.
5. Si `pipewire` 0.10 no compila con Ubuntu 22.04, parar y preguntar, como dice el plan.
6. El cambio de traits no altera Windows. Comprobarlo con el CI; la prueba con pantalla real la hace el usuario después.
7. `ver_portal` no guarda imágenes, no usa la red y se cierra sola.

### Orden

1. Comprobar que `pipewire` compila en Ubuntu 22.04, en GitHub.
2. `ver_portal`, y **parar**: el usuario la ejecuta con el diálogo delante. Anotar el resultado de las dos formas en el plan.
3. Si sale como se espera, seguir con la parte A sin otra ronda. Dejar el PR abierto, sin integrar, hasta que el usuario la pruebe.
4. La parte B empieza después de esa prueba.

### Trabajar en dos laptops

Solo una sesión de Claude Code trabaja a la vez. Antes de cambiar de laptop, todo queda en un commit y subido; al llegar a la otra, primero se descarga.
