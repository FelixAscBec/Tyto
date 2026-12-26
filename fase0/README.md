# Qué tan bien lee Tyto

Herramienta para medir la lectura con páginas reales. Usa el mismo núcleo que la aplicación. Con ella
se eligió el OCR en la fase 0, antes de construir la app.

## Qué se decidió

| Decisión | Valor |
| --- | --- |
| Modelo | PP-OCRv6 `small` |
| Aplanar la hoja con UVDoc | Siempre |
| Seguridad mínima para aceptar un renglón | 0.5, en lugar del 0.6 de fábrica |
| Amarillo | Alguna letra con confianza menor a 0.95, o una letra omitida con más de 0.1 |
| Rojo | No está en el diccionario, salvo que se repita 3 veces o más con confianza de 0.98 o más |

## Por qué

Medido el 25 de diciembre de 2026 en una Mac M1 Pro, solo con el procesador.

**Modelo.** `medium` mejora muy poco y tarda casi 4 veces más.

| Prueba | Letras | Error `small` | Error `medium` |
| --- | ---: | ---: | ---: |
| Fotos reales de celular, 5 páginas de dos libros | 8,677 | 0.20 % | 0.15 % |
| Artículo con texto digital, 16 páginas | 59,890 | 0.36 % | 0.33 % |
| Foto simulada normal | 4,552 | 0.18 % | 0.15 % |
| Foto simulada con hoja curva | 4,552 | 0.31 % | 0.31 % |
| Foto simulada oscura | 4,552 | 0.44 % | 0.37 % |
| Foto simulada borrosa | 4,552 | 0.46 % | 0.44 % |

Las cinco fotos reales se eligieron entre las que daban más dudas: hojas curvas, dedos en la orilla y
zonas quemadas por la luz. La transcripción correcta la hizo Claude mirando la foto, antes de ver
lo que leyó el OCR. Después se revisó cada diferencia.

**Renglones perdidos.** Con los valores de fábrica, el detector descarta renglones enteros en
hojas curvas. Es el peor error posible: no se puede resaltar lo que no está en el texto.

| Ajustes | Error en las fotos reales | Palabras perdidas de 1,570 |
| --- | ---: | ---: |
| De fábrica | 21.47 % | 338 |
| Mínimo de 0.5 | 8.59 % | 135 |
| Mínimo de 0.5 y hoja aplanada | 0.20 % | 2 |

Debajo de 0.4 empieza a leer manchas como si fueran letras.

**Dudas.** `oar-ocr` solo da la confianza promedio de cada renglón. Aquí se decodifica la salida
cruda del modelo para tener la de cada letra, su segunda opción y las letras que casi escribe.

| Señal | Fotos reales | Fotos simuladas | Artículo | Avisos de más en fotos reales | En el artículo |
| --- | ---: | ---: | ---: | ---: | ---: |
| Solo diccionario | 5 de 9 | 14 de 46 | 135 de 156 | 4.2 % | 11.9 % |
| Solo letra menor a 0.95 | 8 de 9 | 40 de 46 | 117 de 156 | 1.5 % | 1.6 % |
| Las tres juntas | 9 de 9 | 45 de 46 | 143 de 156 | 5.5 % | 12.8 % |
| Las tres, sin nombres repetidos | 9 de 9 | no se midió | 142 de 156 | 4.3 % | 7.3 % |

Casi todos los avisos de más son nombres propios y ortografía antigua, como «fué».

**Recursos.** Unos 2.1 s por página, o 2.8 s con los párrafos, con imágenes de 2,800 píxeles de alto. En
la app, un libro completo de 142 páginas tardó 6 min 57 s, sin internet y sin que fallara ninguna. La
memoria llegó a 3.3 GB, más 0.4 GB de la ventana, y bajó a 66 MB al terminar de leer. El PDF pesaba 98 MB
y el libro ocupa 146 MB en la biblioteca.

**Revisión.** Lo anterior es palabra por palabra. En la aplicación, además, no se marca lo que da igual:
una raya que pudo ser guion, una cifra que pudo ir elevada ni un número romano.

