//! El PDF con diseño de libro, que compone Typst.
//!
//! El texto le llega como datos y no como código, así que nada de lo que diga el libro puede
//! confundirse con una orden.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, GenericImageView, ImageEncoder, RgbImage, RgbaImage};
use serde::Serialize;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Label, Selector, Smart, Value};
use typst::introspection::{Introspector, MetadataElem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::{LazyHash, PicoStr};
use typst::{Library, LibraryExt, World};
use typst_layout::{Page, PagedDocument};
use typst_pdf::PdfOptions;
use typst_render::RenderOptions;

use crate::edicion::{Edicion, NotasDeCapitulo, Portada};
use crate::formato::{Hoja, Letra};
use crate::letras::Surtido;
use crate::parrafos::IdPalabra;

const PLANTILLA: &str = include_str!("libro.typ");

const MUESTRA: &str = r#"
#let letra = json("libro.json")
#set page(width: 230pt, height: 58pt, margin: (x: 9pt, y: 0pt))
#set text(font: letra.nombres, size: 11pt, lang: "es")
#show strong: set text(stroke: if letra.sin_negrita { 0.03em })
#set par(leading: 0.62em)
#set align(horizon)
En un lugar de la Mancha, de cuyo nombre no quiero acordarme… \
_En cursiva_, *en negrita* y 0123456789.
"#;

/// Con la página de 210 mm de alto, son unos 1600 píxeles.
const PIXELES_POR_PUNTO: f64 = 2.7;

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
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, 90)
        .encode_image(&dibujar(pagina, PIXELES_POR_PUNTO)?)?;
    Ok(jpg)
}

fn dibujar(pagina: &Page, pixeles_por_punto: f64) -> Result<RgbImage> {
    let opciones = RenderOptions {
        pixel_per_pt: pixeles_por_punto.into(),
        ..RenderOptions::default()
    };
    let dibujo = typst_render::render(pagina, &opciones);
    // La página es opaca, así que no importa que el color venga multiplicado por la opacidad.
    let imagen = RgbaImage::from_raw(dibujo.width(), dibujo.height(), dibujo.take())
        .context("La página salió vacía")?;
    Ok(DynamicImage::ImageRgba8(imagen).into_rgb8())
}

/// El PDF ya compuesto, para verlo página por página antes de guardarlo.
pub struct VistaPrevia {
    documento: PagedDocument,
    /// Dónde empieza cada párrafo.
    lugares: HashMap<IdPalabra, LugarImpreso>,
}

/// Un lugar del PDF.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LugarImpreso {
    /// Contando desde 1.
    pub pagina: usize,
    /// Qué tan abajo, de 0 a 1.
    pub altura: f32,
}

impl LugarImpreso {
    pub const PRINCIPIO: Self = Self {
        pagina: 1,
        altura: 0.0,
    };
}

impl VistaPrevia {
    /// Más no se distingue en ninguna pantalla, y una página ya ocuparía 30 megas.
    const ANCHO_MAXIMO: u32 = 2800;

    pub fn componer(edicion: &Edicion) -> Result<Self> {
        let documento = componer(edicion, false)?;
        let guia = documento.introspector();
        let parrafo = Label::new(PicoStr::intern("parrafo")).context("La etiqueta va vacía")?;
        let lugares = guia
            .query(&Selector::Label(parrafo))
            .iter()
            .filter_map(|marca| {
                let Value::Int(numero) = marca.to_packed::<MetadataElem>()?.value else {
                    return None;
                };
                let id = IdPalabra::de_numero(numero.try_into().ok()?);
                let lugar = guia.position(marca.location()?)?;
                let pagina = lugar.page.get();
                let alto = documento.pages().get(pagina - 1)?.frame.height();
                let altura = (lugar.point.y / alto) as f32;
                Some((id, LugarImpreso { pagina, altura }))
            })
            .collect();
        Ok(Self { documento, lugares })
    }

    pub fn paginas(&self) -> usize {
        self.documento.pages().len()
    }

    /// Dónde empieza un párrafo. Una nota o un pie de foto no tienen lugar propio: van con otro.
    pub fn lugar_de(&self, parrafo: IdPalabra) -> Option<LugarImpreso> {
        self.lugares.get(&parrafo).copied()
    }

