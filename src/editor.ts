import { message, open } from "@tauri-apps/plugin-dialog";
import { buscar, crear } from "./dom";
import { FOTOS, elegirFotos } from "./orden";
import * as paginas from "./paginas";
import * as revision from "./revision";
import * as texto from "./texto";
import type { Punto, Zona } from "./texto";
import type {
  Accion,
  Alineacion,
  CambioDeEstilo,
  Palabra,
  Parrafo,
  Sangria,
  TipoDeParrafo,
} from "./tipos";

/** Cuánto espera a que alguien deje de escribir para guardar. */
const PAUSA = 700;

const listas = [buscar("texto"), buscar("notas")];
const botonRevisar = buscar<HTMLButtonElement>("modo-revisar");
const botonEditar = buscar<HTMLButtonElement>("modo-editar");
const barraDeDudas = buscar("barra-dudas");
const barra = buscar("formato");
const deTexto = buscar("formato-texto");
const deImagen = buscar("formato-imagen");
const tipo = buscar<HTMLSelectElement>("formato-tipo");
const sangria = buscar<HTMLSelectElement>("sangria");
const negrita = buscar<HTMLButtonElement>("negrita");
const cursiva = buscar<HTMLButtonElement>("cursiva");
const letraMenor = buscar<HTMLButtonElement>("letra-menor");
const letraMayor = buscar<HTMLButtonElement>("letra-mayor");
const tamano = buscar<HTMLSelectElement>("letra-tamano");
const espacio = buscar<HTMLButtonElement>("espacio");
const salto = buscar<HTMLButtonElement>("salto");
const agregarFoto = buscar<HTMLButtonElement>("agregar-foto");
const ancho = buscar<HTMLSelectElement>("ancho-imagen");
const imagenOriginal = buscar<HTMLButtonElement>("imagen-original");
const alineaciones = [...barra.querySelectorAll<HTMLButtonElement>("[data-alineacion]")];

let activo = false;
let espera: number | undefined;
/** La imagen que se tocó, por el número de su única palabra. */
let imagen: number | null = null;
/** Dónde estaba el cursor antes de tocar un botón o una lista. */
let recordada: { desde: Punto; hasta: Punto } | null = null;

// Guardar lo escrito

/** Manda a guardar una zona. Se arma al llegarle su turno, con lo último que se escribió. */
function guardarZona(zona: Zona): Promise<boolean> {
  return revision.mandar(() => {
    if (texto.estaGuardada(zona) || !texto.zonasAbiertas().includes(zona)) return null;
    const textos = texto.textosDe(zona);
    zona.enviado = { textos, cuantos: zona.cuantos };
    return { accion: "escribir_parrafos", desde: zona.id, hasta: texto.ultimoDe(zona), textos };
  }).then((se_pudo) => {
    if (!se_pudo) zona.enviado = null;
    return se_pudo;
  });
}

/** Guarda todo lo que se haya escrito y lo dibuja como quedó. */
export async function guardar() {
  clearTimeout(espera);
  const abiertas = [...texto.zonasAbiertas()];
  for (const zona of abiertas) {
    if (await guardarZona(zona)) texto.soltarZona(zona);
  }
  if (abiertas.length > 0) await numerarNotas();
}

/** Lo que se escribió pudo agregar o quitar una nota. Se espera a que nadie escriba, para no moverle el texto. */
const numerarNotas = () =>
  revision.mandar(() => (texto.zonasAbiertas().length === 0 ? { accion: "numerar_notas" } : null));

/** Guarda lo escrito sin quitarle el lugar a quien sigue ahí. */
function guardarSinSoltar() {
  clearTimeout(espera);
  for (const zona of [...texto.zonasAbiertas()]) {
    // Quien vació un párrafo para escribirlo de nuevo no quiere que desaparezca.
    const guardada = zona.soltada || texto.textosDe(zona).length > 0 ? guardarZona(zona) : null;
    if (zona.soltada) void guardada?.then(numerarNotas);
  }
}

function guardarPronto(pausa = PAUSA) {
  clearTimeout(espera);
  espera = setTimeout(guardarSinSoltar, pausa);
}

