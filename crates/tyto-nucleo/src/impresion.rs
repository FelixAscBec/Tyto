//! El PDF con diseño de libro, que compone Typst.
//!
//! El texto le llega como datos y no como código, así que nada de lo que diga el libro puede
//! confundirse con una orden.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use anyhow::{Context, Result, anyhow};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use serde::Serialize;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;
use typst_render::RenderOptions;

use crate::edicion::{Edicion, NotasDeCapitulo, Portada};

const PLANTILLA: &str = include_str!("libro.typ");

/// Con la página de 210 mm de alto, son unos 1600 píxeles.
const PIXELES_POR_PUNTO: f64 = 2.7;

static LETRAS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    typst_assets::fonts()
        .flat_map(|datos| Font::iter(Bytes::new(datos)))
        .collect()
});

/// El libro entero en PDF.
pub fn pdf(edicion: &Edicion) -> Result<Vec<u8>> {
    let documento = componer(edicion, false)?;
    let opciones = PdfOptions {
        ident: Smart::Custom(edicion.identificador.clone()),
        creator: Smart::Custom(Some("Tyto".to_string())),
        ..PdfOptions::default()
    };
    typst_pdf::pdf(&documento, &opciones).map_err(|errores| explicar(&errores))
}

/// La portada en JPG: la foto, o la misma que lleva el PDF.
pub fn portada(edicion: &Edicion) -> Result<Vec<u8>> {
    if let Portada::Foto { archivo } = &edicion.portada {
        return fs::read(archivo).context("No se pudo abrir la foto de la portada");
    }
    let documento = componer(edicion, true)?;
    let pagina = documento
        .pages()
        .first()
        .context("La portada salió vacía")?;
    let opciones = RenderOptions {
        pixel_per_pt: PIXELES_POR_PUNTO.into(),
        ..RenderOptions::default()
    };
    let dibujo = typst_render::render(pagina, &opciones);
    // La portada es opaca, así que no importa que el color venga multiplicado por la opacidad.
    let imagen = RgbaImage::from_raw(dibujo.width(), dibujo.height(), dibujo.take())
        .context("La portada salió vacía")?;
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, 90)
        .encode_image(&DynamicImage::ImageRgba8(imagen).into_rgb8())?;
    Ok(jpg)
}

fn componer(edicion: &Edicion, solo_portada: bool) -> Result<PagedDocument> {
    let taller = Taller::nuevo(edicion, solo_portada)?;
    let documento = typst::compile(&taller).output;
    // Typst guarda lo que calculó por si se compone otra vez, y un libro ocupa mucho.
    comemo::evict(0);
    documento.map_err(|errores| explicar(&errores))
}

fn explicar(errores: &[SourceDiagnostic]) -> anyhow::Error {
    let mensajes: Vec<&str> = errores.iter().map(|e| e.message.as_str()).collect();
    anyhow!(mensajes.join(". ")).context("No se pudo componer el PDF")
}

#[derive(Serialize)]
struct Datos<'a> {
    #[serde(flatten)]
    edicion: &'a Edicion,
    notas: Vec<NotasDeCapitulo<'a>>,
    solo_portada: bool,
}

/// Lo que Typst puede ver: la plantilla, el libro y sus imágenes. Nada más del disco.
struct Taller {
    biblioteca: LazyHash<Library>,
    letras: LazyHash<FontBook>,
    plantilla: Source,
    datos: Bytes,
    portada: Option<PathBuf>,
    imagenes: Vec<PathBuf>,
}

impl Taller {
    fn nuevo(edicion: &Edicion, solo_portada: bool) -> Result<Self> {
        let ruta = VirtualPath::new("libro.typ").map_err(|e| anyhow!("{e:?}"))?;
        let id = RootedPath::new(VirtualRoot::Project, ruta).intern();
        Ok(Self {
            biblioteca: LazyHash::new(<Library as LibraryExt>::default()),
            letras: LazyHash::new(FontBook::from_fonts(LETRAS.iter())),
            plantilla: Source::new(id, PLANTILLA.to_string()),
            datos: Bytes::new(serde_json::to_vec(&Datos {
                edicion,
                notas: edicion.notas_al_final(),
                solo_portada,
            })?),
            portada: match &edicion.portada {
                Portada::Foto { archivo } => Some(archivo.clone()),
                Portada::Letras => None,
            },
            imagenes: edicion.imagenes.clone(),
        })
    }
}

impl World for Taller {
    fn library(&self) -> &LazyHash<Library> {
        &self.biblioteca
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.letras
    }

