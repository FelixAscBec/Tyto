// Prueba la app ya instalada, como la usaría una persona: cambia la configuración, suelta dos fotos,
// espera a que se lean, corrige, edita, mira cómo queda y exporta. Sirve en Windows y Linux; en macOS no se puede manejar la ventana.
//
//   node pruebas/instalada.mjs <ejecutable> <carpeta donde deja las capturas y los libros>
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { setTimeout as esperar } from "node:timers/promises";

const [ejecutable, carpeta] = process.argv.slice(2).map((ruta) => resolve(ruta));
const FOTOS = ["hoja-curva.jpg", "foto-oscura.jpg"].map((foto) => resolve("fase0/muestra", foto));
const PUERTO = 9333;
mkdirSync(carpeta, { recursive: true });

async function insistir(que, segundos, hacer) {
  const limite = Date.now() + segundos * 1000;
  let fallo;
  while (Date.now() < limite) {
    try {
      const respuesta = await hacer();
      if (respuesta) return respuesta;
    } catch (error) {
      fallo = error;
    }
    await esperar(300);
  }
  throw new Error(`No pasó en ${segundos} s: ${que}`, { cause: fallo });
}

const pedir = async (ruta, opciones) => {
  const respuesta = await fetch(`http://127.0.0.1:${PUERTO}${ruta}`, opciones);
  const datos = await respuesta.json();
  if (!respuesta.ok) throw new Error(JSON.stringify(datos));
  return datos;
};

/**
 * En Windows la ventana es Edge: se maneja con su protocolo de depuración. Antes hay que abrir el
 * puerto en el registro, como hace `revision.yml`: Edge ignora la variable de entorno equivalente
 * si la app corre como administrador, y así corre en GitHub.
 */
async function abrirEnWindows() {
  const app = spawn(ejecutable, { stdio: "inherit" });
  app.on("exit", (codigo) => console.log(`La app se cerró con el código ${codigo}`));
  const pagina = await insistir("abrir la ventana", 60, async () =>
    (await pedir("/json/list")).find((p) => p.type === "page" && p.url.includes("tauri")),
  );
  const canal = new WebSocket(pagina.webSocketDebuggerUrl);
  await new Promise((listo, fallo) => {
    canal.onopen = listo;
    canal.onerror = fallo;
  });
  let ultimo = 0;
  const pendientes = new Map();
  canal.onmessage = ({ data }) => {
    const mensaje = JSON.parse(data);
    pendientes.get(mensaje.id)?.(mensaje);
    pendientes.delete(mensaje.id);
  };
  const orden = (method, params) =>
    new Promise((listo, fallo) => {
      const id = ++ultimo;
      pendientes.set(id, ({ result, error }) => (error ? fallo(new Error(error.message)) : listo(result)));
      canal.send(JSON.stringify({ id, method, params }));
    });
  return {
    async evaluar(codigo) {
      const { result, exceptionDetails: error } = await orden("Runtime.evaluate", {
        expression: `(async () => { ${codigo} })()`,
        awaitPromise: true,
        returnByValue: true,
      });
      if (error) throw new Error(error.exception?.description ?? error.exception?.value ?? error.text);
      return result.value;
    },
    capturar: async () => (await orden("Page.captureScreenshot", { format: "png" })).data,
    escribir: (text) => orden("Input.insertText", { text }),
    async pulsarEnter() {
      const tecla = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 };
      await orden("Input.dispatchKeyEvent", { type: "keyDown", text: "\r", ...tecla });
      await orden("Input.dispatchKeyEvent", { type: "keyUp", ...tecla });
    },
    async cerrar() {
      canal.close();
      app.kill();
    },
  };
}

