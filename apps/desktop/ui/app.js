'use strict';

// La página muestra el estado que manda la aplicación y le pide cambios. No decide
// nada: las reglas y los límites están en Rust.

const { invoke, Channel } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

const SECCIONES = [['inicio', 'Inicio', 'home'], ['pantallas', 'Pantallas', 'screens'], ['imagen', 'Imagen', 'image'],
  ['apariencia', 'Apariencia', 'palette'], ['ajustes', 'Ajustes', 'sliders'], ['estado', 'Estado', 'pulse']];
const CALIDADES = {
  rapida: ['Rápida', 'Menos retraso', 1], equilibrada: ['Equilibrada', 'Para el día a día', 2],
  nitida: ['Nítida', 'Texto y diseño', 3], personalizada: ['Personalizada', 'Tú eliges los Mbps', 0],
};
const LETRAS = { 'Atkinson Hyperlegible': 'Atkinson, fácil de leer', 'system-ui': 'La del sistema' };
/** Lo que se ve un aviso que no es un error. */
const AVISO_MS = 8000;
const FONDOS = [['color', 'Color', 'drop'], ['paisaje', 'Paisaje', 'layers'], ['foto', 'Mi imagen', 'image']];
const ICONO_FUNCION = { inicio: 'power', bandeja: 'tray', reconectar: 'link', bateria: 'battery', toque: 'touch', portapapeles: 'clip', audio: 'audio', adaptar: 'wifi', acomodo: 'screens' };
const ICONO_ETAPA = { capturar: 'image', convertir: 'palette', codificar: 'chip', enviar: 'export', red: 'wifi', decodificar: 'layers', dibujar: 'pc' };
const FOTO_MAXIMA = 2560;

/** Lo que manda la aplicación. */
let v = null;
/** Lo que solo le importa a la página. */
const ui = {
  pagina: 'inicio', panel: null, pantalla: 'prueba', red: true, direccion: '', codigo: '', olvidar: null, equipo: null, mbps: null,
  exportar: false, importar: false, texto: '', copiado: false, encima: false, errores: [], dibujada: null, foto: null, medida: null,
};

const numero = (n, decimales = 1) => n.toLocaleString('es', { minimumFractionDigits: decimales, maximumFractionDigits: decimales });
const mayuscula = (t) => t.charAt(0).toUpperCase() + t.slice(1);
const poner = (cambios) => { Object.assign(ui, cambios); pintar(); };
const estrecha = window.matchMedia('(max-width: 820px)');

/** Pide algo a la aplicación. Devuelve si se pudo. */
async function pedir(orden) {
  try {
    v = await invoke('pedir', { orden });
    ui.errores = [];
    pintar();
    return true;
  } catch (error) {
    ui.errores = [mayuscula(String(error))];
    pintar();
    return false;
  }
}

/** Mientras se mueve un control solo viaja un cambio a la vez, y siempre el último. */
const enCurso = new Map();
async function tema(clave, valor) {
  const esperaba = enCurso.has(clave);
  enCurso.set(clave, valor);
  if (esperaba) return;
  let enviado;
  do {
    enviado = enCurso.get(clave);
    await pedir({ pide: 'tema', clave, valor: enviado });
  } while (enCurso.get(clave) !== enviado);
  enCurso.delete(clave);
}

/* Piezas */

const boton = (texto, nombreIcono, onclick, datos) => h('button', { type: 'button', onclick, ...datos }, nombreIcono && icono(nombreIcono), texto);
const losa = (nombreIcono) => h('span', { clase: 'tile' }, icono(nombreIcono));
const titulo = (nombreIcono, texto) => h('h1', null, icono(nombreIcono), texto);

/** Una fila: icono, texto y su control. */
function fila(nombreIcono, texto, nota, control, para) {
  const id = nota && para ? `${para}-nota` : undefined;
  return h('div', { clase: 'row' },
    h('div', { clase: 'lb' }, losa(nombreIcono), h('div', null, para ? h('label', { for: para }, texto) : texto, nota && h('p', { id }, nota))),
    control);
}

/** Botones de los que se elige uno. */
function grupo(etiqueta, opciones, elegida, elegir, datos) {
  return h('div', { clase: 'opciones', role: 'group', 'aria-label': etiqueta }, opciones.map(([valor, texto, nombreIcono, impedido]) =>
    boton(texto, nombreIcono, () => elegir(valor), { 'aria-pressed': String(valor === elegida), disabled: impedido || (datos && datos.disabled) })));
}

function interruptor(id, marcado, onchange, impedido) {
  return h('input', { id, type: 'checkbox', role: 'switch', marcado: !!marcado, disabled: impedido, 'aria-describedby': `${id}-nota`, onchange: (e) => onchange && onchange(e.target.checked) });
}

/** Una fila con su deslizador debajo, a todo lo ancho. */
function filaDeslizador(nombreIcono, texto, valor, nota, control, id) {
  return h('div', { clase: 'row alta' },
    h('div', { clase: 'lb' }, losa(nombreIcono), h('div', null, h('label', { for: id }, texto), nota && h('p', { id: `${id}-nota` }, nota)), h('strong', { clase: 'cifra valor' }, valor)),
    control);
}

const tarjeta = (texto, ...filas) => h('section', { clase: 'tarjeta' }, texto && h('h2', null, texto), filas);
const rejilla = (...tarjetas) => h('div', { clase: 'rejilla' }, tarjetas);

/** Una función que todavía no existe se ve, pero no se puede tocar. */
function filaFuncion(f) {
  const id = `f-${f.id}`;
  const nota = f.estado === 'pendiente' ? `${f.nota}. ${f.motivo}.` : f.existe ? f.nota : `${f.nota}. No está disponible en este sistema.`;
  return fila(ICONO_FUNCION[f.id] || 'sliders', f.nombre, nota,
    interruptor(id, f.activa, (activa) => pedir({ pide: 'funcion', id: f.id, activa }), f.estado !== 'en_prueba' || !f.existe), id);
}

