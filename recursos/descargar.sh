#!/usr/bin/env bash
# Baja los modelos y el diccionario, y comprueba la huella SHA-256 de cada archivo.
set -euo pipefail
cd "$(dirname "$0")"

MODELOS=https://github.com/GreatV/oar-ocr/releases/download
# Versión fija del diccionario, para que la huella no cambie.
DICCIONARIO=https://raw.githubusercontent.com/wooorm/dictionaries/836d7c2032167880e639a1fe522748733e528c2d/dictionaries/es

huella() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

bajar() {
  local destino=$1 url=$2 esperada=$3
  if [[ -f $destino && $(huella "$destino") == "$esperada" ]]; then
    echo "ya está  $destino"
    return
  fi
  mkdir -p "$(dirname "$destino")"
  curl -sSfL --retry 3 -o "$destino.parcial" "$url"
  if [[ $(huella "$destino.parcial") != "$esperada" ]]; then
    rm -f "$destino.parcial"
    echo "huella distinta: $destino" >&2
    exit 1
  fi
  mv "$destino.parcial" "$destino"
  echo "listo    $destino"
}

bajar modelos/pp-ocrv6_small_det.onnx "$MODELOS/v0.7.0/pp-ocrv6_small_det.onnx" d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e
bajar modelos/pp-ocrv6_small_rec.onnx "$MODELOS/v0.7.0/pp-ocrv6_small_rec.onnx" 5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634
bajar modelos/ppocrv6_dict.txt "$MODELOS/v0.7.0/ppocrv6_dict.txt" b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d
bajar modelos/uvdoc.onnx "$MODELOS/v0.3.0/uvdoc.onnx" 1092557894d49644e7858b293df6cb9c873d53e51319b91a8614ca9c71686dc0
bajar modelos/pp-doclayoutv4.onnx "$MODELOS/v0.11.2/pp-doclayoutv4.onnx" 88729081d05408c7435a0c8766dc62f03d655767cca220bae00742e7a0cdf49a
bajar diccionario/index.aff "$DICCIONARIO/index.aff" 892039d59db11d747061b81c3a92a52d48ba0e055b5835af1943cbd3c2fba85b
bajar diccionario/index.dic "$DICCIONARIO/index.dic" 907f786a8ceb3456722b20ad91dd4dbe99c5c16e45015ea63155e36f26b06d2c
bajar diccionario/license "$DICCIONARIO/license" a21581497f07b5e550e438d26890ea2b1704492357de67740613bd589b1c652a

# Solo para comparar: pesa 139 MB y casi no mejora el resultado.
if [[ ${1:-} == --medium ]]; then
  bajar modelos/pp-ocrv6_medium_det.onnx "$MODELOS/v0.7.0/pp-ocrv6_medium_det.onnx" eb13b44b25bb36f89528b68720af8a61d9cf381176107f465db1757b65d086e1
  bajar modelos/pp-ocrv6_medium_rec.onnx "$MODELOS/v0.7.0/pp-ocrv6_medium_rec.onnx" 9c09abf0957f7968c7586464b7397b84ad2387a0497a351af40e9acc71b673ba
fi
