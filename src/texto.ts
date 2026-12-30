import { convertFileSrc } from "@tauri-apps/api/core";
import { buscar, crear, mostrar } from "./dom";
import * as paginas from "./paginas";
import type { Cambio, Palabra, Parrafo } from "./tipos";

/** Las notas van en su propio apartado, y no entre los párrafos. */
export type Apartado = "texto" | "notas";

const apartados: Record<Apartado, HTMLElement> = { texto: buscar("texto"), notas: buscar("notas") };
const listas = Object.values(apartados);
const botones: Record<Apartado, HTMLElement> = {
  texto: buscar("ver-texto"),
  notas: buscar("ver-notas"),
};
const cuantasNotas = buscar("cuantas-notas");

/** Un párrafo del libro. No tiene elemento mientras alguien escribe en él: ver {@link Zona}. */
type Puesto = { parrafo: Parrafo; elemento: HTMLElement | null };

/** Los párrafos del libro, también las notas, en su orden. */
let puestos: Puesto[] = [];
const palabras = new Map<number, { palabra: Palabra; puesto: Puesto }>();
/** El dibujo de cada palabra. Falta si está en un párrafo que se está escribiendo. */
const dibujos = new Map<number, HTMLElement>();

/**
 * Unos párrafos seguidos en los que alguien escribe.
 *
 * Lo que hay en pantalla va siempre por delante de lo guardado, y puede tener otra cantidad de
 * párrafos: al cortar uno son dos en pantalla y todavía uno en el libro. Por eso mientras tanto no
 * se dibujan de nuevo, salvo que ya digan lo mismo.
 */
export type Zona = {
  /** El primero de sus párrafos en el libro, y cuántos son. */
  id: number;
  cuantos: number;
  elementos: HTMLElement[];
  /** Lo que se mandó a guardar, mientras no llegue la respuesta. */
  enviado: { textos: string[]; cuantos: number } | null;
  /** Si ya nadie escribe aquí y solo falta dibujarla como quedó en el libro. */
  soltada: boolean;
};

let zonas: Zona[] = [];

export const enPantalla = (): Apartado => (apartados.notas.hidden ? "texto" : "notas");
const lista = () => apartados[enPantalla()];

export function ver(apartado: Apartado) {
  for (const cual of ["texto", "notas"] as const) {
    apartados[cual].hidden = cual !== apartado;
    botones[cual].setAttribute("aria-pressed", String(cual === apartado));
  }
}

const listaDe = (parrafo: Parrafo) => apartados[parrafo.tipo === "nota" ? "notas" : "texto"];

export function vaciar() {
  puestos = [];
  zonas = [];
  palabras.clear();
  dibujos.clear();
  for (const cada of listas) cada.replaceChildren();
  cuantasNotas.textContent = "";
  ver("texto");
}

/**
 * Pone los cambios en pantalla. Devuelve la primera palabra que cambió, si hubo alguna.
 *
 * `pedido` es si son la respuesta a lo último que se mandó.
 */
export function cambiar(cambios: Cambio[], pedido: boolean): number | null {
  const seleccion = guardarSeleccion();
  let primera: number | null = null;
  const escribiendose = new Set(zonas.flatMap((zona) => zona.elementos));
  for (const { desde, quitar, parrafos: nuevos } of cambios) {
    const cambio = nuevos
      .flatMap((p) => p.palabras)
      .find(({ id, texto, duda }) => {
        const antes = palabras.get(id)?.palabra;
        return !antes || antes.texto !== texto || !antes.duda !== !duda;
      });
    primera ??= cambio?.id ?? nuevos[0]?.palabras[0]?.id ?? null;
    const puestosNuevos = nuevos.map((parrafo): Puesto => ({ parrafo, elemento: null }));
    for (const { parrafo, elemento } of puestos.splice(desde, quitar, ...puestosNuevos)) {
      for (const { id } of parrafo.palabras) {
        palabras.delete(id);
        dibujos.delete(id);
      }
      if (elemento && !escribiendose.has(elemento)) elemento.remove();
    }
    for (const puesto of puestosNuevos) {
      for (const palabra of puesto.parrafo.palabras) palabras.set(palabra.id, { palabra, puesto });
    }
  }
  for (const zona of zonas) {
    if (!pedido || !zona.enviado) continue;
    zona.cuantos += zona.enviado.textos.length - zona.enviado.cuantos;
    zona.enviado = null;
  }
  dibujar();
  ponerSeleccion(seleccion);
  const notas = puestos.reduce((n, p) => n + (p.parrafo.tipo === "nota" ? 1 : 0), 0);
  cuantasNotas.textContent = notas > 0 ? String(notas) : "";
  return primera;
}

