import { invoke } from "@tauri-apps/api/core";
import { buscar } from "./dom";
import type { Diseno, LetraInstalada, Margenes } from "./tipos";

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

/** Las que Tyto trae. Cualquier otra es de la computadora. */
const DE_TYTO = ["libertinus", "computer_modern"];

/** Con el ancho de la columna, en píxeles. */
const ANCHO_DE_LA_MUESTRA = 370;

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

  const letra = lista("letra");
  const deLaComputadora = lugar.querySelector("[data-instaladas]") as HTMLOptGroupElement;
  const muestra = lugar.querySelector("[data-muestra]") as HTMLImageElement;
  const sobreLaLetra = lugar.querySelector("[data-sobre-la-letra]") as HTMLElement;
  /** `null` hasta que se buscan. */
  let instaladas: LetraInstalada[] | null = null;
  let muestraPedida = 0;

  /** Una letra que ya no está sigue elegida: puede estar en otra computadora o volver. */
  function ponerLetra(elegida: string) {
    const nombres = instaladas?.map(({ nombre }) => nombre) ?? [];
    if (!DE_TYTO.includes(elegida) && !nombres.includes(elegida)) nombres.unshift(elegida);
    const puestas = Array.from(deLaComputadora.children, (opcion) => opcion.textContent);
    if (nombres.join("\n") !== puestas.join("\n")) {
      deLaComputadora.replaceChildren(...nombres.map((nombre) => new Option(nombre, nombre)));
    }
    deLaComputadora.hidden = nombres.length === 0;
    letra.value = elegida;
    explicarLetra();
  }

  function explicarLetra() {
    const elegida = letra.value;
    const suya = instaladas?.find(({ nombre }) => nombre === elegida);
    if (!instaladas || suya?.cursiva || DE_TYTO.includes(elegida)) sobreLaLetra.textContent = "";
    else if (suya) {
      sobreLaLetra.textContent = `${elegida} no tiene cursiva en esta computadora. Lo que vaya en cursiva saldrá con la de Libertinus.`;
    } else {
      sobreLaLetra.textContent = `${elegida} no está instalada en esta computadora. El libro saldrá con Libertinus.`;
    }
  }

  /** La dibuja quien hace el PDF, para que se vea igual que en el libro. */
  async function dibujarMuestra() {
    const pedida = ++muestraPedida;
    const ancho = Math.round(ANCHO_DE_LA_MUESTRA * devicePixelRatio);
    const png = await invoke<ArrayBuffer>("muestra_de_letra", { letra: letra.value, ancho });
    if (pedida !== muestraPedida) return;
    URL.revokeObjectURL(muestra.src);
    muestra.src = URL.createObjectURL(new Blob([png], { type: "image/png" }));
  }

  /** Cada vez que se abre la ventana, por si se acaba de instalar una. */
  async function buscarLetras() {
    instaladas = await invoke<LetraInstalada[]>("letras_instaladas");
    ponerLetra(letra.value);
    // Si la elegida se acaba de instalar, ahora se ve distinta.
    await dibujarMuestra();
  }

  lugar.addEventListener("input", (evento) => {
    dibujarHojas();
    if (evento.target === letra) {
      explicarLetra();
      void dibujarMuestra();
    }
    alCambiar();
  });
  return {
    leer,
    poner(diseno) {
      const numeros = { ...diseno.margenes, tamano: diseno.tamano };
      for (const [nombre, cuanto] of Object.entries(numeros)) {
        numero(nombre).defaultValue = numero(nombre).value = String(cuanto);
      }
      ponerLetra(diseno.letra);
      for (const nombre of LISTAS) lista(nombre).value = diseno[nombre];
      for (const nombre of CASILLAS) numero(nombre).checked = diseno[nombre];
      dibujarHojas();
      void buscarLetras();
    },
  };
}
