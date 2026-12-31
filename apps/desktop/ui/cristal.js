'use strict';

// Colores de los paneles cuando detrás hay una imagen. Se mide lo que de verdad hay
// debajo, así que el texto se lee con cualquier foto.

const MINIMO_TEXTO = 4.5;
const MINIMO_COLOR = 3;
const NEGRO = [0, 0, 0], BLANCO = [255, 255, 255];
/** Lo que se sabe de una imagen antes de medirla: nada. */
const SIN_MEDIR = { media: 0, suave: [NEGRO, BLANCO], fina: [NEGRO, BLANCO], colores: [], miniatura: null };
/** El dibujo del paisaje, con sus tonos más oscuro y más claro. */
const PAISAJE = { media: 0.45, suave: [[35, 39, 65], [255, 227, 181]], fina: [[35, 39, 65], [255, 227, 181]], colores: ['#3f6f9e', '#f3b48b', '#b9849a', '#413c60'], miniatura: null };

const aRgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const aHex = (rgb) => `#${rgb.map((n) => Math.round(Math.min(255, Math.max(0, n))).toString(16).padStart(2, '0')).join('')}`;
const css = (rgb, alfa = 1) => `rgba(${rgb.map(Math.round).join(', ')}, ${alfa})`;
/** `parte` de `a`, de 0 a 1, y el resto de `b`. */
const mezclar = (a, b, parte) => a.map((n, i) => n * parte + b[i] * (1 - parte));
const claridad = ([r, g, b]) => (0.299 * r + 0.587 * g + 0.114 * b) / 255;

