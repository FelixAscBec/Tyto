//! Guarda las fotos que muestra la ventana.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, Result};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize};

/// En pantalla no hace falta la foto completa, que puede pesar varios megas.
pub const ALTO_DE_HOJA: u32 = 1600;
/// Para imprimir una imagen a página completa.
pub const ALTO_DE_IMAGEN: u32 = 2400;
pub const ALTO_DE_PORTADA: u32 = 480;
pub const ALTO_DE_MINIATURA: u32 = 320;

pub fn reducir(imagen: &RgbImage, alto_maximo: u32) -> RgbImage {
    let (ancho, alto) = imagen.dimensions();
    if alto <= alto_maximo {
        return imagen.clone();
    }
    let nuevo_ancho = (ancho as u64 * alto_maximo as u64 / alto as u64) as u32;
    resize(
        imagen,
        nuevo_ancho.max(1),
        alto_maximo,
        FilterType::Triangle,
    )
}

pub fn guardar(imagen: &RgbImage, archivo: &Path) -> Result<()> {
    let mut destino = BufWriter::new(
        File::create(archivo)
            .with_context(|| format!("No se pudo guardar {}", archivo.display()))?,
    );
    JpegEncoder::new_with_quality(&mut destino, 85).encode_image(imagen)?;
    Ok(())
}
