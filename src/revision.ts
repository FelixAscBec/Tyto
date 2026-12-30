import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { message } from "@tauri-apps/plugin-dialog";
import { buscar, crear } from "./dom";
import * as editor from "./editor";
import * as paginas from "./paginas";
import * as texto from "./texto";
import type { Accion, Aviso, Detalle, Palabra, TipoDeParrafo } from "./tipos";

const mesa = buscar<HTMLFormElement>("mesa");
const recortes = buscar("recortes");
const motivo = buscar("motivo");
const campo = buscar<HTMLInputElement>("palabra");
const sugerencias = buscar("sugerencias");
const guardar = buscar<HTMLButtonElement>("guardar");
const enTodas = buscar<HTMLButtonElement>("en-todas");
const signos = buscar<HTMLButtonElement>("signos");
const vocabulario = buscar<HTMLButtonElement>("vocabulario");
const parrafo = buscar<HTMLButtonElement>("parrafo");
const tipo = buscar<HTMLSelectElement>("tipo");
const campoTipo = buscar("campo-tipo");
const cambiarImagen = buscar<HTMLButtonElement>("mesa-cambiar-imagen");
const imagenOriginal = buscar<HTMLButtonElement>("mesa-imagen-original");
const editarParrafo = buscar<HTMLButtonElement>("editar-parrafo");
const contador = buscar("dudas");
const cuenta = buscar("cuenta");
const cuantasResueltas = buscar("resueltas");
const avance = buscar<HTMLProgressElement>("avance-dudas");
const anterior = buscar<HTMLButtonElement>("anterior");
const siguiente = buscar<HTMLButtonElement>("siguiente");
const deshacer = buscar<HTMLButtonElement>("deshacer");
const rehacer = buscar<HTMLButtonElement>("rehacer");

let elegida: number | null = null;
let detalle: Detalle | null = null;
let version = 0;
let recuerdo: number | undefined;
/** Primera palabra que tocó el último cambio del texto. */
let ultimoCambio: number | null = null;
/** Quien espera a que la pantalla muestre cierta versión del texto. */
let esperas: { version: number; listo: () => void }[] = [];
/** Las correcciones van de una en una, en el orden en que se pidieron. */
let turno: Promise<unknown> = Promise.resolve();
const alCambiar: (() => void)[] = [];
const alSenalar: ((id: number) => void)[] = [];

export const versionActual = () => version;
export const cuandoCambieElTexto = (hacer: () => void) => alCambiar.push(hacer);
/** Llama a `hacer` con la palabra en la que se empieza a trabajar. */
export const cuandoSeSenale = (hacer: (id: number) => void) => alSenalar.push(hacer);

export function empezar() {
  clearTimeout(recuerdo);
  version = 0;
  esperas = [];
  cerrar();
  texto.vaciar();
  paginas.vaciar();
  contador.hidden = true;
}

export function actualizar(aviso: Extract<Aviso, { evento: "texto" }>) {
  ultimoCambio = texto.cambiar(aviso.cambios, aviso.pedido);
  version = aviso.version;
  deshacer.disabled = !aviso.deshacer;
  rehacer.disabled = !aviso.rehacer;
  // El párrafo de la palabra elegida pudo volver a dibujarse.
  if (elegida !== null && texto.palabra(elegida)) texto.resaltar(elegida);
  contar(aviso.dudas, aviso.resueltas);
  esperas = esperas.filter((espera) => {
    if (espera.version > version) return true;
    espera.listo();
    return false;
  });
  // Numerar las notas puede no cambiar nada.
  if (aviso.cambios.length > 0) for (const hacer of alCambiar) hacer();
}

/** Guarda lo que se esté escribiendo, hace la corrección y espera a verla. Devuelve si se pudo. */
export async function revisar(accion: Accion): Promise<boolean> {
  await editor.guardar();
  return mandar(() => accion);
}