| Prueba | Errores marcados | Acierta la primera sugerencia | Avisos de más |
| --- | ---: | ---: | ---: |
| Fotos reales de celular, 5 páginas | 6 de 6 | 2 de 6 | 4.4 % |
| Fotos simuladas, 16 páginas | 55 de 55 | 47 de 55 | 2.8 % |

Son menos errores que en la tabla anterior porque armar los párrafos ya resuelve algunos, como el
número de página pegado a una palabra. En las fotos reales la sugerencia falla sobre todo donde la luz
borró la letra. En los dos libros completos salen de 5 a 12 dudas por página.

**Párrafos.** Un párrafo está bien si es del tipo correcto y empieza y termina donde debe.

| Prueba | Párrafos y notas correctos |
| --- | ---: |
| Fotos reales de celular, 5 páginas | 22 de 22 |
| Fotos simuladas, 16 páginas | 130 de 132 |

Los 2 que faltan están bien cortados, pero son renglones cortos con más de tres letras mal leídas.
Leído el libro completo, los encabezados se descartan porque se repiten.

La nota al pie se reconoce por el ancho de su letra, entre 0.80 y 0.93 del texto normal. La altura del
renglón no sirve: crece cuando está inclinado.

El libro completo salió en EPUB, sin errores según EPUBCheck, y en un PDF de 103 páginas. Exportar los
dos tardó menos de un segundo.

**Sistemas.** Las dos páginas de muestra dan el mismo resultado, 0.09 % de error, en Windows x64,
macOS con Apple Silicon, Ubuntu 24.04 y Ubuntu 26.04. La app ya instalada las lee y las exporta sin
internet en Windows y Ubuntu 24.04, y también funciona en Ubuntu 26.04, Debian 13 y Fedora 45. Se
revisa en cada cambio con `.github/workflows/revision.yml`. En Ubuntu 22.04 no compila: el ONNX Runtime que descarga `ort`
pide glibc 2.38. Para soportarlo habría que incluir la biblioteca oficial de Microsoft y cargarla
con la opción `load-dynamic` de `ort`, sin probar.

## Qué falta comprobar

- Más libros. Las cinco fotos reales salen de solo dos, y solo hubo 9 errores que resaltar.
- Páginas con varias columnas o con mucho texto dentro de imágenes. Se dejaron fuera 5 páginas así.
- Mac con procesador Intel: `ort` no publica una versión ya compilada para esa plataforma.

## Qué falta resolver

- Zonas quemadas por la luz: la letra ya no existe en la foto. Hay que pedir otra foto.
- El signo `¡` no existe para el modelo, y a veces lee la raya de diálogo `—` como un guion. La
  aplicación los propone, pero hay que aceptarlos.
- Los avisos de más en libros antiguos: «fué» y «dió» no están en el diccionario actual.

## Cómo usarla

Desde la carpeta principal, con los modelos ya descargados. Todos los comandos aceptan `--help`.

```bash
cargo run --release -p tyto-fase0 -- humo
cargo run --release -p tyto-fase0 -- leer carpeta
cargo run --release -p tyto-fase0 -- medir carpeta
cargo run --release -p tyto-fase0 -- umbral fase0/resultados/medicion.json
cargo run --release -p tyto-fase0 -- parrafos carpeta
cargo run --release -p tyto-fase0 -- revision carpeta
cargo run --release -p tyto-fase0 -- libro libro.pdf --desde 9 --paginas 20 --exportar
cargo run --release -p tyto-fase0 -- exportar fase0/muestra/edicion.json
```

Para comparar con el modelo grande: `recursos/descargar.sh --medium`, 139 MB más.

`medir` necesita la transcripción correcta en `foto.txt`, junto a `foto.jpg`, y `parrafos` y
`revision` la necesitan en `foto.parrafos.txt`, con un párrafo por línea.

`fase0/fotos/`, `fase0/resultados/` y `recursos/` quedan fuera de git, salvo el script de descarga. En pantalla solo salen
cifras: el texto de los libros se guarda en `resultados/`.

`muestra/` contiene texto escrito para este proyecto.
