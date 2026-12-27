import { buscar } from "./dom";
import type { PedidoDeVista } from "./tipos";
import { crearVisor } from "./visor";

const ventana = buscar<HTMLDialogElement>("vista");
const exportar = buscar<HTMLButtonElement>("vista-exportar");
const visor = crearVisor(ventana, "ventana");

/**
 * Muestra el PDF en grande, como quedaría. Empieza en `pagina` o, sin ella, en la del lugar que se
 * pidió. Devuelve si se quiere exportar.
 */
export async function abrir(pedido: PedidoDeVista, pagina?: number): Promise<boolean> {
  exportar.disabled = true;
  ventana.returnValue = "";
  ventana.showModal();
  const cerrada = new Promise((listo) => ventana.addEventListener("close", listo, { once: true }));
  void visor.componer(pedido).then((compuesta) => {
    if (!compuesta) return;
    exportar.disabled = false;
    visor.irA(pagina ?? compuesta.lugar.pagina);
    buscar("impresas").focus({ preventScroll: true });
  });
  await cerrada;
  visor.vaciar();
  return ventana.returnValue === "exportar";
}

exportar.addEventListener("click", () => ventana.close("exportar"));
buscar("cerrar-vista").addEventListener("click", () => ventana.close());