/**
 * Hace una corrección cuando terminen las anteriores y espera a verla en pantalla. La arma hasta
 * entonces, y no manda nada si es `null`.
 */
export const mandar = (armar: () => Accion | null) =>
  enTurno(async () => {
    const accion = armar();
    return accion && invoke<number>("revisar", { accion, version });
  });

export const reemplazarImagen = (id: number, ruta: string) =>
  enTurno(() => invoke<number>("reemplazar_imagen", { id, ruta }));

/** Sin `despuesDe`, van al principio del libro. */
export const agregarImagenes = (despuesDe: number | null, rutas: string[]) =>
  enTurno(() => invoke<number>("agregar_imagenes", { despuesDe, rutas }));

function enTurno(pedir: () => Promise<number | null>): Promise<boolean> {
  const hacer = async () => {
    try {
      const nueva = await pedir();
      if (nueva !== null && nueva > version) {
        await new Promise<void>((listo) => esperas.push({ version: nueva, listo }));
      }
      return true;
    } catch (error) {
      await message(String(error), { title: "Tyto", kind: "error" });
      return false;
    }
  };
  const resultado = turno.then(hacer);
  turno = resultado;
  return resultado;
}

export async function elegir(id: number) {
  // Al editar, el cursor hace las veces de la mesa.
  if (editor.editando()) {
    await editor.guardar();
    senalar(id);
    return texto.ponerCursorEn(id);
  }
  const palabra = texto.palabra(id);
  if (!palabra) return;
  elegida = id;
  detalle = null;
  estarEn(id);
  texto.resaltar(id);
  paginas.marcar(palabra.lugares);
  // Una imagen que se agregó no está en la foto: su lugar es el de la palabra que tiene antes.
  const lugares = texto.parrafoCon(id)?.agregada ? [] : palabra.lugares;
  recortes.replaceChildren(...lugares.map(paginas.recortar).filter((r) => r !== null));
  campo.value = palabra.texto;
  const recorte = texto.nombreDeRecorte(texto.tipoDe(id));
  campo.placeholder = recorte ? "Descripción" : "";
  campo.setAttribute("aria-label", recorte ? "Descripción" : "Texto correcto");
  campoTipo.hidden = recorte !== "";
  tipo.value = texto.tipoDe(id) ?? "texto";
  ponerBotonGuardar();
  sugerencias.replaceChildren();
  ponerMotivo(palabra);
  enTodas.hidden = signos.hidden = true;
  // Estos no se esconden mientras llega el detalle: los demás cambiarían de lugar bajo el cursor.
  vocabulario.hidden = parrafo.hidden = editarParrafo.hidden = recorte !== "";
  vocabulario.disabled = parrafo.disabled = true;
  cambiarImagen.hidden = recorte === "";
  imagenOriginal.hidden = !texto.parrafoCon(id)?.reemplazada;
  mesa.hidden = false;
  // Al abrirse, la mesa puede tapar la palabra.
  texto.resaltar(id);
  campo.focus();
  campo.select();

  const nuevo = await invoke<Detalle | null>("detalle", { id });
  if (elegida !== id || !nuevo) return;
  detalle = nuevo;
  ponerMotivo(palabra);
  ponerOpciones(palabra);
}

/** Avisa en qué palabra se está trabajando, y la recuerda. */
export function estarEn(id: number) {
  recordar(id);
  for (const hacer of alSenalar) hacer(id);
}

/** Recuerda el lugar para volver a él al abrir el libro otra vez. */
export function recordar(id: number) {
  clearTimeout(recuerdo);
  recuerdo = setTimeout(() => {
    // El libro pudo cerrarse mientras tanto. No recordar el lugar no estropea nada.
    if (texto.palabra(id)) invoke("recordar_lugar", { id }).catch(() => {});
  }, 600);
}

/** Muestra la palabra en los dos lados sin abrir la mesa, para no quitarle el teclado a nadie. */
export function senalar(id: number) {
  const palabra = texto.palabra(id);
  if (!palabra) return;
  cerrar();
  texto.resaltar(id);
  paginas.marcar(palabra.lugares);
  for (const hacer of alSenalar) hacer(id);
}