/** Dibuja lo que falta. Lo que se está escribiendo solo se toca si ya dice lo mismo que el libro. */
function dibujar() {
  const deZona = new Map<Puesto, Zona>();
  zonas = zonas.filter((zona) => {
    const suyos = puestosDe(zona);
    const quedan = suyos.length > 0;
    if (!quedan) for (const elemento of zona.elementos) elemento.remove();
    for (const puesto of suyos) deZona.set(puesto, zona);
    return quedan;
  });
  // De abajo hacia arriba, cada uno va antes del que ya está puesto.
  const siguiente = new Map<HTMLElement, Element | null>();
  for (let i = puestos.length - 1; i >= 0; i--) {
    const puesto = puestos[i] as Puesto;
    const donde = listaDe(puesto.parrafo);
    const zona = deZona.get(puesto);
    if (zona) {
      siguiente.set(donde, zona.elementos[0] ?? siguiente.get(donde) ?? null);
      continue;
    }
    if (!puesto.elemento) {
      donde.insertBefore(dibujarPuesto(puesto), siguiente.get(donde) ?? null);
    }
    siguiente.set(donde, puesto.elemento);
  }
  for (const zona of [...zonas]) asentar(zona);
}

/** Los párrafos del libro que le tocan a una zona. */
function puestosDe(zona: Zona): Puesto[] {
  const desde = puestos.findIndex((p) => p.parrafo.id === zona.id);
  const primero = puestos[desde];
  if (!primero) return [];
  const suyos: Puesto[] = [];
  for (let i = desde; i < puestos.length && suyos.length < zona.cuantos; i++) {
    const puesto = puestos[i] as Puesto;
    if (listaDe(puesto.parrafo) === listaDe(primero.parrafo)) suyos.push(puesto);
  }
  return suyos;
}

/** El último de sus párrafos en el libro, que puede ya no verse si se borró. */
export const ultimoDe = (zona: Zona) => puestosDe(zona).at(-1)?.parrafo.id ?? zona.id;

const textoDelLibro = ({ parrafo }: Puesto) => parrafo.palabras.map((p) => p.texto).join(" ");

/** Lo que dice un párrafo en pantalla. El navegador escribe algunos espacios de otra manera. */
export const textoDe = (elemento: Element) => (elemento.textContent ?? "").replaceAll("\u00a0", " ");

const limpio = (texto: string) => texto.trim().split(/\s+/).join(" ");

/** Los textos que hay que guardar de una zona. Un párrafo vacío no es un párrafo. */
export const textosDe = (zona: Zona) =>
  zona.elementos.map((e) => limpio(textoDe(e))).filter((texto) => texto !== "");

export function estaGuardada(zona: Zona): boolean {
  const textos = textosDe(zona);
  const delLibro = puestosDe(zona).map(textoDelLibro);
  return textos.length === delLibro.length && textos.every((texto, i) => texto === delLibro[i]);
}

