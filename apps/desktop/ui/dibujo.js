'use strict';

// Lo mínimo para describir la página y actualizarla sin perder el foco ni repetir las
// animaciones. Todo texto entra con `textContent`: nada se interpreta como HTML.

const SVG = 'http://www.w3.org/2000/svg';
const EVENTOS = ['onclick', 'oninput', 'onchange', 'onsubmit', 'onkeydown', 'onpointerdown', 'onpointermove', 'ondragover', 'ondragleave', 'ondrop'];

/** Crea un elemento. `datos` admite atributos, eventos, `clase`, `estilo`, `valor` y `marcado`. */
function h(nombre, datos, ...hijos) {
  const el = document.createElement(nombre);
  for (const [clave, valor] of Object.entries(datos || {})) {
    if (valor === undefined || valor === null || valor === false) continue;
    if (EVENTOS.includes(clave)) el[clave] = valor;
    else if (clave === 'clase') el.className = valor;
    else if (clave === 'estilo') for (const [k, v] of Object.entries(valor)) el.style.setProperty(k, v);
    else if (clave === 'valor') el.valorPedido = String(valor);
    else if (clave === 'marcado') el.marcadoPedido = valor;
    else el.setAttribute(clave, valor === true ? '' : String(valor));
  }
  if (datos && datos.marcado === false) el.marcadoPedido = false;
  for (const hijo of hijos.flat(3)) {
    if (hijo === undefined || hijo === null || hijo === false) continue;
    el.append(hijo instanceof Node ? hijo : document.createTextNode(String(hijo)));
  }
  aplicarValor(el);
  return el;
}

function icono(nombre, clase) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', clase ? `ic ${clase}` : 'ic');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const trazo = document.createElementNS(SVG, 'path');
  trazo.setAttribute('d', ICONOS[nombre]);
  svg.append(trazo);
  return svg;
}

/** Dibujo suelto a partir de una lista de [elemento, atributos]. */
function dibujo(ancho, alto, clase, partes) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', `0 0 ${ancho} ${alto}`);
  svg.setAttribute('class', clase);
  svg.setAttribute('aria-hidden', 'true');
  for (const [nombre, atributos] of partes) {
    const parte = document.createElementNS(SVG, nombre);
    for (const [k, v] of Object.entries(atributos)) parte.setAttribute(k, v);
    svg.append(parte);
  }
  return svg;
}

function aplicarValor(el) {
  if (el.valorPedido !== undefined && el.value !== el.valorPedido) el.value = el.valorPedido;
  if (el.marcadoPedido !== undefined) el.checked = el.marcadoPedido;
}

/** Deja `padre` con los hijos de `nuevos`, tocando solo lo que cambió. */
function actualizar(padre, nuevos) {
  const viejos = [...padre.childNodes];
  nuevos.forEach((nuevo, i) => {
    const viejo = viejos[i];
    if (!viejo) padre.append(nuevo);
    else if (!mismo(viejo, nuevo)) viejo.replaceWith(nuevo);
    else igualar(viejo, nuevo);
  });
  viejos.slice(nuevos.length).forEach((sobra) => sobra.remove());
}

function mismo(a, b) {
  return a.nodeType === b.nodeType && a.nodeName === b.nodeName
    && (a.nodeType !== Node.ELEMENT_NODE || (a.id === b.id && a.getAttribute('data-clave') === b.getAttribute('data-clave')));
}

function igualar(viejo, nuevo) {
  if (viejo.nodeType !== Node.ELEMENT_NODE) {
    if (viejo.data !== nuevo.data) viejo.data = nuevo.data;
    return;
  }
  for (const { name } of [...viejo.attributes]) if (!nuevo.hasAttribute(name)) viejo.removeAttribute(name);
  for (const { name, value } of [...nuevo.attributes]) {
    if (viejo.getAttribute(name) === value) continue;
    // La política de contenido prohíbe los estilos escritos como atributo.
    if (name === 'style') viejo.style.cssText = nuevo.style.cssText;
    else viejo.setAttribute(name, value);
  }
  for (const evento of EVENTOS) if (viejo[evento] !== nuevo[evento]) viejo[evento] = nuevo[evento];
  actualizar(viejo, [...nuevo.childNodes]);
  viejo.valorPedido = nuevo.valorPedido;
  viejo.marcadoPedido = nuevo.marcadoPedido;
  // Lo que se está escribiendo o arrastrando no se toca.
  if (viejo !== document.activeElement || viejo.type === 'checkbox' || viejo.nodeName === 'SELECT') aplicarValor(viejo);
}
