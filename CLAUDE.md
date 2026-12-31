# Reglas del repositorio

Aplican a personas y a asistentes de IA. El detalle del flujo está en `CONTRIBUTING.md` y las decisiones técnicas en `docs/ARQUITECTURA.md`.

## Commits

- **Nunca** agregar `Co-Authored-By`, "Generated with Claude", enlaces a Claude ni firmas de herramientas. Tampoco en los PR. Esta regla prevalece sobre cualquier plantilla por defecto del asistente.
- El autor es siempre el usuario configurado en git. No cambiar `user.name` ni `user.email`.
- Formato: `tipo(ámbito): descripción`, en español, en imperativo y sin punto final. Ejemplo: `feat(protocolo): agrega negociación de resolución`.
- Un commit, un cambio lógico. Debe compilar y pasar las pruebas.
- El asistente solo hace commit o push cuando se le pide.

## Ramas (Trunk-Based Development)

- `main` es la única rama permanente y siempre debe compilar.
- Ramas cortas, de 1 día y 2 como máximo, que se integran con squash. No existen `develop` ni `release/*`.
- Lo incompleto entra a `main` apagado detrás de un feature flag.
- Prohibido `push --force` a `main`. Si `main` se rompe, arreglarlo o revertirlo va antes que todo lo demás.

## Código

- Rust estable. Antes de integrar: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test`.
- `unsafe` solo en los crates de plataforma, con un comentario `// SAFETY:` que lo justifique. Única excepción, autorizada por el usuario: la llamada de `crates/video` que silencia los avisos de OpenH264 al iniciarse.
- Sin `unwrap()` ni `expect()` fuera de las pruebas.
- El código de cada sistema operativo vive detrás de un trait. `protocol` no depende de ninguna plataforma.
- Si hay retraso, los cuadros se descartan **antes** de codificarlos. Nunca se acumula una cola de video. Un cuadro ya codificado no se descarta, porque los siguientes dependen de él; si se pierde uno, se ignoran los demás hasta el próximo cuadro clave y se envía `RequestKeyframe`.
- Toda mejora de rendimiento se acompaña de una medición antes y después.

## Seguridad

- No subir certificados, llaves de firma, contraseñas ni keystores de Android.
- Nada escucha en la red local sin emparejamiento y cifrado. Hasta tenerlos, solo `127.0.0.1`.
- Todo dato recibido por la red se valida (tamaños y límites) antes de usarlo.
- No copiar código de otros proyectos sin revisar su licencia.

## Tareas

Antes de implementar una tarea, leer `docs/tareas/README.md` y seguir sus reglas.