/** Dibuja la zona como quedó en el libro, si con eso no se pierde nada de lo escrito. */
function asentar(zona: Zona) {
  const suyos = puestosDe(zona);
  const aTiempo = zona.enviado === null && estaGuardada(zona);
  // Un espacio al final o un párrafo vacío todavía no son parte del libro, pero quien escribe los ve.
  const exacta =
    zona.elementos.length === suyos.length &&
    zona.elementos.every((e, i) => textoDe(e) === textoDelLibro(suyos[i] as Puesto));
  if (!aTiempo || !(exacta || zona.soltada)) return;
  if (exacta && suyos.every((p, i) => p.elemento && p.elemento === zona.elementos[i])) {
    if (zona.soltada) zonas = zonas.filter((z) => z !== zona);
    return;
  }
  const seleccion = guardarSeleccion();
  const nuevos = suyos.map(dibujarPuesto);
  zona.elementos[0]?.before(...nuevos);
  for (const viejo of zona.elementos) viejo.remove();
  zona.elementos = nuevos;
  ponerSeleccion(seleccion);
  if (zona.soltada) zonas = zonas.filter((z) => z !== zona);
}

export const zonasAbiertas = (): readonly Zona[] => zonas;
export const zonaDe = (elemento: HTMLElement) => zonas.find((z) => z.elementos.includes(elemento));

/** Prepara para escribir todos los párrafos que hay entre dos. */
export function abrirZona(desde: HTMLElement, hasta = desde): Zona {
  const juntas = new Set<Zona>();
  let [primero, ultimo] = [desde, hasta];
  for (const orilla of [desde, hasta]) {
    const zona = zonaDe(orilla);
    if (!zona) continue;
    juntas.add(zona);
    if (orilla === desde) primero = zona.elementos[0] ?? primero;
    if (orilla === hasta) ultimo = zona.elementos.at(-1) ?? ultimo;
  }
  const sola = [...juntas][0];
  if (juntas.size === 1 && sola?.elementos.includes(desde) && sola.elementos.includes(hasta)) {
    sola.soltada = false;
    return sola;
  }
  const elementos: HTMLElement[] = [];
  for (let e: Element | null = primero; e; e = e.nextElementSibling) {
    elementos.push(e as HTMLElement);
    if (e === ultimo) break;
  }
  let id: number | null = null;
  let cuantos = 0;
  for (const elemento of elementos) {
    const zona = zonaDe(elemento);
    if (zona) {
      if (zona.elementos[0] === elemento) cuantos += zona.cuantos;
      juntas.add(zona);
      id ??= zona.id;
    } else {
      cuantos += 1;
      id ??= puestoDe(elemento)?.parrafo.id ?? null;
    }
  }
  // Si algo va en camino, la respuesta le llega a esa zona, que ahora abarca más.
  const zona = [...juntas].find((z) => z.enviado) ?? { enviado: null } as Zona;
  Object.assign(zona, { id: id ?? -1, cuantos, elementos, soltada: false });
  zonas = [...zonas.filter((z) => !juntas.has(z)), zona];
  return zona;
}

/** Quien escribía se fue a otra parte. */
export function soltarZona(zona: Zona) {
  // Pudo juntarse con otra mientras se guardaba.
  if (!zonas.includes(zona)) return;
  zona.soltada = true;
  asentar(zona);
}

// Palabras y párrafos

const puestoDe = (elemento: Element) => puestos.find((p) => p.elemento === elemento);

const estaVacio = (elemento: Element) =>
  !(elemento instanceof HTMLImageElement) && textoDe(elemento).trim() === "";

/** Cuántos párrafos e imágenes hay en el texto antes de un elemento. Uno vacío no cuenta. */
export function cuantosAntes(elemento: Element): number {
  const todos = [...apartados.texto.children];
  return todos.slice(0, todos.indexOf(elemento)).filter((e) => !estaVacio(e)).length;
}

export const elementoEn = (orden: number) => apartados.texto.children[orden];

/** El número de una imagen, o el de la primera palabra de un párrafo. */
export const primeraDe = (elemento: Element): number | undefined =>
  elemento instanceof HTMLImageElement
    ? Number(elemento.dataset.id)
    : parrafoDe(elemento as HTMLElement)?.palabras[0]?.id;