/** Un acento se escribe en dos teclas: a la mitad no se puede tocar nada. */
let acento = false;

// Escribir

function vaciarSiHaceFalta(elemento: HTMLElement) {
  // Sin esto, un párrafo vacío no mide nada y no se puede escribir en él.
  if (texto.textoDe(elemento) === "") elemento.replaceChildren(crear("br"));
}

/** Lo que hay desde un punto hasta el final de su párrafo, sacado de ahí. */
function sacarDesde(punto: Punto): DocumentFragment {
  const rango = document.createRange();
  rango.selectNodeContents(punto.elemento);
  rango.setStart(...texto.lugarDe(punto));
  return rango.extractContents();
}

/** Borra lo seleccionado, también si abarca varios párrafos. */
function borrar(desde: Punto, hasta: Punto) {
  const zona = texto.abrirZona(desde.elemento, hasta.elemento);
  const resto = sacarDesde(hasta);
  sacarDesde(desde);
  const primero = zona.elementos.indexOf(desde.elemento);
  const ultimo = zona.elementos.indexOf(hasta.elemento);
  for (const sobra of zona.elementos.splice(primero + 1, ultimo - primero)) sobra.remove();
  desde.elemento.append(resto);
  vaciarSiHaceFalta(desde.elemento);
  texto.seleccionar(desde);
  guardarPronto();
}

/** Corta el párrafo en el cursor. */
function cortar({ elemento, letra }: Punto) {
  const zona = texto.abrirZona(elemento);
  const despues = sacarDesde({ elemento, letra });
  // Después de un título se escribe texto. Si solo se cortó, los dos siguen siendo títulos.
  const escribeTexto =
    despues.textContent?.trim() === "" && !elemento.matches(".texto, .nota");
  const nuevo = escribeTexto
    ? crear("p", { className: "texto" })
    : (elemento.cloneNode(false) as HTMLElement);
  delete nuevo.dataset.pagina;
  // El salto de página se queda con la primera mitad.
  nuevo.classList.remove("salto");
  nuevo.append(despues);
  elemento.after(nuevo);
  zona.elementos.splice(zona.elementos.indexOf(elemento) + 1, 0, nuevo);
  vaciarSiHaceFalta(elemento);
  vaciarSiHaceFalta(nuevo);
  texto.seleccionar({ elemento: nuevo, letra: 0 });
  guardarPronto();
}

/** Une dos párrafos seguidos y deja el cursor donde se juntaron. */
function unir(arriba: Element | null, abajo: Element | null) {
  // Una imagen no se une con el texto. Se quita tocándola.
  if (!texto.parrafoEn(arriba) || !texto.parrafoEn(abajo)) return;
  const [primero, segundo] = [arriba as HTMLElement, abajo as HTMLElement];
  const zona = texto.abrirZona(primero, segundo);
  const [antes, despues] = [texto.textoDe(primero), texto.textoDe(segundo)];
  if (antes === "") primero.replaceChildren();
  // «Dijo.» y «Pasa.» son dos palabras aunque ninguna traiga el espacio.
  const separar = antes !== "" && despues !== "" && !antes.endsWith(" ") && !despues.startsWith(" ");
  if (separar) primero.append(" ");
  if (despues !== "") primero.append(...segundo.childNodes);
  segundo.remove();
  zona.elementos.splice(zona.elementos.indexOf(segundo), 1);
  vaciarSiHaceFalta(primero);
  texto.seleccionar({ elemento: primero, letra: antes.length + (separar ? 1 : 0) });
  guardarPronto();
}

/** Escribe donde está el cursor, en lugar de lo seleccionado. */
function escribir(escrito: string) {
  const actual = texto.seleccion();
  if (!actual) return;
  if (!getSelection()?.isCollapsed) borrar(actual.desde, actual.hasta);
  // No todos los navegadores avisan con «beforeinput» de lo que se escribe así.
  texto.abrirZona(actual.desde.elemento);
  document.execCommand("insertText", false, escrito);
}