/** En Linux la ventana es WebKitGTK, que trae su propio manejador. */
async function abrirEnLinux() {
  const manejador = spawn("WebKitWebDriver", [`--port=${PUERTO}`], {
    stdio: "inherit",
    env: { ...process.env, TAURI_WEBVIEW_AUTOMATION: "true" },
  });
  const enviar = async (ruta, cuerpo) =>
    (
      await pedir(ruta, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(cuerpo),
      })
    ).value;
  await insistir("arrancar WebKitWebDriver", 20, () => pedir("/status"));
  const { sessionId } = await enviar("/session", {
    capabilities: {
      alwaysMatch: { "webkitgtk:browserOptions": { binary: ejecutable, args: [] } },
    },
  });
  const sesion = `/session/${sessionId}`;
  await enviar(`${sesion}/timeouts`, { script: 120_000 });
  const teclear = (texto) =>
    enviar(`${sesion}/actions`, {
      actions: [
        {
          type: "key",
          id: "teclado",
          actions: [...texto].flatMap((value) => [
            { type: "keyDown", value },
            { type: "keyUp", value },
          ]),
        },
      ],
    });
  return {
    async evaluar(codigo) {
      const { bien, mal } = await enviar(`${sesion}/execute/async`, {
        script: `const listo = arguments[arguments.length - 1];
          (async () => { ${codigo} })().then((bien) => listo({ bien }), (e) => listo({ mal: String(e) }));`,
        args: [],
      });
      if (mal) throw new Error(mal);
      return bien;
    },
    capturar: async () => (await pedir(`${sesion}/screenshot`)).value,
    escribir: teclear,
    // Así nombra WebDriver la tecla Enter.
    pulsarEnter: () => teclear("\uE007"),
    async cerrar() {
      await pedir(sesion, { method: "DELETE" }).catch(() => {});
      manejador.kill();
    },
  };
}

const comprobar = (condicion, que) => {
  if (!condicion) throw new Error(`Falló: ${que}`);
  console.log(`✓ ${que}`);
};

const ventana = await (process.platform === "win32" ? abrirEnWindows() : abrirEnLinux());
const { evaluar } = ventana;
const capturar = async (nombre) => {
  // Lo que acaba de cambiar puede no estar dibujado todavía.
  await esperar(500);
  writeFileSync(join(carpeta, `${nombre}.png`), Buffer.from(await ventana.capturar(), "base64"));
};
const aLaVista = (id) => `(document.getElementById("${id}")?.checkVisibility() ?? false)`;
const pulsar = (id) => evaluar(`document.getElementById("${id}").click()`);
const app = (orden, datos = {}) =>
  evaluar(`return await window.__TAURI_INTERNALS__.invoke("${orden}", ${JSON.stringify(datos)})`);