/** El párrafo que se ve en un elemento, como está guardado. */
export function parrafoDe(elemento: HTMLElement): Parrafo | undefined {
  const zona = zonaDe(elemento);
  if (!zona) return puestoDe(elemento)?.parrafo;
  return puestosDe(zona)[Math.min(zona.elementos.indexOf(elemento), zona.cuantos - 1)]?.parrafo;
}

export const palabra = (id: number) => palabras.get(id)?.palabra;
/** Lo que se ve de una palabra o de una imagen. */
export const dibujoDe = (id: number) => dibujos.get(id);

/** Primero las del texto y después las de las notas, que es como se revisan. */
export const todas = () => {
  const son = (notas: boolean) =>
    puestos.flatMap(({ parrafo }) => ((parrafo.tipo === "nota") === notas ? parrafo.palabras : []));
  return [...son(false), ...son(true)];
};

/** El párrafo de esta palabra. */
export const parrafoCon = (id: number) => palabras.get(id)?.puesto.parrafo;

/** Qué es el párrafo de esta palabra. */
export const tipoDe = (id: number) => parrafoCon(id)?.tipo;

export const dudas = () => todas().filter((p) => p.duda);

export function resaltar(id: number | null) {
  for (const cada of listas) cada.querySelector(".elegida")?.classList.remove("elegida");
  const puesto = id === null ? undefined : palabras.get(id)?.puesto;
  if (id === null || !puesto) return;
  ver(puesto.parrafo.tipo === "nota" ? "notas" : "texto");
  const elemento = dibujos.get(id);
  if (!elemento) return;
  elemento.classList.add("elegida");
  mostrar(elemento, lista());
}

export function alElegir(elegir: (id: number) => void) {
  for (const cada of listas) {
    cada.addEventListener("click", (evento) => {
      // Quien arrastra para copiar texto no está eligiendo una palabra.
      if (!getSelection()?.isCollapsed) return;
      const elemento = (evento.target as Element).closest<HTMLElement>("[data-id]");
      if (elemento) elegir(Number(elemento.dataset.id));
    });
  }
}

/** La palabra en la que va quien lee. */
export function dondeVa(): number | null {
  const palabra = alaVista();
  return palabra ? Number(palabra.dataset.id) : null;
}

/** Llama a `avisar` con la palabra en la que va quien lee, cada vez que se mueve por el texto. */
export function alMoverse(avisar: (id: number) => void) {
  let espera: number | undefined;
  for (const cada of listas) {
    cada.addEventListener("scroll", () => {
      clearTimeout(espera);
      espera = setTimeout(() => {
        const palabra = alaVista();
        if (palabra) avisar(Number(palabra.dataset.id));
      }, 200);
    });
  }
}

/** La palabra señalada si se ve; si no, la primera de la pantalla. */
function alaVista(): HTMLElement | undefined {
  const visible = lista();
  // Con la biblioteca delante, el texto no mide nada.
  if (visible.clientHeight === 0) return undefined;
  const { top, bottom } = visible.getBoundingClientRect();
  const senalada = visible.querySelector<HTMLElement>(".elegida");
  const caja = senalada?.getBoundingClientRect();
  if (senalada && caja && caja.bottom > top && caja.top < bottom) return senalada;
  // Los párrafos van uno debajo de otro: se busca por mitades, sin medirlos todos.
  let desde = 0;
  let hasta = visible.children.length - 1;
  while (desde < hasta) {
    const medio = (desde + hasta) >> 1;
    const fin = visible.children[medio]?.getBoundingClientRect().bottom ?? 0;
    if (fin <= top + 8) desde = medio + 1;
    else hasta = medio;
  }
  const parrafo = visible.children[desde];
  if (parrafo instanceof HTMLImageElement) return parrafo;
  const enElParrafo = parrafo?.querySelectorAll<HTMLElement>("[data-id]") ?? [];
  return [...enElParrafo].find((palabra) => palabra.getBoundingClientRect().top >= top - 2);
}

// Dónde está el cursor

export type Punto = { elemento: HTMLElement; letra: number };

