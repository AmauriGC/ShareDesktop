# 005a - Respuesta

## Revisión, ronda 1

**Aprobada para integrar**, con el CI en verde. Revisada leyendo el código; no se ejecutó.

- El hilo propio con plazo, la comprobación de que cada resultado es del cuadro enviado y el cambio a OpenH264 con la misma imagen resuelven bien los fallos de la GPU.
- `auto` como opción inicial: de acuerdo. La GPU no comprime más rápido con el equipo libre, pero gasta mucho menos procesador y da más nitidez.
- El QP mínimo de 26 y capturar sin pasar por la CPU quedan como ideas. No hacerlas ahora.

Quedan pendientes, sin impedir la integración: verla en la otra laptop y medir con la pantalla real, `cpu` frente a `gpu`.

En el Informe, corregir la nota sobre el PR 7: ya está integrado.

## Al integrar

La rama sale de `feat/control-retraso`, que entró en `main` con squash. Por eso Git marca conflictos que no son reales: `f902704` y `878dd0d` tienen exactamente el mismo contenido.

1. Comprobar que `git diff f902704 878dd0d` no muestra nada.
2. En la rama: `git merge -s ours 878dd0d`. Usar ese commit y no `origin/main`, por si `main` avanzó.
3. Cambiar la base del PR a `main`.
