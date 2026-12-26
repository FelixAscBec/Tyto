import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { buscar } from "./dom";

const ventana = buscar<HTMLDialogElement>("acerca");
const detalles = buscar<HTMLDetailsElement>("detalles-licencias");
const licencias = buscar("licencias");

function abrir() {
  // Desde el menú se puede pedir con otra ventana delante, o con esta ya abierta.
  if (document.querySelector("dialog[open]")) return;
  ventana.showModal();
}

void getVersion().then((version) => (buscar("version").textContent = version));

buscar("abrir-acerca").addEventListener("click", abrir);
// En macOS también está en el menú.
void listen("acerca", abrir);
buscar("ver-codigo").addEventListener("click", () => void invoke("ver_codigo"));

// Son cientos de páginas: se leen solo si alguien las pide.
detalles.addEventListener("toggle", async () => {
  if (!detalles.open || licencias.textContent) return;
  licencias.textContent = await invoke<string>("licencias").catch(String);
});
