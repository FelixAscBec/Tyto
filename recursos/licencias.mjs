// Reúne las licencias de todo lo que va dentro de los instaladores en `licencias/componentes.txt`.
// Se corre con `npm run licencias` cada vez que cambian las dependencias.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const RAIZ = dirname(dirname(fileURLToPath(import.meta.url)));
const SISTEMAS = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"];
// Estas no piden que se repita su texto.
const SIN_CONDICIONES = ["CC0-1.0", "0BSD", "Unlicense", "MIT-0"];

/** Las bibliotecas de Rust que terminan dentro de la app, en cualquiera de los tres sistemas. */
function bibliotecasDeRust() {
  const usadas = new Map();
  for (const sistema of SISTEMAS) {
    const orden = ["metadata", "--format-version=1", "--locked", "--filter-platform", sistema];
    const { packages, resolve } = JSON.parse(
      execFileSync("cargo", orden, { cwd: RAIZ, maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] }),
    );
    const paquetes = new Map(packages.map((p) => [p.id, p]));
    const nodos = new Map(resolve.nodes.map((n) => [n.id, n]));
    const pendientes = [packages.find((p) => p.name === "tyto").id];
    const vistos = new Set();
    while (pendientes.length > 0) {
      const id = pendientes.pop();
      if (vistos.has(id)) continue;
      vistos.add(id);
      // Sin `kind` es una dependencia normal; las de construir y probar no van en la app.
      const normales = nodos.get(id).deps.filter((d) => d.dep_kinds.some((k) => k.kind === null));
      pendientes.push(...normales.map((d) => d.pkg));
      const p = paquetes.get(id);
      // Los del propio proyecto no traen `source`.
      if (p.source) usadas.set(id, { ...p, carpeta: dirname(p.manifest_path) });
    }
  }
  return [...usadas.values()];
}

/** Las de la ventana son pocas y cada una declara las suyas. */
function bibliotecasDeLaVentana() {
  const { packages } = JSON.parse(readFileSync(join(RAIZ, "package-lock.json"), "utf8"));
  return Object.entries(packages)
    .filter(([ruta, p]) => ruta && !p.dev)
    .map(([ruta, p]) => ({
      name: ruta.replace(/^.*node_modules\//, ""),
      version: p.version,
      license: p.license,
      authors: [],
      carpeta: join(RAIZ, ruta),
    }));
}

const leer = (carpeta, patron) =>
  readdirSync(carpeta, { withFileTypes: true })
    .filter((archivo) => archivo.isFile() && patron.test(archivo.name))
    .map((archivo) => archivo.name)
    // Cada sistema de archivos los da en un orden distinto.
    .sort()
    .map((archivo) => readFileSync(join(carpeta, archivo), "utf8"))
    .map((texto) => texto.replace(/\r\n/g, "\n").replace(/[ \t]+$/gm, "").trim());

const opciones = (licencia) => licencia.split(/\s+OR\s+|\s*\/\s*/);
const nombre = (p) => `${p.name} ${p.version}`;
const ARCHIVOS = /^(licen[cs]e|copying)/i;

const todas = [...bibliotecasDeRust(), ...bibliotecasDeLaVentana()].sort((a, b) =>
  nombre(a) < nombre(b) ? -1 : 1,
);

/** El texto de una licencia sin los nombres, para quien olvidó incluir el suyo. */
function textoComun(licencia) {
  for (const p of todas.filter((p) => p.license === licencia)) {
    const [texto] = leer(p.carpeta, ARCHIVOS);
    if (texto) return texto.replace(/^.*(copyright \(c\)|copyright ©).*\n/gim, "").trim();
  }
  throw new Error(`Ninguna biblioteca trae el texto de ${licencia}`);
}

const apache = [];
const libres = [];
const avisos = [];
/** Texto de la licencia → bibliotecas que lo comparten. */
const otras = new Map();
for (const p of todas) {
  if (!p.license) throw new Error(`${nombre(p)} no dice su licencia`);
  // Si deja elegir, Apache 2.0: es compatible con la GPL 3.0 y su texto es igual para todas.
  if (opciones(p.license).includes("Apache-2.0")) {
    apache.push(p);
    const aviso = leer(p.carpeta, /^notice/i).join("\n\n");
    if (aviso) avisos.push([nombre(p), aviso]);
    continue;
  }
  let textos = leer(p.carpeta, ARCHIVOS);
  if (textos.length === 0) {
    if (opciones(p.license).some((l) => SIN_CONDICIONES.includes(l))) {
      libres.push(p);
      continue;
    }
    const autores = p.authors.join(", ") || `Los autores de ${p.name}, ${p.repository}`;
    textos = [`Copyright (c) ${autores}\n\n${textoComun(p.license)}`];
  }
  const texto = textos.join("\n\n");
  otras.set(texto, [...(otras.get(texto) ?? []), p]);
}

const lista = (bibliotecas) => bibliotecas.map((p) => `  ${nombre(p)}`).join("\n");
const parte = (titulo, ...parrafos) => [`${"=".repeat(80)}\n${titulo}`, ...parrafos].join("\n\n");
const textoApache = leer(apache.find((p) => p.name === "hayro").carpeta, /^license-apache/i)[0];

const partes = [
  `LO QUE INCLUYE TYTO

Tyto usa la licencia GPL-3.0. Dentro lleva trabajo de otras personas, con sus propias licencias.
Este archivo lo arma recursos/licencias.mjs.`,
  parte(
    "MODELOS PARA LEER LAS PÁGINAS",
    `PP-OCRv6 y PP-DocLayoutV4, de PaddlePaddle: https://github.com/PaddlePaddle/PaddleOCR
UVDoc, de Floor Verhoeven, Tanguy Magne y Olga Sorkine-Hornung, en la versión de PaddlePaddle.
Convertidos por el proyecto OAR-OCR: https://github.com/GreatV/oar-ocr
Usan la licencia Apache 2.0, que está más abajo.`,
  ),
  parte(
    "DICCIONARIO ESPAÑOL",
    "Va sin cambios. Su aviso:",
    readFileSync(join(RAIZ, "recursos/diccionario/license"), "utf8").trim(),
  ),
  parte("ONNX RUNTIME 1.31.0", "De Microsoft. Su licencia y sus avisos están en onnxruntime.txt."),
  parte("BIBLIOTECAS CON LICENCIA APACHE 2.0", lista(apache), textoApache),
  ...avisos.map(([quien, aviso]) => parte(`AVISO DE ${quien}`, aviso)),
  ...[...otras].map(([texto, quienes]) =>
    parte(quienes.map((p) => `${nombre(p)} (${p.license})`).join("\n"), texto),
  ),
  parte("BIBLIOTECAS SIN CONDICIONES", lista(libres)),
];
const destino = join(RAIZ, "recursos/licencias/componentes.txt");
writeFileSync(destino, `${partes.join("\n\n")}\n`);
console.log(`${todas.length} bibliotecas: ${apache.length} con Apache 2.0 y ${otras.size} textos más`);