function pegar(pegado: string) {
  // Si separa los párrafos con renglones en blanco, un renglón nuevo es solo por falta de espacio.
  const conBlancos = /\n\s*\n/.test(pegado.trim());
  const parrafos = pegado
    .replaceAll("\r", "")
    .split(conBlancos ? /\n\s*\n/ : /\n/)
    .map((p) => p.replace(/\s+/g, " "))
    .filter((p) => p.trim() !== "");
  parrafos.forEach((parrafo, i) => {
    const cursor = i > 0 ? texto.seleccion() : null;
    if (cursor) cortar(cursor.hasta);
    escribir(parrafos.length > 1 ? parrafo.trim() : parrafo);
  });
}

function antesDeEscribir(evento: InputEvent) {
  const que = evento.inputType;
  if (que.includes("Composition")) return;
  const actual = texto.seleccion();
  // Fuera de un párrafo no se escribe.
  if (!actual) return evento.preventDefault();
  const { desde, hasta } = actual;
  const varios = desde.elemento !== hasta.elemento;
  const vacia = !varios && desde.letra === hasta.letra;
  const propio = (hacer: () => void) => {
    evento.preventDefault();
    hacer();
  };
  if (que.startsWith("format")) {
    return propio(() => {
      if (que === "formatBold") void darEnfasis("negrita");
      if (que === "formatItalic") void darEnfasis("cursiva");
    });
  }
  if (que === "historyUndo" || que === "historyRedo") {
    return propio(() => revision.pedirDeshacer(que === "historyUndo" ? "deshacer" : "rehacer"));
  }
  if (que === "insertParagraph" || que === "insertLineBreak") {
    return propio(() => {
      if (!vacia) borrar(desde, hasta);
      cortar(desde);
    });
  }
  // Se atienden en «paste». Arrastrar texto de un lado a otro lo desordenaría.
  if (que === "insertFromPaste" || que === "insertFromDrop" || que === "deleteByDrag") {
    return propio(() => {});
  }
  if (que.startsWith("delete")) {
    const alFinal = desde.letra === texto.textoDe(desde.elemento).length;
    if (!vacia) return propio(() => borrar(desde, hasta));
    const siguiente = desde.elemento.nextElementSibling;
    // Entre dos páginas, lo primero que se borra es el salto.
    if (que.endsWith("Backward") && desde.letra === 0) {
      return propio(() => {
        if (tieneSalto(desde.elemento)) void ponerSalto((actual) => actual, false);
        else unir(desde.elemento.previousElementSibling, desde.elemento);
      });
    }
    if (que.endsWith("Forward") && alFinal) {
      return propio(() => {
        if (tieneSalto(siguiente)) void ponerSalto((actual) => actual.nextElementSibling, false);
        else unir(desde.elemento, siguiente);
      });
    }
  }
  if (!vacia) {
    // Lo seleccionado puede llegar hasta otro párrafo, y el navegador los mezclaría a su manera.
    return propio(() => {
      borrar(desde, hasta);
      if (evento.data) escribir(evento.data);
    });
  }
  if (texto.entreParrafos()) {
    return propio(() => {
      texto.seleccionar(desde);
      if (evento.data) escribir(evento.data);
    });
  }
  // Lo demás es escribir o borrar dentro de un párrafo, que el navegador hace bien.
  texto.abrirZona(desde.elemento);
}

for (const lista of listas) {
  lista.addEventListener("beforeinput", (evento) => {
    // A la mitad de un acento el navegador no deja cambiar nada.
    if (activo && !evento.isComposing) antesDeEscribir(evento);
  });
  lista.addEventListener("input", () => {
    if (!activo) return;
    const actual = texto.seleccion();
    if (actual) vaciarSiHaceFalta(actual.desde.elemento);
    if (!acento) guardarPronto();
  });
  lista.addEventListener("compositionstart", () => {
    const actual = texto.seleccion();
    if (!activo || !actual) return;
    acento = true;
    clearTimeout(espera);
    if (!getSelection()?.isCollapsed) borrar(actual.desde, actual.hasta);
    else if (texto.entreParrafos()) texto.seleccionar(actual.desde);
    clearTimeout(espera);
    texto.abrirZona(actual.desde.elemento);
  });
  lista.addEventListener("compositionend", () => {
    acento = false;
    if (activo) guardarPronto();
  });
  lista.addEventListener("paste", (evento) => {
    if (!activo) return;
    evento.preventDefault();
    const pegado = evento.clipboardData?.getData("text/plain");
    if (pegado) pegar(pegado);
  });
  lista.addEventListener("click", (evento) => {
    if (!activo) return;
    const tocada = evento.target instanceof HTMLImageElement ? evento.target : null;
    elegirImagen(tocada ? Number(tocada.dataset.id) : null);
  });
  lista.addEventListener("keydown", (evento) => {
    if (activo && imagen !== null && (evento.key === "Backspace" || evento.key === "Delete")) {
      evento.preventDefault();
      void quitarImagen();
      return;
    }
    if (!activo || !(evento.metaKey || evento.ctrlKey) || evento.altKey) return;
    const tecla = evento.key.toLowerCase();
    if (tecla === "enter") {
      evento.preventDefault();
      saltarAqui();
      return;
    }
    if (tecla !== "b" && tecla !== "i") return;
    evento.preventDefault();
    void darEnfasis(tecla === "b" ? "negrita" : "cursiva");
  });
}

