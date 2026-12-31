//! De dónde salen las páginas de un libro: un PDF, fotos sueltas, o un PDF con fotos agregadas.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};

use crate::pdf::ArchivoPdf;

/// Tipos de foto que se pueden importar.
pub const EXTENSIONES: [&str; 6] = ["jpg", "jpeg", "png", "webp", "heic", "heif"];

pub struct Original {
    pdf: Option<ArchivoPdf>,
    /// Van después de las páginas del PDF.
    fotos: Vec<PathBuf>,
}

impl Original {
    pub fn abrir(pdf: Option<&Path>, fotos: Vec<PathBuf>) -> Result<Self> {
        let pdf = pdf.map(ArchivoPdf::abrir).transpose()?;
        if pdf.is_none() && fotos.is_empty() {
            bail!("El libro no tiene páginas");
        }
        Ok(Self { pdf, fotos })
    }

    pub fn paginas(&self) -> usize {
        self.paginas_del_pdf() + self.fotos.len()
    }

    /// `indice` cuenta desde 0.
    pub fn imagen(&self, indice: usize) -> Result<RgbImage> {
        if let Some(pdf) = &self.pdf
            && indice < pdf.paginas()
        {
            return pdf.imagen(indice);
        }
        let foto = self
            .fotos
            .get(indice - self.paginas_del_pdf())
            .with_context(|| format!("El libro no tiene página {}", indice + 1))?;
        abrir_foto(foto)
    }

    fn paginas_del_pdf(&self) -> usize {
        self.pdf.as_ref().map_or(0, ArchivoPdf::paginas)
    }
}

pub fn es_foto(ruta: &Path) -> bool {
    extension(ruta).is_some_and(|e| EXTENSIONES.contains(&e.as_str()))
}

pub fn es_pdf(ruta: &Path) -> bool {
    extension(ruta).as_deref() == Some("pdf")
}

fn extension(ruta: &Path) -> Option<String> {
    Some(ruta.extension()?.to_str()?.to_lowercase())
}

/// Abre la foto y la gira según la marca que deja el celular.
pub fn abrir_foto(ruta: &Path) -> Result<RgbImage> {
    let nombre = || {
        let nombre = ruta.file_name().unwrap_or(ruta.as_os_str());
        nombre.to_string_lossy().into_owned()
    };
    if matches!(extension(ruta).as_deref(), Some("heic" | "heif")) {
        // Las fotos del iPhone. Este decodificador ya las entrega giradas.
        let foto = heif_oxide::decode_file(ruta)
            .map_err(|error| anyhow!("No se pudo abrir la foto {}: {error}", nombre()))?;
        let rgb = foto
            .to_rgba8()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[r, g, b, _]| [*r, *g, *b])
            .collect();
        return RgbImage::from_raw(foto.width as u32, foto.height as u32, rgb)
            .with_context(|| format!("La foto {} está incompleta", nombre()));
    }
    fs::read(ruta)
        .map_err(Into::into)
        .and_then(|datos| leer_foto(&datos))
        .with_context(|| format!("No se pudo abrir la foto {}", nombre()))
}

fn leer_foto(datos: &[u8]) -> Result<RgbImage> {
    let mut lector = ImageReader::new(Cursor::new(datos)).with_guessed_format()?;
    if lector.format() == Some(ImageFormat::Jpeg) && !jpg_completo(datos) {
        bail!("El archivo está incompleto y le falta parte de la imagen");
    }
    lector.no_limits();
    let mut decodificador = lector.into_decoder()?;
    let giro = decodificador.orientation()?;
    let mut imagen = DynamicImage::from_decoder(decodificador)?;
    imagen.apply_orientation(giro);
    Ok(sobre_blanco(imagen))
}

/// Si el archivo llega hasta su marca de fin. Al decodificador no le importa: pinta de gris lo que
/// falte, y esa parte del texto se perdería sin que nadie lo notara.
fn jpg_completo(datos: &[u8]) -> bool {
    const FIN: u8 = 0xD9;
    // Después de la marca de inicio, que mide dos bytes.
    let mut lugar = 2;
    loop {
        // Dentro de la imagen, un 0xFF seguido de estos no es una marca que la termine.
        let marca = datos
            .get(lugar..)
            .unwrap_or_default()
            .windows(2)
            .position(|par| par[0] == 0xFF && !matches!(par[1], 0x00 | 0xD0..=0xD7 | 0xFF));
        let Some(marca) = marca.map(|avance| lugar + avance) else {
            return false;
        };
        if datos[marca + 1] == FIN {
            return true;
        }
        // Se salta entera: la miniatura que guarda el celular es otro JPG, con su propio fin.
        let Some(&[alto, bajo]) = datos.get(marca + 2..marca + 4) else {
            return false;
        };
        lugar = marca + 2 + usize::from(u16::from_be_bytes([alto, bajo]));
    }
}

/// Lo transparente se ve blanco, como el papel. Si solo se quitara, saldría negro.
fn sobre_blanco(imagen: DynamicImage) -> RgbImage {
    if !imagen.color().has_alpha() {
        return imagen.into_rgb8();
    }
    let imagen = imagen.into_rgba8();
    RgbImage::from_fn(imagen.width(), imagen.height(), |x, y| {
        let [r, g, b, opaco] = imagen.get_pixel(x, y).0;
        let mezclar = |color: u8| {
            let opaco = u32::from(opaco);
            ((u32::from(color) * opaco + 255 * (255 - opaco)) / 255) as u8
        };
        image::Rgb([mezclar(r), mezclar(g), mezclar(b)])
    })
}