    /// Una página en PNG. `numero` cuenta desde 1, y `ancho` va en píxeles.
    pub fn pagina(&self, numero: usize, ancho: u32) -> Result<Vec<u8>> {
        let pagina = numero
            .checked_sub(1)
            .and_then(|i| self.documento.pages().get(i))
            .context("Esa página no existe")?;
        let ancho = ancho.clamp(1, Self::ANCHO_MAXIMO);
        let imagen = dibujar(pagina, f64::from(ancho) / pagina.frame.width().to_pt())?;
        let mut png = Vec::new();
        // Son para verlas un momento: importa más la prisa que el tamaño.
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
            .write_image(
                &imagen,
                imagen.width(),
                imagen.height(),
                image::ExtendedColorType::Rgb8,
            )?;
        Ok(png)
    }
}

/// Unos renglones con esa letra, en PNG, para elegirla viéndola. `ancho` va en píxeles.
pub fn muestra(letra: &Letra, ancho: u32) -> Result<Vec<u8>> {
    let documento = compilar(&Taller::de_muestra(letra)?)?;
    VistaPrevia {
        documento,
        lugares: HashMap::new(),
    }
    .pagina(1, ancho)
}

fn componer(edicion: &Edicion, solo_portada: bool) -> Result<PagedDocument> {
    compilar(&Taller::nuevo(edicion, solo_portada)?)
}

fn compilar(taller: &Taller) -> Result<PagedDocument> {
    let documento = typst::compile(taller).output;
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
    diseno: Diseno<'a>,
    /// Falta si la portada llena la página.
    encuadre: Option<Encuadre>,
    solo_portada: bool,
}

/// Una portada que no tiene la forma de la página va completa, sin recortarle nada. Lo que sobra se
/// pinta del color de sus orillas.
#[derive(Debug, PartialEq, Serialize)]
struct Encuadre {
    /// Si lo que sobra queda a los lados, y no arriba y abajo.
    a_los_lados: bool,
    antes: String,
    despues: String,
}

impl Encuadre {
    /// Hasta aquí se puede recortar para llenar la página sin que se note.
    const SE_CONSERVA: f32 = 0.85;

    /// `forma` es el ancho de la página entre su alto.
    fn de(imagen: &RgbImage, forma: f32) -> Option<Self> {
        let (ancho, alto) = imagen.dimensions();
        let suya = ancho as f32 / alto as f32;
        if (suya / forma).min(forma / suya) >= Self::SE_CONSERVA {
            return None;
        }
        let a_los_lados = suya < forma;
        let grueso = |largo: u32| (largo / 50).max(1);
        let color = |x: u32, y: u32, ancho: u32, alto: u32| {
            let mut suma = [0u64; 3];
            for (_, _, punto) in imagen.view(x, y, ancho, alto).pixels() {
                for (total, canal) in suma.iter_mut().zip(punto.0) {
                    *total += u64::from(canal);
                }
            }
            let [r, g, b] = suma.map(|total| total / u64::from(ancho * alto));
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        let (antes, despues) = if a_los_lados {
            let g = grueso(ancho);
            (color(0, 0, g, alto), color(ancho - g, 0, g, alto))
        } else {
            let g = grueso(alto);
            (color(0, 0, ancho, g), color(0, alto - g, ancho, g))
        };
        Some(Self {
            a_los_lados,
            antes,
            despues,
        })
    }
}

/// Lo que se eligió, en las medidas de Typst.
#[derive(Serialize)]
struct Diseno<'a> {
    ancho: f32,
    alto: f32,
    letra: LetraElegida<'a>,
    entre_renglones: f32,
}

#[derive(Serialize)]
struct LetraElegida<'a> {
    nombres: &'a [String],
    sin_negrita: bool,
}

impl<'a> From<&'a Surtido> for LetraElegida<'a> {
    fn from(surtido: &'a Surtido) -> Self {
        Self {
            nombres: &surtido.nombres,
            sin_negrita: surtido.sin_negrita,
        }
    }
}

/// Lo que Typst puede ver: la plantilla, el libro y sus imágenes. Nada más del disco.
struct Taller {
    biblioteca: LazyHash<Library>,
    letras: Surtido,
    plantilla: Source,
    datos: Bytes,
    portada: Option<PathBuf>,
    imagenes: Vec<PathBuf>,
}