try {
  await insistir("mostrar la biblioteca vacía", 60, () => evaluar(`return ${aLaVista("vacia")}`));
  comprobar(true, "Abre en una biblioteca vacía");
  await capturar("1-biblioteca");

  const licencias = await app("licencias");
  comprobar(
    ["GNU GENERAL PUBLIC LICENSE", "LO QUE INCLUYE TYTO", "ONNX RUNTIME"].every((t) => licencias.includes(t)),
    "Trae las licencias",
  );

  const oscura = () => evaluar(`return matchMedia("(prefers-color-scheme: dark)").matches`);
  const configurar = async (cambios) => {
    await pulsar("abrir-configuracion");
    await evaluar(`const campos = document.querySelector("#configuracion form").elements;
      for (const [nombre, valor] of Object.entries(${JSON.stringify(cambios)})) campos[nombre].value = valor`);
    if (cambios.apariencia === "oscura") await capturar("2-configuracion");
    await evaluar(`document.querySelector("#configuracion [type=submit]").click()`);
    await insistir("guardar la configuración", 10, async () => !(await evaluar(`return ${aLaVista("configuracion")}`)));
  };
  await configurar({ apariencia: "oscura", letra_en_pantalla: "21", tamano: "12" });
  await insistir("poner oscura la ventana", 10, oscura);
  await configurar({ apariencia: "clara" });
  await insistir("poner clara la ventana", 10, async () => !(await oscura()));
  comprobar(true, "Cambia la apariencia desde la configuración");
  await pulsar("tema");
  await insistir("poner oscura la ventana con el botón Tema", 10, oscura);
  await capturar("2-oscura");
  await pulsar("tema");
  await insistir("volver a la ventana clara con el botón Tema", 10, async () => !(await oscura()));
  comprobar(true, "Cambia la apariencia con el botón Tema");

  await pulsar("abrir-configuracion");
  const enElDiseno = (que) =>
    evaluar(`return document.querySelector("#configuracion [data-diseno]").querySelector${que}`);
  await insistir("mostrar unos renglones con la letra del PDF", 20, () =>
    enElDiseno(`("[data-muestra]").naturalWidth > 0`),
  );
  // Las de GitHub con Linux casi no traen.
  const instaladas = (await app("letras_instaladas")).length;
  comprobar(
    (await enElDiseno(`All("[data-instaladas] option").length`)) === instaladas,
    `Ofrece las letras de la computadora: ${instaladas}`,
  );
  await pulsar("cancelar-configuracion");

  await app("plugin:event|emit", {
    event: "tauri://drag-drop",
    payload: { paths: FOTOS, position: { x: 100, y: 100 } },
  });
  await insistir("mostrar las miniaturas de las fotos", 60, () =>
    evaluar(`const fotos = [...document.querySelectorAll("#fotos img")];
      return ${aLaVista("orden")} && fotos.length === 2 && fotos.every((f) => f.naturalWidth > 0)`),
  );
  comprobar(true, "Ordena las fotos que se sueltan en la ventana");
  await capturar("3-orden");

  const inicio = Date.now();
  await evaluar(`document.getElementById("titulo-nuevo").value = "Muestra"`);
  await pulsar("crear");
  await insistir("leer las dos páginas", 600, () =>
    evaluar(`return ${aLaVista("exportar")} && ${aLaVista("texto")} && !${aLaVista("barra")}`),
  );
  console.log(`  ${((Date.now() - inicio) / 1000).toFixed(1)} s, contando cargar los modelos`);
  // Una página que falla también cuenta como leída.
  const avance = await evaluar(`return document.getElementById("avance").textContent`);
  comprobar(avance === "2 páginas", `Lee las páginas: «${avance}»`);
  const texto = await evaluar(`return document.getElementById("texto").textContent`);
  comprobar(texto.includes("olía a barniz y a lluvia vieja"), "El texto es el de la foto");
  comprobar(
    texto.includes("humor.¹") && (await evaluar(`return document.getElementById("notas").textContent`)).startsWith("¹ "),
    "Pone la llamada de la nota como un número elevado",
  );
  const letra = await evaluar(`return getComputedStyle(document.getElementById("texto")).fontSize`);
  comprobar(letra === "21px", "El texto se ve del tamaño que se eligió");
  await insistir("mostrar las fotos de las páginas", 20, () =>
    evaluar(`const fotos = [...document.querySelectorAll("#paginas img")];
      return fotos.length === 2 && fotos.some((f) => f.naturalWidth > 0)`),
  );
  comprobar(true, "Muestra las fotos junto al texto");

  const cuenta = () => evaluar(`return parseInt(document.getElementById("cuenta").textContent)`);
  const dudas = await cuenta();
  await pulsar("siguiente");
  await insistir("abrir la mesa de corrección", 10, () => evaluar(`return ${aLaVista("mesa")}`));
  await capturar("4-revision");
  await pulsar("guardar");
  await insistir("quitar la duda revisada", 10, async () => (await cuenta()) < dudas);
  comprobar(true, `Revisa una duda: había ${dudas} y quedan ${await cuenta()}`);

  // El editor, con el teclado: un párrafo nuevo detrás del segundo, que luego será un título.
  await pulsar("modo-editar");
  const parrafos = () =>
    evaluar(`return [...document.getElementById("texto").children].map((e) => [e.localName, e.textContent])`);
  const antes = await parrafos();
  await evaluar(`const texto = document.getElementById("texto");
    texto.focus();
    getSelection().selectAllChildren(texto.children[1]);
    getSelection().collapseToEnd()`);
  await ventana.pulsarEnter();
  await ventana.escribir("Escrito en el editor");
  await insistir("guardar lo que se escribe", 20, () =>
    evaluar(`return document.getElementById("texto").children[2]?.querySelectorAll("[data-id]").length === 4`),
  );
  const despues = await parrafos();
  comprobar(
    despues.length === antes.length + 1 &&
      despues[1][1] === antes[1][1] &&
      despues[2][1] === "Escrito en el editor",
    "Escribe un párrafo nuevo en el editor",
  );
  await pulsar("letra-mayor");
  await insistir("agrandar las letras del párrafo", 20, () =>
    evaluar(`const palabras = [...document.getElementById("texto").children[2].querySelectorAll("[data-id]")];
      return palabras.length === 4 && palabras.every((p) => p.style.fontSize === "115%")`),
  );
  comprobar(true, "Agranda las letras del párrafo");
  // Por su orden y no por el botón, que abre una ventana del sistema.
  const palabra = await evaluar(
    `return Number(document.getElementById("texto").children[2].querySelector("[data-id]").dataset.id)`,
  );
  await app("agregar_imagenes", { despuesDe: palabra, rutas: [FOTOS[0]] });
  await insistir("mostrar la foto agregada", 20, () =>
    evaluar(`const foto = document.getElementById("texto").children[3];
      return foto?.localName === "img" && foto.naturalWidth > 0`),
  );
  comprobar(true, "Agrega una foto detrás del párrafo");
  // Se quita: con ella, el salto de página de más abajo no cambiaría cuántas páginas hay.
  await pulsar("deshacer");
  await insistir("quitar la foto al deshacer", 20, async () => (await parrafos()).length === despues.length);
  await evaluar(`const texto = document.getElementById("texto");
    texto.focus();
    getSelection().selectAllChildren(texto.children[2]);
    getSelection().collapseToEnd()`);
  await evaluar(`const tipo = document.getElementById("formato-tipo");
    tipo.value = "subtitulo";
    tipo.dispatchEvent(new Event("change", { bubbles: true }))`);
  await insistir("cambiar el párrafo a título", 20, async () => (await parrafos())[2][0] === "h3");
  comprobar(true, "Lo cambia a un título de nivel 2");
  await capturar("5-editor");

  // La vista previa, en el mismo lugar que las páginas originales.
  const dibujadas = (lista) =>
    insistir(`dibujar las páginas del PDF en ${lista}`, 30, () =>
      evaluar(`const fotos = [...document.querySelectorAll("#${lista} img")];
        return fotos.filter((f) => f.naturalWidth > 0).length > 1`),
    );
  const paginas = () =>
    evaluar(`return Number(document.querySelector('#lado-derecho [data-visor="total"]').textContent)`);
  await pulsar("ver-vista");
  await dibujadas("lado-vista");
  comprobar(!(await evaluar(`return ${aLaVista("lado-paginas")}`)), "La vista previa toma el lugar de las fotos");
  const sinSalto = await paginas();
  await evaluar(`const texto = document.getElementById("texto");
    texto.focus();
    getSelection().selectAllChildren(texto.children[2]);
    getSelection().collapseToStart()`);
  await pulsar("salto");
  await insistir("actualizar sola la vista previa", 30, async () => (await paginas()) > sinSalto);
  await insistir("señalar el párrafo en su página nueva", 10, () =>
    evaluar(`const marca = document.querySelector("#lado-vista .aqui").getBoundingClientRect();
      const lista = document.getElementById("lado-vista").getBoundingClientRect();
      return marca.top > lista.top && marca.bottom < lista.bottom`),
  );
  comprobar(true, `Un salto de página se ve al momento: de ${sinSalto} páginas a ${await paginas()}`);
  await dibujadas("lado-vista");
  await capturar("6-vista-previa");
  await pulsar("ampliar");
  await dibujadas("impresas");
  await capturar("7-ampliada");
  await pulsar("cerrar-vista");
  await pulsar("ver-original");
  comprobar(await evaluar(`return ${aLaVista("lado-paginas")}`), "Vuelve a las páginas originales");
  await pulsar("deshacer");
  await insistir("deshacer el salto", 20, () => evaluar(`return !document.querySelector("#texto .salto")`));

  await pulsar("deshacer");
  await insistir("deshacer el título", 20, async () => (await parrafos())[2][0] === "p");
  comprobar(true, "Deshace en el editor");
  await pulsar("modo-revisar");

  const ajustes = {
    notas_al_final: true,
    cubierta: false,
    margenes: { interior: 25, exterior: 15, superior: 20, inferior: 20 },
  };
  for (const [formato, firma] of [["epub", "PK"], ["pdf", "%PDF"]]) {
    const ruta = await app("exportar", { ruta: join(carpeta, "muestra"), formato, ajustes });
    comprobar(readFileSync(ruta).subarray(0, firma.length).toString() === firma, `Exporta en ${formato}`);
  }
  await pulsar("exportar");
  await insistir("abrir la ventana de exportar", 20, () => evaluar(`return ${aLaVista("exportacion")}`));
  await evaluar(`document.querySelector('#exportacion [value="pdf"]').click()`);
  const campo = (nombre) => evaluar(`return document.querySelector('#exportacion [name="${nombre}"]').value`);
  comprobar((await campo("interior")) === "25", "Recuerda los márgenes de la última vez");
  await pulsar("como-todos");
  comprobar(
    (await campo("interior")) === "18" && (await campo("tamano")) === "12",
    "Vuelve al diseño de la configuración",
  );
  await capturar("8-exportar");
} catch (error) {
  await capturar("fallo").catch(() => {});
  console.error(error);
  process.exitCode = 1;
} finally {
  await ventana.cerrar();
}
process.exit();