const funciones = (seccion) => v.funciones.filter((f) => f.seccion === seccion);
const funcion = (id) => v.funciones.find((f) => f.id === id);

/* Avisos, siempre arriba */

function avisos() {
  const lista = [];
  const c = v.compartiendo;
  if (c) {
    const conQuien = c.equipo ? ` ${c.equipo.nombre} sigue conectado y ve negro${c.nueva && c.acceso === 'bloqueada' ? '.' : ''}` : '';
    const medida = c.pantalla && `${c.pantalla.ancho} x ${c.pantalla.alto}`;
    // Una pantalla nueva sigue en el escritorio aunque nadie la vea: se dice siempre.
    const nueva = c.nueva && (c.preguntando ? 'Acepta la pantalla nueva en el diálogo del sistema. Todavía no se comparte nada'
      : c.acceso === 'bloqueada' ? `Sesión bloqueada.${conQuien}${c.pantalla ? ' La pantalla nueva vuelve al desbloquear' : conQuien ? '' : ' No se comparte nada'}`
      : c.acceso === 'preguntando' ? `El sistema pide permiso otra vez para la pantalla nueva.${conQuien}`
      : c.equipo ? `Pantalla nueva de ${medida} en ${c.equipo.nombre}`
      : c.pantalla ? `La pantalla nueva de ${medida} sigue en tu escritorio, sin nadie conectado. Se quita al detener`
      : c.codigo ? 'Esperando a emparejar. La pantalla nueva aparecerá al conectarse' : 'La pantalla nueva aparecerá cuando se conecte un equipo');
    const texto = nueva || (c.preguntando ? 'Elige la pantalla en el diálogo del sistema. Todavía no se comparte nada'
      : c.acceso === 'bloqueada' ? `Sesión bloqueada.${conQuien || ' No se comparte nada'}`
      : c.acceso === 'preguntando' ? `El sistema pide elegir la pantalla otra vez: quizá la anterior ya no está.${conQuien}`
      : c.equipo ? `Compartiendo ${c.que} con ${c.equipo.nombre}` : c.codigo ? `Esperando a emparejar para compartir ${c.que}` : `Compartiendo ${c.que}. Todavía no hay nadie conectado`);
    lista.push(h('div', { clase: 'aviso marcha', 'data-clave': 'compartir' }, icono('export'), h('span', null, h('strong', null, texto)),
      boton('Detener', 'stop', () => pedir({ pide: 'detener_compartir' }))));
  }
  const o = v.viendo;
  if (o) {
    const texto = o.equipo ? `Viendo la pantalla de ${o.equipo.nombre}` : o.emparejando ? `Emparejando con ${o.direccion}` : `Conectando con ${o.nombre || o.direccion}`;
    lista.push(h('div', { clase: 'aviso', 'data-clave': 'ver' }, icono('pc'), h('span', null, h('strong', null, texto)),
      boton('Detener', 'stop', () => pedir({ pide: 'detener_ver' }))));
  }
  return lista;
}

/* Mensajes, en una esquina */

const relojes = new Map();
/** Los avisos se van solos, salvo que se estén leyendo. Los errores se quedan. */
function programarCierre(a) {
  if (a.error || relojes.has(a.id)) return;
  const cerrar = async () => {
    if ($('mensajes').matches(':hover, :focus-within')) return relojes.set(a.id, setTimeout(cerrar, 2000));
    relojes.delete(a.id);
    try { v = await invoke('pedir', { orden: { pide: 'cerrar_aviso', id: a.id } }); pintar(); } catch { /* Ya no existe. */ }
  };
  relojes.set(a.id, setTimeout(cerrar, AVISO_MS));
}

function mensajes() {
  const lista = [];
  for (const texto of ui.errores) {
    lista.push(h('div', { clase: 'aviso error', role: 'alert', 'data-clave': 'error' }, icono('warn'), h('span', null, texto),
      boton(null, 'close', () => poner({ errores: [] }), { 'aria-label': 'Cerrar aviso' })));
  }
  for (const a of v.avisos) {
    programarCierre(a);
    lista.push(h('div', { clase: a.error ? 'aviso error' : 'aviso', role: a.error ? 'alert' : 'status', 'data-clave': `aviso-${a.id}` }, icono(a.error ? 'warn' : 'info'), h('span', null, a.texto),
      boton(null, 'close', () => pedir({ pide: 'cerrar_aviso', id: a.id }), { 'aria-label': 'Cerrar aviso' })));
  }
  return lista;
}

/* Inicio */

function inicio() {
  const abrir = (panel) => () => poner({ panel: ui.panel === panel ? null : panel });
  const compartir = [['rect', { x: 3, y: 3, width: 84, height: 54, rx: 6, class: 'lleno' }], ['path', { d: 'M29 74h32' }], ['rect', { x: 98, y: 16, width: 49, height: 41, rx: 6, 'stroke-dasharray': '8 6' }]];
  const [nombre, nota, ocupado] = v.comparte_escritorio ? ['Compartir mi escritorio', v.pantalla_nueva ? 'Copia una pantalla o añade una nueva en otro equipo' : 'Otro equipo muestra una pantalla de este', 'Ya se está compartiendo']
    : ['Probar la conexión', 'Envía una imagen de prueba. Compartir el escritorio necesita GNOME con Wayland', 'Ya se está enviando la imagen de prueba'];
  const usar = [['rect', { x: 60, y: 3, width: 87, height: 56, rx: 6 }], ['path', { d: 'M88 76h32M3 31h40M30 18l14 13-14 13' }]];
  return [
    titulo('home', '¿Qué hará este equipo?'),
    h('div', { clase: 'grandes' },
      h('button', { type: 'button', clase: 'grande go', onclick: abrir('compartir'), 'aria-expanded': String(ui.panel === 'compartir'), disabled: !!v.compartiendo },
        dibujo(150, 84, '', compartir), h('span', null, h('strong', null, nombre), h('small', null, v.compartiendo ? (v.compartiendo.preguntando ? 'Esperando tu elección' : v.compartiendo.codigo ? 'Esperando el código' : ocupado) : nota))),
      h('button', { type: 'button', clase: 'grande', onclick: abrir('ver'), 'aria-expanded': String(ui.panel === 'ver'), disabled: !!v.viendo },
        dibujo(150, 84, '', usar), h('span', null, h('strong', null, 'Usar como pantalla'), h('small', null, v.viendo ? 'Ya se está viendo otro equipo' : 'Muestra el escritorio de otro equipo')))),
    v.compartiendo && v.compartiendo.codigo && mostrarCodigo(v.compartiendo),
    v.viendo && v.viendo.falta_codigo && escribirCodigo(v.viendo),
    ui.panel === 'compartir' && !v.compartiendo && panelCompartir(),
    ui.panel === 'ver' && !v.viendo && panelVer(),
    h('h2', null, 'Equipos conocidos'),
    h('div', { clase: 'tarjeta' }, v.equipos.length ? v.equipos.map(equipo) : h('p', null, 'Todavía no hay ninguno. Se añaden al emparejarlos con un código.')),
  ];
}

