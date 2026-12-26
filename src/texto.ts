import { convertFileSrc } from "@tauri-apps/api/core";
import { buscar, crear, mostrar } from "./dom";
import type { Cambio, Palabra, Parrafo } from "./tipos";

const texto = buscar("texto");

/** Los mismos párrafos que hay en pantalla, en el mismo orden. */
let parrafos: Parrafo[] = [];
const palabras = new Map<number, { palabra: Palabra; elemento: HTMLElement }>();

export function vaciar() {
  parrafos = [];
  palabras.clear();
  texto.replaceChildren();
}

/** Pone los cambios en pantalla. Devuelve la primera palabra que cambió, si hubo alguna. */
export function cambiar(cambios: Cambio[]): number | null {
  let primera: number | null = null;
  for (const { desde, quitar, parrafos: nuevos } of cambios) {
    const cambio = nuevos
      .flatMap((p) => p.palabras)
      .find(({ id, texto, duda }) => {
        const antes = palabras.get(id)?.palabra;
        return !antes || antes.texto !== texto || !antes.duda !== !duda;
      });
    primera ??= cambio?.id ?? nuevos[0]?.palabras[0]?.id ?? null;
    for (const viejo of parrafos.splice(desde, quitar, ...nuevos)) {
      for (const { id } of viejo.palabras) palabras.delete(id);
    }
    for (let i = 0; i < quitar; i++) texto.children[desde]?.remove();
    const elementos = nuevos.map(crearParrafo);
    const siguiente = texto.children[desde];
    if (siguiente) siguiente.before(...elementos);
    else texto.append(...elementos);
  }
  return primera;
}

export const palabra = (id: number) => palabras.get(id)?.palabra;

export const todas = () => parrafos.flatMap((p) => p.palabras);

/** Qué es el párrafo de esta palabra. */
export const tipoDe = (id: number) =>
  parrafos.find((p) => p.palabras.some((palabra) => palabra.id === id))?.tipo;

export const dudas = () => todas().filter((p) => p.duda);

export function resaltar(id: number | null) {
  texto.querySelector(".elegida")?.classList.remove("elegida");
  const elemento = id === null ? undefined : palabras.get(id)?.elemento;
  if (!elemento) return;
  elemento.classList.add("elegida");
  mostrar(elemento, texto);
}

export function alElegir(elegir: (id: number) => void) {
  texto.addEventListener("click", (evento) => {
    // Quien arrastra para copiar texto no está eligiendo una palabra.
    if (!getSelection()?.isCollapsed) return;
    const elemento = (evento.target as Element).closest<HTMLElement>("[data-id]");
    if (elemento) elegir(Number(elemento.dataset.id));
  });
}

/** Llama a `avisar` con la palabra en la que va quien lee, cada vez que se mueve por el texto. */
export function alMoverse(avisar: (id: number) => void) {
  let espera: number | undefined;
  texto.addEventListener("scroll", () => {
    clearTimeout(espera);
    espera = setTimeout(() => {
      const palabra = alaVista();
      if (palabra) avisar(Number(palabra.dataset.id));
    }, 200);
  });
}

/** La palabra señalada si se ve; si no, la primera de la pantalla. */
function alaVista(): HTMLElement | undefined {
  // Con la biblioteca delante, el texto no mide nada.
  if (texto.clientHeight === 0) return undefined;
  const { top, bottom } = texto.getBoundingClientRect();
  const senalada = texto.querySelector<HTMLElement>(".elegida");
  const caja = senalada?.getBoundingClientRect();
  if (senalada && caja && caja.bottom > top && caja.top < bottom) return senalada;
  // Los párrafos van uno debajo de otro: se busca por mitades, sin medirlos todos.
  let desde = 0;
  let hasta = texto.children.length - 1;
  while (desde < hasta) {
    const medio = (desde + hasta) >> 1;
    const fin = texto.children[medio]?.getBoundingClientRect().bottom ?? 0;
    if (fin <= top + 8) desde = medio + 1;
    else hasta = medio;
  }
  const parrafo = texto.children[desde];
  if (parrafo instanceof HTMLImageElement) return parrafo;
  const enElParrafo = parrafo?.querySelectorAll<HTMLElement>("[data-id]") ?? [];
  return [...enElParrafo].find((palabra) => palabra.getBoundingClientRect().top >= top - 2);
}

function crearParrafo({ tipo, palabras: contenido, recorte }: Parrafo): HTMLElement {
  const [primera] = contenido;
  if (recorte && primera) {
    const alt = primera.texto || nombreDeRecorte(tipo);
    const elemento = crear("img", { src: convertFileSrc(recorte), alt, title: alt });
    elemento.dataset.id = String(primera.id);
    palabras.set(primera.id, { palabra: primera, elemento });
    return elemento;
  }
  const etiqueta = tipo === "titulo" ? "h2" : tipo === "subtitulo" ? "h3" : "p";
  const parrafo = crear(etiqueta, { className: tipo });
  for (const palabra of contenido) {
    const elemento = crearPalabra(palabra);
    palabras.set(palabra.id, { palabra, elemento });
    if (parrafo.childNodes.length > 0) parrafo.append(" ");
    parrafo.append(elemento);
  }
  return parrafo;
}

/** Vacío si no es un recorte de la foto. */
export function nombreDeRecorte(tipo: Parrafo["tipo"] | undefined): string {
  const nombres: Partial<Record<Parrafo["tipo"], string>> = {
    imagen: "Imagen",
    tabla: "Tabla",
    formula: "Fórmula",
  };
  return (tipo && nombres[tipo]) ?? "";
}

function crearPalabra({ id, texto, duda }: Palabra): HTMLElement {
  const elemento = crear("span");
  elemento.dataset.id = String(id);
  if (duda) elemento.className = `duda ${duda.clase}`;
  if (duda?.clase === "letras") {
    [...texto].forEach((letra, i) => {
      elemento.append(duda.letras.includes(i) ? crear("u", {}, letra) : letra);
    });
  } else {
    elemento.textContent = texto;
  }
  return elemento;
}
