import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open } from "@tauri-apps/plugin-dialog";
import * as busqueda from "./busqueda";
import { buscar } from "./dom";
import * as paginas from "./paginas";
import * as revision from "./revision";
import type { Aviso } from "./tipos";

const inicio = buscar("inicio");
const lectura = buscar("lectura");
const error = buscar("error");
const nombre = buscar("nombre");
const avance = buscar("avance");
const barra = buscar<HTMLProgressElement>("barra");
const detener = buscar<HTMLButtonElement>("detener");

/** Cambia con cada PDF, para ignorar los avisos atrasados del anterior. */
let lecturaActual = 0;

async function elegir() {
  const ruta = await open({ filters: [{ name: "PDF", extensions: ["pdf"] }] });
  if (ruta) await leer(ruta);
}

/** Tyto todavía no guarda: hay que avisar antes de perder el trabajo. */
async function sePuedePerder(): Promise<boolean> {
  if (!revision.sinGuardar()) return true;
  return ask("Tyto todavía no guarda los libros. Si sigues, se pierden tus correcciones.", {
    title: "¿Perder las correcciones?",
    kind: "warning",
    okLabel: "Perderlas",
    cancelLabel: "Volver al libro",
  });
}

async function leer(ruta: string) {
  if (!(await sePuedePerder())) return;
  const esta = ++lecturaActual;
  revision.empezar();
  busqueda.cerrar();
  error.hidden = true;
  inicio.hidden = true;
  lectura.hidden = false;
  nombre.textContent = ruta.split(/[\\/]/).pop() ?? ruta;
  avance.textContent = "Abriendo el PDF…";
  barra.removeAttribute("value");
  barra.hidden = false;
  detener.hidden = false;
  detener.disabled = false;

  const avisos = new Channel<Aviso>();
  avisos.onmessage = (aviso) => {
    if (esta === lecturaActual) atender(aviso);
  };
  await invoke("leer_pdf", { ruta, avisos });
}

function atender(aviso: Aviso) {
  switch (aviso.evento) {
    case "abierto":
      barra.max = aviso.paginas;
      avance.textContent = `Leyendo la página 1 de ${aviso.paginas}`;
      break;
    case "hoja":
      paginas.agregar(aviso);
      break;
    case "texto":
      revision.actualizar(aviso);
      break;
    case "pagina_leida":
      avanzar(aviso.pagina);
      break;
    case "pagina_fallida":
      paginas.agregarFallo(aviso.pagina, aviso.mensaje);
      avanzar(aviso.pagina);
      break;
    case "terminado":
      terminar(aviso.detenido);
      break;
    case "error":
      lectura.hidden = true;
      inicio.hidden = false;
      error.textContent = aviso.mensaje;
      error.hidden = false;
      break;
  }
}

function avanzar(leidas: number) {
  barra.value = leidas;
  if (leidas < barra.max) avance.textContent = `Leyendo la página ${leidas + 1} de ${barra.max}`;
}

function terminar(detenido: boolean) {
  const total = barra.max === 1 ? "1 página" : `${barra.max} páginas`;
  avance.textContent = detenido
    ? `Detenido en la página ${barra.value} de ${barra.max}`
    : `${total}, lectura terminada`;
  barra.hidden = true;
  detener.hidden = true;
}

buscar("elegir").addEventListener("click", elegir);
buscar("otro").addEventListener("click", elegir);
detener.addEventListener("click", () => {
  detener.disabled = true;
  avance.textContent = "Terminando la página…";
  void invoke("detener");
});

void getCurrentWindow().onCloseRequested(async (evento) => {
  if (!(await sePuedePerder())) evento.preventDefault();
});

void getCurrentWebview().onDragDropEvent(({ payload }) => {
  inicio.classList.toggle("soltar", payload.type === "enter" || payload.type === "over");
  if (payload.type !== "drop") return;
  const pdf = payload.paths.find((ruta) => ruta.toLowerCase().endsWith(".pdf"));
  if (pdf) {
    void leer(pdf);
  } else {
    error.textContent = "Ese archivo no es un PDF.";
    error.hidden = false;
  }
});
