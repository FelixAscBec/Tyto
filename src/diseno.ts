import { buscar } from "./dom";
import type { Diseno, Margenes } from "./tipos";

const plantilla = document.getElementById("plantilla-diseno") as HTMLTemplateElement;

const LADOS = ["interior", "exterior", "superior", "inferior"] as const;
const LISTAS = ["hoja", "letra", "interlineado", "separacion"] as const;
const CASILLAS = [
  "justificar",
  "guiones",
  "numeros_de_pagina",
  "encabezados",
  "indice",
  "capitulos_a_la_derecha",
] as const;

/** Ancho y alto de cada tamaño de página, en milímetros. Lo mismo que en `formato.rs`. */
const HOJAS: Record<Diseno["hoja"], [number, number]> = {
  libro: [140, 210],
  a5: [148, 210],
  media_carta: [139.7, 215.9],
  seis_por_nueve: [152.4, 228.6],
  a4: [210, 297],
  carta: [215.9, 279.4],
};

export const iguales = (uno: Diseno, otro: Diseno) =>
  uno.tamano === otro.tamano &&
  LADOS.every((lado) => uno.margenes[lado] === otro.margenes[lado]) &&
  [...LISTAS, ...CASILLAS].every((nombre) => uno[nombre] === otro[nombre]);

/** Los campos del diseño del PDF, dentro de una ventana. */
export type CamposDeDiseno = { leer: () => Diseno; poner: (diseno: Diseno) => void };

export function crearDiseno(ventana: string, alCambiar: () => void = () => {}): CamposDeDiseno {
  const lugar = buscar(ventana).querySelector<HTMLElement>("[data-diseno]") as HTMLElement;
  lugar.append(plantilla.content.cloneNode(true));
  const campo = <T extends HTMLElement>(nombre: string) =>
    lugar.querySelector<T>(`[name="${nombre}"]`) as T;
  const numero = (nombre: string) => campo<HTMLInputElement>(nombre);
  const lista = (nombre: string) => campo<HTMLSelectElement>(nombre);

  /** Si alguien lo dejó vacío, vale lo que tenía. */
  const valor = (nombre: string) => {
    const escrito = numero(nombre).valueAsNumber;
    return Number.isNaN(escrito) ? Number(numero(nombre).defaultValue) : escrito;
  };
  const leer = () =>
    ({
      margenes: Object.fromEntries(LADOS.map((lado) => [lado, valor(lado)])) as Margenes,
      tamano: valor("tamano"),
      ...Object.fromEntries(LISTAS.map((nombre) => [nombre, lista(nombre).value])),
      ...Object.fromEntries(CASILLAS.map((nombre) => [nombre, numero(nombre).checked])),
    }) as Diseno;

  /** Dos páginas enfrentadas, para ver qué lado es cuál. */
  function dibujarHojas() {
    const { hoja, margenes } = leer();
    const [ancho, alto] = HOJAS[hoja];
    const { interior, exterior, superior, inferior } = margenes;
    lugar.querySelectorAll<HTMLElement>(".hojas i").forEach((texto, i) => {
      const [izquierda, derecha] = i === 0 ? [exterior, interior] : [interior, exterior];
      const [x, y] = [100 / ancho, 100 / alto];
      texto.style.inset = `${superior * y}% ${derecha * x}% ${inferior * y}% ${izquierda * x}%`;
      (texto.parentElement as HTMLElement).style.aspectRatio = `${ancho} / ${alto}`;
    });
  }

  lugar.addEventListener("input", () => {
    dibujarHojas();
    alCambiar();
  });
  return {
    leer,
    poner(diseno) {
      const numeros = { ...diseno.margenes, tamano: diseno.tamano };
      for (const [nombre, cuanto] of Object.entries(numeros)) {
        numero(nombre).defaultValue = numero(nombre).value = String(cuanto);
      }
      for (const nombre of LISTAS) lista(nombre).value = diseno[nombre];
      for (const nombre of CASILLAS) numero(nombre).checked = diseno[nombre];
      dibujarHojas();
    },
  };
}
