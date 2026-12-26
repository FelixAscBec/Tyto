# Tyto

Convierte fotos de un libro en texto limpio, sin salir de tu computadora.

Tyto abre un PDF con fotos de las páginas, endereza cada hoja, lee el texto y lo ordena en párrafos.
Todo ocurre en tu equipo: no sube nada a internet. Funciona en Windows, macOS y Linux.

> En desarrollo. Hoy abre un PDF y muestra el texto junto a las páginas. Todavía no guarda ni exporta.

## Qué hace ya

- Lee libros en español, aunque la hoja esté curvada, oscura o algo borrosa.
- Une los renglones en párrafos y junta las palabras cortadas con guion, también de una página a otra.
- Aparta encabezados y números de página, y distingue títulos, diálogos, notas al pie e imágenes.
- Avisa si falla una página o si parece faltar un renglón.

En cinco fotos reales de celular se equivocó en 0.20 % de las letras. Las mediciones están en
[fase0/README.md](fase0/README.md).

## Qué falta

1. Revisar: resaltar las dudas y corregirlas junto a la foto.
2. Biblioteca: guardar cada libro y retomarlo.
3. Exportar en PDF y EPUB.
4. Instaladores.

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
| `crates/tyto-nucleo` | Saca las páginas del PDF, lee el texto y arma los párrafos |
| `src-tauri` | La app: lee en segundo plano y le cuenta el avance a la ventana |
| `src` | La ventana, en TypeScript |
| `fase0` | Herramienta para medir qué tan bien se lee |
| `recursos` | Modelos y diccionario. Se descargan aparte |

## Licencia

GPL-3.0. Los modelos PP-OCRv6, UVDoc y PP-DocLayoutV4 usan Apache 2.0. El diccionario español de
Hunspell usa GPL-3.0, LGPL-3.0 o MPL-1.1.