impl Taller {
    fn nuevo(edicion: &Edicion, solo_portada: bool) -> Result<Self> {
        let ajustes = &edicion.ajustes;
        // Sola, la portada es para un EPUB, donde el tamaño de la página no existe.
        let hoja = if solo_portada {
            Hoja::default()
        } else {
            ajustes.hoja
        };
        let (ancho, alto) = hoja.medidas();
        let encuadre = match &edicion.portada {
            Portada::Foto { archivo } => {
                let foto =
                    image::open(archivo).context("No se pudo abrir la foto de la portada")?;
                Encuadre::de(&foto.into_rgb8(), ancho / alto)
            }
            Portada::Letras => None,
        };
        let letras = Surtido::con(&ajustes.letra);
        let datos = serde_json::to_vec(&Datos {
            edicion,
            notas: edicion.notas_al_final(),
            diseno: Diseno {
                ancho,
                alto,
                letra: (&letras).into(),
                entre_renglones: ajustes.interlineado.espacio(),
            },
            encuadre,
            solo_portada,
        })?;
        Ok(Self {
            portada: match &edicion.portada {
                Portada::Foto { archivo } => Some(archivo.clone()),
                Portada::Letras => None,
            },
            imagenes: edicion.imagenes.clone(),
            ..Self::con(PLANTILLA, letras, datos)?
        })
    }

    fn de_muestra(letra: &Letra) -> Result<Self> {
        let letras = Surtido::con(letra);
        let datos = serde_json::to_vec(&LetraElegida::from(&letras))?;
        Self::con(MUESTRA, letras, datos)
    }

    fn con(plantilla: &str, letras: Surtido, datos: Vec<u8>) -> Result<Self> {
        let ruta = VirtualPath::new("libro.typ").map_err(|e| anyhow!("{e:?}"))?;
        let id = RootedPath::new(VirtualRoot::Project, ruta).intern();
        Ok(Self {
            biblioteca: LazyHash::new(<Library as LibraryExt>::default()),
            letras,
            plantilla: Source::new(id, plantilla.to_string()),
            datos: Bytes::new(datos),
            portada: None,
            imagenes: Vec::new(),
        })
    }
}