function mostrarCodigo(c) {
  const { texto, segundos, intentos } = c.codigo;
  return h('section', { clase: 'caja', id: 'codigo-host', 'aria-label': 'Código para emparejar' },
    h('h2', null, 'Escribe este código en el otro equipo'),
    h('div', { clase: 'codigo' }, texto),
    h('p', null, 'En el otro equipo abre ', h('strong', null, 'Usar como pantalla'), ' y escribe la dirección ', h('span', { clase: 'dato' }, c.direccion || ''), ' y luego el código.'),
    h('p', { clase: 'cifra' }, `Vale ${Math.floor(segundos / 60)}:${String(segundos % 60).padStart(2, '0')} más y ${intentos} intentos. Mientras tanto no se comparte nada.`));
}

function escribirCodigo(o) {
  const enviar = (e) => {
    e.preventDefault();
    const codigo = ui.codigo.trim();
    ui.codigo = '';
    if (codigo) pedir({ pide: 'codigo', codigo });
  };
  return h('form', { clase: 'caja', id: 'codigo-receptor', onsubmit: enviar },
    h('label', { for: 'codigo' }, h('strong', null, `Código que muestra ${o.direccion}`)),
    h('div', { clase: 'campo' },
      h('input', { id: 'codigo', type: 'text', clase: 'cifras', inputmode: 'numeric', autocomplete: 'off', maxlength: 12, valor: ui.codigo, oninput: (e) => { ui.codigo = e.target.value; } }),
      h('button', { type: 'submit', clase: 'go' }, icono('check'), 'Emparejar')),
    h('p', null, 'Son 6 cifras. Solo se pide la primera vez.'));
}

function panelCompartir() {
  const pantallas = v.pantallas.map((p) => [p.numero, `Pantalla ${p.numero}`, 'laptop']);
  if (v.elige_sistema) pantallas.push(['elegir', 'Copiar una pantalla', 'copy']);
  if (v.pantalla_nueva) pantallas.push(['nueva', 'Pantalla nueva', 'extend']);
  pantallas.push(['prueba', 'Imagen de prueba', 'image']);
  const elegida = pantallas.some(([n]) => n === ui.pantalla) ? ui.pantalla : pantallas[0][0];
  const conocidos = v.equipos.filter((e) => e.puede_verme).length;
  const empezar = (emparejar) => () => pedir({ pide: 'compartir', pantalla: elegida === 'prueba' ? null : elegida, red: ui.red, emparejar });
  const pide = elegida === 'elegir' || elegida === 'nueva';
  const guardado = elegida === 'nueva' ? v.permiso.guardado_nueva : v.permiso.guardado;
  const notaPantalla = elegida === 'nueva' ? 'Añade a tu escritorio una pantalla más, vacía y del tamaño de la del otro equipo, que solo se ve en él. Arrastra ventanas hasta ella. Aparece al conectarse y se quita al detener.'
    : elegida === 'elegir' ? `El otro equipo muestra lo mismo que una pantalla de este. ${v.permiso.recordar && guardado ? 'Se usará la que elegiste la última vez, sin preguntar.' : 'Al empezar, el sistema te pregunta cuál, y se verá todo lo que aparezca en ella.'}`
    : !v.pantallas.length && !v.elige_sistema && !v.pantalla_nueva ? 'No se encontró ninguna pantalla. La imagen de prueba sirve para probar la conexión.'
    : elegida === 'prueba' ? 'Sirve para probar la conexión sin enseñar tu escritorio.' : 'El otro equipo verá todo lo que aparezca en ella.';
  return h('section', { clase: 'caja', id: 'panel-compartir', 'aria-label': v.comparte_escritorio ? 'Compartir' : 'Probar la conexión' },
    v.comparte_escritorio && fila('screens', 'Qué se comparte', notaPantalla, grupo('Qué se comparte', pantallas, elegida, (pantalla) => poner({ pantalla }))),
    pide && fila('lock', elegida === 'nueva' ? 'Recordar el permiso' : 'Recordar la pantalla elegida', `La próxima vez se ${elegida === 'nueva' ? 'añade' : 'comparte la misma'} sin preguntar. Al apagarlo se olvida.`,
      h('div', { clase: 'seg', estilo: { 'align-items': 'center' } },
        guardado && boton('Olvidar', 'trash', () => pedir({ pide: 'olvidar_permiso' }), { 'aria-label': 'Olvidar los permisos para compartir' }),
        interruptor('recordar', v.permiso.recordar, (activa) => pedir({ pide: 'recordar_permiso', activa }))), 'recordar'),
    fila('wifi', 'Quién puede conectarse', ui.red ? 'Los equipos emparejados que estén en tu red.' : 'Solo programas de este mismo equipo. Para hacer pruebas.',
      grupo('Quién puede conectarse', [[true, 'Mi red', 'wifi'], [false, 'Solo este equipo', 'laptop']], ui.red, (red) => poner({ red }))),
    h('div', { clase: 'seg' },
      conocidos > 0 && boton('Empezar', 'check', empezar(false), { clase: 'go' }),
      boton('Empezar y emparejar otro equipo', 'plus', empezar(true), { clase: conocidos ? undefined : 'go' })),
    conocidos === 0 && h('p', null, 'La primera vez se muestra un código para el otro equipo.'));
}

