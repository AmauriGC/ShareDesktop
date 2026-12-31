# Cómo trabajar en este repositorio

## Preparación (una vez por clon)

```
git config core.hooksPath .githooks
```

Esto activa el hook que rechaza coautores, firmas de herramientas y mensajes con formato incorrecto.

## Flujo diario

1. Actualiza: `git switch main` y `git pull --ff-only`.
2. Crea una rama corta: `git switch -c feat/captura-windows`.
3. Haz cambios pequeños y ejecuta las verificaciones.
4. Sube la rama, abre un PR e intégralo con **squash** el mismo día.
5. Borra la rama.

Los cambios triviales (documentación, erratas) pueden ir directo a `main`.

**Al hacer squash en GitHub**, revisa el mensaje final: GitHub puede agregar `Co-authored-by` por su cuenta y el hook local no lo ve.

## Tipos de commit

| Tipo | Uso |
|---|---|
| `feat` | Función nueva |
| `fix` | Corrección de un error |
| `perf` | Mejora de rendimiento, con medición |
| `refactor` | Cambio interno sin alterar el comportamiento |
| `test` | Pruebas |
| `docs` | Documentación |
| `build` | Dependencias o compilación |
| `ci` | Integración continua |
| `chore` | Mantenimiento |

Ámbitos sugeridos: `protocolo`, `transporte`, `video`, `windows`, `linux`, `android`, `host`, `receptor`.

## Verificaciones

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Feature flags

- Un flag por función incompleta, apagado por defecto.
- Cargo features para lo que cambia dependencias; configuración para lo que cambia comportamiento.
- El flag se elimina cuando la función queda estable.

## Versiones

Se etiquetan desde `main` con SemVer: `v0.1.0`. Una corrección urgente se hace en `main` y se publica una etiqueta nueva.