impl World for Taller {
    fn library(&self) -> &LazyHash<Library> {
        &self.biblioteca
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.letras.catalogo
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
        self.letras.letra(indice)
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod pruebas {
    use typst::layout::{Frame, FrameItem};

    use super::*;
    use crate::edicion::{Capitulo, Letras, Nota, Pieza, Trozo};
    use crate::formato::{
        AjustesDeExportar, Alineacion, Enfasis, Estilo, Interlineado, Letra, Margenes, Sangria,
        Separacion,
    };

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
                        tamano: Some(150),
                    },
                }),
            ],
            estilo,
        };
        let mut piezas = vec![Pieza::Parrafo {
            trozos: vec![
                Trozo::Texto(letras("Dijo")),
                Trozo::Nota {
                    nota: nota(1),
                    tamano: None,
                },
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
                    ..Estilo::default()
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
                parrafos: (1..).map(IdPalabra::de_numero).take(piezas.len()).collect(),
                piezas,
            }],
            imagenes: Vec::new(),
            ajustes,
        }
    }

    fn paginas(edicion: &Edicion) -> usize {
        componer(edicion, false).unwrap().pages().len()
    }

    fn parrafo_largo() -> Pieza {
        Pieza::Parrafo {
            trozos: vec![Trozo::Texto(letras(&"palabra ".repeat(3000)))],
            estilo: Estilo::default(),
        }
    }

    #[test]
    fn compone_todos_los_estilos() {
        let con = |notas_al_final| {
            paginas(&libro(AjustesDeExportar {
                notas_al_final,
                ..AjustesDeExportar::default()
            }))
        };
        // Al final, las notas van en su propia página.
        assert_eq!(con(true), con(false) + 1);
    }

    #[test]
    fn el_diseno_cambia_cuanto_cabe() {
        let con = |ajustes: AjustesDeExportar| {
            let mut edicion = libro(ajustes);
            edicion.capitulos[0].piezas.push(parrafo_largo());
            paginas(&edicion)
        };
        let normal = AjustesDeExportar::default();
        let margen = |margen: f32| Margenes {
            interior: margen,
            exterior: margen,
            superior: margen,
            inferior: margen,
        };
        let margenes = |m| {
            con(AjustesDeExportar {
                margenes: margen(m),
                ..normal.clone()
            })
        };
        assert!(margenes(45.0) > margenes(10.0) * 2);
        let tamano = |tamano| {
            con(AjustesDeExportar {
                tamano,
                ..normal.clone()
            })
        };
        assert!(tamano(18.0) > tamano(10.5) * 2);
        let entre = |interlineado| {
            con(AjustesDeExportar {
                interlineado,
                ..normal.clone()
            })
        };
        assert!(entre(Interlineado::Doble) > entre(Interlineado::Compacto));
        let hoja = |hoja| {
            con(AjustesDeExportar {
                hoja,
                ..normal.clone()
            })
        };
        assert!(hoja(Hoja::Libro) > hoja(Hoja::Carta));
    }

    #[test]
    fn un_parrafo_mas_grande_ocupa_mas_en_proporcion() {
        // Cuánto mide de alto un párrafo que cabe en una página, por lo que baja el que le sigue.
        let alto = |tamano, tipo: fn(Vec<Trozo>) -> Pieza| {
            let mut edicion = libro(AjustesDeExportar::default());
            let grande = Trozo::Texto(Letras {
                texto: "la ".repeat(75),
                enfasis: Enfasis {
                    tamano,
                    ..Enfasis::default()
                },
            });
            edicion.capitulos[0].piezas = vec![
                tipo(vec![grande]),
                Pieza::Parrafo {
                    trozos: vec![Trozo::Texto(letras("Fin."))],
                    estilo: Estilo::default(),
                },
            ];
            let vista = VistaPrevia::componer(&edicion).unwrap();
            let [uno, dos] = [1, 2].map(|n| vista.lugar_de(IdPalabra::de_numero(n)).unwrap());
            assert_eq!(uno.pagina, dos.pagina);
            dos.altura - uno.altura
        };
        let parrafo: fn(Vec<Trozo>) -> Pieza = |trozos| Pieza::Parrafo {
            trozos,
            estilo: Estilo::default(),
        };
        let titulo: fn(Vec<Trozo>) -> Pieza = |trozos| Pieza::Subtitulo {
            nivel: 2,
            trozos,
            estilo: Estilo::default(),
        };
        for tipo in [parrafo, titulo] {
            // Al doble de tamaño caben la mitad de palabras en renglones del doble de alto. Si los
            // renglones siguieran igual de juntos, apenas llegaría al triple.
            let veces = alto(Some(200), tipo) / alto(None, tipo);
            assert!((3.4..5.0).contains(&veces), "{veces}");
        }
    }

    #[test]
    fn compone_con_todo_al_reves() {
        let ajustes = AjustesDeExportar {
            letra: Letra::ComputerModern,
            separacion: Separacion::Espacio,
            justificar: false,
            guiones: false,
            numeros_de_pagina: false,
            encabezados: false,
            indice: false,
            capitulos_a_la_derecha: true,
            ..AjustesDeExportar::default()
        };
        let mut edicion = libro(ajustes);
        for nombre in ["Dos", "Tres"] {
            edicion.capitulos.push(Capitulo {
                nombre: nombre.to_string(),
                titulo: vec![vec![Trozo::Texto(letras(nombre))]],
                piezas: vec![parrafo_largo()],
                ..Capitulo::default()
            });
        }
        let vista = VistaPrevia::componer(&edicion).unwrap();
        let segundo = componer(&edicion, false).unwrap();
        let guia = segundo.introspector();
        let capitulo = Label::new(PicoStr::intern("capitulo")).unwrap();
        let empiezan = guia.query(&Selector::Label(capitulo));
        // Los tres, y el de las notas.
        assert_eq!(empiezan.len(), 4);
        for marca in &empiezan {
            let pagina = guia.page(marca.location().unwrap()).unwrap().get();
            assert_eq!(pagina % 2, 1, "un capítulo empieza en la página {pagina}");
        }
        assert_eq!(vista.paginas(), segundo.pages().len());
    }

    /// Si no se ve nada en ella.
    fn vacia(marco: &Frame) -> bool {
        marco.items().all(|(_, pieza)| match pieza {
            FrameItem::Group(grupo) => vacia(&grupo.frame),
            FrameItem::Tag(_) | FrameItem::Link(..) => true,
            _ => false,
        })
    }

    #[test]
    fn la_pagina_que_queda_en_blanco_va_limpia() {
        let mut edicion = libro(AjustesDeExportar {
            capitulos_a_la_derecha: true,
            indice: false,
            ..AjustesDeExportar::default()
        });
        edicion.capitulos[0].piezas.clear();
        edicion.capitulos.push(Capitulo {
            nombre: "Dos".to_string(),
            titulo: vec![vec![Trozo::Texto(letras("Dos"))]],
            ..Capitulo::default()
        });
        let documento = componer(&edicion, false).unwrap();
        let vacias: Vec<bool> = documento.pages().iter().map(|p| vacia(&p.frame)).collect();
        // La portada, una en blanco, el primero, otra en blanco y el segundo.
        assert_eq!(vacias, [false, true, false, true, false]);
    }

    #[test]
    fn el_salto_empieza_otra_pagina() {
        let id = IdPalabra::de_numero;
        let mut edicion = libro(AjustesDeExportar::default());
        let antes = VistaPrevia::componer(&edicion).unwrap();
        let [uno, dos] = [1, 2].map(|n| antes.lugar_de(id(n)).unwrap());
        assert_eq!((uno.pagina, dos.pagina), (2, 2));
        assert!(0.1 < uno.altura && uno.altura < dos.altura && dos.altura < 0.9);
        let Pieza::Parrafo { estilo, .. } = &mut edicion.capitulos[0].piezas[1] else {
            unreachable!()
        };
        estilo.salto = true;
        let despues = VistaPrevia::componer(&edicion).unwrap();
        assert_eq!(despues.lugar_de(id(1)), Some(uno));
        assert_eq!(despues.lugar_de(id(2)).unwrap().pagina, 3);
        assert_eq!(despues.lugar_de(id(999)), None);
    }

    #[test]
    fn una_portada_de_otra_forma_va_completa() {
        let pagina = 140.0 / 210.0;
        let de = |ancho, alto| {
            let mitades = RgbImage::from_fn(ancho, alto, |x, y| {
                let primera = if ancho < alto {
                    x < ancho / 2
                } else {
                    y < alto / 2
                };
                image::Rgb(if primera { [255, 0, 0] } else { [0, 0, 255] })
            });
            Encuadre::de(&mitades, pagina)
        };
        let con = |a_los_lados| {
            Some(Encuadre {
                a_los_lados,
                antes: "#ff0000".to_string(),
                despues: "#0000ff".to_string(),
            })
        };
        // La foto de un celular se recorta un poco, y nadie lo nota.
        assert_eq!(de(300, 400), None);
        assert_eq!(de(400, 400), con(false));
        assert_eq!(de(100, 400), con(true));
    }

    #[test]
    fn dibuja_la_portada_que_se_puso() {
        let archivo = std::env::temp_dir().join(format!("tyto-portada-{}.jpg", std::process::id()));
        RgbImage::from_pixel(60, 60, image::Rgb([200, 30, 30]))
            .save(&archivo)
            .unwrap();
        let mut edicion = libro(AjustesDeExportar::default());
        edicion.portada = Portada::Foto {
            archivo: archivo.clone(),
        };
        let vista = VistaPrevia::componer(&edicion);
        let _ = fs::remove_file(&archivo);
        let png = vista.unwrap().pagina(1, 140).unwrap();
        let imagen = image::load_from_memory(&png).unwrap().into_rgb8();
        // Cuadrada, y lo de arriba y abajo de su color.
        for y in [2, 105, 207] {
            let [r, g, _] = imagen.get_pixel(70, y).0;
            assert!(r > 190 && g < 45, "{y}: {:?}", imagen.get_pixel(70, y));
        }
    }

    #[test]
    fn dibuja_una_pagina_del_ancho_que_se_pide() {
        let vista = VistaPrevia::componer(&libro(AjustesDeExportar::default())).unwrap();
        let png = vista.pagina(2, 700).unwrap();
        let imagen = image::load_from_memory(&png).unwrap().into_rgb8();
        assert_eq!(imagen.dimensions(), (700, 1050));
        assert_eq!(imagen.get_pixel(0, 0).0, [255; 3]);
        assert!(vista.pagina(0, 700).is_err());
        assert!(vista.pagina(vista.paginas() + 1, 700).is_err());
    }
}