export function cerrar() {
  elegida = null;
  detalle = null;
  mesa.hidden = true;
  texto.resaltar(null);
  paginas.marcar([]);
}

function ponerMotivo({ id, duda }: Palabra) {
  const recorte = texto.nombreDeRecorte(texto.tipoDe(id));
  if (recorte) {
    const parrafo = texto.parrafoCon(id);
    const cual = parrafo?.agregada
      ? "La agregaste tú"
      : `Saldrá ${parrafo?.reemplazada ? "la que pusiste" : "como está en la foto"}`;
    motivo.textContent = `${recorte}. ${cual}. Si la describes, también servirá a quien no puede verla.`;
  } else if (duda?.clase === "llamada") {
    motivo.textContent = "Parece la llamada de una nota, pero no se sabe de cuál. Escribe el número de su nota entre paréntesis, como (14).";
  } else if (detalle?.original) {
    motivo.textContent = `El OCR leyó «${detalle.original}».`;
  } else if (duda?.clase === "desconocida") {
    motivo.textContent = "No está en el diccionario.";
  } else if (duda?.clase === "letras") {
    motivo.textContent = "Las letras subrayadas no se leyeron con seguridad.";
  } else if (duda?.clase === "signo") {
    motivo.textContent = {
      exclamacion: "Falta abrir la exclamación. El OCR no conoce el signo ¡.",
      raya: "Parece una raya de diálogo.",
    }[duda.signo];
  } else {
    motivo.textContent = "";
  }
}

function ponerOpciones({ id, duda }: Palabra) {
  if (!detalle) return;
  sugerencias.replaceChildren(
    ...detalle.sugerencias.map((sugerida) => {
      const boton = crear("button", { type: "button", className: "sugerencia" }, sugerida);
      boton.addEventListener("click", () => seguirDespuesDe({ accion: "escribir", id, texto: sugerida }));
      return boton;
    }),
  );
  ponerEnTodas();
  vocabulario.disabled = duda?.clase !== "desconocida";
  if (detalle.empieza_parrafo) ponerIcono(parrafo, "unir", "Unir con el párrafo anterior");
  else ponerIcono(parrafo, "separar", "Empezar párrafo aquí");
  parrafo.disabled = detalle.empieza_parrafo && texto.todas()[0]?.id === id;
  signos.hidden = duda?.clase !== "signo" || detalle.signos_iguales < 2;
  if (duda?.clase === "signo") {
    const nombre = { exclamacion: "exclamaciones", raya: "rayas" }[duda.signo];
    signos.textContent = `Aceptar las ${detalle.signos_iguales} ${nombre}`;
  }
}

const sinCambios = () =>
  elegida !== null && campo.value.trim() === texto.palabra(elegida)?.texto;

/** Deja a la vista uno de los iconos del botón. Su nombre sale al pasar el cursor. */
function ponerIcono(boton: HTMLButtonElement, icono: string, nombre: string) {
  for (const cada of boton.querySelectorAll<SVGElement>("[data-icono]")) {
    cada.toggleAttribute("hidden", cada.dataset.icono !== icono);
  }
  boton.title = nombre;
  boton.setAttribute("aria-label", nombre);
}

/** Aceptar lo que hay y cambiarlo son cosas distintas: el botón dice cuál de las dos va a pasar. */
function ponerBotonGuardar() {
  if (sinCambios()) ponerIcono(guardar, "bien", "Está bien así");
  else ponerIcono(guardar, "guardar", "Guardar y seguir");
  guardar.title += " (Enter)";
}

/** Lo escrito o, si no se ha escrito nada, la primera sugerencia. */
const paraTodas = () => (sinCambios() ? detalle?.sugerencias[0] : campo.value.trim());