// Moverse

/** Al pasar a otro párrafo se guarda el anterior, y la foto sigue al cursor. */
document.addEventListener("selectionchange", () => {
  if (!activo) return;
  const actual = texto.seleccion();
  if (!actual) return;
  if (getSelection()?.isCollapsed && texto.entreParrafos()) return texto.seleccionar(actual.desde);
  recordada = actual;
  imagen = null;
  texto.resaltar(null);
  const aqui = [texto.zonaDe(actual.desde.elemento), texto.zonaDe(actual.hasta.elemento)];
  for (const zona of [...texto.zonasAbiertas()]) {
    if (aqui.includes(zona)) {
      zona.soltada = false;
    } else if (!zona.soltada) {
      texto.soltarZona(zona);
      guardarPronto(0);
    }
  }
  ponerBotones();
});

let senalada: number | null = null;

function senalarEnLaFoto() {
  const [palabra] = texto.palabrasSeleccionadas();
  if (!palabra || palabra.id === senalada) return;
  senalada = palabra.id;
  paginas.marcar(palabra.lugares);
  revision.estarEn(palabra.id);
}

// Dar formato

/** Lo que hay que cambiar: la imagen que se tocó o los párrafos seleccionados. */
function elegidos(): Parrafo[] {
  const deLaImagen = imagen === null ? undefined : texto.parrafoCon(imagen);
  return deLaImagen ? [deLaImagen] : texto.parrafosSeleccionados();
}

const primeras = (parrafos: Parrafo[]) => parrafos.flatMap((p) => p.palabras[0]?.id ?? []);

/** Guarda lo escrito, hace el cambio y devuelve el cursor a su lugar. */
async function hacer(armar: () => Accion | null) {
  const lista = listas.find((l) => !l.hidden);
  if (imagen === null) {
    // En algunos sistemas, tocar una lista de opciones quita el cursor del texto.
    if (!texto.seleccion() && recordada?.desde.elemento.isConnected) {
      texto.seleccionar(recordada.desde, recordada.hasta);
    }
  }
  await guardar();
  const accion = armar();
  if (accion) await revision.mandar(() => accion);
  if (imagen === null) lista?.focus({ preventScroll: true });
  ponerBotones();
}

const darEstilo = (estilo: CambioDeEstilo) =>
  hacer(() => {
    const ids = primeras(elegidos());
    return ids.length > 0 ? { accion: "dar_estilo", ids, estilo } : null;
  });

const darEnfasis = (cual: "cursiva" | "negrita") =>
  hacer(() => {
    const palabras = texto.palabrasSeleccionadas();
    if (palabras.length === 0) return null;
    // Si ya la llevan todas, se quita.
    const poner = !palabras.every((p) => p.enfasis[cual]);
    return { accion: "dar_enfasis", ids: palabras.map((p) => p.id), [cual]: poner };
  });

// Tamaño de la letra

const TAMANOS = [...tamano.options].map((opcion) => Number(opcion.value));
const tamanoDe = (palabra: Palabra) => palabra.enfasis.tamano ?? 100;