function luminancia(rgb) {
  const [r, g, b] = rgb.map((n) => (n / 255 <= 0.04045 ? n / 255 / 12.92 : ((n / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contraste(a, b) {
  const [x, y] = [luminancia(a), luminancia(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

function aHsv([r, g, b]) {
  const mayor = Math.max(r, g, b), d = mayor - Math.min(r, g, b);
  const tono = !d ? 0 : mayor === r ? ((g - b) / d + 6) % 6 : mayor === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [tono * 60, mayor ? d / mayor : 0, mayor / 255];
}

function deHsv([h, s, v]) {
  return [5, 3, 1].map((n) => {
    const k = (n + h / 60) % 6;
    return 255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1)));
  });
}

function puntos(imagen, ancho, alto) {
  const lienzo = document.createElement('canvas');
  lienzo.width = ancho;
  lienzo.height = alto;
  const dibujo = lienzo.getContext('2d', { willReadFrequently: true });
  dibujo.imageSmoothingQuality = 'high';
  dibujo.drawImage(imagen, 0, 0, ancho, alto);
  const { data } = dibujo.getImageData(0, 0, ancho, alto);
  const lista = [];
  for (let i = 0; i < data.length; i += 4) lista.push([data[i], data[i + 1], data[i + 2]]);
  return { lienzo, lista };
}

function extremos(lista) {
  const orden = [...lista].sort((a, b) => luminancia(a) - luminancia(b));
  return [orden[0], orden[orden.length - 1]];
}

/** Mide una imagen: lo claro que es, sus extremos y sus colores más vivos. */
function medir(imagen) {
  const { lista } = puntos(imagen, 32, 20);
  const fina = puntos(imagen, 160, 100);
  const grupos = new Map();
  for (const rgb of fina.lista) {
    const [h, s, v] = aHsv(rgb);
    const peso = s * v;
    if (peso < 0.12) continue;
    const clave = Math.floor(h / 30);
    const grupo = grupos.get(clave) || { peso: 0, suma: [0, 0, 0] };
    grupo.peso += peso;
    grupo.suma = grupo.suma.map((n, i) => n + rgb[i] * peso);
    grupos.set(clave, grupo);
  }
  const colores = [...grupos.values()].sort((a, b) => b.peso - a.peso).slice(0, 5).map((g) => {
    // La media de muchos puntos sale apagada: se le devuelve algo de fuerza.
    const [h, s, v] = aHsv(g.suma.map((n) => n / g.peso));
    return aHex(deHsv([h, Math.min(1, s * 1.15), Math.max(0.55, v)]));
  });
  return {
    media: lista.reduce((suma, rgb) => suma + claridad(rgb), 0) / lista.length,
    suave: extremos(lista), fina: extremos(fina.lista), colores,
    miniatura: fina.lienzo.toDataURL('image/jpeg', 0.8),
  };
}

/** Acerca un color al blanco o al negro hasta que se distinga del panel. */
function distinguir(color, panel, oscuro) {
  let actual = color;
  for (let i = 0; i < 20 && contraste(actual, panel) < MINIMO_COLOR; i++) actual = mezclar(actual, oscuro ? BLANCO : NEGRO, 0.9);
  return actual;
}

const textoSobre = (fondo) => (contraste(NEGRO, fondo) > contraste(BLANCO, fondo) ? [17, 17, 18] : BLANCO);

/**
 * Colores con los que se dibuja todo. `medida` es `null` si el fondo es un color.
 * `adaptar` permite cambiar un tema claro a oscuro, o al revés, según la imagen.
 */
function colores(t, medida, adaptar) {
  const c = t.colors;
  const tema = Object.fromEntries(['background', 'surface', 'field', 'ink', 'muted', 'line', 'accent', 'second'].map((k) => [k, aRgb(c[k])]));
  if (!medida || t.base === 'contraste') {
    const real = t.transparencia_real / 100;
    return {
      oscuro: claridad(tema.background) < 0.5, real: t.transparencia_real, accent: c.accent, second: c.second, on: t.on_accent, onsecond: t.on_second, cambio: false,
      surface: css(tema.surface, 1 - real), opaco: c.surface, field: c.field, ink: c.ink, muted: c.muted, line: c.line, velo: 'transparent',
    };
  }
  const temaOscuro = claridad(tema.surface) < 0.5;
  const oscuro = adaptar ? medida.media < 0.6 : temaOscuro;
  const tinte = medida.colores.length ? aRgb(medida.colores[0]) : [128, 128, 128];
  // Con el mismo tono se respeta el panel del tema; si no, nace de la propia imagen.
  const panel = oscuro === temaOscuro ? tema.surface : oscuro ? mezclar(tinte, [13, 13, 17], 0.08) : mezclar(tinte, BLANCO, 0.06);
  const ink = oscuro ? [247, 247, 250] : [17, 17, 20];
  const muted = oscuro ? [212, 212, 221] : [58, 58, 66];
  const [capa, alfaCampo] = oscuro ? [BLANCO, 0.09] : [BLANCO, 0.5];
  const detras = t.blur >= 10 ? medida.suave : medida.fina;
  const seLee = (transparencia) => detras.every((fondo) => {
    const liso = mezclar(panel, fondo, 1 - transparencia / 100);
    return [liso, mezclar(capa, liso, alfaCampo)].every((f) => contraste(ink, f) >= MINIMO_TEXTO && contraste(muted, f) >= MINIMO_TEXTO);
  });
  let real = t.transparency;
  while (real > 0 && !seLee(real)) real = Math.max(0, real - 5);
  const visto = mezclar(panel, detras[oscuro ? 1 : 0], 1 - real / 100);
  const accent = distinguir(tema.accent, visto, oscuro), second = distinguir(tema.second, visto, oscuro);
  return {
    oscuro, real, accent: aHex(accent), second: aHex(second), on: aHex(textoSobre(accent)), onsecond: aHex(textoSobre(second)), cambio: aHex(accent) !== aHex(tema.accent),
    surface: css(panel, 1 - real / 100), opaco: aHex(oscuro ? mezclar(BLANCO, panel, 0.07) : panel), field: css(capa, alfaCampo),
    ink: aHex(ink), muted: aHex(muted), line: oscuro ? css(BLANCO, 0.15) : css(NEGRO, 0.14), velo: oscuro ? css(NEGRO, 0.22) : css(BLANCO, 0.12),
  };
}
