'use strict';

// Controles propios que el navegador dibujaría a su manera: lista, color, archivo y
// deslizador. Los que se despliegan comparten una sola capa, encima de todo.

const PALETA = ['#111112', '#ffffff', '#8c8c92', '#c23d17', '#ff8a5c', '#f2b01e', '#2f9e5f', '#1f8a9c', '#1f55c0', '#6b46c1', '#c2408f'];

/** Lo que está desplegado: `{ tipo, id, ... }`, o `null`. */
let capa = null;

function abrirCapa(nueva) {
  capa = nueva;
  pintar();
}

function cerrarCapa(devolverFoco) {
  if (!capa) return;
  const ancla = $(capa.id);
  capa = null;
  pintar();
  if (devolverFoco && ancla) ancla.focus();
}

/** Lista desplegable. `opciones` son `[valor, texto, letra]`. */
function selector(id, opciones, elegida, elegir, datos) {
  const abierta = capa && capa.id === id;
  const actual = Math.max(0, opciones.findIndex(([valor]) => valor === elegida));
  if (abierta) Object.assign(capa, { opciones, elegida, elegir });
  const mover = (i) => abrirCapa({ ...capa, activa: Math.min(opciones.length - 1, Math.max(0, i)) });
  const tecla = (e) => {
    const abrir = () => abrirCapa({ tipo: 'lista', id, opciones, elegida, elegir, activa: actual });
    if (!abierta) {
      if (['ArrowDown', 'ArrowUp'].includes(e.key)) { e.preventDefault(); abrir(); }
      return;
    }
    const pasos = { ArrowDown: capa.activa + 1, ArrowUp: capa.activa - 1, Home: 0, End: opciones.length - 1 };
    if (e.key in pasos) { e.preventDefault(); mover(pasos[e.key]); }
    else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); elegirDeLista(capa.activa); }
    else if (e.key === 'Tab') cerrarCapa(false);
    else if (e.key.length === 1) {
      const i = opciones.findIndex(([, texto], n) => n !== capa.activa && texto.toLowerCase().startsWith(e.key.toLowerCase()));
      if (i >= 0) mover(i);
    }
  };
  return h('button', {
    id, type: 'button', clase: 'selector', role: 'combobox', 'aria-haspopup': 'listbox', 'aria-expanded': String(!!abierta), 'aria-controls': abierta ? 'lista' : undefined,
    'aria-activedescendant': abierta ? `lista-${capa.activa}` : undefined, onkeydown: tecla,
    onclick: () => (abierta ? cerrarCapa(true) : abrirCapa({ tipo: 'lista', id, opciones, elegida, elegir, activa: actual })), ...datos,
  }, h('span', { estilo: opciones[actual][2] ? { 'font-family': opciones[actual][2] } : undefined }, opciones[actual][1]), icono('down', abierta ? 'girar' : ''));
}

function elegirDeLista(i) {
  const { opciones, elegir } = capa;
  cerrarCapa(true);
  elegir(opciones[i][0]);
}

function lista() {
  return h('div', { id: 'lista', clase: 'flotante lista', role: 'listbox', 'data-clave': capa.id }, capa.opciones.map(([valor, texto, letra], i) =>
    h('div', { id: `lista-${i}`, role: 'option', clase: i === capa.activa ? 'activa' : undefined, 'aria-selected': String(valor === capa.elegida), estilo: letra ? { 'font-family': letra } : undefined, onclick: () => elegirDeLista(i) },
      h('span', null, texto), valor === capa.elegida && icono('check'))));
}

/** Botón que abre el selector de color. `delTema` vuelve al color original. */
function color(id, valor, elegir, datos) {
  const abierta = capa && capa.id === id;
  if (abierta) Object.assign(capa, { elegir });
  return h('button', {
    id, type: 'button', clase: 'color', 'aria-haspopup': 'dialog', 'aria-expanded': String(!!abierta),
    onclick: () => { if (abierta) cerrarCapa(true); else { abrirCapa({ tipo: 'color', id, valor, elegir, hsv: aHsv(aRgb(valor)), texto: valor }); $('tono-area').focus(); } }, ...datos,
  }, h('span', { clase: 'gota', estilo: { '--c': valor } }), h('span', { clase: 'cifra' }, valor.toUpperCase()));
}

function cambiarColor(hsv, texto) {
  const valor = aHex(deHsv(hsv));
  const elegir = capa.elegir;
  capa = { ...capa, hsv, valor, texto: texto === undefined ? valor : texto };
  pintar();
  elegir(valor);
}

