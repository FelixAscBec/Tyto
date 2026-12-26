import { invoke } from "@tauri-apps/api/core";
import { buscar as porId, crear, mostrar } from "./dom";
import * as revision from "./revision";
import type { Coincidencia, Consulta } from "./tipos";

/** Más no caben en una lista que alguien vaya a revisar. */
const MAXIMO = 300;

const panel = porId("busqueda");
const paginas = porId("lado-paginas");
const abridor = porId<HTMLButtonElement>("abrir-busqueda");
const buscado = porId<HTMLInputElement>("buscar");
const nuevo = porId<HTMLInputElement>("reemplazar");
const completa = porId<HTMLInputElement>("palabra-completa");
const mayusculas = porId<HTMLInputElement>("mayusculas");
const aplicar = porId<HTMLButtonElement>("aplicar");
const encontradas = porId("encontradas");
const resultados = porId("resultados");

let espera: number | undefined;
let coincidencias: Coincidencia[] = [];
/** La última que se visitó con Enter. */
let actual = -1;
/** Las que se dejaron fuera, por su primera palabra y su lugar en ella. */
const excluidas = new Set<string>();

const consulta = (): Consulta => ({
  buscar: buscado.value,
  reemplazar: nuevo.value,
  palabra_completa: completa.checked,
  distinguir_mayusculas: mayusculas.checked,
});

const clave = (c: Coincidencia) => `${c.palabras.join()} ${c.antes}`;

const elegidas = () =>
  coincidencias
    .slice(0, MAXIMO)
    .flatMap((c, i) => (excluidas.has(clave(c)) ? [] : [i]));

export function abrir() {
  panel.hidden = false;
  paginas.hidden = true;
  abridor.setAttribute("aria-expanded", "true");
  buscado.focus();
  buscado.select();
  void actualizar();
}

export function cerrar() {
  panel.hidden = true;
  paginas.hidden = false;
  abridor.setAttribute("aria-expanded", "false");
}

async function actualizar() {
  if (panel.hidden) return;
  const pedida = consulta();
  const { coincidencias: nuevas } = pedida.buscar
    ? await invoke<{ coincidencias: Coincidencia[] }>("buscar", { consulta: pedida })
    : { coincidencias: [] };
  // Mientras se buscaba pudo cambiar lo escrito.
  if (JSON.stringify(pedida) !== JSON.stringify(consulta())) return;
  coincidencias = nuevas;
  actual = -1;
  resultados.replaceChildren(...coincidencias.slice(0, MAXIMO).map(crearResultado));
  contar();
}

function contar() {
  const total = coincidencias.length;
  const marcadas = elegidas().length;
  if (!buscado.value) encontradas.textContent = "";
  else if (total === 0) encontradas.textContent = "No aparece en el libro.";
  else if (total > MAXIMO) {
    encontradas.textContent = `Aparece ${total} veces. Se muestran y se cambian las primeras ${MAXIMO}.`;
  } else encontradas.textContent = total === 1 ? "Aparece 1 vez." : `Aparece ${total} veces.`;
  // Cambiar por nada es borrar, y hay que decirlo.
  aplicar.textContent = `${nuevo.value ? "Cambiar" : "Borrar"} ${marcadas}`;
  aplicar.disabled = marcadas === 0;
}

function crearResultado(c: Coincidencia): HTMLElement {
  const casilla = crear("input", { type: "checkbox", checked: !excluidas.has(clave(c)) });
  casilla.setAttribute("aria-label", `Cambiar «${c.encontrado}» por «${c.reemplazo}»`);
  casilla.addEventListener("change", () => {
    if (casilla.checked) excluidas.delete(clave(c));
    else excluidas.add(clave(c));
    contar();
  });
  const contexto = crear(
    "button",
    { type: "button" },
    c.antes,
    crear("del", {}, c.encontrado),
    crear("ins", {}, c.reemplazo),
    c.despues,
  );
  contexto.addEventListener("click", () => {
    if (c.palabras[0] !== undefined) void revision.elegir(c.palabras[0]);
  });
  return crear("li", {}, casilla, contexto);
}

function pronto() {
  clearTimeout(espera);
  espera = setTimeout(() => void actualizar(), 150);
}

porId("consulta").addEventListener("input", (evento) => {
  if (evento.target !== nuevo) excluidas.clear();
  contar();
  pronto();
});
porId("consulta").addEventListener("submit", async (evento) => {
  evento.preventDefault();
  clearTimeout(espera);
  await actualizar();
  if (elegidas().length === 0) return;
  await revision.revisar({ accion: "reemplazar", consulta: consulta(), elegidas: elegidas() });
});
// Enter en «Buscar» recorre las coincidencias. Si enviara el formulario, borraría sin querer.
buscado.addEventListener("keydown", (evento) => {
  if (evento.key !== "Enter") return;
  evento.preventDefault();
  if (coincidencias.length === 0) return;
  actual = (actual + 1) % Math.min(coincidencias.length, MAXIMO);
  const fila = resultados.children[actual];
  if (fila) mostrar(fila, panel);
  const palabra = coincidencias[actual]?.palabras[0];
  if (palabra !== undefined) revision.senalar(palabra);
});
abridor.addEventListener("click", () => (panel.hidden ? abrir() : cerrar()));
porId("cerrar-busqueda").addEventListener("click", cerrar);
revision.cuandoCambieElTexto(pronto);

document.addEventListener("keydown", (evento) => {
  if ((evento.metaKey || evento.ctrlKey) && evento.key.toLowerCase() === "f") {
    if (porId("lectura").hidden) return;
    evento.preventDefault();
    abrir();
  }
});