function panelVer() {
  const enviar = async (e) => { e.preventDefault(); if (await pedir({ pide: 'emparejar', direccion: ui.direccion })) poner({ panel: null }); };
  return h('form', { clase: 'caja', id: 'panel-ver', onsubmit: enviar },
    h('label', { for: 'direccion' }, h('strong', null, 'Dirección del equipo nuevo')),
    h('div', { clase: 'campo' },
      h('input', { id: 'direccion', type: 'text', autocomplete: 'off', spellcheck: 'false', maxlength: 64, valor: ui.direccion, 'aria-describedby': 'direccion-nota', oninput: (e) => { ui.direccion = e.target.value; } }),
      h('button', { type: 'submit', clase: 'go' }, icono('link'), 'Continuar')),
    h('p', { id: 'direccion-nota' }, 'La muestra el otro equipo al compartir, junto con un código. Si ya lo emparejaste, usa Conectar en la lista de abajo.'));
}

function equipo(e) {
  const datos = [e.puedo_verlo && 'Puedes ver su pantalla', e.puede_verme && 'Puede ver la tuya'].filter(Boolean).join('. ');
  const ocupado = !!v.viendo;
  const olvidando = ui.olvidar === e.huella;
  return h('div', { clase: 'row', 'data-clave': e.huella },
    h('div', { clase: 'lb' }, losa('laptop'), h('div', null, h('strong', null, e.nombre), h('p', null, datos))),
    olvidando
      ? h('div', { clase: 'seg', role: 'group', 'aria-label': `Olvidar ${e.nombre}` }, boton('Sí, olvidar', 'trash', () => { ui.olvidar = null; pedir({ pide: 'olvidar', huella: e.huella }); }, { clase: 'go' }), boton('No', null, () => poner({ olvidar: null })))
      : h('div', { clase: 'seg' },
        e.puedo_verlo && boton(e.lo_veo ? 'Conectado' : 'Conectar', e.lo_veo ? 'check' : 'link', () => pedir({ pide: 'ver', huella: e.huella }), { 'aria-pressed': String(e.lo_veo), disabled: ocupado, 'data-ayuda': e.direccion || undefined, 'aria-description': e.direccion ? `Dirección ${e.direccion}` : undefined, 'aria-label': `${e.lo_veo ? 'Conectado con' : 'Conectar con'} ${e.nombre}` }),
        boton('Olvidar', 'trash', () => poner({ olvidar: e.huella }), { 'aria-label': `Olvidar ${e.nombre}` })));
}

/* Pantallas: todavía solo se ven */

function pantallas() {
  const f = funcion('acomodo');
  const no = { disabled: true };
  return [
    h('div', { clase: 'cabecera' }, titulo('screens', 'Pantallas'), grupo('Modo', [['extender', 'Extender', 'extend'], ['duplicar', 'Duplicar', 'copy'], ['otra', 'Solo la otra', 'pc']], 'duplicar', () => {}, no)),
    h('div', { clase: 'aviso', role: 'note' }, icono('lock'), h('span', null, h('strong', null, `${f.motivo}.`), v.pantalla_nueva ? ' Al compartir puedes copiar una pantalla o añadir una nueva.' : v.comparte_escritorio ? ' Por ahora el otro equipo muestra una copia de la pantalla que elijas al compartir.' : ' Compartir el escritorio necesita GNOME con Wayland.')),
    h('p', null, v.elige_sistema ? 'Para mover las pantallas, usa los ajustes de tu sistema.' : 'Así están ahora las pantallas de este equipo. Para moverlas, usa los ajustes de tu sistema.'),
    mesa(),
    tarjeta(null,
      fila('star', 'Pantalla principal', null, boton('Hacer principal', 'star', null, no)),
      fila('rotate', 'Orientación', null, grupo('Orientación', [[0, 'Horizontal', 'wide'], [1, 'Vertical', 'tall']], null, () => {}, no)),
      fila('zoom', 'Escala', null, grupo('Escala', [100, 125, 150, 200].map((n) => [n, `${n} %`]), null, () => {}, no))),
    h('div', null, boton('Volver a mirar', 'rotate', () => pedir({ pide: 'pantallas' }))),
  ];
}

function mesa() {
  const p = v.pantallas;
  if (!p.length) return h('div', { clase: 'mesa' }, h('p', { estilo: { padding: '16px' } }, v.elige_sistema ? 'Este sistema no dice qué pantallas hay. La eliges en su diálogo al empezar a compartir.' : 'No se pudo consultar ninguna pantalla en este sistema.'));
  const x0 = Math.min(...p.map((m) => m.x)), y0 = Math.min(...p.map((m) => m.y));
  const ancho = Math.max(...p.map((m) => m.x + m.ancho)) - x0, alto = Math.max(...p.map((m) => m.y + m.alto)) - y0;
  const k = Math.min(620 / ancho, 270 / alto, 0.16);
  // Lo que mide un píxel de las pantallas en el dibujo: menos si la ventana es estrecha.
  const escala = `min(${k}px, (100cqw - 24px) / ${ancho})`;
  const medida = (n) => `calc(${n} * ${escala})`;
  return h('div', { clase: 'mesa' }, p.map((m) => h('div', { clase: 'monitor', estilo: {
    left: `calc(50% + ${(m.x - x0) - ancho / 2} * ${escala})`, top: `calc(50% + ${(m.y - y0) - alto / 2} * ${escala})`, width: medida(m.ancho), height: medida(m.alto) } },
  h('strong', null, m.numero), h('span', null, `${m.ancho} x ${m.alto}`))));
}

/* Imagen */

