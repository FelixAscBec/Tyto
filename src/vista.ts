import { invoke } from "@tauri-apps/api/core";
import { buscar, crear } from "./dom";
import type { PedidoDeVista, VistaCompuesta } from "./tipos";

const ventana = buscar<HTMLDialogElement>("vista");
const lista = buscar("impresas");
const estado = buscar("vista-estado");
const lugar = buscar("vista-lugar");
const cual = buscar<HTMLInputElement>("vista-pagina");
const total = buscar("vista-total");
const dos = buscar<HTMLButtonElement>("vista-dos");
const una = buscar<HTMLButtonElement>("vista-una");
const acercar = buscar<HTMLButtonElement>("acercar");
const alejar = buscar<HTMLButtonElement>("alejar");
const exportar = buscar<HTMLButtonElement>("vista-exportar");

/** Con 1 se ve la página completa. */
const TAMANOS = [0.6, 1, 1.4, 1.9, 2.6];
/** Lo que se deja libre alrededor de las páginas y entre dos filas, en píxeles. Igual que en el CSS. */
const ORILLA = 24;
const ENTRE_FILAS = 36;
/** Cuánto espera a que alguien deje de moverse para dibujar lo que se ve. */
const PAUSA = 90;

type Impresa = {
  numero: number;
  figura: HTMLElement;
  foto: HTMLImageElement;
  /** El ancho en píxeles con el que se pidió, o 0 si no se ha pedido. */
  ancho: number;
};

let compuesta: VistaCompuesta | null = null;
let impresas: Impresa[] = [];
/** Las que se ven o están por verse. */
const cerca = new Set<Impresa>();
let actual = 1;
let tamano = 1;
let deDosEnDos = true;
/** De cada página en pantalla, en píxeles. */
let medida = { ancho: 0, alto: 0 };
let espera: number | undefined;
/** Cambia cada vez que se abre, para ignorar lo que llegue tarde. */
let turno = 0;

/** Muestra el PDF como quedaría. Devuelve si se pidió exportarlo. */
export async function abrir(pedido: PedidoDeVista): Promise<boolean> {
  const este = ++turno;
  estado.className = "";
  estado.textContent = "Armando el PDF…";
  lugar.hidden = true;
  exportar.disabled = true;
  ventana.returnValue = "";
  ventana.showModal();
  const cerrada = new Promise((listo) => ventana.addEventListener("close", listo, { once: true }));
  invoke<VistaCompuesta | null>("componer_vista", { pedido }).then(
    (nueva) => {
      if (nueva && este === turno) mostrar(nueva);
    },
    (error) => {
      if (este !== turno) return;
      estado.className = "fallo";
      estado.textContent = String(error);
    },
  );
  await cerrada;
  turno++;
  vaciar();
  // Un libro largo ocupa mucho: no se queda en memoria si nadie lo ve.
  await invoke("cerrar_vista").catch(() => {});
  return ventana.returnValue === "exportar";
}

function vaciar() {
  clearTimeout(espera);
  vigia.disconnect();
  cerca.clear();
  for (const impresa of impresas) soltar(impresa);
  impresas = [];
  compuesta = null;
  lista.replaceChildren();
}

function mostrar(nueva: VistaCompuesta) {
  compuesta = nueva;
  impresas = Array.from({ length: nueva.paginas }, (_, i) => {
    const numero = i + 1;
    const foto = crear("img", { alt: `Página ${numero}`, draggable: false });
    foto.hidden = true;
    const figura = crear("figure", {}, foto);
    figura.dataset.pagina = String(numero);
    return { numero, figura, foto, ancho: 0 };
  });
  lista.replaceChildren(...impresas.map((i) => i.figura));
  for (const { figura } of impresas) vigia.observe(figura);
  estado.textContent = "";
  total.textContent = String(nueva.paginas);
  cual.max = String(nueva.paginas);
  lugar.hidden = exportar.disabled = false;
  actual = nueva.pagina;
  acomodar();
  lista.focus({ preventScroll: true });
}

// Dónde va cada página

/** Como en un libro abierto: la portada va sola a la derecha, y después las pares a la izquierda. */
const filaDe = (numero: number) => (deDosEnDos ? Math.floor(numero / 2) : numero - 1);
const primeraDe = (fila: number) => (deDosEnDos ? Math.max(1, fila * 2) : fila + 1);
const altoDeFila = () => medida.alto + ENTRE_FILAS;

