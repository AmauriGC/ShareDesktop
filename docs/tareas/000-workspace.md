# 000 - Workspace inicial y CI

- Estado: terminada
- Rama: `build/workspace-inicial`
- Depende de: ninguna

## Objetivo

Tener una base de Rust que compile y se verifique sola en Windows y Linux.

## Alcance

- Workspace de Cargo con `crates/protocol`, `crates/transport`, `crates/video`, `apps/host` y `apps/receiver`.
- `host` y `receiver` solo muestran su nombre y versión.
- CI de GitHub Actions en Windows y Linux: fmt, clippy y test.
- En `CLAUDE.md`, una sección breve "Tareas" que indique leer `docs/tareas/README.md` antes de implementar.

## Fuera de alcance

- Red, video, captura, Android y controladores.
- Crates `platform-*`: se crean cuando tengan código.

## Consideraciones

- Nombres de paquete con prefijo `sharedesktop-` para evitar choques con crates públicos.
- Versión, edición y lints se definen una vez en el workspace y los crates los heredan.
- Lints: `unsafe_code = "deny"` y `clippy::unwrap_used` / `clippy::expect_used` en `warn`. Permitir estos dos últimos en pruebas mediante `clippy.toml`.
- Fijar Rust estable con `rust-toolchain.toml`, incluyendo `rustfmt` y `clippy`.
- `Cargo.lock` se sube al repositorio, porque hay ejecutables.
- CI con permisos `contents: read`, en push a `main` y en PR.
- Sin dependencias externas en esta tarea.

## Criterios de aceptación

- [x] `cargo fmt --check` sin diferencias.
- [x] `cargo clippy --all-targets -- -D warnings` sin avisos.
- [x] `cargo test` pasa.
- [x] `cargo run -p sharedesktop-host` y `cargo run -p sharedesktop-receiver` muestran nombre y versión.
- [x] `CLAUDE.md` menciona `docs/tareas/README.md`.
- [x] CI en verde en Windows y Linux (se comprueba después del push).

## Informe

### Qué se hizo

- Workspace con los cinco crates. Heredan versión (`0.1.0`), edición (2024) y lints. Las bibliotecas solo tienen su comentario de documentación.
- `host` y `receiver` muestran nombre y versión tomados de Cargo.
- `rust-toolchain.toml`, `clippy.toml` y `Cargo.lock`, sin dependencias externas.
- CI en `.github/workflows/ci.yml` para Windows y Linux.
- Sección "Tareas" en `CLAUDE.md`.

### Cambios respecto al plan y por qué

Ninguno en el alcance. Detalles que la tarea no fijaba:

- `publish = false`, para evitar publicar los crates por accidente.
- El CI usa `--locked` en clippy y test, para que falle si `Cargo.lock` está desactualizado.
- Tras la revisión, `rust-toolchain.toml` fija `1.101.0` en lugar de `stable`. Se repitieron fmt, clippy y test con esa versión.

### Complicaciones

El equipo no tiene Rust ni las Build Tools de Visual Studio. Se verificó con un Rust portátil en una carpeta temporal, sin instalar nada en el sistema. Usa el destino `x86_64-pc-windows-gnu`; el CI de Windows usará normalmente MSVC, que aquí no se probó en local.

### Verificaciones (comando y resultado)

En Windows 11 con Rust 1.101.0 (`windows-gnu`):

- `cargo fmt --check`: sin diferencias.
- `cargo clippy --locked --all-targets -- -D warnings`: sin avisos.
- `cargo test --locked`: termina bien, pero todavía hay 0 pruebas; solo demuestra que todo compila.
- `cargo run -p sharedesktop-host`: `sharedesktop-host 0.1.0`.
- `cargo run -p sharedesktop-receiver`: `sharedesktop-receiver 0.1.0`.
- Lints, en una copia temporal: clippy rechaza `unwrap()`, `expect()` y `unsafe` en código normal, y acepta `unwrap()` y `expect()` en pruebas.
- `rustup toolchain install` sin argumentos: usa `rust-toolchain.toml`, como necesita el CI.

En GitHub Actions, con Rust 1.101.0: [ejecución en verde](https://github.com/AmauriGC/ShareDesktop/actions/runs/52902237174) en Windows (MSVC) y Linux.

### Pendientes, dudas e ideas

- Para desarrollar en este equipo hay que instalar Rust y, para el destino MSVC, las Build Tools de C++.

## Revisión

**Resultado: aprobada, pendiente del CI.** Revisada por lectura el 30 de diciembre de 2026; el planificador no volvió a ejecutar las verificaciones.

- El código, los lints y el CI cumplen el alcance. `publish = false` y `--locked` son buenas adiciones.
- **Un cambio antes del commit**: en `rust-toolchain.toml`, usar `channel = "1.101.0"` en lugar de `"stable"`. Se desarrollará en Windows y Linux, y así todos los equipos y el CI usan la misma versión. Se actualiza a propósito, en su propio commit.
- Pasa a `terminada` cuando el CI esté en verde en Windows (MSVC) y Linux. Anotar aquí el enlace de la ejecución.
