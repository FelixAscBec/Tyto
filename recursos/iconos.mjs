// Hace los iconos de la app a partir de `src/logo.svg`. Se corre en una Mac, con `npm run iconos`,
// cada vez que cambia el logo.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const RAIZ = dirname(dirname(fileURLToPath(import.meta.url)));
const ICONOS = join(RAIZ, "src-tauri/icons");
const PLATA = "#8e9ba8";
const HUESO = "#efece2";

const svg = readFileSync(join(RAIZ, "src/logo.svg"), "utf8");
const [, dibujo] = svg.match(/<svg[^>]*>([\s\S]*)<\/svg>/);
const [, hueso] = svg.match(/class="hueso"[^>]* d="([^"]*)"/);

// En un icono chico el libro sería una mancha: queda solo la cara, con las líneas más gruesas.
const contorno =
  "M1000 397.5C871 397.5 762 467.5 718 590C705 627.5 699 666 694.5 705C708 800 762 865 822 905C878 943 938 962 1000 980" +
  "C1062 962 1122 943 1178 905C1238 865 1292 800 1305.5 705C1301 666 1295 627.5 1282 590C1238 467.5 1129 397.5 1000 397.5Z";
// Lo primero del logo son la frente, la cara y los ojos.
const facciones = `${hueso.split("Z").slice(0, 3).join("Z")}Z`;
const cara = `<g stroke="${PLATA}" stroke-linejoin="round">
  <path fill="${PLATA}" stroke-width="20" d="${contorno}"/>
  <path fill="${HUESO}" stroke-width="10" fill-rule="evenodd" d="${facciones}"/>
</g>`;

/** El dibujo en un cuadro oscuro de `lado` puntos, de los 1024 que mide el icono. */
function icono(lado, dentro, [x, y], escala) {
  const orilla = (1024 - lado) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<linearGradient id="noche" x2="0" y2="1"><stop stop-color="#2a2f3a"/><stop offset="1" stop-color="#121418"/></linearGradient>
<rect x="${orilla}" y="${orilla}" width="${lado}" height="${lado}" rx="${lado * 0.2237}" fill="url(#noche)"/>
<g transform="translate(512 512) scale(${escala}) translate(${-x} ${-y})">${dentro}</g></svg>`;
}

const temporal = mkdtempSync(join(tmpdir(), "tyto-iconos-"));

function dibujar(nombre, contenido, tamanos) {
  const carpeta = join(temporal, nombre);
  mkdirSync(carpeta);
  writeFileSync(`${carpeta}.svg`, contenido);
  const medidas = tamanos.flatMap((t) => ["--png", String(t)]);
  const orden = [join(RAIZ, "node_modules/@tauri-apps/cli/tauri.js"), "icon", `${carpeta}.svg`, "-o", carpeta, ...medidas];
  execFileSync(process.execPath, orden, { cwd: RAIZ, stdio: ["ignore", "ignore", "inherit"] });
  return (tamano) => join(carpeta, `${tamano}x${tamano}.png`);
}

const CENTRO = [1000, 1000];
const CENTRO_DE_LA_CARA = [1000, 689];

// macOS pide un margen alrededor del cuadro; en Windows y Linux va casi hasta la orilla.
const mac = dibujar("mac", icono(824, dibujo, CENTRO, 0.415), [64, 128, 256, 512, 1024]);
const macChico = dibujar("mac-chico", icono(880, cara, CENTRO_DE_LA_CARA, 1.05), [16, 32]);
const otros = dibujar("otros", icono(976, dibujo, CENTRO, 0.5), [48, 64, 128, 256, 512]);
const otrosChico = dibujar("otros-chico", icono(1024, cara, CENTRO_DE_LA_CARA, 1.25), [16, 24, 32]);

const juego = join(temporal, "icon.iconset");
mkdirSync(juego);
for (const tamano of [16, 32, 128, 256, 512]) {
  for (const veces of [1, 2]) {
    const puntos = tamano * veces;
    const origen = (puntos <= 32 ? macChico : mac)(puntos);
    copyFileSync(origen, join(juego, `icon_${tamano}x${tamano}${veces === 2 ? "@2x" : ""}.png`));
  }
}
execFileSync("iconutil", ["-c", "icns", juego, "-o", join(ICONOS, "icon.icns")]);

/** Un `.ico` es una lista de imágenes PNG, una por tamaño. */
function ico(imagenes) {
  const cabeza = Buffer.alloc(6 + 16 * imagenes.length);
  cabeza.writeUInt16LE(1, 2);
  cabeza.writeUInt16LE(imagenes.length, 4);
  let lugar = cabeza.length;
  imagenes.forEach(({ tamano, png }, i) => {
    const ficha = 6 + 16 * i;
    // 256 no cabe en un byte: se escribe como 0.
    cabeza.writeUInt8(tamano % 256, ficha);
    cabeza.writeUInt8(tamano % 256, ficha + 1);
    cabeza.writeUInt16LE(1, ficha + 4);
    cabeza.writeUInt16LE(32, ficha + 6);
    cabeza.writeUInt32LE(png.length, ficha + 8);
    cabeza.writeUInt32LE(lugar, ficha + 12);
    lugar += png.length;
  });
  return Buffer.concat([cabeza, ...imagenes.map(({ png }) => png)]);
}

const paraIco = [32, 16, 24, 48, 64, 256].map((tamano) => ({
  tamano,
  png: readFileSync((tamano <= 32 ? otrosChico : otros)(tamano)),
}));
writeFileSync(join(ICONOS, "icon.ico"), ico(paraIco));
copyFileSync(otrosChico(32), join(ICONOS, "32x32.png"));
copyFileSync(otros(128), join(ICONOS, "128x128.png"));
copyFileSync(otros(256), join(ICONOS, "128x128@2x.png"));
copyFileSync(otros(512), join(ICONOS, "icon.png"));
rmSync(temporal, { recursive: true });
console.log("Los iconos quedaron en src-tauri/icons");
