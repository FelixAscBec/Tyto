import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { buscar, crear } from "./dom";
import type { Ficha } from "./tipos";

const libros = buscar("libros");
const nuevo = buscar("nuevo");
const vacia = buscar("vacia");
const filtro = buscar<HTMLInputElement>("filtro");
const aviso = buscar("aviso");
const ventana = buscar<HTMLDialogElement>("ficha");
const campoTitulo = buscar<HTMLInputElement>("ficha-nombre");
const campoAutor = buscar<HTMLInputElement>("ficha-autor");

let fichas: Ficha[] = [];
/** El libro que se está leyendo ahora mismo, si hay alguno. */
let leyendo: number | null = null;
let abrir: (id: number) => void = () => {};
let alBorrar: (id: number) => void = () => {};

export function empezar(alAbrir: (id: number) => void, borrado: (id: number) => void) {
  abrir = alAbrir;
  alBorrar = borrado;
}

export async function actualizar() {
  fichas = await invoke<Ficha[]>("biblioteca");
  dibujar();
}

/** Pone al día un solo libro, por ejemplo mientras se leen sus páginas. */
export function cambiarFicha(ficha: Ficha, estaLeyendo: boolean) {
  leyendo = estaLeyendo ? ficha.id : leyendo === ficha.id ? null : leyendo;
  fichas = fichas.map((f) => (f.id === ficha.id ? ficha : f));
  // Solo cambia el avance: si se reemplazara toda la tarjeta, se perdería un clic a medias.
  const libro = libros.querySelector(`[data-libro="${ficha.id}"]`);
  libro?.querySelector(".avance")?.replaceWith(crearAvance(ficha));
  libro?.querySelector(".fallo")?.replaceChildren(sinLeer(ficha));
}

/** La lectura se detiene al abrir otro libro. */
export function nadieLee() {
  leyendo = null;
}

export const titulo = (id: number) => fichas.find((f) => f.id === id)?.titulo ?? "";

export function decir(mensaje: string | null) {
  aviso.textContent = mensaje;
  aviso.hidden = mensaje === null;
}

function dibujar() {
  const buscado = sinAcentos(filtro.value.trim());
  const visibles = fichas.filter((f) => sinAcentos(`${f.titulo} ${f.autor}`).includes(buscado));
  libros.replaceChildren(nuevo, vacia, ...visibles.map(crearLibro));
  if (fichas.length > 0 && visibles.length === 0) {
    libros.append(crear("p", { className: "ayuda" }, "Ningún libro coincide."));
  }
  vacia.hidden = fichas.length > 0;
}

const sinAcentos = (texto: string) =>
  texto.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

function crearLibro(ficha: Ficha): HTMLElement {
  // Toda la tarjeta abre el libro: el botón se extiende sobre ella.
  const portada = crear("button", { type: "button", className: "portada", title: ficha.titulo });
  portada.setAttribute("aria-label", `Abrir ${ficha.titulo}`);
  if (ficha.portada) {
    portada.append(crear("img", { src: convertFileSrc(ficha.portada), alt: "", loading: "lazy" }));
  } else {
    portada.append(ficha.titulo);
  }
  portada.addEventListener("click", () => abrir(ficha.id));

  const editar = crear("button", { type: "button" }, "Editar");
  editar.addEventListener("click", () => void cambiarDatos(ficha));
  const borrar = crear("button", { type: "button", className: "peligro" }, "Borrar");
  borrar.addEventListener("click", () => void quitar(ficha));

  const libro = crear(
    "article",
    { className: "libro" },
    portada,
    crear("h2", {}, ficha.titulo),
    crear("p", { className: "autor" }, ficha.autor),
    crearAvance(ficha),
    crear("p", { className: "fallo" }, sinLeer(ficha)),
    crear("div", { className: "fila" }, editar, borrar),
  );
  libro.dataset.libro = String(ficha.id);
  return libro;
}

function crearAvance(ficha: Ficha): HTMLElement {
  const { texto, hecho } = estado(ficha);
  const insignia = hecho === 1 ? "insignia bien" : "insignia";
  const barra = crear("progress", { max: 1, value: hecho });
  barra.setAttribute("aria-label", texto);
  const lugar = ficha.pagina ? `Te quedaste en la página ${ficha.pagina}` : "";
  return crear(
    "div",
    { className: "avance" },
    barra,
    crear("p", { className: insignia }, texto),
    crear("p", { className: "lugar" }, lugar),
  );
}

/** Primero hay que leer las páginas y después revisar las dudas: la barra muestra lo que toca. */
function estado(f: Ficha): { texto: string; hecho: number } {
  if (f.leidas < f.paginas) {
    const cuantas = `${f.leidas} de ${f.paginas} páginas`;
    const texto =
      leyendo === f.id
        ? `Leyendo: ${cuantas}`
        : f.pausado
          ? `En pausa: ${cuantas}`
          : `Leídas ${cuantas}`;
    return { texto, hecho: f.leidas / f.paginas };
  }
  if (f.dudas === 0) return { texto: "Sin dudas", hecho: 1 };
  const texto = f.dudas === 1 ? "1 duda por revisar" : `${f.dudas} dudas por revisar`;
  return { texto, hecho: f.corregidas / (f.corregidas + f.dudas) };
}

/** Aviso de las páginas que fallaron, o nada si todas se leyeron. */
export function sinLeer({ fallidas }: Ficha): string {
  if (fallidas === 0) return "";
  return fallidas === 1
    ? "1 página no se pudo leer"
    : `${fallidas} páginas no se pudieron leer`;
}

async function cambiarDatos(ficha: Ficha) {
  campoTitulo.value = ficha.titulo;
  campoAutor.value = ficha.autor;
  ventana.returnValue = "";
  ventana.showModal();
  campoTitulo.select();
  await new Promise((listo) => ventana.addEventListener("close", listo, { once: true }));
  if (ventana.returnValue !== "guardar") return;
  await intentar(() =>
    invoke("cambiar_ficha", {
      id: ficha.id,
      titulo: campoTitulo.value,
      autor: campoAutor.value,
    }),
  );
}

async function quitar(ficha: Ficha) {
  const seguro = await ask(
    "Se borran de Tyto el texto, tus correcciones y la copia de las páginas. No se puede deshacer. Tu archivo original no se toca.",
    {
      title: `¿Borrar «${ficha.titulo}»?`,
      kind: "warning",
      okLabel: "Borrar",
      cancelLabel: "Conservar",
    },
  );
  if (!seguro) return;
  await intentar(() => invoke("borrar_libro", { id: ficha.id }));
  alBorrar(ficha.id);
}

async function intentar(hacer: () => Promise<unknown>) {
  try {
    decir(null);
    await hacer();
  } catch (error) {
    decir(String(error));
  }
  await actualizar();
}

filtro.addEventListener("input", dibujar);