    fn main(&self) -> FileId {
        self.plantilla.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        match id == self.plantilla.id() {
            true => Ok(self.plantilla.clone()),
            false => Err(FileError::NotSource),
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let ruta = id.get().vpath().get_without_slash().to_string();
        let archivo = match ruta.as_str() {
            "libro.json" => return Ok(self.datos.clone()),
            "portada.jpg" => self.portada.as_ref(),
            otra => otra
                .strip_prefix("imagenes/")
                .and_then(|n| n.strip_suffix(".jpg"))
                .and_then(|n| n.parse().ok())
                .and_then(|n: usize| self.imagenes.get(n)),
        };
        let archivo = archivo.ok_or_else(|| FileError::NotFound(ruta.into()))?;
        let datos = fs::read(archivo).map_err(|e| FileError::from_io(e, archivo))?;
        Ok(Bytes::new(datos))
    }

    fn font(&self, indice: usize) -> Option<Font> {
        LETRAS.get(indice).cloned()
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::edicion::{Capitulo, Letras, Nota, Pieza, Trozo};
    use crate::formato::{AjustesDeExportar, Alineacion, Enfasis, Estilo, Margenes, Sangria};

    fn letras(texto: &str) -> Letras {
        Letras {
            texto: texto.to_string(),
            ..Letras::default()
        }
    }

    /// Un libro con todo lo que se puede elegir en el editor.
    fn libro(ajustes: AjustesDeExportar) -> Edicion {
        let nota = |numero: usize| Nota {
            numero,
            llamada: numero.to_string(),
            parrafos: vec![vec![letras("Hijas de Zeus.")], vec![letras("Y más.")]],
        };
        let parrafo = |estilo| Pieza::Parrafo {
            trozos: vec![
                Trozo::Texto(letras("Las musas ")),
                Trozo::Texto(Letras {
                    texto: "de Homero".to_string(),
                    enfasis: Enfasis {
                        cursiva: true,
                        negrita: true,
                    },
                }),
            ],
            estilo,
        };
        let mut piezas = vec![Pieza::Parrafo {
            trozos: vec![
                Trozo::Texto(letras("Dijo")),
                Trozo::Nota { nota: nota(1) },
                Trozo::Texto(letras(".")),
            ],
            estilo: Estilo::default(),
        }];
        for alineacion in [
            Alineacion::Izquierda,
            Alineacion::Centro,
            Alineacion::Derecha,
            Alineacion::Justificado,
        ] {
            for sangria in [Sangria::Primera, Sangria::Ninguna, Sangria::Bloque] {
                piezas.push(parrafo(Estilo {
                    alineacion: Some(alineacion),
                    sangria: Some(sangria),
                    espacio: true,
                    ancho: None,
                }));
            }
        }
        piezas.extend((2..=4).map(|nivel| Pieza::Subtitulo {
            nivel,
            trozos: vec![Trozo::Texto(letras("Un apartado"))],
            estilo: Estilo::default(),
        }));
        piezas.push(Pieza::NotaSuelta { nota: nota(2) });
        Edicion {
            titulo: "Prueba".to_string(),
            autor: String::new(),
            identificador: "0".repeat(32),
            portada: Portada::Letras,
            capitulos: vec![Capitulo {
                nombre: "Uno".to_string(),
                titulo: vec![vec![Trozo::Texto(letras("Uno"))]],
                alineacion: Some(Alineacion::Izquierda),
                piezas,
            }],
            imagenes: Vec::new(),
            ajustes,
        }
    }

    #[test]
    fn compone_todos_los_estilos() {
        let paginas = |notas_al_final| {
            let ajustes = AjustesDeExportar {
                notas_al_final,
                ..AjustesDeExportar::default()
            };
            let edicion = libro(ajustes);
            componer(&edicion, false).unwrap().pages().len()
        };
        // Al final, las notas van en su propia página.
        assert_eq!(paginas(true), paginas(false) + 1);
    }

    #[test]
    fn los_margenes_cambian_cuanto_cabe() {
        let paginas = |margen: f32| {
            let mut edicion = libro(AjustesDeExportar {
                margenes: Margenes {
                    interior: margen,
                    exterior: margen,
                    superior: margen,
                    inferior: margen,
                },
                ..AjustesDeExportar::default()
            });
            let largo = Pieza::Parrafo {
                trozos: vec![Trozo::Texto(letras(&"palabra ".repeat(3000)))],
                estilo: Estilo::default(),
            };
            edicion.capitulos[0].piezas.push(largo);
            componer(&edicion, false).unwrap().pages().len()
        };
        assert!(paginas(45.0) > paginas(10.0) * 2);
    }
}
