//! Guarda las fotos que muestra la ventana.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize};

/// En pantalla no hace falta la foto completa, que puede pesar varios megas.
const ALTO_EN_PANTALLA: u32 = 1600;

/// Cada lectura usa su carpeta, porque la ventana recuerda las imágenes por su nombre.
pub fn carpeta_nueva(base: &Path) -> Result<PathBuf> {
    // Windows no deja borrar una imagen que la ventana aún muestra: se borrará la próxima vez.
    let _ = fs::remove_dir_all(base);
    let ahora = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let carpeta = base.join(ahora.to_string());
    fs::create_dir_all(&carpeta).context("No se pudo crear la carpeta de trabajo")?;
    Ok(carpeta)
}

pub fn reducir(imagen: &RgbImage) -> RgbImage {
    let (ancho, alto) = imagen.dimensions();
    if alto <= ALTO_EN_PANTALLA {
        return imagen.clone();
    }
    let nuevo_ancho = (ancho as u64 * ALTO_EN_PANTALLA as u64 / alto as u64) as u32;
    resize(
        imagen,
        nuevo_ancho.max(1),
        ALTO_EN_PANTALLA,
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
