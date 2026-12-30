<img src="src/logo.svg" alt="Una lechuza delante de un libro abierto" width="180">

# Tyto

Convierte fotos de un libro en texto limpio, sin salir de tu computadora.

Tyto abre un PDF o las fotos de las páginas, endereza cada hoja, lee el texto y lo ordena en párrafos.
Todo ocurre en tu equipo: no sube nada a internet. Funciona en Windows, macOS y Linux.

**[Cómo instalarla](INSTALAR.md)**

## Qué hace

- Lee libros en español, aunque la hoja esté curvada, oscura o algo borrosa.
- Une los renglones en párrafos y junta las palabras cortadas con guion, también de una página a otra.
- Aparta encabezados y números de página, y distingue títulos, diálogos, notas al pie e imágenes.
- Avisa si falla una página o si parece faltar un renglón.
- Marca en rojo lo que no está en el diccionario y en amarillo las letras poco seguras.
- Conecta el texto con la foto: al tocar una palabra se marca en los dos lados y se ve su recorte.
- Sugiere correcciones, propone los signos `¡` y `—` que el OCR confunde, y permite deshacer.
- Cuenta las dudas que faltan y las que ya resolviste.
- Tiene un editor para escribir, cortar, unir y mover párrafos, y darles tipo, posición, sangría,
  tamaño de letra, negritas, cursivas y saltos de página.
- Guarda las notas al pie en su propio apartado, las numera de corrido y pone sus llamadas como números
  elevados: «musas (14)» queda como «musas¹⁴».
- Agrega fotos tuyas donde quieras, y reemplaza las imágenes del libro por otras.
- Busca y reemplaza en todo el libro, mostrando cada cambio antes de hacerlo.
- Empieza desde un PDF o desde fotos JPG, PNG, WebP o HEIC, que se ordenan antes de leer.
- Guarda solo cada página y cada corrección. Al abrir un libro, sigue donde te quedaste.
- Pausa y reanuda la lectura, y permite agregar páginas después.
- Exporta en EPUB y en PDF con capítulos, índice, portada, imágenes y notas enlazadas.
- En el PDF eliges el tamaño de la página, los márgenes, la letra y qué lleva cada página. Sirven las
  letras instaladas en tu computadora.
- Alterna las páginas originales con una vista previa del PDF, al lado del texto. Se actualiza mientras
  editas y señala el párrafo del cursor.
- Antes de exportar, avisa de las dudas sin revisar y de las páginas que faltan.

En cinco fotos reales de celular se equivocó en 0.20 % de las letras. Un libro de 142 páginas tarda 7
minutos en una Mac M1 Pro. Las mediciones están en [fase0/README.md](fase0/README.md).

## Qué falta

- Leer tablas y fórmulas. Por ahora entran al libro como imagen.

## Cómo sale el libro

- Cada «Título 1» empieza un capítulo, y los títulos 2, 3 y 4 lo dividen. Si Tyto no reconoció uno,
  toca una de sus palabras y elige qué es. Igual se marca una nota o un pie de foto.
- Las notas salen juntas al final del libro, separadas por capítulo, o al pie de su página. El número
  en el texto lleva a su nota, y la nota de vuelta. Si Tyto no encuentra ese número, lo avisa.
- Las notas van del 1 a la última aunque el original empiece otra vez en cada capítulo. Si quitas,
  agregas o mueves una, cambian las demás con sus llamadas.
- Las llamadas pierden los paréntesis solas, aunque se hayan leído mal: «(a4)» o «()» toman el número
  de su nota. Si a una nota nada la llama, su número va en la palabra que explica: «Tersites: el más
  feo» se enlaza con el «Tersites» de su página. Si borras una llamada, no se vuelve a poner.
- Lo demás que vaya entre paréntesis es del autor y no se toca. Si algo parece una llamada y no se sabe
  de cuál nota, se marca como duda: escribe el número de su nota entre paréntesis y se eleva. Todo esto
  se puede apagar en **Configuración**.
- Las imágenes salen como están en la foto. Al tocar una se puede reemplazar, describir, cambiar de
  tamaño o quitar.
- Una foto que agregas va donde está el cursor y ocupa todo el ancho, hasta que elijas otro tamaño. Si
  la agregas a la mitad de un párrafo, lo corta. Su pie es el párrafo que tenga justo antes o después,
  marcado como «Pie de foto».
- El tamaño de la letra va en porcentaje. Cambia lo seleccionado o, sin nada seleccionado, el párrafo
  completo. Si después cambias la letra de todo el PDF, o quien lee agranda la de su lector, la
  proporción se conserva.
- El margen interior del PDF es el del lomo: cambia de lado en cada página, para imprimirlo por los dos
  lados. Los márgenes de un EPUB los pone cada lector.
- Un salto de página empieza un párrafo en una página nueva, en el PDF y en el EPUB. Entre dos títulos
  seguidos los separa: «Primera parte» queda sola en su página.
- La portada es la imagen de la cubierta o una con el título y el autor. Si reemplazas esa imagen,
  cambia en el libro y también en la biblioteca.

## Configuración

El botón **Configuración** de la biblioteca guarda lo que vale para todos los libros:

- La apariencia clara u oscura, el tamaño del texto en la ventana, si un libro se abre para revisarlo o
  para editarlo, si se empieza a leer en cuanto se agrega y si las llamadas de las notas se elevan.