function selectorColor() {
  const [tono, s, luz] = capa.hsv;
  const limitar = (n) => Math.min(1, Math.max(0, n));
  const enArea = (e) => {
    const r = $('tono-area').getBoundingClientRect();
    cambiarColor([tono, limitar((e.clientX - r.left) / r.width), limitar(1 - (e.clientY - r.top) / r.height)]);
  };
  const tecla = (e) => {
    const paso = e.shiftKey ? 0.1 : 0.02;
    const cambio = { ArrowLeft: [-paso, 0], ArrowRight: [paso, 0], ArrowUp: [0, paso], ArrowDown: [0, -paso] }[e.key];
    if (!cambio) return;
    e.preventDefault();
    cambiarColor([tono, limitar(s + cambio[0]), limitar(luz + cambio[1])]);
  };
  const muestras = (nombre, colores) => h('div', { clase: 'muestras', role: 'group', 'aria-label': nombre }, colores.map((c) =>
    h('button', { type: 'button', clase: 'gota', 'aria-label': `Color ${c}`, 'aria-pressed': String(c === capa.valor), estilo: { '--c': c }, onclick: () => cambiarColor(aHsv(aRgb(c))) })));
  const deImagen = (ui.medida && v.tema.background === 'foto' && ui.medida.colores) || [];
  return h('div', { clase: 'flotante paleta', role: 'dialog', 'aria-label': 'Elegir color', 'data-clave': capa.id },
    h('div', { id: 'tono-area', clase: 'area', tabindex: '0', role: 'slider', 'aria-label': 'Intensidad y brillo', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(Math.round(luz * 100)), 'aria-valuetext': `Intensidad ${Math.round(s * 100)} %, brillo ${Math.round(luz * 100)} %`,
      estilo: { '--h': String(tono), '--x': `${s * 100}%`, '--y': `${(1 - luz) * 100}%`, '--c': capa.valor }, onkeydown: tecla,
      onpointerdown: (e) => { e.currentTarget.setPointerCapture(e.pointerId); enArea(e); }, onpointermove: (e) => { if (e.buttons & 1) enArea(e); } }, h('span', { clase: 'mira' })),
    h('input', { id: 'tono', type: 'range', clase: 'arcoiris', min: 0, max: 359, step: 1, valor: Math.round(tono), 'aria-label': 'Tono', oninput: (e) => cambiarColor([Number(e.target.value), s, luz]) }),
    deImagen.length > 0 && h('small', null, 'De tu imagen'),
    deImagen.length > 0 && muestras('De tu imagen', deImagen),
    h('small', null, 'Sugeridos'),
    muestras('Sugeridos', PALETA),
    h('div', { clase: 'campo' }, h('input', { id: 'hexa', type: 'text', maxlength: 7, spellcheck: 'false', autocomplete: 'off', 'aria-label': 'Código del color', valor: capa.texto, oninput: (e) => {
      const texto = e.target.value.trim();
      const bueno = /^#?[0-9a-f]{6}$/i.exec(texto);
      if (bueno) cambiarColor(aHsv(aRgb(`#${texto.replace('#', '')}`)), texto); else capa.texto = texto;
    } }), boton('Listo', 'check', () => cerrarCapa(true), { clase: 'go' })));
}

/** Zona para elegir un archivo o soltarlo encima. */
function archivo(id, texto, nota, acepta, abrir, miniatura) {
  const encima = (si) => (e) => { e.preventDefault(); e.currentTarget.classList.toggle('encima', si); };
  return h('div', { clase: 'archivo', ondragover: encima(true), ondragleave: encima(false), ondrop: (e) => { encima(false)(e); abrir({ target: { files: e.dataTransfer.files } }); } },
    miniatura ? h('img', { src: miniatura, alt: '' }) : h('span', { clase: 'hueco' }, icono('image')),
    h('div', null, h('p', null, nota),
      h('input', { id, type: 'file', clase: 'oculto', accept: acepta, onchange: (e) => { abrir(e); e.target.value = ''; } }),
      h('label', { for: id, clase: 'boton' }, icono('tray'), texto)));
}

function deslizador(id, valor, [min, max, step], datos) {
  const parte = (n) => `${((n - min) / (max - min)) * 100}%`;
  return h('input', { id, type: 'range', min, max, step, valor, ...datos, estilo: { '--v': parte(valor) }, oninput: (e) => {
    e.target.style.setProperty('--v', parte(Number(e.target.value)));
    if (datos && datos.oninput) datos.oninput(e);
  } });
}

/** Dibuja lo desplegado junto a su control, siempre dentro de la ventana. */
function pintarCapa() {
  const zona = $('capa');
  const ancla = capa && $(capa.id);
  if (!ancla) capa = null;
  actualizar(zona, capa ? [capa.tipo === 'lista' ? lista() : selectorColor()] : []);
  if (!capa) return;
  const caja = zona.firstElementChild, r = ancla.getBoundingClientRect(), margen = 10;
  caja.style.minWidth = capa.tipo === 'lista' ? `${r.width}px` : '';
  const { offsetWidth: ancho, offsetHeight: alto } = caja;
  const abajo = r.bottom + 8 + alto <= innerHeight - margen;
  caja.style.left = `${Math.max(margen, Math.min(r.right - ancho, innerWidth - ancho - margen))}px`;
  caja.style.top = `${Math.max(margen, abajo ? r.bottom + 8 : Math.min(r.top - 8 - alto, innerHeight - alto - margen))}px`;
  const activa = caja.querySelector('.activa');
  if (activa) activa.scrollIntoView({ block: 'nearest' });
}

document.addEventListener('pointerdown', (e) => {
  if (capa && !e.target.closest('.flotante') && !e.target.closest(`#${capa.id}`)) cerrarCapa(false);
});
document.addEventListener('focusin', (e) => {
  if (capa && capa.tipo === 'color' && !e.target.closest('.flotante') && e.target.id !== capa.id) cerrarCapa(false);
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && capa) { e.preventDefault(); e.stopImmediatePropagation(); cerrarCapa(true); }
}, true);
window.addEventListener('resize', () => cerrarCapa(false));
// Soltar un archivo fuera de su zona no debe hacer nada.
for (const nombre of ['dragover', 'drop']) document.addEventListener(nombre, (e) => e.preventDefault());