/** El párrafo en el que cae un nodo, si es de texto. */
export function parrafoEn(nodo: Node | null): HTMLElement | null {
  let aqui = nodo;
  while (aqui && !listas.includes(aqui.parentNode as HTMLElement)) aqui = aqui.parentNode;
  return aqui instanceof HTMLElement && !(aqui instanceof HTMLImageElement) ? aqui : null;
}

function puntoEn(nodo: Node, posicion: number, alFinal: boolean): Punto | null {
  if (listas.includes(nodo as HTMLElement)) {
    // Al seleccionar todo, algunos navegadores señalan la lista y no uno de sus párrafos.
    let hijo = (nodo as HTMLElement).children[alFinal ? posicion - 1 : posicion] ?? null;
    while (hijo instanceof HTMLImageElement) {
      hijo = alFinal ? hijo.previousElementSibling : hijo.nextElementSibling;
    }
    if (!(hijo instanceof HTMLElement)) return null;
    return { elemento: hijo, letra: alFinal ? textoDe(hijo).length : 0 };
  }
  const elemento = parrafoEn(nodo);
  if (!elemento) return null;
  const hasta = document.createRange();
  hasta.setStart(elemento, 0);
  hasta.setEnd(nodo, posicion);
  return { elemento, letra: hasta.toString().length };
}

/** De dónde a dónde va lo seleccionado, en el orden del texto. */
export function seleccion(): { desde: Punto; hasta: Punto } | null {
  const actual = getSelection();
  if (!actual || actual.rangeCount === 0) return null;
  const rango = actual.getRangeAt(0);
  const desde = puntoEn(rango.startContainer, rango.startOffset, false);
  if (!desde) return null;
  const hasta = rango.collapsed ? desde : puntoEn(rango.endContainer, rango.endOffset, true);
  if (!hasta) return { desde, hasta: desde };
  // Con tres clics, lo seleccionado termina donde empieza el párrafo siguiente.
  if (hasta.letra === 0 && hasta.elemento !== desde.elemento) {
    const anterior = hasta.elemento.previousElementSibling;
    if (anterior instanceof HTMLElement && !(anterior instanceof HTMLImageElement)) {
      const letra = textoDe(anterior).length;
      // Si solo se seleccionó el salto entre los dos, eso es justo lo que se quiere borrar.
      const soloElSalto = anterior === desde.elemento && desde.letra === letra;
      if (!soloElSalto) return { desde, hasta: { elemento: anterior, letra } };
    }
  }
  return { desde, hasta };
}

/**
 * Si el cursor quedó entre dos párrafos y no en uno, como cuando se borra el que lo tenía. Ahí el
 * navegador escribiría en un renglón propio, que no es de ningún párrafo del libro.
 */
export const entreParrafos = () => listas.includes(getSelection()?.focusNode as HTMLElement);

/** El lugar del documento que corresponde a una letra de un párrafo. */
export function lugarDe({ elemento, letra }: Punto): [Node, number] {
  const textos = document.createTreeWalker(elemento, NodeFilter.SHOW_TEXT);
  let faltan = letra;
  let ultimo: Text | null = null;
  while (textos.nextNode()) {
    ultimo = textos.currentNode as Text;
    if (faltan <= ultimo.length) return [ultimo, faltan];
    faltan -= ultimo.length;
  }
  return ultimo ? [ultimo, ultimo.length] : [elemento, 0];
}

export function seleccionar(desde: Punto, hasta = desde) {
  const [a, b] = [lugarDe(desde), lugarDe(hasta)];
  getSelection()?.setBaseAndExtent(...a, ...b);
}

/** Un punto que se puede volver a encontrar aunque se dibuje otra vez su párrafo. */
type PuntoGuardado = { punto: Punto; id: number | undefined; zona: Zona | undefined; orden: number };

function guardarSeleccion(): [PuntoGuardado, PuntoGuardado] | null {
  const actual = seleccion();
  if (!actual) return null;
  const guardar = (punto: Punto): PuntoGuardado => {
    const zona = zonaDe(punto.elemento);
    return {
      punto,
      id: zona ? undefined : puestoDe(punto.elemento)?.parrafo.id,
      zona,
      orden: zona?.elementos.indexOf(punto.elemento) ?? 0,
    };
  };
  return [guardar(actual.desde), guardar(actual.hasta)];
}

