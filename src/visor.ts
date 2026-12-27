import { invoke } from "@tauri-apps/api/core";
import { crear } from "./dom";
import type { LugarImpreso, PedidoDeVista, VistaCompuesta } from "./tipos";

/** Cuánto se acerca. Con 1, la página cabe justa en su lugar. */
const TAMANOS = [0.4, 0.6, 1, 1.4, 1.9, 2.6];
const JUSTO = TAMANOS.indexOf(1);
/** Lo que se deja libre alrededor de las páginas y entre dos filas, en píxeles. Igual que en el CSS. */
const ORILLA = 24;
const ENTRE_FILAS = 36;
/** Cuánto espera a que alguien deje de moverse para dibujar lo que se ve. */
const PAUSA = 90;

type Impresa = {
  numero: number;
  figura: HTMLElement;
  foto: HTMLImageElement;
  /** De qué versión del PDF y de qué ancho es lo último que se pidió. Vacío si no se ha pedido. */
  pedida: string;
};

export type Visor = {
  /** Compone el PDF y lo muestra. Lo anterior se queda a la vista hasta que el nuevo esté listo. */
  componer: (pedido: PedidoDeVista) => Promise<VistaCompuesta | null>;
  /** Olvida el PDF, que ocupa mucho si el libro es largo. */
  vaciar: () => void;
  irA: (pagina: number) => void;
  /** Señala un lugar, y lo acerca si no se ve. */
  senalar: (lugar: LugarImpreso, acercar: boolean) => void;
  /** Lo que se ve ahora, si ya hay algo. */
  compuesta: () => VistaCompuesta | null;
  pagina: () => number;
};

/**
 * Las páginas del PDF como van a salir. Sus botones y campos son los de `raiz` que llevan
 * `data-visor`; los que falten no se pueden usar.
 */
