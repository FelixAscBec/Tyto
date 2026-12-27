import { invoke } from "@tauri-apps/api/core";
import { buscar } from "./dom";
import * as editor from "./editor";
import * as paginas from "./paginas";
import * as revision from "./revision";
import type { LugarImpreso } from "./tipos";
import * as vista from "./vista";
import { crearVisor } from "./visor";

/** Lo que va al lado del texto: las páginas originales o el PDF como va a salir. */
type Cara = "original" | "vista";

/** Cuánto espera después de un cambio para armar otra vez el PDF. */
const PAUSA = 300;

const lado = buscar("lado-derecho");
const original = buscar("lado-paginas");
const impresas = buscar("lado-vista");
const botones: Record<Cara, HTMLButtonElement> = {
  original: buscar<HTMLButtonElement>("ver-original"),
  vista: buscar<HTMLButtonElement>("ver-vista"),
};
const deLaVista = buscar("herramientas-vista");
const visor = crearVisor(lado, "lado");

let cara: Cara = "original";
/** Si el PDF ya tiene los últimos cambios del texto. */
let alDia = false;
let armando = false;
/** Cuánto tardó la última vez, en milisegundos. */
let tardanza = 0;
let espera: number | undefined;
/** La palabra a la que se pasó mientras se armaba. */
let pendiente: number | null = null;
/** Dónde quedó en el PDF el párrafo en el que se trabaja. */
let aqui: LugarImpreso | null = null;
let alExportar: () => void = () => {};

export const cuandoSeExporte = (hacer: () => void) => (alExportar = hacer);

/** Prepara el lado para otro libro. */
export function empezar() {
  clearTimeout(espera);
  alDia = false;
  aqui = null;
  permitir(false);
  ponerCara("original");
  visor.vaciar();
}

/** Sin ninguna página leída no hay PDF que ver. */
export function permitir(si: boolean) {
  botones.vista.disabled = !si;
}

function ponerCara(nueva: Cara) {
  cara = nueva;
  original.hidden = cara !== "original";
  impresas.hidden = deLaVista.hidden = cara !== "vista";
  for (const [cual, boton] of Object.entries(botones)) {
    boton.setAttribute("aria-pressed", String(cual === cara));
  }
}

async function alternar(nueva: Cara) {
  if (nueva === cara) return;
  ponerCara(nueva);
  if (cara === "original") return paginas.acercarMarca();
  await editor.guardar();
  if (!alDia) return armar();
  const lugar = editor.lugar();
  if (lugar !== null) await seguir(lugar);
}

/** El texto o el diseño cambió. Con las páginas originales a la vista, se arma hasta que haga falta. */
export function cambio() {
  alDia = false;
  clearTimeout(espera);
  // En una computadora lenta, armarlo sin parar no dejaría trabajar.
  espera = setTimeout(() => void armar(), Math.max(PAUSA, 2 * tardanza));
}

async function armar() {
  if (cara !== "vista" || lado.hidden || armando || alDia) return;
  armando = true;
  alDia = true;
  const inicio = performance.now();
  const pedido = { ajustes: null, titulo: null, autor: null, lugar: editor.lugar() };
  const compuesta = await visor.componer(pedido);
  tardanza = performance.now() - inicio;
  armando = false;
  if (compuesta) ponerAqui(compuesta.lugar);
  if (!alDia) cambio();
  else if (pendiente !== null) void seguir(pendiente);
  pendiente = null;
}

/** Si el párrafo sigue donde estaba, no hay por qué mover lo que alguien esté viendo. */
function ponerAqui(lugar: LugarImpreso) {
  const seMovio = lugar.pagina !== aqui?.pagina || lugar.altura !== aqui.altura;
  aqui = lugar;
  visor.senalar(lugar, seMovio);
}

/** Muestra en el PDF el párrafo de esta palabra. */
async function seguir(palabra: number) {
  if (armando) pendiente = palabra;
  const turno = visor.compuesta()?.turno;
  if (cara !== "vista" || armando || turno === undefined) return;
  const lugar = await invoke<LugarImpreso>("lugar_en_vista", { turno, palabra }).catch(() => null);
  if (lugar && turno === visor.compuesta()?.turno) ponerAqui(lugar);
}

for (const nueva of ["original", "vista"] as const) {
  // Tocar un botón no debe quitar el cursor del texto.
  botones[nueva].addEventListener("mousedown", (evento) => evento.preventDefault());
  botones[nueva].addEventListener("click", () => void alternar(nueva));
}
buscar("ampliar").addEventListener("click", async () => {
  await editor.guardar();
  const pedido = { ajustes: null, titulo: null, autor: null, lugar: editor.lugar() };
  if (await vista.abrir(pedido, visor.pagina())) alExportar();
});
revision.cuandoCambieElTexto(cambio);
revision.cuandoSeSenale((palabra) => void seguir(palabra));
// Al cerrar la búsqueda, que ocupa el mismo lugar.
new ResizeObserver(() => void armar()).observe(impresas);