function ponerSeleccion(guardada: [PuntoGuardado, PuntoGuardado] | null) {
  // Si nadie dibujó otra vez esos párrafos, el navegador no la perdió.
  if (!guardada || guardada.every(({ punto }) => punto.elemento.isConnected)) return;
  const buscarPunto = ({ punto, id, zona, orden }: PuntoGuardado): Punto | null => {
    if (punto.elemento.isConnected) return punto;
    const elemento = zona
      ? zona.elementos[Math.min(orden, zona.elementos.length - 1)]
      : puestos.find((p) => p.parrafo.id === id)?.elemento;
    return elemento ? { elemento, letra: punto.letra } : null;
  };
  const [desde, hasta] = guardada.map(buscarPunto);
  if (desde && hasta) seleccionar(desde, hasta);
}

/** Si es solo el cursor, sin nada seleccionado. */
const esSoloCursor = ({ desde, hasta }: { desde: Punto; hasta: Punto }) =>
  desde.elemento === hasta.elemento && desde.letra === hasta.letra;

/** Las palabras que toca lo seleccionado o, sin nada seleccionado, las de todo el párrafo. */
export function palabrasOParrafo(): Palabra[] {
  const actual = seleccion();
  if (!actual) return [];
  const palabras = esSoloCursor(actual)
    ? parrafosSeleccionados().flatMap((p) => p.palabras)
    : palabrasSeleccionadas();
  // La de una imagen es su descripción, que no se ve.
  return palabras.filter(({ id }) => nombreDeRecorte(tipoDe(id)) === "");
}

/** Las palabras que toca lo seleccionado, o la del cursor. */
export function palabrasSeleccionadas(): Palabra[] {
  const actual = seleccion();
  if (!actual) return [];
  const { desde, hasta } = actual;
  const vacia = esSoloCursor(actual);
  const tocadas: Palabra[] = [];
  for (let e: Element | null = desde.elemento; e; e = e.nextElementSibling) {
    let letra = 0;
    for (const { id, texto } of parrafoDe(e as HTMLElement)?.palabras ?? []) {
      const [empieza, termina] = [letra, letra + texto.length];
      letra = termina + 1;
      // El cursor junto a una palabra también está en ella.
      const despues = e !== desde.elemento || (vacia ? termina >= desde.letra : termina > desde.letra);
      const antes = e !== hasta.elemento || (vacia ? empieza <= hasta.letra : empieza < hasta.letra);
      const esta = palabra(id);
      if (despues && antes && esta) tocadas.push(esta);
    }
    if (e === hasta.elemento) break;
  }
  return vacia ? tocadas.slice(0, 1) : tocadas;
}

/** Los párrafos que toca lo seleccionado. */
export function parrafosSeleccionados(): Parrafo[] {
  const actual = seleccion();
  const tocados = new Set<Parrafo>();
  for (let e: Element | null = actual?.desde.elemento ?? null; e; e = e.nextElementSibling) {
    const parrafo = parrafoDe(e as HTMLElement);
    if (parrafo) tocados.add(parrafo);
    if (e === actual?.hasta.elemento) break;
  }
  return [...tocados];
}

/** Pone el cursor junto a una palabra. */
export function ponerCursorEn(id: number) {
  const dibujo = dibujos.get(id);
  const elemento = dibujo && parrafoEn(dibujo);
  if (!dibujo || !elemento) return;
  lista().focus({ preventScroll: true });
  getSelection()?.collapse(dibujo.firstChild ?? dibujo, 0);
  mostrar(dibujo, lista());
}

/** Muestra una palabra que quedó fuera de la vista, sin tocar el cursor. */
export function acercar(id: number) {
  const dibujo = dibujos.get(id);
  if (dibujo) mostrar(dibujo, lista());
}