function ponerEnTodas() {
  const nuevo = paraTodas();
  enTodas.hidden = !detalle || detalle.iguales < 2 || !nuevo;
  enTodas.textContent = `Cambiar las ${detalle?.iguales} por «${nuevo}»`;
}

/** Con las flechas se recorren las sugerencias sin soltar el teclado. */
function probarSugerencia(sentido: 1 | -1) {
  if (elegida === null || !detalle?.sugerencias.length) return;
  const opciones = [texto.palabra(elegida)?.texto ?? "", ...detalle.sugerencias];
  const aqui = Math.max(0, opciones.indexOf(campo.value));
  campo.value = opciones[(aqui + sentido + opciones.length) % opciones.length] ?? "";
  campo.dispatchEvent(new Event("input"));
}

/** Corrige y pasa a la duda que sigue, que es lo que hace quien revisa un libro. */
async function seguirDespuesDe(accion: Accion) {
  if (elegida === null) return;
  const lista = texto.todas();
  const aqui = lista.findIndex((p) => p.id === elegida);
  // Al llegar al final vuelve a empezar, por si quedó alguna antes.
  const despues = [...lista.slice(aqui + 1), ...lista.slice(0, aqui)].map((p) => p.id);
  if (!(await revisar(accion))) return;
  // La corrección pudo resolver también las siguientes.
  const proxima = despues.find((id) => texto.palabra(id)?.duda);
  if (proxima === undefined) cerrar();
  else await elegir(proxima);
}

/** Corrige sin moverse de la palabra. */
async function quedarseDespuesDe(accion: Accion) {
  const id = elegida;
  if (!(await revisar(accion)) || id === null) return;
  if (texto.palabra(id)) await elegir(id);
  else cerrar();
}

/** Lleva a la palabra que volvió a cambiar: puede estar lejos de lo que se ve. */
async function volverAtras(accion: "deshacer" | "rehacer") {
  if (!(await revisar({ accion }))) return;
  if (ultimoCambio !== null) await elegir(ultimoCambio);
}

export const irALaPrimeraDuda = async () => {
  await editor.editar(false);
  const primera = texto.dudas()[0];
  if (primera) await elegir(primera.id);
};

function saltar(sentido: 1 | -1) {
  const lista = texto.todas();
  const dudas = lista.filter((p) => p.duda || p.id === elegida);
  if (dudas.length === 0) return;
  const aqui = dudas.findIndex((p) => p.id === elegida);
  const inicio = aqui === -1 && sentido === -1 ? 0 : aqui;
  // Al llegar al final vuelve a empezar.
  const destino = dudas[(inicio + sentido + dudas.length) % dudas.length];
  if (destino) void elegir(destino.id);
}

function contar(faltan: number, resueltas: number) {
  // Sin texto todavía no se sabe si hay dudas.
  contador.hidden = texto.todas().length === 0;
  cuenta.textContent =
    faltan === 0 ? "Sin dudas pendientes" : faltan === 1 ? "1 duda por resolver" : `${faltan} dudas por resolver`;
  cuantasResueltas.textContent = resueltas === 1 ? "1 resuelta" : `${resueltas} resueltas`;
  avance.max = Math.max(1, faltan + resueltas);
  avance.value = faltan === 0 ? avance.max : resueltas;
  anterior.disabled = siguiente.disabled = faltan === 0;
}

mesa.addEventListener("submit", (evento) => {
  evento.preventDefault();
  if (elegida === null) return;
  void seguirDespuesDe(
    sinCambios()
      ? { accion: "aceptar", id: elegida }
      : { accion: "escribir", id: elegida, texto: campo.value },
  );
});

