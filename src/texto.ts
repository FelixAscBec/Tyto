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

function crearParrafo({ tipo, palabras: contenido, recorte }: Parrafo): HTMLElement {
  if (recorte) {
    const nombres: Partial<Record<Parrafo["tipo"], string>> = {
      imagen: "Imagen",
      tabla: "Tabla",
      formula: "Fórmula",
    };
    return crear("img", { src: convertFileSrc(recorte), alt: nombres[tipo] ?? "" });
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