function imagen() {
  const pueden = v.equipos.filter((e) => e.puede_verme);
  const actual = pueden.find((e) => e.huella === ui.equipo);
  const equipoElegido = actual ? actual.huella : null;
  const i = (actual && actual.imagen) || v.imagen;
  const cambiar = (cambio) => pedir({ pide: 'imagen', equipo: equipoElegido, ...cambio });
  const mbps = ui.mbps ?? i.mbps;
  const adaptar = funcion('adaptar');
  return [
    titulo('image', 'Imagen'),
    pueden.length > 0 && grupo('Para qué equipo', [[null, 'Todos', 'screens'], ...pueden.map((e) => [e.huella, e.nombre, 'laptop'])], equipoElegido, (e) => poner({ equipo: e, mbps: null })),
    h('p', null, actual ? (actual.imagen ? `${actual.nombre} tiene su propia configuración.` : `${actual.nombre} usa la de todos. Si cambias algo, tendrá la suya.`) : 'Se aplica cuando este equipo comparte. Los cambios se notan al momento, sin desconectar.'),
    h('div', { clase: 'calidades', role: 'group', 'aria-label': 'Calidad' }, v.calidades.map((c) => {
      const [nombre, nota, llenas] = CALIDADES[c.id];
      return h('button', { type: 'button', 'aria-pressed': String(i.calidad === c.id), onclick: () => { ui.mbps = null; cambiar(c.mbps ? { calidad: c.id } : { mbps: i.mbps }); } },
        h('span', { clase: 'barras', 'aria-hidden': 'true' }, [1, 2, 3].map((n) => h('span', { clase: n <= llenas ? 'llena' : undefined }))),
        h('span', null, h('strong', null, nombre), h('br'), nota));
    })),
    rejilla(tarjeta('Velocidad y tamaño',
      filaDeslizador('gauge', 'Velocidad máxima', `${mbps} Mbps`, null,
        deslizador('mbps', mbps, [v.mbps[0], v.mbps[1], 5], { oninput: (e) => poner({ mbps: Number(e.target.value) }), onchange: async (e) => { await cambiar({ mbps: Number(e.target.value) }); poner({ mbps: null }); } }), 'mbps'),
      fila('expand', 'Resolución', 'Se comparte al tamaño de la pantalla. Reducirla todavía no está hecho.',
        selector('res', [['auto', 'Automática']], 'auto', () => {}, { disabled: true, 'aria-describedby': 'res-nota' }), 'res'),
      fila('clock', 'Frecuencia', '120 Hz todavía no está hecho.',
        grupo('Frecuencia', [...v.frecuencias.map((hz) => [hz, `${hz} Hz`]), [120, '120 Hz', null, true]], i.hz, (hz) => cambiar({ hz })))),
      tarjeta('Rendimiento',
      !actual && fila('chip', 'Comprimir con la GPU', v.gpu.existe ? 'Libera al procesador, y si falla se sigue con él. El cambio se aplica al empezar a compartir.' : 'Todavía no está disponible en este sistema.',
        interruptor('gpu', v.gpu.activa && v.gpu.existe, (activa) => pedir({ pide: 'gpu', activa }), !v.gpu.existe), 'gpu'),
      filaFuncion(adaptar))),
    actual && actual.imagen && h('div', null, boton('Usar la misma que todos', 'undo', () => pedir({ pide: 'imagen_como_todos', equipo: equipoElegido }))),
  ];
}

/* Apariencia */

