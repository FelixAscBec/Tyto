import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import "./acerca";
import * as biblioteca from "./biblioteca";
import * as busqueda from "./busqueda";
import * as configuracion from "./configuracion";
import * as editor from "./editor";
import * as exportacion from "./exportacion";
import { buscar, crear } from "./dom";
import * as lado from "./lado";
import logo from "./logo.svg?raw";
import * as orden from "./orden";
import * as paginas from "./paginas";
import * as revision from "./revision";
import type { Aviso, Ficha } from "./tipos";

// La computadora no debe «corregir» lo que se escribe: aquí las erratas se respetan.
for (const campo of document.querySelectorAll("input")) {
  campo.autocomplete = "off";
  campo.spellcheck = false;
  campo.setAttribute("autocorrect", "off");
  campo.setAttribute("autocapitalize", "off");
}

for (const lugar of document.querySelectorAll("[data-logo]")) lugar.innerHTML = logo;

const estante = buscar("biblioteca");
const lectura = buscar("lectura");
const nombre = buscar("nombre");
const avance = buscar("avance");
const barra = buscar<HTMLProgressElement>("barra");
const pausa = buscar<HTMLButtonElement>("pausa");
const agregarPaginas = buscar<HTMLButtonElement>("agregar-paginas");
const exportar = buscar<HTMLButtonElement>("exportar");

/** El libro cargado en la ventana. Sigue cargado, y leyéndose, al volver a la biblioteca. */
let abierto: number | null = null;
/** Cambia con cada libro, para ignorar los avisos atrasados del anterior. */
let turno = 0;
let leyendo = false;
/** Lo último que se supo del libro abierto. */
let ficha: Ficha | null = null;

function mostrar(vista: "biblioteca" | "lectura" | "orden") {
  estante.hidden = vista !== "biblioteca";
  lectura.hidden = vista !== "lectura";
}

async function irALaBiblioteca() {
  await editor.guardar();
  await biblioteca.actualizar();
  mostrar("biblioteca");
}

async function abrirLibro(id: number) {
  biblioteca.decir(null);
  nombre.textContent = biblioteca.titulo(id);
  if (id === abierto) {
    mostrar("lectura");
    // El título o el autor pudieron cambiarse en la biblioteca.
    lado.cambio();
    return;
  }
  await editor.editar(false);
  abierto = id;
  const este = ++turno;
  biblioteca.nadieLee();
  revision.empezar();
  lado.empezar();
  busqueda.cerrar();
  avance.textContent = "Abriendo el libro…";
  barra.hidden = pausa.hidden = agregarPaginas.hidden = exportar.hidden = true;
  mostrar("lectura");

  const avisos = new Channel<Aviso>();
  avisos.onmessage = (aviso) => {
    if (este === turno) atender(aviso);
  };
  await invoke("abrir_libro", { id, avisos });
}

function atender(aviso: Aviso) {
  switch (aviso.evento) {
    case "hoja":
      paginas.agregar(aviso);
      break;
    case "texto":
      revision.actualizar(aviso);
      break;
    case "pagina_fallida":
      paginas.agregarFallo(aviso.pagina, aviso.mensaje);
      break;
    case "retomado":
      agregarPaginas.hidden = exportar.hidden = false;
      ponerAvance(aviso.ficha, false);
      void retomar(aviso.lugar);
      break;
    case "avance":
      ponerAvance(aviso.ficha, aviso.leyendo);
      biblioteca.cambiarFicha(aviso.ficha, aviso.leyendo);
      break;
    case "lectura_detenida": {
      const fallo = `La lectura se detuvo. ${aviso.mensaje}`;
      avance.replaceChildren(crear("span", { className: "fallo" }, fallo));
      avance.title = fallo;
      biblioteca.decir(fallo);
      break;
    }
    case "error":
      abierto = null;
      turno++;
      biblioteca.nadieLee();
      biblioteca.decir(aviso.mensaje);
      void irALaBiblioteca();
      break;
  }
}

/** Deja el libro listo para seguir donde se quedó, de la manera que se eligió. */
async function retomar(lugar: number | null) {
  const editar = configuracion.configuracion()?.al_abrir === "editar";
  if (editar) await editor.editar(true);
  if (lugar === null) return;
  // Al editar, además de señalar la palabra, pone ahí el cursor.
  if (editar) await revision.elegir(lugar);
  else revision.senalar(lugar);
}

function ponerAvance(nueva: Ficha, sigue: boolean) {
  leyendo = sigue;
  ficha = nueva;
  exportar.disabled = ficha.leidas === ficha.fallidas;
  lado.permitir(!exportar.disabled);
  const falta = ficha.leidas < ficha.paginas;
  nombre.textContent = ficha.titulo;
  avance.title = "";
  barra.hidden = pausa.hidden = !falta;
  barra.max = ficha.paginas;
  barra.value = ficha.leidas;
  pausa.disabled = false;
  pausa.textContent = leyendo ? "Pausar" : ficha.leidas === 0 ? "Empezar a leer" : "Seguir leyendo";
  // Al terminar la última página, la lectura sigue abierta un momento.
  if (leyendo && falta) avance.textContent = `Leyendo la página ${ficha.leidas + 1} de ${ficha.paginas}`;
  else if (falta) avance.textContent = `Leídas ${ficha.leidas} de ${ficha.paginas} páginas`;
  else avance.textContent = ficha.paginas === 1 ? "1 página" : `${ficha.paginas} páginas`;
  const fallo = biblioteca.sinLeer(ficha);
  if (fallo) avance.append(" · ", crear("span", { className: "fallo" }, fallo));
}