// Dibujo

function dibujarPuesto(puesto: Puesto): HTMLElement {
  puesto.elemento = crearParrafo(puesto.parrafo);
  return puesto.elemento;
}

export const etiquetas: Partial<Record<Parrafo["tipo"], "h2" | "h3" | "h4" | "h5">> = {
  titulo: "h2",
  subtitulo: "h3",
  apartado: "h4",
  subapartado: "h5",
};

function crearParrafo(parrafoDelLibro: Parrafo): HTMLElement {
  const { tipo, estilo, palabras: contenido, recorte } = parrafoDelLibro;
  const [primera] = contenido;
  const clases = [
    tipo,
    estilo.alineacion ?? "",
    estilo.sangria ? `sangria-${estilo.sangria}` : "",
    estilo.espacio ? "espacio" : "",
    estilo.salto ? "salto" : "",
  ];
  const className = clases.filter((clase) => clase !== "").join(" ");
  if (recorte && primera) {
    const alt = primera.texto || nombreDeRecorte(tipo);
    const elemento = crear("img", {
      src: convertFileSrc(recorte),
      alt,
      title: alt,
      className,
      draggable: false,
    });
    elemento.dataset.id = String(primera.id);
    const ancho = anchoDe(parrafoDelLibro);
    if (ancho !== null) elemento.style.width = `${ancho}%`;
    dibujos.set(primera.id, elemento);
    return elemento;
  }
  const parrafo = crear(etiquetas[tipo] ?? "p", { className });
  // Se ve al lado de la nota, pero no es parte de lo que se escribe.
  const hoja = primera?.lugares[0]?.hoja;
  if (tipo === "nota" && hoja !== undefined) {
    parrafo.dataset.pagina = `Página ${paginas.numeroDe(hoja)}`;
  }
  for (const palabra of contenido) {
    const elemento = crearPalabra(palabra);
    dibujos.set(palabra.id, elemento);
    if (parrafo.childNodes.length > 0) parrafo.append(" ");
    parrafo.append(elemento);
  }
  return parrafo;
}

/** Qué parte del ancho del texto ocupa una imagen. `null` si es la que ocupa en la foto. */
export const anchoDe = ({ estilo, agregada }: Parrafo) => estilo.ancho ?? (agregada ? 100 : null);

/** Vacío si no es un recorte de la foto. */
export function nombreDeRecorte(tipo: Parrafo["tipo"] | undefined): string {
  const nombres: Partial<Record<Parrafo["tipo"], string>> = {
    imagen: "Imagen",
    tabla: "Tabla",
    formula: "Fórmula",
  };
  return (tipo && nombres[tipo]) ?? "";
}

function crearPalabra({ id, texto, duda, enfasis }: Palabra): HTMLElement {
  const elemento = crear("span");
  elemento.dataset.id = String(id);
  if (duda) elemento.classList.add("duda", duda.clase);
  if (enfasis.cursiva) elemento.classList.add("cursiva");
  if (enfasis.negrita) elemento.classList.add("negrita");
  if (enfasis.tamano !== null) elemento.style.fontSize = `${enfasis.tamano}%`;
  const dudosas = duda?.clase === "letras" ? duda.letras : [];
  let i = 0;
  // La llamada de una nota va aparte: en muchas letras, sus cifras no son todas del mismo tamaño.
  for (const [orden, tramo] of texto.split(/([⁰¹²³⁴-⁹]+)/).entries()) {
    const letras = [...tramo].map((letra) =>
      dudosas.includes(i++) ? crear("u", {}, letra) : letra,
    );
    if (orden % 2 === 0) {
      elemento.append(...letras);
      continue;
    }
    // «¹Midas:» no trae el espacio si el OCR no vio el número de la nota.
    const pegada = orden === 1 && /^[⁰¹²³⁴-⁹]+./u.test(texto);
    elemento.append(crear("span", { className: pegada ? "elevada pegada" : "elevada" }, ...letras));
  }
  elemento.normalize();
  return elemento;
}