function apariencia() {
  const t = v.tema, o = v.opciones;
  const conImagen = t.background !== 'color', limitada = t.transparency > vestido.real;
  const maxima = o.transparencia_maxima || 40;
  return [
    h('div', { clase: 'cabecera' }, titulo('palette', 'Apariencia'), h('div', { clase: 'seg' },
      boton('Restablecer', 'undo', () => pedir({ pide: 'restablecer_tema' }), { 'data-ayuda': 'Ctrl + Alt + 0' }),
      boton('Exportar tema', 'export', () => poner({ exportar: !ui.exportar, importar: false, copiado: false }), { 'aria-pressed': String(ui.exportar) }),
      boton('Importar tema', 'tray', () => poner({ importar: !ui.importar, exportar: false }), { 'aria-pressed': String(ui.importar) }))),
    ui.exportar && h('div', { clase: 'caja', id: 'exportar' }, h('label', { for: 'exp' }, 'Texto del tema, para guardarlo o compartirlo. No incluye tu imagen de fondo.'),
      h('textarea', { id: 'exp', readonly: true, valor: v.tema_texto }), h('div', null, boton(ui.copiado ? 'Copiado' : 'Copiar', ui.copiado ? 'check' : 'copy', copiar))),
    ui.importar && h('div', { clase: 'caja', id: 'importar' }, h('label', { for: 'imp' }, 'Pega el texto de un tema o abre su archivo. Solo cambia la apariencia.'),
      h('textarea', { id: 'imp', spellcheck: 'false', maxlength: 16384, valor: ui.texto, oninput: (e) => { ui.texto = e.target.value; } }),
      h('div', { clase: 'campo' }, archivo('archivo-tema', 'Abrir un archivo', 'O arrástralo aquí', '.toml,.txt', abrirTema),
        boton('Usar este tema', 'check', async () => { if (await pedir({ pide: 'importar', texto: ui.texto })) poner({ importar: false, texto: '' }); }, { clase: 'go' }))),
    h('div', { clase: 'temas', role: 'group', 'aria-label': 'Tema' }, v.temas.map((b) => h('button', { type: 'button', 'aria-pressed': String(b.id === t.base), onclick: () => pedir({ pide: 'base', base: b.id }) },
      h('span', { clase: 'muestra', 'aria-hidden': 'true', estilo: { '--m1': b.colores.background, '--m2': b.colores.accent, '--m3': b.colores.second } }, h('span'), h('span')),
      h('span', { clase: 'nombre' }, b.colores.label)))),
    rejilla(
      tarjeta('Color y fondo',
        fila('drop', 'Color principal', vestido.cambio ? 'Se ajusta un poco para que se distinga sobre tu fondo.' : t.accent_is_distinguishable || conImagen ? 'Botones y lo que está elegido.' : 'Se distingue poco del panel. Prueba otro tono.',
          h('div', { clase: 'seg' }, t.colors.accent !== colorDelTema(t.base) && boton(null, 'undo', () => tema('color.principal', null), { 'aria-label': 'Volver al color del tema', 'data-ayuda': 'Color del tema' }),
            color('acc', t.colors.accent, (valor) => tema('color.principal', valor))), 'acc'),
        fila('layers', 'Fondo', null, grupo('Fondo', FONDOS, t.background, (tipo) => tema('fondo.tipo', tipo))),
        !conImagen && fila('palette', 'Color de fondo', null, color('fondo-color', t.colors.background, (valor) => tema('fondo.color', valor)), 'fondo-color'),
        t.background === 'foto' && archivo('archivo', v.foto === null ? 'Elegir imagen' : 'Cambiar imagen', 'Arrástrala aquí o búscala. Se guarda una copia reducida, sin sus datos ocultos.', 'image/*', abrirFoto, ui.medida && ui.medida.miniatura),
        conImagen && t.tono !== undefined && fila('half', 'Colores de los paneles', 'Claros u oscuros según tu imagen, o siempre los del tema.', grupo('Colores de los paneles', [['imagen', 'Según la imagen'], ['tema', 'Los del tema']], t.tono, (valor) => tema('fondo.tono', valor))),
        filaDeslizador('half', 'Transparencia', `${t.transparency} %`, limitada && `Se queda en ${vestido.real} % para que el texto se lea.`,
          deslizador('op', t.transparency, [0, maxima, 5], { oninput: (e) => tema('fondo.transparencia', Number(e.target.value)) }), 'op'),
        filaDeslizador('dots', 'Desenfoque', t.blur, null, deslizador('bl', t.blur, [0, 30, 2], { oninput: (e) => tema('fondo.desenfoque', Number(e.target.value)) }), 'bl')),
      h('div', { clase: 'columna' },
        tarjeta('Texto y forma',
          fila('font', 'Letra', null, selector('font', o.letras.map((l) => [l, LETRAS[l] || l, l === 'system-ui' ? l : `"${l}"`]), t.font, (valor) => tema('texto.letra', valor)), 'font'),
          filaDeslizador('size', 'Tamaño de letra', `${t.size} px`, null, deslizador('fs', t.size, [14, 22, 1], { oninput: (e) => tema('texto.tamano', Number(e.target.value)) }), 'fs'),
          filaDeslizador('corner', 'Esquinas redondeadas', t.radius, null, deslizador('rd', t.radius, [0, 22, 2], { oninput: (e) => tema('forma.esquinas', Number(e.target.value)) }), 'rd'),
          fila('space', 'Espaciado', null, grupo('Espaciado', o.espaciados.map((e) => [e.valor, mayuscula(e.id)]), t.space, (valor) => tema('forma.espaciado', valor)))),
        tarjeta('Menú y movimiento',
          fila('fold', 'Menú lateral', estrecha.matches ? 'Con la ventana tan estrecha siempre está compacto.' : null, grupo('Menú lateral', o.menus.map((m) => [m, mayuscula(m)]), t.menu, (valor) => tema('forma.menu', valor))),
          fila('side', 'Lado del menú', null, grupo('Lado del menú', o.lados.map((m) => [m, mayuscula(m)]), t.side, (valor) => tema('forma.lado', valor))),
          fila('spark', 'Animaciones', matchMedia('(prefers-reduced-motion: reduce)').matches ? 'Tu sistema pide reducir el movimiento, así que no hay ninguna.' : null,
            grupo('Animaciones', o.animaciones.map((m) => [m, mayuscula(m)]), t.motion, (valor) => tema('movimiento.animaciones', valor)))))),
  ];
}

const colorDelTema = (base) => v.temas.find((b) => b.id === base).colores.accent;

async function copiar() {
  try {
    await navigator.clipboard.writeText(v.tema_texto);
  } catch {
    $('exp').select();
    if (!document.execCommand('copy')) return;
  }
  poner({ copiado: true });
}

function leer(archivo, como) {
  return new Promise((bien, mal) => {
    const lector = new FileReader();
    lector.onload = () => bien(lector.result);
    lector.onerror = mal;
    lector[como](archivo);
  });
}

async function abrirTema(e) {
  const archivo = e.target.files[0];
  if (!archivo) return;
  if (archivo.size > 16384) return poner({ errores: ['Ese archivo es demasiado grande para ser un tema'] });
  ui.texto = await leer(archivo, 'readAsText');
  $('imp').value = ui.texto;
}

/** Reduce la imagen y la guarda de nuevo: así pesa poco y pierde el lugar y la fecha. */
async function abrirFoto(e) {
  const archivo = e.target.files[0];
  if (!archivo) return;
  try {
    const imagenLeida = new Image();
    imagenLeida.src = await leer(archivo, 'readAsDataURL');
    await imagenLeida.decode();
    const k = Math.min(1, FOTO_MAXIMA / Math.max(imagenLeida.naturalWidth, imagenLeida.naturalHeight));
    const lienzo = document.createElement('canvas');
    lienzo.width = Math.max(1, Math.round(imagenLeida.naturalWidth * k));
    lienzo.height = Math.max(1, Math.round(imagenLeida.naturalHeight * k));
    lienzo.getContext('2d').drawImage(imagenLeida, 0, 0, lienzo.width, lienzo.height);
    await pedir({ pide: 'foto', datos: lienzo.toDataURL('image/jpeg', 0.85) });
  } catch {
    poner({ errores: ['No se pudo abrir esa imagen'] });
  }
}

/* Ajustes */

