# 006 - Respuesta

## Plan, ronda 1: aprobado con condiciones

Muy buen hallazgo el de la carpeta de las claves y el de `vcruntime140.dll`.

| Duda | Decisión |
|---|---|
| 1. Paquetes cifrados entre trabajos | Sí |
| 2. Secreto `CLAVE_PAQUETES` | Solo si el usuario lo autoriza en su mensaje |
| 3. Inno Setup | Sí |
| 4. Procedencia | Solo con etiqueta, si el usuario está de acuerdo |
| 5. H.264 | Opción A propuesta. Va en una tarea propia, antes de publicar. No implementarla aquí |

### Condiciones

1. La clave no aparece en argumentos, registros ni archivos que queden: se pasa por la entrada estándar, tanto a `gh secret set` como a `gpg`.
2. El flujo con secreto y permiso de escritura nunca se ejecuta desde un PR de otra copia del repositorio. Nada de `pull_request_target`.
3. Durante esta tarea solo se crean borradores a mano, titulados "Prueba". **No crear ninguna etiqueta**: eso lo decide el usuario. Lo que depende de la etiqueta se prueba sin publicarla y se dice en el Informe qué quedó sin probar.
4. Borrar solo los borradores creados por la propia ejecución.
5. Con `crt-static`, repetir en Windows la sesión con la GPU real y la apertura de la aplicación: cambia cómo se enlazan C y C++.
6. En los datos de prueba del flujo, carpetas temporales. Nunca las claves del equipo del usuario.

Con esto se puede implementar sin otra ronda. Dejar el PR abierto, sin integrar, hasta que el usuario instale en Windows y en Ubuntu.

## Datos del usuario para otros Informes

Anotarlos en esta misma rama:

- **005c**: usó la aplicación con ventana en las dos laptops, de Windows a Ubuntu por Wi-Fi. Conecta y se ve bien. La 005c queda completa.
- **005a**: la GPU funciona con la pantalla real y se ve en la otra laptop.
- **004**, lectura puntual de Estado con la GPU, no una medición completa: 42,0 ms de retraso, 52,6 ms los más lentos, 58 cuadros por segundo, 3,7 Mbps, 89 omitidos por el equipo y 85 por la red. Cumple el objetivo de 80 ms en ese momento. Medianas: capturar 2,9, convertir 1,9, codificar 11,4, enviar 0,1 y red 11,8 ms.
- **Observación**: el usuario nota algo menos de resolución y calidad en Ubuntu. Se está averiguando; no tocarlo en la 006.
