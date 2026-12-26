# Fase 0: validar el OCR

Herramienta para medir qué tan bien se leen los libros antes de construir la aplicación.
No es la aplicación.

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

**Recursos.** Unos 2.1 s por página y un pico de 2.9 GB de memoria con imágenes de 2,800 píxeles de alto.

**Sistemas.** Las dos páginas de muestra dan el mismo resultado, 0.09 % de error, en Windows x64,
macOS con Apple Silicon, Ubuntu 24.04 y Ubuntu 26.04. Se revisa en cada cambio con
`.github/workflows/fase0.yml`. En Ubuntu 22.04 no compila: el ONNX Runtime que descarga `ort`
pide glibc 2.38. Para soportarlo habría que incluir la biblioteca oficial de Microsoft y cargarla
con la opción `load-dynamic` de `ort`, sin probar.

## Qué falta comprobar

- Más libros. Las cinco fotos reales salen de solo dos, y solo hubo 9 errores que resaltar.
- Páginas con varias columnas o con mucho texto dentro de imágenes. Se dejaron fuera 5 páginas así.
- Mac con procesador Intel: `ort` no publica una versión ya compilada para esa plataforma.

## Qué debe resolver la aplicación

- Zonas quemadas por la luz: la letra ya no existe en la foto. Hay que pedir otra foto.
- El número de página en el margen se pega al renglón de al lado.
- Las llamadas de nota salen con números normales y elevados mezclados, como `(1⁴)`.

## Cómo usarla

Necesita Rust 1.95 o posterior.

```bash
./descargar.sh            # modelos y diccionario, 64 MB
./descargar.sh --medium   # además el modelo grande, 139 MB
```

Todos los comandos aceptan `--help`.

```bash
cargo run --release -- humo
cargo run --release -- leer fotos
cargo run --release -- medir carpeta
cargo run --release -- umbral resultados/medicion.json
```

`medir` necesita la transcripción correcta en `foto.txt`, junto a `foto.jpg`. Las fotos HEIC hay que
convertirlas antes a JPG.

`fotos/`, `modelos/`, `diccionario/` y `resultados/` quedan fuera de git. En pantalla solo salen
cifras: el texto de los libros se guarda en `resultados/`.

## Licencias

- `oar-ocr`, PP-OCRv6 y UVDoc: Apache 2.0.
- Diccionario español de Hunspell: GPL-3.0, LGPL-3.0 o MPL-1.1.
- `muestra/` contiene texto escrito para este proyecto.