/** Va fuera de `pintar`: el texto es largo y no cambia. */
async function abrirLicencias() {
  try {
    $('licencias-texto').textContent = await invoke('licencias');
    $('licencias').showModal();
    $('licencias-texto').scrollTop = 0;
  } catch (error) {
    poner({ errores: [mayuscula(String(error))] });
  }
}

function ajustes() {
  return [
    titulo('sliders', 'Ajustes'),
    rejilla(tarjeta('General',
      fila('expand', 'Pantalla completa al conectar', 'Cuando este equipo se usa como pantalla. Se cambia con F11 y se sale con Esc.',
        interruptor('completa', v.pantalla_completa, (activa) => pedir({ pide: 'pantalla_completa', activa })), 'completa'),
      fila('lock', 'Poner en negro al bloquear', 'La otra pantalla deja de mostrar tu escritorio. Siempre está activo.', interruptor('negro', true, null, true), 'negro'),
      funciones('ajustes').map(filaFuncion)),
    tarjeta('Funciones en prueba',
      h('p', null, 'Lo nuevo llega aquí apagado. Si algo falla, se desactiva sin afectar al resto.'),
      funciones('pruebas').map(filaFuncion))),
    h('p', null, `ShareDesktop ${v.version}. Letras Figtree, Atkinson Hyperlegible, Space Grotesk y JetBrains Mono, con licencia SIL Open Font 1.1.`),
    h('div', { clase: 'seg' }, boton('Licencias', 'layers', abrirLicencias)),
  ];
}

/* Estado */

function estado() {
  const c = v.compartiendo && v.compartiendo.estado, o = v.viendo && v.viendo.estado;
  if (!c && !o) {
    const abrir = (panel) => () => { ir('inicio'); poner({ panel }); };
    return [titulo('pulse', 'Estado'), h('div', { clase: 'vacio' }, h('span', { clase: 'hueco' }, icono('pulse')), h('h2', null, 'Sin nada que medir'),
      h('p', null, 'Aquí aparecen el retraso, los cuadros por segundo y los errores mientras hay una pantalla compartida.'),
      h('div', { clase: 'seg' }, boton('Compartir mi escritorio', 'export', abrir('compartir'), { clase: 'go' }), boton('Usar como pantalla', 'pc', abrir('ver'))))];
  }
  const quieta = 'La pantalla está quieta';
  const principal = c ? (c.retraso_ms ? `${numero(c.retraso_ms)} ms de retraso` : quieta) : o.retraso_ms ? `${numero(o.retraso_ms)} ms en este equipo` : quieta;
  return [
    titulo('pulse', principal),
    c && h('p', null, 'Desde que cambia la pantalla hasta que el otro equipo confirma que la mostró. Las barras son de toda la sesión.'),
    c && medidas(c, `Al compartir con ${v.compartiendo.equipo ? v.compartiendo.equipo.nombre : 'otro equipo'}`, 'compartir', v.compartiendo.codificador),
    o && medidas(o, `Al ver ${v.viendo.equipo ? v.viendo.equipo.nombre : 'otro equipo'}`, 'ver'),
  ];
}

function medidas(e, nombre, clave, codificador) {
  const etapas = e.etapas.filter((x) => ICONO_ETAPA[x.nombre]);
  const mayor = Math.max(...etapas.map((x) => x.ms), 0.001);
  const dato = (i, texto, valor) => fila(i, texto, null, h('strong', { clase: 'cifra' }, valor));
  return h('section', { clase: 'seccion', id: `medidas-${clave}` }, h('h2', null, nombre), h('div', { clase: 'rejilla' },
    h('div', { clase: 'tarjeta' }, etapas.map((x) => h('div', { clase: 'etapa' }, h('span', { clase: 'lb' }, losa(ICONO_ETAPA[x.nombre]), mayuscula(x.nombre)),
      h('span', { clase: x.ms === mayor ? 'crece mayor' : 'crece', estilo: { '--w': `${(x.ms / mayor) * 100}%` } }), h('strong', null, `${numero(x.ms)} ms`)))),
    h('div', { clase: 'tarjeta' },
      codificador && fila('chip', 'Codificador', codificador.motivo && `${mayuscula(codificador.motivo)}.`, h('strong', null, codificador.nombre)),
      e.entregados_por_segundo !== undefined && dato('image', 'Imágenes que entrega el sistema, por segundo', numero(e.entregados_por_segundo, 0)),
      dato('clock', clave === 'compartir' ? 'Cuadros enviados por segundo' : 'Cuadros por segundo', numero(e.cuadros_por_segundo, 0)),
      dato('gauge', 'Velocidad', `${numero(e.mbps)} Mbps`),
      e.retraso_p99_ms !== undefined && dato('pulse', 'Los más lentos', `${numero(e.retraso_p99_ms)} ms`),
      clave === 'ver' ? dato('check', 'Errores', e.errores) : [dato('chip', 'Cuadros omitidos por este equipo', e.omitidos_codificar), dato('wifi', 'Cuadros omitidos por la red', e.omitidos_red)])));
}

/* Conjunto */

const PAGINAS = { inicio, pantallas, imagen, apariencia, ajustes, estado };