export function crearVisor(raiz: HTMLElement, donde: "lado" | "ventana"): Visor {
  const parte = <T extends HTMLElement>(nombre: string) =>
    raiz.querySelector<T>(`[data-visor="${nombre}"]`);
  const lista = parte("lista") as HTMLElement;
  const estado = parte("estado") as HTMLElement;
  const lugar = parte("lugar") as HTMLElement;
  const cual = parte("pagina") as HTMLInputElement;
  const total = parte("total") as HTMLElement;
  const acercar = parte("acercar") as HTMLButtonElement;
  const alejar = parte("alejar") as HTMLButtonElement;
  const dos = parte<HTMLButtonElement>("dos");
  const una = parte<HTMLButtonElement>("una");
  const marca = crear("div", { className: "aqui" });

  let compuesta: VistaCompuesta | null = null;
  let impresas: Impresa[] = [];
  /** Las que se ven o están por verse. */
  const cerca = new Set<Impresa>();
  let actual = 1;
  let tamano = JUSTO;
  /** Al lado del texto no caben dos, y una tiene que poder leerse. */
  let deDosEnDos = donde === "ventana";
  /** De cada página en pantalla, en píxeles. */
  let medida = { ancho: 0, alto: 0 };
  /** En qué fila va lo que se ve, con decimales: 2.5 es la mitad de la tercera. */
  let posicion = 0;
  let espera: number | undefined;
  /** Cambia con cada pedido, para ignorar lo que llegue tarde. */
  let turno = 0;

  async function componer(pedido: PedidoDeVista): Promise<VistaCompuesta | null> {
    const este = ++turno;
    if (!compuesta) {
      estado.className = "";
      estado.textContent = "Armando el PDF…";
      lugar.hidden = true;
    }
    try {
      const nueva = await invoke<VistaCompuesta | null>("componer_vista", { donde, pedido });
      if (!nueva || este !== turno) return null;
      mostrar(nueva);
      return nueva;
    } catch (error) {
      if (este === turno) {
        estado.className = "fallo";
        estado.textContent = String(error);
      }
      return null;
    }
  }

  function vaciar() {
    turno++;
    clearTimeout(espera);
    vigia.disconnect();
    cerca.clear();
    for (const impresa of impresas) soltar(impresa);
    impresas = [];
    compuesta = null;
    lista.replaceChildren();
    estado.textContent = "";
    lugar.hidden = true;
    actual = 1;
    posicion = 0;
    void invoke("cerrar_vista", { donde }).catch(() => {});
  }

  function mostrar(nueva: VistaCompuesta) {
    const mismaHoja = compuesta?.ancho === nueva.ancho && compuesta.alto === nueva.alto;
    compuesta = nueva;
    // Lo que ya se veía se queda hasta que llegue lo nuevo, para que la pantalla no parpadee.
    for (const sobra of impresas.splice(nueva.paginas)) {
      vigia.unobserve(sobra.figura);
      cerca.delete(sobra);
      soltar(sobra);
      sobra.figura.remove();
    }
    while (impresas.length < nueva.paginas) agregarPagina();
    estado.className = "";
    estado.textContent = "";
    total.textContent = String(nueva.paginas);
    cual.max = String(nueva.paginas);
    lugar.hidden = false;
    if (!mismaHoja) acomodar();
    ponerActual(Math.min(actual, impresas.length));
    dibujarPronto();
  }

  function agregarPagina() {
    const numero = impresas.length + 1;
    const foto = crear("img", { alt: `Página ${numero}`, draggable: false });
    foto.hidden = true;
    const figura = crear("figure", {}, foto);
    figura.dataset.pagina = String(numero);
    impresas.push({ numero, figura, foto, pedida: "" });
    lista.append(figura);
    vigia.observe(figura);
  }

  // Dónde va cada página

  /** Como en un libro abierto: la portada va sola a la derecha, y después las pares a la izquierda. */
  const filaDe = (numero: number) => (deDosEnDos ? Math.floor(numero / 2) : numero - 1);
  const primeraDe = (fila: number) => (deDosEnDos ? Math.max(1, fila * 2) : fila + 1);
  const altoDeFila = () => medida.alto + ENTRE_FILAS;

  /** Calcula el tamaño de las páginas sin moverse de lo que se estaba viendo. */
  function acomodar() {
    // Escondida no mide nada. Al volver a verse, avisa.
    if (!compuesta || lista.clientHeight === 0) return;
    const { ancho, alto } = compuesta;
    const deAncho = (lista.clientWidth - 2 * ORILLA) / (deDosEnDos ? 2 : 1);
    const deAlto = ((lista.clientHeight - 2 * ORILLA) * ancho) / alto;
    const justa = donde === "lado" ? deAncho : Math.min(deAncho, deAlto);
    const nuevo = Math.max(80, Math.floor(justa * (TAMANOS[tamano] ?? 1)));
    medida = { ancho: nuevo, alto: Math.round((nuevo * alto) / ancho) };
    lista.classList.toggle("dobles", deDosEnDos);
    lista.style.setProperty("--ancho", `${medida.ancho}px`);
    lista.style.setProperty("--alto", `${medida.alto}px`);
    dos?.setAttribute("aria-pressed", String(deDosEnDos));
    una?.setAttribute("aria-pressed", String(!deDosEnDos));
    alejar.disabled = tamano === 0;
    acercar.disabled = tamano === TAMANOS.length - 1;
    lista.scrollTop = posicion * altoDeFila();
    // De lado, el centro de lo que se ve.
    lista.scrollLeft = (lista.scrollWidth - lista.clientWidth) / 2;
    dibujarPronto();
  }

  function ponerActual(numero: number) {
    actual = numero;
    if (document.activeElement !== cual) cual.value = String(actual);
  }

  function irA(numero: number) {
    if (impresas.length === 0) return;
    ponerActual(Math.min(Math.max(1, numero), impresas.length));
    posicion = filaDe(actual);
    lista.scrollTop = posicion * altoDeFila();
    dibujarPronto();
  }

  function senalar({ pagina, altura }: LugarImpreso, conAcercar: boolean) {
    const figura = impresas[pagina - 1]?.figura;
    if (!figura) return;
    marca.style.top = `${altura * 100}%`;
    // La portada entera es el lugar: no hay renglón que señalar.
    marca.hidden = altura === 0;
    figura.append(marca);
    if (!conAcercar || lista.clientHeight === 0) return;
    const y = filaDe(pagina) * altoDeFila() + ORILLA + altura * medida.alto;
    const desde = y - lista.scrollTop;
    if (desde > 0 && desde < lista.clientHeight * 0.85) return;
    // Un poco de lo que va antes ayuda a ubicarse. Al principio de la página, se ve desde su orilla.
    const arriba = Math.min(lista.clientHeight * 0.25, altura * medida.alto + ORILLA);
    lista.scrollTop = y - arriba;
  }

  const pasar = (sentido: 1 | -1) => irA(primeraDe(Math.max(0, filaDe(actual) + sentido)));

  lista.addEventListener("scroll", () => {
    if (impresas.length === 0 || lista.clientHeight === 0) return;
    posicion = lista.scrollTop / altoDeFila();
    const fila = Math.floor((lista.scrollTop + lista.clientHeight / 2) / altoDeFila());
    // La derecha y la izquierda se ven juntas: si se pidió una de las dos, se queda esa.
    if (fila !== filaDe(actual)) ponerActual(Math.min(primeraDe(fila), impresas.length));
    dibujarPronto();
  });

  // Dibujar las páginas

  /** Solo hay foto de las que se ven y de sus vecinas: un libro entero no cabe en memoria. */
  const vigia = new IntersectionObserver(
    (cambios) => {
      // Si solo se escondió la lista, se guardan para cuando vuelva.
      if (lista.clientHeight === 0) return;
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
    if (!compuesta) return;
    const { numero } = impresa;
    const ancho = Math.ceil(medida.ancho * devicePixelRatio);
    const pedida = `${compuesta.turno}/${ancho}`;
    if (impresa.pedida === pedida) return;
    impresa.pedida = pedida;
    try {
      const datos = await invoke<ArrayBuffer>("pagina_de_vista", {
        turno: compuesta.turno,
        numero,
        ancho,
      });
      // Mientras tanto pudo cambiar el libro o el tamaño, o dejar de verse.
      if (impresa.pedida !== pedida) return;
      const anterior = impresa.foto.src;
      impresa.foto.src = URL.createObjectURL(new Blob([datos], { type: "image/png" }));
      impresa.foto.hidden = false;
      impresa.figura.title = "";
      if (anterior) URL.revokeObjectURL(anterior);
    } catch (error) {
      if (impresa.pedida === pedida) impresa.figura.title = String(error);
    }
  }

  function soltar(impresa: Impresa) {
    impresa.pedida = "";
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
    boton?.addEventListener("click", () => {
      deDosEnDos = si;
      posicion = filaDe(actual);
      acomodar();
    });
  }
  cual.addEventListener("change", () => {
    if (!Number.isNaN(cual.valueAsNumber)) irA(cual.valueAsNumber);
    cual.value = String(actual);
  });
  lista.addEventListener("keydown", (evento) => {
    if (evento.metaKey || evento.ctrlKey || evento.altKey) return;
    const sentido = { ArrowRight: 1, PageDown: 1, ArrowLeft: -1, PageUp: -1 }[evento.key];
    if (!sentido || !compuesta) return;
    evento.preventDefault();
    pasar(sentido as 1 | -1);
  });
  new ResizeObserver(acomodar).observe(lista);

  return { componer, vaciar, irA, senalar, compuesta: () => compuesta, pagina: () => actual };
}