/** Calcula el tamaño de las páginas y se queda en la que se estaba viendo. */
function acomodar() {
  if (!compuesta) return;
  const { ancho, alto } = compuesta;
  const porFila = deDosEnDos ? 2 : 1;
  const completa = Math.min(
    ((lista.clientHeight - 2 * ORILLA) * ancho) / alto,
    (lista.clientWidth - 2 * ORILLA) / porFila,
  );
  const nuevo = Math.max(80, Math.floor(completa * (TAMANOS[tamano] ?? 1)));
  medida = { ancho: nuevo, alto: Math.round((nuevo * alto) / ancho) };
  lista.classList.toggle("dobles", deDosEnDos);
  lista.style.setProperty("--ancho", `${medida.ancho}px`);
  lista.style.setProperty("--alto", `${medida.alto}px`);
  dos.setAttribute("aria-pressed", String(deDosEnDos));
  una.setAttribute("aria-pressed", String(!deDosEnDos));
  alejar.disabled = tamano === 0;
  acercar.disabled = tamano === TAMANOS.length - 1;
  irA(actual);
  // De lado, el centro de lo que se ve.
  lista.scrollLeft = (lista.scrollWidth - lista.clientWidth) / 2;
}

function irA(numero: number) {
  actual = Math.min(Math.max(1, numero), impresas.length);
  cual.value = String(actual);
  lista.scrollTop = filaDe(actual) * altoDeFila();
  dibujarPronto();
}

const pasar = (sentido: 1 | -1) => irA(primeraDe(Math.max(0, filaDe(actual) + sentido)));

lista.addEventListener("scroll", () => {
  if (impresas.length === 0) return;
  const fila = Math.floor((lista.scrollTop + lista.clientHeight / 2) / altoDeFila());
  // La derecha y la izquierda se ven juntas: si se pidió una de las dos, se queda esa.
  if (fila !== filaDe(actual)) {
    actual = Math.min(primeraDe(fila), impresas.length);
    if (document.activeElement !== cual) cual.value = String(actual);
  }
  dibujarPronto();
});

// Dibujar las páginas

/** Solo hay foto de las que se ven y de sus vecinas: un libro entero no cabe en memoria. */
const vigia = new IntersectionObserver(
  (cambios) => {
    for (const { target, isIntersecting } of cambios) {
      const impresa = impresas[Number((target as HTMLElement).dataset.pagina) - 1];
      if (!impresa) continue;
      if (isIntersecting) {
        cerca.add(impresa);
      } else {
        cerca.delete(impresa);
        soltar(impresa);
      }
    }
    dibujarPronto();
  },
  { root: lista, rootMargin: "100% 0px" },
);

function dibujarPronto() {
  clearTimeout(espera);
  espera = setTimeout(() => {
    // Primero la que se está viendo.
    const distancia = ({ numero }: Impresa) => Math.abs(numero - actual);
    for (const impresa of [...cerca].sort((a, b) => distancia(a) - distancia(b))) {
      void dibujar(impresa);
    }
  }, PAUSA);
}

async function dibujar(impresa: Impresa) {
  const ancho = Math.ceil(medida.ancho * devicePixelRatio);
  if (!compuesta || impresa.ancho === ancho) return;
  impresa.ancho = ancho;
  const { numero } = impresa;
  try {
    const datos = await invoke<ArrayBuffer>("pagina_de_vista", {
      turno: compuesta.turno,
      numero,
      ancho,
    });
    // Mientras tanto pudo cambiar el tamaño o dejar de verse.
    if (impresa.ancho !== ancho) return;
    const anterior = impresa.foto.src;
    impresa.foto.src = URL.createObjectURL(new Blob([datos], { type: "image/png" }));
    impresa.foto.hidden = false;
    if (anterior) URL.revokeObjectURL(anterior);
  } catch (error) {
    if (impresa.ancho === ancho && compuesta) impresa.figura.title = String(error);
  }
}

function soltar(impresa: Impresa) {
  impresa.ancho = 0;
  if (!impresa.foto.src) return;
  URL.revokeObjectURL(impresa.foto.src);
  impresa.foto.removeAttribute("src");
  impresa.foto.hidden = true;
}

// Botones y teclas

function cambiarTamano(sentido: 1 | -1) {
  tamano = Math.min(Math.max(0, tamano + sentido), TAMANOS.length - 1);
  acomodar();
}

acercar.addEventListener("click", () => cambiarTamano(1));
alejar.addEventListener("click", () => cambiarTamano(-1));
for (const [boton, si] of [[dos, true], [una, false]] as const) {
  boton.addEventListener("click", () => {
    deDosEnDos = si;
    acomodar();
  });
}
cual.addEventListener("change", () => {
  if (!Number.isNaN(cual.valueAsNumber)) irA(cual.valueAsNumber);
  cual.value = String(actual);
});
ventana.addEventListener("keydown", (evento) => {
  if (evento.target === cual || evento.metaKey || evento.ctrlKey || evento.altKey) return;
  const sentido = { ArrowRight: 1, PageDown: 1, ArrowLeft: -1, PageUp: -1 }[evento.key];
  if (!sentido || !compuesta) return;
  evento.preventDefault();
  pasar(sentido as 1 | -1);
});
exportar.addEventListener("click", () => ventana.close("exportar"));
buscar("cerrar-vista").addEventListener("click", () => ventana.close());
new ResizeObserver(() => ventana.open && acomodar()).observe(lista);