function menu() {
  const m = v.tema.menu;
  const abierto = (m === 'abierto' && !estrecha.matches) || (m === 'al pasar' && ui.encima);
  const conectados = [v.compartiendo && v.compartiendo.equipo, v.viendo && v.viendo.equipo].filter(Boolean).map((e) => e.nombre);
  const nombre = m === 'abierto' ? 'Compactar menú' : 'Mantener abierto';
  const logo = dibujo(34, 28, '', [['rect', { x: 1, y: 1, width: 21, height: 16, rx: 3, class: 'logo1' }], ['rect', { x: 13, y: 10, width: 20, height: 17, rx: 3, class: 'logo2' }]]);
  $('menu').classList.toggle('corto', !abierto);
  actualizar($('menu'), [
    h('div', { clase: 'marca' }, logo, h('strong', { clase: 'txt' }, 'ShareDesktop')),
    h('div', { clase: 'secciones' }, h('span', { clase: 'pastilla', 'aria-hidden': 'true', estilo: { '--n': String(SECCIONES.findIndex(([id]) => id === ui.pagina)) } }),
      SECCIONES.map(([id, texto, i]) => h('button', { type: 'button', 'aria-label': texto, 'aria-current': id === ui.pagina ? 'page' : undefined, onclick: () => ir(id) }, icono(i), h('span', { clase: 'txt' }, texto), h('span', { clase: 'tip', 'aria-hidden': 'true' }, texto)))),
    h('div', { clase: 'pie' },
      h('div', { clase: 'conexion' }, h('span', { clase: conectados.length ? 'punto activo' : 'punto', 'aria-hidden': 'true' }), h('span', { clase: 'txt' }, conectados.length ? [...new Set(conectados)].join(', ') : v.compartiendo ? 'Esperando a otro equipo' : 'Sin conexión')),
      !estrecha.matches && h('button', { type: 'button', 'aria-label': nombre, 'aria-expanded': String(abierto), onclick: () => tema('forma.menu', m === 'abierto' ? 'compacto' : 'abierto') },
        icono('fold', abierto === (v.tema.side === 'derecha') ? 'girar' : ''), h('span', { clase: 'txt' }, nombre), h('span', { clase: 'tip', 'aria-hidden': 'true' }, nombre))),
  ]);
}

function ir(pagina) {
  capa = null;
  Object.assign(ui, { pagina, olvidar: null, mbps: null });
  pintar();
  $('contenido').scrollTo(0, 0);
}

/** Colores con los que se dibujó la última vez. */
let vestido = null;

function vestir() {
  const t = v.tema;
  const hayFoto = t.background === 'foto' && v.foto !== null;
  const medida = hayFoto ? ui.medida || SIN_MEDIR : t.background === 'paisaje' ? PAISAJE : null;
  vestido = colores(t, medida, t.tono !== 'tema');
  const variables = {
    pagina: t.colors.background, ink: vestido.ink, muted: vestido.muted, line: vestido.line, opaco: vestido.opaco, field: vestido.field, accent: vestido.accent, second: vestido.second,
    surface: vestido.surface, on: vestido.on, onsecond: vestido.onsecond, velo: vestido.velo, r: `${t.radius}px`, p: `${t.space}px`, blur: `${vestido.real ? t.blur : 0}px`,
    d: { ninguna: '0s', suaves: '0.28s', vivas: '0.5s' }[t.motion], ease: t.motion === 'vivas' ? 'cubic-bezier(.34,1.7,.5,1)' : 'cubic-bezier(.2,.8,.2,1)',
    font: t.font === 'system-ui' ? 'system-ui' : `"${t.font}"`, size: `${t.size}px`,
  };
  for (const [nombre, valor] of Object.entries(variables)) document.documentElement.style.setProperty(`--${nombre}`, valor);
  document.documentElement.style.setProperty('color-scheme', vestido.oscuro ? 'dark' : 'light');
  $('marco').classList.toggle('derecha', t.side === 'derecha');
  $('paisaje').toggleAttribute('hidden', t.background !== 'paisaje');
  $('foto').hidden = !hayFoto;
  $('marco').classList.toggle('cristal', !!medida);
  if (!$('foto').hidden && ui.foto !== v.foto) {
    ui.foto = v.foto;
    // Si mientras tanto se elige otra, esta ya no cuenta.
    const pedida = v.foto;
    invoke('foto').then(async (datos) => {
      if (ui.foto !== pedida) return;
      $('foto').src = datos;
      await $('foto').decode();
      ui.medida = medir($('foto'));
      pintar();
    }).catch(() => { if (ui.foto !== pedida) return; ui.errores = ['No se pudo abrir la imagen de fondo guardada']; pintar(); });
  }
}

function pintar() {
  if (!v) return;
  vestir();
  menu();
  const nueva = ui.dibujada !== ui.pagina;
  ui.dibujada = ui.pagina;
  // Una sección distinta es un elemento distinto: así entra con su animación.
  actualizar($('contenido'), [
    h('div', { clase: 'seccion', id: 'avisos', hidden: !avisos().length }, avisos()),
    h('div', { clase: 'seccion entra', id: `s-${ui.pagina}` }, PAGINAS[ui.pagina]()),
  ]);
  actualizar($('mensajes'), mensajes());
  pintarCapa();
  const codigo = $('codigo');
  if (codigo && !ui.pidiendo) codigo.focus();
  ui.pidiendo = !!codigo;
  if (nueva) document.title = `ShareDesktop: ${SECCIONES.find(([id]) => id === ui.pagina)[1]}`;
}

$('menu').addEventListener('mouseenter', () => { if (v && v.tema.menu === 'al pasar') poner({ encima: true }); });
$('menu').addEventListener('mouseleave', () => { if (ui.encima) poner({ encima: false }); });
estrecha.addEventListener('change', pintar);
document.addEventListener('visibilitychange', () => document.body.classList.toggle('quieta', document.hidden));
document.addEventListener('keydown', (e) => {
  // Aunque un tema deje la aplicación ilegible, esto la recupera.
  if (e.ctrlKey && e.altKey && e.code === 'Digit0') { e.preventDefault(); pedir({ pide: 'restablecer_tema' }); }
  if (e.key === 'Escape' && (ui.panel || ui.olvidar)) poner({ panel: null, olvidar: null });
});

$('licencias-cerrar').addEventListener('click', () => $('licencias').close());
$('contenido').addEventListener('scroll', () => cerrarCapa(false));

const canal = new Channel();
canal.onmessage = (nuevo) => { v = nuevo; pintar(); };
invoke('conectar', { canal }).then((primero) => {
  v = primero;
  if (v.pantallas.length) ui.pantalla = v.pantallas[0].numero;
  else if (v.elige_sistema) ui.pantalla = 'elegir';
  else if (v.pantalla_nueva) ui.pantalla = 'nueva';
  const seccion = location.hash.slice(1);
  if (PAGINAS[seccion]) ui.pagina = seccion;
  pintar();
});