const darTamano = (valor: number) =>
  hacer(() => {
    const ids = texto.palabrasOParrafo().map((p) => p.id);
    return ids.length > 0
      ? { accion: "dar_tamano", ids, tamano: valor === 100 ? null : valor }
      : null;
  });

/** El tamaño que sigue al de la primera de estas palabras, si hay otro. */
const tamanoVecino = ([primera]: Palabra[], sentido: 1 | -1): number | undefined =>
  primera && TAMANOS[TAMANOS.indexOf(tamanoDe(primera)) + sentido];

// Saltos de página

const tieneSalto = (elemento: Element | null) => elemento?.classList.contains("salto") ?? false;

/** Pone o quita el salto antes de un párrafo o una imagen, que se busca a partir del cursor. */
const ponerSalto = (cual: (actual: HTMLElement) => Element | null, valor: boolean) =>
  hacer(() => {
    const actual = texto.seleccion()?.desde.elemento;
    const elemento = actual && cual(actual);
    const id = elemento ? texto.primeraDe(elemento) : undefined;
    return id === undefined
      ? null
      : { accion: "dar_estilo", ids: [id], estilo: { cambio: "salto", valor } };
  });

/** Lo que sigue al cursor empieza en otra página. */
function saltarAqui() {
  const desde = texto.seleccion()?.desde;
  // Las notas no están en una página propia: van con su llamada o al final.
  if (!desde || texto.enPantalla() === "notas") return;
  const quedan = texto.textoDe(desde.elemento).slice(desde.letra).trim() !== "";
  if (desde.letra > 0 && !quedan) {
    void ponerSalto((actual) => actual.nextElementSibling, true);
    return;
  }
  if (desde.letra > 0) cortar(desde);
  void ponerSalto((actual) => actual, true);
}

const mover = (sentido: "arriba" | "abajo") =>
  hacer(() => {
    const ids = primeras(elegidos());
    return ids.length > 0 ? { accion: "mover_parrafos", ids, sentido } : null;
  }).then(() => {
    const [parrafo] = elegidos();
    const primera = parrafo?.palabras[0];
    if (primera) texto.acercar(primera.id);
  });

/** Lo que lleva un párrafo cuando nadie ha elegido otra cosa. */
export const alineacionNormal = (tipo: Parrafo["tipo"]): Alineacion =>
  tipo === "texto" || tipo === "nota" ? "justificado" : "centro";

function ponerBotones() {
  if (!activo) return;
  const parrafos = elegidos();
  const [primero] = parrafos;
  const deUnaImagen = imagen !== null && primero !== undefined;
  deTexto.hidden = deUnaImagen;
  deImagen.hidden = !deUnaImagen;
  for (const control of barra.querySelectorAll<HTMLButtonElement | HTMLSelectElement>("button, select")) {
    control.disabled = !primero;
    if (!primero && control.hasAttribute("aria-pressed")) control.setAttribute("aria-pressed", "false");
  }
  if (!primero) return;
  const { estilo } = primero;
  const alineacion = estilo.alineacion ?? alineacionNormal(primero.tipo);
  for (const boton of alineaciones) {
    boton.setAttribute("aria-pressed", String(boton.dataset.alineacion === alineacion));
    // Una imagen no se justifica: para eso está su tamaño.
    boton.hidden = deUnaImagen && boton.dataset.alineacion === "justificado";
  }
  espacio.setAttribute("aria-pressed", String(estilo.espacio));
  salto.setAttribute("aria-pressed", String(estilo.salto));
  // Ni un salto ni una foto van en las notas.
  salto.disabled = agregarFoto.disabled = primero.tipo === "nota";
  if (deUnaImagen) {
    ancho.value = String(texto.anchoDe(primero) ?? "");
    // La que se agregó no tiene un tamaño en la foto.
    const deLaFoto = ancho.options[0];
    if (deLaFoto) deLaFoto.hidden = deLaFoto.disabled = primero.agregada;
    imagenOriginal.hidden = !primero.reemplazada;
    return;
  }
  tipo.value = primero.tipo;
  const deTitulo = primero.tipo !== "texto" && primero.tipo !== "nota";
  const alLado = alineacion === "centro" || alineacion === "derecha";
  sangria.value = estilo.sangria ?? (deTitulo || alLado || primero.tipo === "nota" ? "ninguna" : "primera");
  // En un título o centrada, la sangría no se nota.
  sangria.disabled = deTitulo;
  const palabras = texto.palabrasSeleccionadas();
  for (const [boton, cual] of [[negrita, "negrita"], [cursiva, "cursiva"]] as const) {
    const todas = palabras.length > 0 && palabras.every((p) => p.enfasis[cual]);
    boton.setAttribute("aria-pressed", String(todas));
  }
  const cambiarian = texto.palabrasOParrafo();
  const tamanos = new Set(cambiarian.map(tamanoDe));
  // Si hay varios, la lista queda en blanco.
  tamano.value = tamanos.size === 1 ? String([...tamanos][0]) : "";
  letraMenor.disabled = tamanoVecino(cambiarian, -1) === undefined;
  letraMayor.disabled = tamanoVecino(cambiarian, 1) === undefined;
  senalarEnLaFoto();
}

