import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import type { Aviso, Parrafo } from "./avisos";

const buscar = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const inicio = buscar("inicio");
const lectura = buscar("lectura");
const error = buscar("error");
const nombre = buscar("nombre");
const avance = buscar("avance");
const barra = buscar<HTMLProgressElement>("barra");
const detener = buscar<HTMLButtonElement>("detener");
const texto = buscar("texto");
const paginas = buscar("paginas");

/** Cambia con cada PDF, para ignorar los avisos atrasados del anterior. */
let lecturaActual = 0;

async function elegir() {
  const ruta = await open({ filters: [{ name: "PDF", extensions: ["pdf"] }] });
  if (ruta) await leer(ruta);
}

async function leer(ruta: string) {
  const esta = ++lecturaActual;
  texto.replaceChildren();
  paginas.replaceChildren();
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
    case "pagina":
      while (texto.children.length > aviso.desde) texto.lastElementChild?.remove();
      texto.append(...aviso.parrafos.map(crearParrafo));
      for (const imagen of aviso.imagenes) {
        agregarPagina(`Página ${aviso.numero}`, imagen, aviso.renglones_perdidos);
      }
      avanzar(aviso.numero);
      break;
    case "pagina_fallida":
      agregarPagina(`Página ${aviso.numero}: ${aviso.mensaje}`);
      avanzar(aviso.numero);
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

function crearParrafo({ tipo, texto, recorte }: Parrafo): HTMLElement {
  if (recorte) {
    const imagen = document.createElement("img");
    imagen.src = convertFileSrc(recorte);
    imagen.alt = { imagen: "Imagen", tabla: "Tabla", formula: "Fórmula" }[tipo as string] ?? "";
    return imagen;
  }
  const etiquetas: Partial<Record<Parrafo["tipo"], string>> = { titulo: "h2", subtitulo: "h3" };
  const parrafo = document.createElement(etiquetas[tipo] ?? "p");
  if (tipo === "nota") parrafo.className = "nota";
  parrafo.textContent = texto;
  return parrafo;
}

function agregarPagina(titulo: string, imagen?: string, renglonesPerdidos = 0) {
  const figura = document.createElement("figure");
  const pie = document.createElement("figcaption");
  pie.textContent = titulo;
  if (imagen) {
    const foto = document.createElement("img");
    foto.src = convertFileSrc(imagen);
    foto.alt = titulo;
    foto.loading = "lazy";
    figura.append(foto);
  } else {
    pie.className = "fallo";
  }
  if (renglonesPerdidos > 0) {
    pie.className = "fallo";
    pie.textContent += ". Puede faltar algún renglón: compárala con el texto.";
  }
  figura.append(pie);
  paginas.append(figura);
}

buscar("elegir").addEventListener("click", elegir);
buscar("otro").addEventListener("click", elegir);
detener.addEventListener("click", () => {
  detener.disabled = true;
  avance.textContent = "Terminando la página…";
  void invoke("detener");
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
