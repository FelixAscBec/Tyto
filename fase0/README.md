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

**Modelo.** `medium` casi no mejora y tarda 3.4 veces más.

| Prueba | Letras | Error `small` | Error `medium` |
| --- | ---: | ---: | ---: |
| Artículo con texto digital, 16 páginas | 59,890 | 0.36 % | 0.33 % |
| Foto simulada normal | 4,552 | 0.18 % | 0.15 % |
| Foto simulada con hoja curva | 4,552 | 0.31 % | 0.31 % |
| Foto simulada oscura | 4,552 | 0.44 % | 0.37 % |
| Foto simulada borrosa | 4,552 | 0.46 % | 0.44 % |

**Renglones perdidos.** Con los valores de fábrica, el detector descarta renglones enteros en
hojas curvas. Es el peor error posible: no se puede resaltar lo que no está en el texto.

| Ajustes | Error en hoja curva | Palabras leídas en un escaneo real de 16 páginas |
| --- | ---: | ---: |
| De fábrica | 11.53 % | 4,137 |
| Con aplanado | 0.31 % | 4,605 |
| Con aplanado y mínimo de 0.5 | 0.31 % | 4,769 |

Debajo de 0.4 empieza a leer manchas como si fueran letras.

**Dudas.** `oar-ocr` solo da la confianza promedio de cada renglón. Aquí se decodifica la salida
cruda del modelo para tener la de cada letra, su segunda opción y las letras que casi escribe.

| Señal | Errores resaltados en fotos simuladas | Errores resaltados en el artículo | Avisos de más en el artículo |
| --- | ---: | ---: | ---: |
| Solo diccionario | 14 de 46 | 135 de 156 | 11.9 % |
| Solo letra menor a 0.95 | 40 de 46 | 117 de 156 | 1.6 % |
| Las tres juntas | 45 de 46 | 143 de 156 | 12.8 % |
| Las tres, sin nombres repetidos | no se midió | 142 de 156 | 7.3 % |

**Recursos.** Unos 2.1 s por página y un pico de 2.9 GB de memoria con imágenes de 2,800 píxeles de alto.

**Sistemas.** Las dos páginas de muestra dan el mismo resultado, 0.09 % de error, en Windows x64,
macOS con Apple Silicon, Ubuntu 24.04 y Ubuntu 26.04. Se revisa en cada cambio con
`.github/workflows/fase0.yml`. En Ubuntu 22.04 no compila: el ONNX Runtime que descarga `ort`
pide glibc 2.38. Para soportarlo habría que incluir la biblioteca oficial de Microsoft y cargarla
con la opción `load-dynamic` de `ort`, sin probar.

## Qué falta comprobar

- El error real en escaneos: dos de los tres PDF de prueba no tienen una transcripción correcta con
  qué comparar. Sus cifras dicen cuántas palabras se leyeron, no cuántas están bien.
- Fotos de celular verdaderas. Las curvas, oscuras y borrosas de la tabla son simuladas.
- Páginas con varias columnas o con mucho texto dentro de imágenes. Se dejaron fuera 5 páginas así.
- Mac con procesador Intel: `ort` no publica una versión ya compilada para esa plataforma.

## Cómo usarla

Necesita Rust 1.95 o posterior.

```bash
./descargar.sh            # modelos y diccionario, 64 MB
./descargar.sh --medium   # además el modelo grande, 139 MB
```

Todos los comandos aceptan `--help`.

```bash
cargo run --release -- humo
cargo run --release -- leer fotos --aplanar
cargo run --release -- medir carpeta --aplanar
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