// Tocar un botón no debe quitar el cursor del texto.
barra.addEventListener("mousedown", (evento) => {
  if (!(evento.target instanceof HTMLSelectElement)) evento.preventDefault();
});
tipo.addEventListener("change", async () => {
  const elegido = tipo.value as TipoDeParrafo;
  await hacer(() => {
    const ids = primeras(elegidos());
    return ids.length > 0 ? { accion: "cambiar_tipo", ids, tipo: elegido } : null;
  });
  // Las notas se ven aparte: se va con el párrafo para que nadie crea que se borró.
  const punto = texto.seleccion()?.desde.elemento;
  if (punto) texto.ver(punto.classList.contains("nota") ? "notas" : "texto");
});
negrita.addEventListener("click", () => void darEnfasis("negrita"));
cursiva.addEventListener("click", () => void darEnfasis("cursiva"));
tamano.addEventListener("change", () => void darTamano(Number(tamano.value)));
for (const [boton, sentido] of [[letraMenor, -1], [letraMayor, 1]] as const) {
  boton.addEventListener("click", () => {
    const valor = tamanoVecino(texto.palabrasOParrafo(), sentido);
    if (valor !== undefined) void darTamano(valor);
  });
}
for (const boton of alineaciones) {
  boton.addEventListener("click", () => {
    const valor = boton.dataset.alineacion as Alineacion;
    const normal = elegidos().every((p) => alineacionNormal(p.tipo) === valor);
    void darEstilo({ cambio: "alineacion", valor: normal ? null : valor });
  });
}
sangria.addEventListener("change", () => {
  void darEstilo({ cambio: "sangria", valor: sangria.value as Sangria });
});
espacio.addEventListener("click", () => {
  void darEstilo({ cambio: "espacio", valor: !elegidos().every((p) => p.estilo.espacio) });
});
salto.addEventListener("click", () => {
  void hacer(() => {
    // Con varios párrafos seleccionados, juntos empiezan en una página: el salto va en el primero.
    const [primero] = elegidos();
    const id = primero?.palabras[0]?.id;
    return primero && id !== undefined
      ? { accion: "dar_estilo", ids: [id], estilo: { cambio: "salto", valor: !primero.estilo.salto } }
      : null;
  });
});
buscar("quitar-estilo").addEventListener("click", () => void darEstilo({ cambio: "quitar" }));
buscar("subir").addEventListener("click", () => void mover("arriba"));
buscar("bajar").addEventListener("click", () => void mover("abajo"));

// Imágenes

function elegirImagen(id: number | null) {
  imagen = id;
  texto.resaltar(id);
  const lugares = id === null ? undefined : texto.palabra(id)?.lugares;
  if (id !== null && lugares) {
    revision.estarEn(id);
    getSelection()?.removeAllRanges();
    paginas.marcar(lugares);
  }
  ponerBotones();
}

/** Pide un archivo y lo pone en lugar de la imagen. */
export async function reemplazarImagen(id: number) {
  const ruta = await open({ filters: [{ name: "Imágenes", extensions: FOTOS }] });
  if (ruta) await revision.reemplazarImagen(id, ruta);
}

/**
 * Cuántos párrafos e imágenes van a quedar antes de la foto nueva: va donde está el cursor, y si está
 * a la mitad de un párrafo, lo corta.
 */
