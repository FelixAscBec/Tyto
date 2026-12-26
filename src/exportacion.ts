import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { buscar, crear } from "./dom";
import * as revision from "./revision";
import type { Ficha, Resumen } from "./tipos";

const ventana = buscar<HTMLDialogElement>("exportacion");
const formulario = ventana.querySelector("form") as HTMLFormElement;
const titulo = buscar<HTMLInputElement>("exportar-nombre");
const autor = buscar<HTMLInputElement>("exportar-autor");
const cuantos = buscar("cuantos-capitulos");
const capitulos = buscar("capitulos");
const avisos = buscar("avisos");
const resultado = buscar("exportado");
const guardar = buscar<HTMLButtonElement>("guardar-libro");
const revisar = buscar<HTMLButtonElement>("revisar-dudas");
const mostrar = buscar<HTMLButtonElement>("mostrar-archivo");

let libro: Ficha | null = null;
let archivo = "";

const elegido = (nombre: "formato" | "portada") =>
  (formulario.elements.namedItem(nombre) as RadioNodeList).value;

/** Muestra la ventana y devuelve el título y el autor con los que quedó el libro. */
export async function abrir(ficha: Ficha): Promise<Pick<Ficha, "titulo" | "autor">> {
  libro = ficha;
  titulo.value = ficha.titulo;
  autor.value = ficha.autor;
  await resumir(null);
  mostrar.hidden = true;
  resultado.textContent = "";
  ventana.showModal();
  await new Promise((listo) => ventana.addEventListener("close", listo, { once: true }));
  return { titulo: libro.titulo, autor: libro.autor };
}

/** Con la cubierta de portada, lo que dice ya no sale en el texto y los capítulos cambian. */
async function resumir(cubierta: boolean | null) {
  if (!libro) return;
  const resumen = await invoke<Resumen>("resumen", { cubierta });
  (formulario.elements.namedItem("portada") as RadioNodeList).value = resumen.cubierta
    ? "foto"
    : "letras";
  ponerCapitulos(resumen.capitulos);
  avisos.replaceChildren(...avisosDe(libro, resumen).map((aviso) => crear("li", {}, aviso)));
  revisar.hidden = resumen.dudas === 0;
}

function ponerCapitulos(nombres: string[]) {
  capitulos.replaceChildren(...nombres.map((nombre) => crear("li", {}, nombre)));
  const detalles = capitulos.parentElement as HTMLDetailsElement;
  detalles.open = false;
  detalles.hidden = nombres.length === 0;
  cuantos.textContent = nombres.length === 1 ? "1 capítulo" : `${nombres.length} capítulos`;
}

/** Lo que saldría mal o incompleto. Nadie debería descubrirlo ya con el libro impreso. */
function avisosDe(ficha: Ficha, resumen: Resumen): string[] {
  const lista: string[] = [];
  const { dudas, notas_sueltas: notas } = resumen;
  const faltan = ficha.paginas - ficha.leidas;
  if (dudas > 0) {
    lista.push(
      dudas === 1
        ? "Queda 1 duda sin revisar. Saldrá como la leyó el OCR."
        : `Quedan ${dudas} dudas sin revisar. Saldrán como las leyó el OCR.`,
    );
  }
  if (faltan > 0) {
    lista.push(
      faltan === 1
        ? "Falta leer 1 página, que no saldrá en el libro."
        : `Faltan ${faltan} páginas por leer, que no saldrán en el libro.`,
    );
  }
  if (ficha.fallidas > 0) {
    lista.push(
      ficha.fallidas === 1
        ? "1 página no se pudo leer y no saldrá en el libro."
        : `${ficha.fallidas} páginas no se pudieron leer y no saldrán en el libro.`,
    );
  }
  if (notas > 0) {
    lista.push(
      notas === 1
        ? "1 nota no tiene su número en el texto. Irá junto a los párrafos de su página."
        : `${notas} notas no tienen su número en el texto. Irán junto a los párrafos de su página.`,
    );
  }
  if (resumen.capitulos.length === 0) {
    lista.push(
      "No hay capítulos. Para marcar uno, toca su título en el texto y elige «Título de capítulo».",
    );
  }
  return lista;
}

async function exportar() {
  if (!libro) return;
  const datos = { titulo: titulo.value.trim(), autor: autor.value.trim() };
  const formato = elegido("formato");
  // Estos signos no se pueden usar en el nombre de un archivo en Windows.
  const nombre = datos.titulo.replace(/[\\/:*?"<>|]/g, " ").replace(/\s+/g, " ").trim() || "Libro";
  const ruta = await save({
    defaultPath: `${nombre}.${formato}`,
    filters: [{ name: formato.toUpperCase(), extensions: [formato] }],
  });
  if (!ruta) return;
  mostrar.hidden = true;
  guardar.disabled = true;
  resultado.className = "";
  resultado.textContent = "Armando el libro…";
  try {
    await invoke("cambiar_ficha", { id: libro.id, ...datos });
    libro = { ...libro, ...datos };
    archivo = await invoke<string>("exportar", {
      ruta,
      formato,
      cubierta: elegido("portada") === "foto",
    });
    resultado.textContent = `Listo: ${archivo.split(/[\\/]/).pop()}`;
    mostrar.hidden = false;
  } catch (error) {
    resultado.className = "fallo";
    resultado.textContent = String(error);
  }
  guardar.disabled = false;
}

formulario.addEventListener("submit", (evento) => {
  evento.preventDefault();
  void exportar();
});
for (const opcion of formulario.querySelectorAll<HTMLInputElement>('[name="portada"]')) {
  opcion.addEventListener("change", () => void resumir(elegido("portada") === "foto"));
}
revisar.addEventListener("click", () => {
  ventana.close();
  revision.irALaPrimeraDuda();
});
mostrar.addEventListener("click", async () => {
  try {
    await invoke("mostrar_en_carpeta", { ruta: archivo });
  } catch (error) {
    resultado.className = "fallo";
    resultado.textContent = String(error);
  }
});
buscar("cerrar-exportacion").addEventListener("click", () => ventana.close());
