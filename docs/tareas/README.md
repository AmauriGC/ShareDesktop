# Tareas

Canal de trabajo entre quien planifica (Claude Desktop), quien implementa (Claude Code) y quien decide (el usuario). Una tarea es un archivo: `NNN-nombre.md`.

## Quién escribe qué

| Sección | La escribe |
|---|---|
| Objetivo, Alcance, Consideraciones, Criterios | Planificador |
| `Estado`, casillas e Informe | Implementador |
| Revisión | Planificador |

El implementador no modifica el objetivo ni los criterios. Si algo está mal o no conviene, lo escribe en el Informe y pregunta al usuario.

## Estados

`pendiente` -> `en curso` -> `en revisión` -> `terminada`

`bloqueada` si no se puede avanzar sin una decisión. Solo pasa a `terminada` después de la revisión.

## Reglas para el implementador

1. Leer `CLAUDE.md`, `docs/ARQUITECTURA.md` y la tarea completa antes de empezar.
2. Poner `Estado: en curso` y trabajar en la rama indicada.
3. Marcar una casilla solo si se comprobó de verdad. Si no se pudo comprobar, dejarla vacía y explicar por qué.
4. Hacer solo lo que está en el alcance. Las ideas extra van al Informe.
5. Al terminar, completar el Informe, poner `Estado: en revisión` y avisar al usuario. No hacer commit ni push sin que lo pida.

## Plantilla

```
# NNN - Título

- Estado: pendiente
- Rama: tipo/nombre
- Depende de: ninguna

## Objetivo
## Alcance
## Fuera de alcance
## Consideraciones
## Criterios de aceptación
- [ ] ...

## Informe
### Qué se hizo
### Cambios respecto al plan y por qué
### Complicaciones
### Verificaciones (comando y resultado)
### Pendientes, dudas e ideas

## Revisión
```