- El formato y el lugar de las notas al exportar.
- El diseño del PDF: tamaño de página, márgenes, letra, renglones, párrafos, índice, encabezados,
  números de página y si los capítulos empiezan en página derecha.

En **Letra** aparecen las dos que trae Tyto y las instaladas en la computadora que sirven para escribir
en español, con unos renglones de muestra. Si la que eliges no tiene cursiva, esas palabras salen con la
de Libertinus. Si un día no está instalada, el libro sale completo con Libertinus y la ventana lo avisa.

El botón **Tema**, al lado, cambia entre clara y oscura. Para que Tyto siga a la computadora, elige «La de
la computadora» en **Apariencia**.

Al exportar un libro puedes cambiarle el diseño solo a ese. Lo que no le cambies sigue a la
configuración, aunque la cambies después.

## Dónde se guardan los libros

Tyto copia el original, así que puedes mover o borrar tu archivo. Todo queda en una carpeta:

| Sistema | Carpeta |
| --- | --- |
| Windows | `%APPDATA%\io.github.felixascbec.tyto` |
| macOS | `~/Library/Application Support/io.github.felixascbec.tyto` |
| Linux | `~/.local/share/io.github.felixascbec.tyto` |

El historial para deshacer dura mientras el libro está abierto; las correcciones no se pierden.

## Cómo se corrige

- **Revisar** recorre las dudas de una en una, con el recorte de la foto y sus sugerencias.
- **Editar** abre el texto para escribir en él. Enter corta un párrafo y Retroceso, al principio, lo une
  con el anterior. Los botones cambian los párrafos seleccionados, o el del cursor.
- A la derecha, **Original** muestra las páginas que subiste y **Vista previa**, las del PDF como van a
  salir. **Ampliar** las abre en grande, de dos en dos.

Todo se guarda solo. Lo que agregas no se marca como duda, y lo que no tocas conserva las suyas.

## Teclas

| Tecla | Al revisar |
| --- | --- |
| Alt + ↓ / ↑ | Siguiente duda o anterior |
| ↓ / ↑ | Pone en el campo la siguiente sugerencia |
| Enter | Guarda la palabra y pasa a la siguiente duda |
| Esc | Cierra la corrección |

| Tecla | Al editar |
| --- | --- |
| Ctrl + B, o ⌘B | Negrita |
| Ctrl + I, o ⌘I | Cursiva |
| Ctrl + Enter, o ⌘ Enter | Salto de página en el cursor. Retroceso lo quita |

| Tecla | Siempre |
| --- | --- |
| Ctrl + Z, o ⌘Z | Deshace. Con mayúsculas, rehace |
| Ctrl + F, o ⌘F | Busca y reemplaza |
| ⌘, en una Mac | Configuración |

## Cómo construirla

Necesitas [Rust](https://rustup.rs) 1.95 o posterior, [Node](https://nodejs.org) 24 y las
[bibliotecas que pide Tauri](https://v2.tauri.app/start/prerequisites/) en tu sistema. En Linux,
Ubuntu 24.04 o una distribución igual de reciente.

```bash
recursos/descargar.sh   # modelos y diccionario, 201 MB
npm install
npm run tauri dev
```

`npm run tauri build` deja los instaladores de tu sistema en `target/release/bundle`. En una Mac, si
se detiene al acomodar los iconos del DMG, usa `CI=true npm run tauri build`.

Al cambiar las dependencias, corre `npm run licencias`. Al cambiar el logo, que está en `src/logo.svg`,
corre `npm run iconos` en una Mac. GitHub construye los instaladores en cada
cambio, los instala y prueba que lean, editen, muestren y exporten dos páginas sin internet.

Para sacar una versión, cambia el número en `Cargo.toml` y `package.json`, y sube una etiqueta como
`v0.1.0`: GitHub deja un borrador con los instaladores, y solo falta publicarlo.

## Cómo está organizado

| Carpeta | Qué tiene |
| --- | --- |
| `crates/tyto-nucleo` | Abre las páginas, lee el texto, arma los párrafos, guarda la biblioteca y exporta |
| `src-tauri` | La app: lee en segundo plano y le cuenta el avance a la ventana |
| `src` | La ventana, en TypeScript |
| `fase0` | Herramienta para medir qué tan bien se lee |
| `pruebas` | Maneja la app ya instalada, como lo haría una persona |
| `recursos` | Licencias, el guion de los iconos, y los modelos y el diccionario, que se descargan aparte |

## Licencia

GPL-3.0, con [un permiso adicional](recursos/licencias/permiso.txt) para incluir en el instalador de
Windows las bibliotecas de Microsoft Visual C++. Los modelos PP-OCRv6, UVDoc y PP-DocLayoutV4 usan Apache 2.0. El diccionario español de
Hunspell usa GPL-3.0, LGPL-3.0 o MPL-1.1. El PDF lo compone [Typst](https://typst.app), con Apache 2.0, y
usa las letras Libertinus, con licencia OFL, y New Computer Modern, con licencia GUST. Los modelos los ejecuta ONNX Runtime, con licencia MIT.

La lista completa está en [recursos/licencias](recursos/licencias) y en la ventana «Acerca de Tyto».
