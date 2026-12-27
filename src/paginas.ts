import { convertFileSrc } from "@tauri-apps/api/core";
import { buscar, crear, mostrar } from "./dom";
import type { Hoja, Lugar, Palabra } from "./tipos";

const paginas = buscar("paginas");
const lado = buscar("lado-paginas");

let hojas: { hoja: Hoja; marco: HTMLElement }[] = [];

export function vaciar() {
  hojas = [];
  paginas.replaceChildren();
}

export function agregar(hoja: Hoja) {
  const titulo = `Página ${hoja.pagina}`;
  const foto = crear("img", { src: convertFileSrc(hoja.imagen), alt: titulo, loading: "lazy" });
  // Reserva el lugar antes de cargar la foto, para poder llegar a cualquier página.
  foto.width = hoja.ancho;
  foto.height = hoja.alto;
  const marco = crear("div", { className: "marco" }, foto);
  marco.dataset.hoja = String(hojas.length);
  hojas.push({ hoja, marco });
  const pie = crear("figcaption", {}, titulo);
  if (hoja.renglones_perdidos > 0) {
    pie.className = "fallo";
    pie.append(". Puede faltar algún renglón: compárala con el texto.");
  }
  paginas.append(crear("figure", {}, marco, pie));
}

/** Qué página del original es una hoja. */
export const numeroDe = (hoja: number) => hojas[hoja]?.hoja.pagina ?? hoja + 1;

export function agregarFallo(pagina: number, mensaje: string) {
  const pie = crear("figcaption", { className: "fallo" }, `Página ${pagina}: ${mensaje}`);
  paginas.append(crear("figure", {}, pie));
}

/** Marca la palabra en la foto. Si venía cortada con guion, marca los dos pedazos. */
export function marcar(lugares: Lugar[]) {
  for (const marca of paginas.querySelectorAll(".marca")) marca.remove();
  const marcas = lugares.flatMap(({ hoja, x, y, ancho, alto }) => {
    const marco = hojas[hoja]?.marco;
    if (!marco) return [];
    const marca = crear("div", { className: "marca" });
    Object.assign(marca.style, {
      left: `${x * 100}%`,
      top: `${y * 100}%`,
      width: `${ancho * 100}%`,
      height: `${alto * 100}%`,
    });
    marco.append(marca);
    return [marca];
  });
  if (marcas[0]) mostrar(marcas[0], lado);
}

/** Vuelve a la palabra marcada, si se marcó cuando las páginas no se veían. */
export function acercarMarca() {
  const marca = paginas.querySelector(".marca");
  if (marca) mostrar(marca, lado);
}

/** Un pedazo ampliado de la foto con la palabra y un poco de lo que la rodea. */
export function recortar({ hoja: numero, x, y, ancho, alto }: Lugar): HTMLElement | null {
  const hoja = hojas[numero]?.hoja;
  if (!hoja) return null;
  const altoEnPantalla = 60;
  const margen = 0.35;
  const escala = altoEnPantalla / (alto * hoja.alto * (1 + 2 * margen));
  const orilla = alto * hoja.alto * margen * escala;
  const recorte = crear("div", { className: "recorte" });
  Object.assign(recorte.style, {
    width: `${ancho * hoja.ancho * escala + 2 * orilla}px`,
    height: `${altoEnPantalla}px`,
    backgroundImage: `url("${convertFileSrc(hoja.imagen)}")`,
    backgroundSize: `${hoja.ancho * escala}px ${hoja.alto * escala}px`,
    backgroundPosition: `${orilla - x * hoja.ancho * escala}px ${orilla - y * hoja.alto * escala}px`,
  });
  return recorte;
}

/** Llama a `elegir` con la palabra que se tocó en la foto. */
export function alElegir(palabras: () => Palabra[], elegir: (id: number) => void) {
  paginas.addEventListener("click", (evento) => {
    const marco = (evento.target as Element).closest<HTMLElement>(".marco");
    if (!marco) return;
    const caja = marco.getBoundingClientRect();
    const px = (evento.clientX - caja.left) / caja.width;
    const py = (evento.clientY - caja.top) / caja.height;
    const hoja = Number(marco.dataset.hoja);
    const tocada = palabras().find((palabra) =>
      palabra.lugares.some(
        (l) =>
          l.hoja === hoja && px >= l.x && px <= l.x + l.ancho && py >= l.y && py <= l.y + l.alto,
      ),
    );
    if (tocada) elegir(tocada.id);
  });
}
