import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { crearDiseno } from "./diseno";
import { buscar } from "./dom";
import type { Configuracion } from "./tipos";

const ventana = buscar<HTMLDialogElement>("configuracion");
const formulario = ventana.querySelector("form") as HTMLFormElement;
const fallo = buscar("fallo-al-configurar");
const diseno = crearDiseno("configuracion");
const campo = <T extends HTMLElement>(nombre: string) =>
  formulario.elements.namedItem(nombre) as unknown as T;
const lista = (nombre: string) => campo<HTMLSelectElement>(nombre);
const leerAlAgregar = campo<HTMLInputElement>("leer_al_agregar");
const llamadasElevadas = campo<HTMLInputElement>("llamadas_elevadas");

let actual: Configuracion | null = null;
const alCambiar: ((configuracion: Configuracion) => void)[] = [];

export const configuracion = () => actual;
/** Llama a `hacer` al abrir la app y cada vez que se guarda. */
export const cuandoCambie = (hacer: (configuracion: Configuracion) => void) => alCambiar.push(hacer);

export const cargar = async () => aplicar(await invoke<Configuracion>("configuracion"));

/** Cambia solo eso de la configuración, sin abrir la ventana. */
export async function vestir(apariencia: Configuracion["apariencia"]) {
  if (actual) await guardar({ ...actual, apariencia });
}

const guardar = async (nueva: Configuracion) =>
  aplicar(await invoke<Configuracion>("configurar", { nueva }));

function aplicar(nueva: Configuracion) {
  actual = nueva;
  // Clara u oscura, lo decide la ventana entera desde Rust.
  document.documentElement.style.setProperty("--letra", `${nueva.letra}px`);
  for (const hacer of alCambiar) hacer(nueva);
}

function poner(elegida: Configuracion) {
  lista("apariencia").value = elegida.apariencia;
  lista("letra_en_pantalla").value = String(elegida.letra);
  lista("al_abrir").value = elegida.al_abrir;
  leerAlAgregar.checked = elegida.leer_al_agregar;
  llamadasElevadas.checked = elegida.llamadas_elevadas;
  lista("formato").value = elegida.formato;
  lista("notas").value = elegida.exportar.notas_al_final ? "final" : "pie";
  diseno.poner(elegida.exportar);
}

const leer = () =>
  ({
    apariencia: lista("apariencia").value,
    letra: Number(lista("letra_en_pantalla").value),
    al_abrir: lista("al_abrir").value,
    leer_al_agregar: leerAlAgregar.checked,
    llamadas_elevadas: llamadasElevadas.checked,
    formato: lista("formato").value,
    exportar: {
      ...diseno.leer(),
      notas_al_final: lista("notas").value === "final",
      // La portada se elige en cada libro.
      cubierta: null,
    },
  }) as Configuracion;

function abrir() {
  // Desde el menú se puede pedir con otra ventana delante, o con esta ya abierta.
  if (!actual || document.querySelector("dialog[open]")) return;
  fallo.textContent = "";
  poner(actual);
  ventana.showModal();
}

formulario.addEventListener("submit", async (evento) => {
  evento.preventDefault();
  try {
    await guardar(leer());
    ventana.close();
  } catch (error) {
    fallo.textContent = String(error);
  }
});
buscar("abrir-configuracion").addEventListener("click", abrir);
// En macOS también está en el menú.
void listen("configuracion", abrir);
buscar("cancelar-configuracion").addEventListener("click", () => ventana.close());
// Solo llena los campos: nada cambia hasta guardar.
buscar("de-fabrica").addEventListener("click", async () => {
  poner(await invoke<Configuracion>("configuracion_de_fabrica"));
});
buscar("mostrar-biblioteca").addEventListener("click", async () => {
  fallo.textContent = "";
  await invoke("mostrar_biblioteca").catch((error) => (fallo.textContent = String(error)));
});