/// Ordena por nombre como lo haría una persona: «IMG_9» va antes que «IMG_10».
pub fn ordenar_por_nombre(rutas: &mut [PathBuf]) {
    rutas.sort_by_cached_key(|ruta| {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        partes(&nombre.to_lowercase())
    });
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Parte {
    // El largo va primero: con más cifras es un número mayor. Así no importa cuántas tenga.
    Numero(usize, String),
    Texto(String),
}

fn partes(nombre: &str) -> Vec<Parte> {
    let letras: Vec<char> = nombre.chars().collect();
    letras
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|grupo| {
            let texto: String = grupo.iter().collect();
            if !grupo[0].is_ascii_digit() {
                return Parte::Texto(texto);
            }
            let sin_ceros = texto.trim_start_matches('0').to_string();
            Parte::Numero(sin_ceros.len(), sin_ceros)
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_transparente_se_ve_blanco() {
        let mut dibujo = image::RgbaImage::new(2, 1);
        dibujo.put_pixel(1, 0, image::Rgba([10, 20, 30, 255]));
        let foto = sobre_blanco(DynamicImage::ImageRgba8(dibujo));
        assert_eq!(foto.get_pixel(0, 0).0, [255; 3]);
        assert_eq!(foto.get_pixel(1, 0).0, [10, 20, 30]);
    }

    #[test]
    fn ordena_los_numeros_como_numeros() {
        let mut rutas: Vec<PathBuf> = [
            "IMG_10.jpg",
            "IMG_9.HEIC",
            "img_1.png",
            "a.jpg",
            "IMG_010b.jpg",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        ordenar_por_nombre(&mut rutas);
        let nombres: Vec<&str> = rutas.iter().filter_map(|r| r.to_str()).collect();
        assert_eq!(
            nombres,
            [
                "a.jpg",
                "img_1.png",
                "IMG_9.HEIC",
                "IMG_10.jpg",
                "IMG_010b.jpg"
            ]
        );
    }

    #[test]
    fn reconoce_los_archivos_por_su_extension() {
        assert!(es_foto(Path::new("IMG_1.HEIC")));
        assert!(es_pdf(Path::new("Libro.PDF")));
        assert!(!es_foto(Path::new("notas.txt")));
        assert!(!es_pdf(Path::new("pdf")));
    }

    #[test]
    fn abre_igual_una_foto_de_iphone_que_una_jpg_y_las_gira() {
        let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("pruebas");
        let heic = abrir_foto(&carpeta.join("girada.heic")).unwrap();
        let jpg = abrir_foto(&carpeta.join("girada.jpg")).unwrap();
        // La foto se tomó de lado: guardada mide 300 por 440.
        assert_eq!(heic.dimensions(), (440, 300));
        assert_eq!(jpg.dimensions(), (440, 300));
        let suma: u64 = heic
            .iter()
            .zip(jpg.iter())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        assert!(suma / (heic.len() as u64) < 6, "las fotos no se parecen");
    }

    #[test]
    fn una_foto_incompleta_no_se_abre() {
        let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("pruebas");
        let jpg = fs::read(carpeta.join("girada.jpg")).unwrap();
        let en = |formato| {
            let mut datos = Cursor::new(Vec::new());
            let foto = leer_foto(&jpg).unwrap();
            foto.write_to(&mut datos, formato).unwrap();
            datos.into_inner()
        };
        for foto in [en(ImageFormat::Png), en(ImageFormat::WebP), jpg.clone()] {
            assert!(leer_foto(&foto).is_ok());
            for falta in [foto.len() / 2, foto.len() / 20] {
                assert!(leer_foto(&foto[..foto.len() - falta]).is_err());
            }
        }
        // Una copia interrumpida también puede dejar el resto en ceros.
        let mut en_ceros = jpg.clone();
        en_ceros[jpg.len() / 2..].fill(0);
        assert!(leer_foto(&en_ceros).is_err());
    }

    #[test]
    fn el_fin_de_la_miniatura_no_es_el_de_la_foto() {
        let miniatura = [0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD8, 0xFF, 0xD9];
        let imagen = [0xFF, 0xDA, 0x00, 0x02, 0x12, 0xFF, 0x00, 0xFF, 0xD0, 0x34];
        let mut jpg = [&[0xFF, 0xD8], &miniatura[..], &imagen[..]].concat();
        assert!(!jpg_completo(&jpg));
        jpg.extend([0xFF, 0xD9]);
        assert!(jpg_completo(&jpg));
    }

    #[test]
    fn lo_que_siga_al_fin_de_un_jpg_no_estorba() {
        // Algunos celulares guardan ahí un video.
        let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("pruebas");
        let mut jpg = fs::read(carpeta.join("girada.jpg")).unwrap();
        jpg.extend([0x00, 0xFF, 0xE1, 0x12, 0x34]);
        assert!(leer_foto(&jpg).is_ok());
    }

    #[test]
    fn un_libro_vacio_no_se_abre() {
        assert!(Original::abrir(None, Vec::new()).is_err());
    }
}