campo.addEventListener("input", () => {
  ponerBotonGuardar();
  ponerEnTodas();
});
campo.addEventListener("keydown", (evento) => {
  if (evento.altKey || (evento.key !== "ArrowDown" && evento.key !== "ArrowUp")) return;
  evento.preventDefault();
  probarSugerencia(evento.key === "ArrowDown" ? 1 : -1);
});
enTodas.addEventListener("click", () => {
  const nuevo = paraTodas();
  if (elegida === null || !nuevo) return;
  void seguirDespuesDe({ accion: "escribir_en_todas", id: elegida, texto: nuevo });
});
signos.addEventListener("click", () => {
  const duda = elegida === null ? null : texto.palabra(elegida)?.duda;
  if (duda?.clase === "signo") void seguirDespuesDe({ accion: "aceptar_signos", signo: duda.signo });
});
vocabulario.addEventListener("click", () => {
  if (elegida !== null) void seguirDespuesDe({ accion: "agregar_al_vocabulario", id: elegida });
});
parrafo.addEventListener("click", () => {
  if (elegida === null || !detalle) return;
  const accion = detalle.empieza_parrafo ? "unir_parrafo" : "separar_parrafo";
  void quedarseDespuesDe({ accion, id: elegida });
});
tipo.addEventListener("change", async () => {
  const id = elegida;
  if (id === null) return;
  // Sin volver a elegir la palabra: el teclado se queda en la lista, por si se quiere otra opción.
  await revisar({ accion: "cambiar_tipo", ids: [id], tipo: tipo.value as TipoDeParrafo });
  if (elegida === id) tipo.value = texto.tipoDe(id) ?? "texto";
});
buscar("quitar").addEventListener("click", () => {
  if (elegida !== null) void seguirDespuesDe({ accion: "escribir", id: elegida, texto: "" });
});
cambiarImagen.addEventListener("click", async () => {
  const id = elegida;
  if (id === null) return;
  await editor.reemplazarImagen(id);
  if (elegida === id) await elegir(id);
});
imagenOriginal.addEventListener("click", () => {
  if (elegida !== null) {
    void quedarseDespuesDe({ accion: "poner_imagen", id: elegida, archivo: null });
  }
});
editarParrafo.addEventListener("click", async () => {
  const id = elegida;
  if (id === null) return;
  await editor.editar(true);
  texto.ponerCursorEn(id);
});
buscar("cerrar-mesa").addEventListener("click", cerrar);
anterior.addEventListener("click", () => saltar(-1));
siguiente.addEventListener("click", () => saltar(1));
deshacer.addEventListener("click", () => void volverAtras("deshacer"));
rehacer.addEventListener("click", () => void volverAtras("rehacer"));

/** Mientras se escribe en un campo, deshacer es deshacer lo escrito. */
export function pedirDeshacer(accion: "deshacer" | "rehacer") {
  const activo = document.activeElement;
  const escribiendo =
    activo instanceof HTMLInputElement && (activo === campo ? !sinCambios() : activo.value !== "");
  if (escribiendo) document.execCommand(accion === "deshacer" ? "undo" : "redo");
  // Lo que se acaba de escribir en el editor puede no estar guardado todavía.
  else void editor.guardar().then(() => {
    if (!(accion === "deshacer" ? deshacer : rehacer).disabled) void volverAtras(accion);
  });
}

// En macOS las teclas de deshacer llegan por el menú.
void listen("deshacer", () => pedirDeshacer("deshacer"));
void listen("rehacer", () => pedirDeshacer("rehacer"));

document.addEventListener("keydown", (evento) => {
  const comando = evento.metaKey || evento.ctrlKey;
  if (evento.key === "Escape" && elegida !== null) {
    cerrar();
  } else if (evento.altKey && (evento.key === "ArrowDown" || evento.key === "ArrowUp")) {
    evento.preventDefault();
    saltar(evento.key === "ArrowDown" ? 1 : -1);
  } else if (comando && evento.key.toLowerCase() === "z") {
    evento.preventDefault();
    pedirDeshacer(evento.shiftKey ? "rehacer" : "deshacer");
  }
});

texto.alMoverse(recordar);
texto.alElegir((id) => void elegir(id));
paginas.alElegir(texto.todas, (id) => void elegir(id));