function antesDeLaFoto(): number | null {
  const tocada = imagen === null ? null : texto.dibujoDe(imagen);
  if (tocada) return texto.cuantosAntes(tocada) + 1;
  const desde = (texto.seleccion() ?? recordada)?.desde;
  if (!desde?.elemento.isConnected) return null;
  const escrito = texto.textoDe(desde.elemento);
  const hayAntes = escrito.slice(0, desde.letra).trim() !== "";
  if (hayAntes && escrito.slice(desde.letra).trim() !== "") cortar(desde);
  return texto.cuantosAntes(desde.elemento) + (hayAntes ? 1 : 0);
}

agregarFoto.addEventListener("click", async () => {
  const rutas = await elegirFotos();
  if (rutas.length === 0) return;
  const antes = antesDeLaFoto();
  if (antes === null) {
    await message("Toca el lugar del texto donde va la foto y vuelve a agregarla.", { title: "Tyto" });
    return;
  }
  // Al guardar se dibujan otra vez los párrafos, pero siguen siendo los mismos y en el mismo orden.
  await guardar();
  const anterior = antes > 0 ? texto.elementoEn(antes - 1) : undefined;
  const id = anterior && texto.primeraDe(anterior);
  if (antes > 0 && id === undefined) return;
  if (!(await revision.agregarImagenes(id ?? null, rutas))) return;
  const nueva = texto.elementoEn(antes);
  if (!(nueva instanceof HTMLImageElement)) return;
  // Mientras no cargue no mide nada, y no se sabría hasta dónde bajar para verla.
  await nueva.decode().catch(() => {});
  listas[0]?.focus({ preventScroll: true });
  elegirImagen(Number(nueva.dataset.id));
});

buscar("cambiar-imagen").addEventListener("click", async () => {
  if (imagen === null) return;
  await reemplazarImagen(imagen);
  elegirImagen(imagen);
});
imagenOriginal.addEventListener("click", async () => {
  const id = imagen;
  if (id === null) return;
  await revision.mandar(() => ({ accion: "poner_imagen", id, archivo: null }));
  elegirImagen(id);
});
ancho.addEventListener("change", () => {
  void darEstilo({ cambio: "ancho", valor: ancho.value === "" ? null : Number(ancho.value) });
});
async function quitarImagen() {
  const id = imagen;
  if (id === null) return;
  elegirImagen(null);
  await revision.mandar(() => ({ accion: "escribir", id, texto: "" }));
}

buscar("quitar-imagen").addEventListener("click", () => void quitarImagen());

// Cambiar de modo

export const editando = () => activo;

/** La palabra en la que se está trabajando: la del cursor o la primera que se ve. */
export const lugar = (): number | null =>
  (activo ? (imagen ?? texto.palabrasSeleccionadas()[0]?.id) : null) ?? texto.dondeVa();

export async function editar(si: boolean) {
  if (activo === si) return;
  if (!si) await guardar();
  activo = si;
  if (si) revision.cerrar();
  else elegirImagen(null);
  recordada = senalada = null;
  botonEditar.setAttribute("aria-pressed", String(si));
  botonRevisar.setAttribute("aria-pressed", String(!si));
  barra.hidden = !si;
  barraDeDudas.hidden = si;
  for (const lista of listas) {
    lista.classList.toggle("editable", si);
    if (si) lista.setAttribute("contenteditable", "true");
    else lista.removeAttribute("contenteditable");
  }
  ponerBotones();
}

botonRevisar.addEventListener("click", () => void editar(false));
botonEditar.addEventListener("click", () => void editar(true));
for (const apartado of ["texto", "notas"] as const) {
  buscar(`ver-${apartado}`).addEventListener("click", async () => {
    await guardar();
    // Lo elegido se queda en el otro apartado, donde ya no se ve.
    revision.cerrar();
    if (activo) elegirImagen(null);
    texto.ver(apartado);
    getSelection()?.removeAllRanges();
    ponerBotones();
  });
}
// Si la ventana se deja a un lado, que no quede nada sin guardar.
window.addEventListener("blur", () => {
  if (activo && !acento) guardarSinSoltar();
});