async function crearDePdf(rutas: string[]) {
  let primero: number | null = null;
  const fallos: string[] = [];
  for (const ruta of rutas) {
    await invoke<number>("crear_de_pdf", { ruta }).then(
      (id) => (primero ??= id),
      (error) => fallos.push(`${ruta.split(/[\\/]/).pop()}: ${error}`),
    );
  }
  await biblioteca.actualizar();
  // Con un libro abierto delante no se vería lo que falló.
  if (fallos.length > 0) biblioteca.decir(fallos.join(". "));
  else if (primero !== null) await abrirLibro(primero);
}

async function crearDeFotos(rutas: string[]) {
  mostrar("orden");
  const resultado = await orden.ordenar(rutas);
  if (!resultado) return irALaBiblioteca();
  const id = await intentar(() => invoke<number>("crear_de_fotos", resultado));
  await irALaBiblioteca();
  if (id !== null) await abrirLibro(id);
}

/** Si algo falla, lo explica en la biblioteca y devuelve `null`. */
async function intentar<T>(hacer: () => Promise<T>): Promise<T | null> {
  try {
    biblioteca.decir(null);
    return await hacer();
  } catch (error) {
    biblioteca.decir(String(error));
    return null;
  }
}

/** De clara a oscura y al revés. Para seguir a la computadora está la configuración. */
const apariencia = matchMedia("(prefers-color-scheme: dark)");
// Se pregunta otra vez cada vez: la de arriba no se pone al día hasta que la ventana se dibuja.
const laOtra = () =>
  matchMedia("(prefers-color-scheme: dark)").matches ? "clara" : "oscura";
const tema = buscar("tema");
const nombrarTema = () => {
  tema.title = `Cambiar a la apariencia ${laOtra()}`;
};
nombrarTema();
apariencia.addEventListener("change", nombrarTema);
tema.addEventListener("click", () => intentar(() => configuracion.vestir(laOtra())));

buscar("volver").addEventListener("click", irALaBiblioteca);
buscar("nuevo").addEventListener("click", async () => {
  const filters = [{ name: "PDF o fotos", extensions: ["pdf", ...orden.FOTOS] }];
  const rutas = await open({ multiple: true, filters });
  if (rutas) await agregarLibros(rutas);
});
pausa.addEventListener("click", async () => {
  pausa.disabled = true;
  avance.textContent = leyendo ? "Terminando la página…" : "Preparando la lectura…";
  await invoke(leyendo ? "pausar" : "seguir_leyendo");
});
agregarPaginas.addEventListener("click", async () => {
  const rutas = await orden.elegirFotos();
  if (rutas.length === 0) return;
  mostrar("orden");
  const resultado = await orden.ordenar(rutas, ficha?.paginas);
  mostrar("lectura");
  if (!resultado) return;
  const fallo = await invoke<null>("agregar_fotos", { rutas: resultado.rutas }).catch(String);
  if (fallo) {
    await irALaBiblioteca();
    biblioteca.decir(fallo);
  }
});

async function exportarLibro() {
  if (!ficha) return;
  await editor.guardar();
  const datos = await exportacion.abrir(ficha);
  // El título y el autor se pudieron cambiar ahí.
  if (ficha) ponerAvance({ ...ficha, ...datos }, leyendo);
  // Y también el diseño.
  lado.cambio();
  await biblioteca.actualizar();
}

exportar.addEventListener("click", () => void exportarLibro());
lado.cuandoSeExporte(() => {
  exportacion.ponerFormato("pdf");
  void exportarLibro();
});

biblioteca.empezar(
  (id) => void abrirLibro(id),
  (id) => {
    if (id !== abierto) return;
    abierto = null;
    turno++;
  },
);
configuracion.cuandoCambie(({ formato }) => {
  exportacion.ponerFormato(formato);
  lado.cambio();
});
void configuracion
  .cargar()
  .catch((error) => biblioteca.decir(String(error)))
  .then(irALaBiblioteca);

void getCurrentWebview().onDragDropEvent(({ payload }) => {
  estante.classList.toggle("soltar", payload.type === "enter" || payload.type === "over");
  // Solo en la biblioteca: en medio de una corrección sería una sorpresa.
  if (payload.type === "drop" && !estante.hidden) void agregarLibros(payload.paths);
});

/** Un libro por cada PDF, o uno solo con todas las fotos. */
async function agregarLibros(rutas: string[]) {
  const pdfs = rutas.filter((ruta) => ruta.toLowerCase().endsWith(".pdf"));
  if (pdfs.length > 0) return crearDePdf(pdfs);
  const fotos = await invoke<string[]>("ordenar_fotos", { rutas });
  if (fotos.length > 0) await crearDeFotos(fotos);
  else biblioteca.decir("Tyto abre archivos PDF y fotos JPG, PNG, WebP o HEIC.");
}
