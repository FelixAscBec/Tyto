//! Saca las páginas de un PDF como imágenes.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::object::{Name, Stream};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::RgbImage;

/// Un PDF sin fotos, hecho en computadora, se dibuja a 200 puntos por pulgada.
const ESCALA_SIN_FOTO: f32 = 200.0 / 72.0;
/// Más grande no mejora la lectura y gasta mucha memoria.
const LADO_MAXIMO: f32 = 4000.0;

pub struct ArchivoPdf(Pdf);

impl ArchivoPdf {
    pub fn abrir(ruta: &Path) -> Result<Self> {
        let datos = std::fs::read(ruta)
            .with_context(|| format!("No se pudo abrir el archivo {}", ruta.display()))?;
        let pdf = catch_unwind(AssertUnwindSafe(|| Pdf::new(datos)))
            .map_err(|_| anyhow!("El PDF está dañado"))?
            .map_err(|error| match error {
                LoadPdfError::Decryption(_) => anyhow!("El PDF está protegido con contraseña"),
                LoadPdfError::Invalid => anyhow!("El archivo no es un PDF válido"),
            })?;
        if pdf.pages().is_empty() {
            return Err(anyhow!("El PDF no tiene páginas"));
        }
        Ok(Self(pdf))
    }

    pub fn paginas(&self) -> usize {
        self.0.pages().len()
    }

    /// Dibuja la página al tamaño de la foto que contiene, para no perder detalle.
    pub fn imagen(&self, indice: usize) -> Result<RgbImage> {
        let pagina = self
            .0
            .pages()
            .get(indice)
            .with_context(|| format!("El PDF no tiene página {}", indice + 1))?;
        let (ancho, alto) = pagina.render_dimensions();
        let escala = ancho_de_la_foto(pagina)
            .map_or(ESCALA_SIN_FOTO, |foto| foto / pagina.base_dimensions().0)
            .max(ESCALA_SIN_FOTO)
            .min(LADO_MAXIMO / ancho.max(alto));

        // Un PDF dañado puede hacer fallar al lector: se pierde esa página, no el libro.
        let dibujo = catch_unwind(AssertUnwindSafe(|| {
            render(
                pagina,
                &RenderCache::new(),
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: escala,
                    y_scale: escala,
                    bg_color: WHITE,
                },
            )
        }))
        .map_err(|_| anyhow!("No se pudo dibujar la página {}", indice + 1))?;
        let rgb = dibujo
            .data_as_u8_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect();
        RgbImage::from_raw(dibujo.width().into(), dibujo.height().into(), rgb)
            .context("La imagen de la página quedó incompleta")
    }
}

/// Ancho en píxeles de la foto más grande de la página.
fn ancho_de_la_foto(pagina: &Page<'_>) -> Option<f32> {
    let objetos = &pagina.resources().x_objects;
    objetos
        .keys()
        .filter_map(|nombre: Name<'_>| objetos.get::<Stream<'_>>(nombre))
        .filter_map(|objeto| objeto.dict().get::<f32>(b"Width"))
        .reduce(f32::max)
}
