import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { buscar, crear } from "./dom";

/** Cuántas miniaturas se preparan a la vez: abrir una foto de celular ocupa mucha memoria. */
const A_LA_VEZ = 4;

const vista = buscar<HTMLFormElement>("orden");
const campoTitulo = buscar("campo-titulo");
const titulo = buscar<HTMLInputElement>("titulo-nuevo");
const lista = buscar<HTMLOListElement>("fotos");
const cuantas = buscar("cuantas");
const crearLibro = buscar<HTMLButtonElement>("crear");

const elementos = new Map<string, HTMLLIElement>();
let pendientes: string[] = [];
let trabajando = 0;
let terminar: (resultado: Resultado | null) => void = () => {};

export const FOTOS = ["jpg", "jpeg", "png", "webp", "heic", "heif"];

export type Resultado = { titulo: string; rutas: string[] };

export async function elegirFotos(): Promise<string[]> {
  const rutas = await open({
    multiple: true,
    filters: [{ name: "Fotos", extensions: FOTOS }],
  });
  return rutas ?? [];
}

/**
 * Deja ordenar las fotos. Devuelve `null` si se cancela. Si `paginas` no es cero, son para un libro
 * que ya tiene esas páginas.
 */
export async function ordenar(rutas: string[], paginas = 0): Promise<Resultado | null> {
  const pedirTitulo = paginas === 0;
  lista.style.counterReset = `pagina ${paginas}`;
  elementos.clear();
  pendientes = [];
  lista.replaceChildren();
  titulo.value = "";
  titulo.required = pedirTitulo;
  campoTitulo.hidden = !pedirTitulo;
  crearLibro.textContent = pedirTitulo ? "Crear libro" : "Agregar al libro";
  vista.hidden = false;
  await agregar(rutas);
  if (pedirTitulo) titulo.focus();
  const resultado = await new Promise<Resultado | null>((listo) => (terminar = listo));
  vista.hidden = true;
  pendientes = [];
  return resultado;
}

async function agregar(rutas: string[]) {
  const nuevas = (await invoke<string[]>("ordenar_fotos", { rutas })).filter(
    (ruta) => !elementos.has(ruta),
  );
  for (const ruta of nuevas) {
    const elemento = crearFoto(ruta);
    elementos.set(ruta, elemento);
    lista.append(elemento);
  }
  pendientes.push(...nuevas);
  while (trabajando < A_LA_VEZ && pendientes.length > 0) void preparar();
  contar();
}

async function preparar() {
  trabajando++;
  for (let ruta = pendientes.shift(); ruta; ruta = pendientes.shift()) {
    const marco = elementos.get(ruta)?.querySelector(".miniatura");
    try {
      const archivo = await invoke<string>("miniatura", { ruta });
      marco?.replaceChildren(crear("img", { src: convertFileSrc(archivo), alt: "", draggable: false }));
    } catch (error) {
      marco?.replaceChildren(crear("span", { className: "fallo", title: String(error) }, "No se puede abrir esta foto"));
    }
  }
  trabajando--;
}

function crearFoto(ruta: string): HTMLLIElement {
  const nombre = ruta.split(/[\\/]/).pop() ?? ruta;
  const boton = (texto: string, etiqueta: string, hacer: () => void) => {
    const elemento = crear("button", { type: "button", title: etiqueta }, texto);
    elemento.setAttribute("aria-label", `${etiqueta}: ${nombre}`);
    elemento.addEventListener("click", () => {
      hacer();
      contar();
      // Al moverse, el botón pierde el foco y hay que devolvérselo.
      elemento.focus();
    });
    return elemento;
  };
  const elemento = crear(
    "li",
    {},
    crear("div", { className: "miniatura" }, "Abriendo…"),
    crear("span", { className: "archivo", title: nombre }, nombre),
    crear(
      "div",
      { className: "fila" },
      boton("←", "Mover antes", () => elemento.previousElementSibling?.before(elemento)),
      boton("→", "Mover después", () => elemento.nextElementSibling?.after(elemento)),
      boton("Quitar", "Quitar", () => {
        elementos.delete(ruta);
        elemento.remove();
      }),
    ),
  );
  elemento.dataset.ruta = ruta;
  elemento.addEventListener("pointerdown", arrastrar);
  return elemento;
}

/**
 * Arrastra una foto a su lugar. No usa el arrastre del navegador porque en Windows Tauri lo reserva
 * para los archivos que se sueltan en la ventana.
 */
function arrastrar(evento: PointerEvent) {
  const elemento = evento.currentTarget as HTMLLIElement;
  if (evento.button !== 0 || (evento.target as Element).closest("button")) return;
  evento.preventDefault();
  elemento.classList.add("arrastrada");
  // Se escucha en la ventana: al cambiar de lugar, la foto pierde el puntero.
  const fin = new AbortController();
  const soltar = () => {
    elemento.classList.remove("arrastrada");
    fin.abort();
  };
  const mover = ({ clientX, clientY }: PointerEvent) => {
    const debajo = document
      .elementsFromPoint(clientX, clientY)
      .map((e) => e.closest<HTMLLIElement>("#fotos > li"))
      .find((li) => li && li !== elemento);
    if (!debajo) return;
    const caja = debajo.getBoundingClientRect();
    if (clientX < caja.left + caja.width / 2) debajo.before(elemento);
    else debajo.after(elemento);
  };
  window.addEventListener("pointermove", mover, { signal: fin.signal });
  window.addEventListener("pointerup", soltar, { signal: fin.signal });
  window.addEventListener("pointercancel", soltar, { signal: fin.signal });
}

const rutasEnOrden = () =>
  [...lista.children].map((e) => (e as HTMLElement).dataset.ruta).filter((r) => r !== undefined);

function contar() {
  const total = lista.children.length;
  cuantas.textContent =
    total === 0
      ? "No hay fotos. Agrega al menos una."
      : `${total === 1 ? "1 página" : `${total} páginas`}. Arrastra las fotos para ordenarlas.`;
  crearLibro.disabled = total === 0;
}

buscar("por-nombre").addEventListener("click", async () => {
  const rutas = await invoke<string[]>("ordenar_fotos", { rutas: rutasEnOrden() });
  lista.append(...rutas.map((ruta) => elementos.get(ruta)).filter((e) => e !== undefined));
});
buscar("al-reves").addEventListener("click", () => lista.append(...[...lista.children].reverse()));
buscar("mas-fotos").addEventListener("click", async () => agregar(await elegirFotos()));
buscar("cancelar-orden").addEventListener("click", () => terminar(null));
vista.addEventListener("submit", (evento) => {
  evento.preventDefault();
  terminar({ titulo: titulo.value, rutas: rutasEnOrden() });
});
