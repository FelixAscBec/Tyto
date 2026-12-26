export const buscar = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export function crear<K extends keyof HTMLElementTagNameMap>(
  etiqueta: K,
  propiedades: Partial<HTMLElementTagNameMap[K]> = {},
  ...hijos: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const elemento = Object.assign(document.createElement(etiqueta), propiedades);
  elemento.append(...hijos);
  return elemento;
}

/** Acerca el elemento solo si no se ve completo, para no mover la página sin necesidad. */
export function mostrar(elemento: Element, contenedor: Element) {
  const caja = elemento.getBoundingClientRect();
  const marco = contenedor.getBoundingClientRect();
  if (caja.top < marco.top || caja.bottom > marco.bottom) {
    elemento.scrollIntoView({ block: "center" });
  }
}
