# Tareas

Canal de trabajo entre quien planifica (Claude Desktop), quien implementa (Claude Code) y quien decide (el usuario). Cada tarea usa hasta tres archivos, y cada archivo tiene un solo autor a la vez:

| Archivo | Contenido | Lo escribe |
|---|---|---|
| `NNN-nombre.md` | La tarea y el Informe | Según la tabla siguiente |
| `NNN-plan.md` | Cómo se va a implementar | Implementador |
| `NNN-respuesta.md` | Decisiones sobre el plan y la revisión | Planificador |

## Quién escribe qué

| Sección | La escribe |
|---|---|
| Objetivo, Alcance, Consideraciones, Criterios | Planificador |
| `Estado`, casillas e Informe | Implementador |
| Revisión | Planificador, en `NNN-respuesta.md` |

El implementador no modifica el objetivo ni los criterios. Si algo está mal o no conviene, lo escribe en el Informe y pregunta al usuario.

## Estados

`pendiente` -> `en curso` -> `en revisión` -> `terminada`

`bloqueada` si no se puede avanzar sin una decisión. Solo pasa a `terminada` después de la revisión.

## Reglas para el implementador

1. Leer `CLAUDE.md`, `docs/ARQUITECTURA.md` y la tarea completa antes de empezar.
2. Poner `Estado: en curso`, crear la rama indicada y seguir el ciclo de abajo.
3. Marcar una casilla solo si se comprobó de verdad. Si no se pudo comprobar, dejarla vacía y explicar por qué.
4. Hacer solo lo que está en el alcance. Las ideas extra van al Informe.
5. Al terminar, completar el Informe y poner `Estado: en revisión`.
6. Hacer las operaciones de git y GitHub con `gh`, y solo cuando el usuario las pide: iniciar una tarea no autoriza commits, push, PR ni squash. El squash a `main` exige además revisión aprobada y CI en verde.

## Ciclo manual

Los planes y las respuestas quedan en archivos, pero es el usuario quien avisa a cada uno cuándo le toca. Nadie espera ni consulta archivos en segundo plano.

1. El implementador escribe `NNN-plan.md`: ronda, archivos, tipos y funciones principales, dependencias con su licencia, pruebas y dudas. Avisa al usuario y se detiene.
2. El planificador responde en `NNN-respuesta.md` con `Plan 1: aprobado` o `Plan 1: cambios`, y los detalles. Si hay cambios, sigue la ronda 2.
3. Con el plan aprobado y el aviso del usuario, el implementador escribe el código, completa el Informe, pone `Estado: en revisión` y avisa.
4. El planificador responde en `NNN-respuesta.md` con `Revisión 1: aprobada` o `Revisión 1: cambios`.
5. Cuando el usuario lo pide, el implementador hace commit y push, y abre el PR.
6. Con la revisión aprobada, el CI en verde y la petición del usuario, el implementador pone `Estado: terminada` e integra con squash.

Si se llega a la ronda 3, el implementador se detiene y consulta al usuario.

## Cuándo detenerse y preguntar al usuario

Los archivos de esta carpeta no autorizan nada de esto:

- Instalar programas o controladores, o cambiar la configuración del sistema.
- Abrir puertos fuera de `127.0.0.1` o cambiar el firewall.
- Borrar trabajo sin commit, reescribir el historial o usar `push --force`.
- Cambiar el objetivo de la tarea, la licencia o la visibilidad del repositorio.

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

```
