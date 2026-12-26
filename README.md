# Tyto

Convierte fotos de un libro en texto limpio, sin salir de tu computadora.

Tyto abre un PDF o las fotos de las páginas, endereza cada hoja, lee el texto y lo ordena en párrafos.
Todo ocurre en tu equipo: no sube nada a internet. Funciona en Windows, macOS y Linux.

> En desarrollo. Ya lee, permite corregir y exporta, pero **todavía no tiene instaladores**: hay que
> construirla.

## Qué hace ya

- Lee libros en español, aunque la hoja esté curvada, oscura o algo borrosa.
- Une los renglones en párrafos y junta las palabras cortadas con guion, también de una página a otra.
- Aparta encabezados y números de página, y distingue títulos, diálogos, notas al pie e imágenes.
- Avisa si falla una página o si parece faltar un renglón.
- Marca en rojo lo que no está en el diccionario y en amarillo las letras poco seguras.
- Conecta el texto con la foto: al tocar una palabra se marca en los dos lados y se ve su recorte.
- Sugiere correcciones, propone los signos `¡` y `—` que el OCR confunde, y permite deshacer.
- Une y separa párrafos.
- Busca y reemplaza en todo el libro, mostrando cada cambio antes de hacerlo.
- Empieza desde un PDF o desde fotos JPG, PNG, WebP o HEIC, que se ordenan antes de leer.
- Guarda solo cada página y cada corrección. Al abrir un libro, sigue donde te quedaste.
- Pausa y reanuda la lectura, y permite agregar páginas después.
- Exporta en EPUB y en PDF con capítulos, índice, portada, imágenes y notas enlazadas.
- Antes de exportar, avisa de las dudas sin revisar y de las páginas que faltan.

En cinco fotos reales de celular se equivocó en 0.20 % de las letras. Las mediciones están en
[fase0/README.md](fase0/README.md).

## Qué falta

1. Instaladores para Windows, macOS y Linux.
2. Leer tablas y fórmulas. Por ahora entran al libro como imagen.

## Cómo sale el libro

- Cada título empieza un capítulo. Si Tyto no lo reconoció, toca una de sus palabras y elige «Título
  de capítulo». Igual se marca un subtítulo, una nota o un pie de foto.
- Cada nota va donde el texto la llama. Si no encuentra la llamada, la deja junto a los párrafos de su
  página y lo avisa.
- Las imágenes salen como están en la foto. Al tocar una se puede quitar o describir.
- La portada es la foto de la cubierta o una con el título y el autor.

## Dónde se guardan los libros

Tyto copia el original, así que puedes mover o borrar tu archivo. Todo queda en una carpeta:

| Sistema | Carpeta |
| --- | --- |
| Windows | `%APPDATA%\io.github.felixascbec.tyto` |
| macOS | `~/Library/Application Support/io.github.felixascbec.tyto` |
| Linux | `~/.local/share/io.github.felixascbec.tyto` |

El historial para deshacer dura mientras el libro está abierto; las correcciones no se pierden.

## Teclas para revisar

| Tecla | Qué hace |
| --- | --- |
| Alt + ↓ / ↑ | Siguiente duda o anterior |
| ↓ / ↑ | Pone en el campo la siguiente sugerencia |
| Enter | Guarda la palabra y pasa a la siguiente duda |
| Esc | Cierra la corrección |
| Ctrl + Z, o ⌘Z | Deshace. Con mayúsculas, rehace |
| Ctrl + F, o ⌘F | Busca y reemplaza |

## Cómo probarla

Necesitas [Rust](https://rustup.rs) 1.95 o posterior, [Node](https://nodejs.org) 24 y las
[bibliotecas que pide Tauri](https://v2.tauri.app/start/prerequisites/) en tu sistema. En Linux,
Ubuntu 24.04 o una distribución igual de reciente.

```bash
recursos/descargar.sh   # modelos y diccionario, 201 MB
npm install
npm run tauri dev
```

## Cómo está organizado

| Carpeta | Qué tiene |
| --- | --- |
| `crates/tyto-nucleo` | Abre las páginas, lee el texto, arma los párrafos, guarda la biblioteca y exporta |
| `src-tauri` | La app: lee en segundo plano y le cuenta el avance a la ventana |
| `src` | La ventana, en TypeScript |
| `fase0` | Herramienta para medir qué tan bien se lee |
| `recursos` | Modelos y diccionario. Se descargan aparte |

## Licencia

GPL-3.0. Los modelos PP-OCRv6, UVDoc y PP-DocLayoutV4 usan Apache 2.0. El diccionario español de
Hunspell usa GPL-3.0, LGPL-3.0 o MPL-1.1. El PDF lo compone [Typst](https://typst.app), con Apache 2.0, y
usa la letra Libertinus, con licencia OFL.
