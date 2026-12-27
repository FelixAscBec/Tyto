//! Las letras del PDF: las que Tyto trae y las instaladas en la computadora.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use fontdb::{Database, Source};
use serde::Serialize;
use ttf_parser::{Face, Permissions};
use typst::foundations::Bytes;
use typst::text::{Font, FontAxis, FontBook, FontInfo, FontStyle, FontWeight, StandardAxes};
use typst::utils::LazyHash;

use crate::formato::Letra;

/// La que suple lo que le falte a otra.
const SUPLENTE: &str = "Libertinus Serif";
const COMPUTER_MODERN: &str = "New Computer Modern";

/// Una letra sin alguno de estos signos no sirve para un libro en español.
const NECESARIOS: &str = "ABCDEFGHIJKLMNÑOPQRSTUVWXYZÁÉÍÓÚÜabcdefghijklmnñopqrstuvwxyzáéíóúü\
                          0123456789¿?¡!.,;:";

static INCLUIDAS: LazyLock<Vec<Font>> = LazyLock::new(|| {
    typst_assets::fonts()
        .flat_map(|datos| Font::iter(Bytes::new(datos)))
        .collect()
});

/// Lo que se encontró la última vez que se buscó.
static INSTALADAS: Mutex<Option<Arc<Vec<Familia>>>> = Mutex::new(None);

/// Una letra con todas sus variantes: normal, cursiva, negrita…
struct Familia {
    nombre: String,
    caras: Vec<Cara>,
}

struct Cara {
    archivo: PathBuf,
    /// Un archivo puede traer varias.
    lugar: u32,
    datos: FontInfo,
}

/// Una letra de la computadora, para elegirla.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LetraInstalada {
    pub nombre: String,
    /// Si no trae cursiva, esas palabras salen con la de Libertinus.
    pub cursiva: bool,
}

/// Las que sirven para un libro en español, por orden alfabético. Vuelve a buscarlas, por si se acaba
/// de instalar una.
pub fn instaladas() -> Vec<LetraInstalada> {
    let familias = Arc::new(buscar());
    *INSTALADAS.lock().unwrap_or_else(PoisonError::into_inner) = Some(familias.clone());
    familias
        .iter()
        .map(|familia| LetraInstalada {
            nombre: familia.nombre.clone(),
            cursiva: familia.caras.iter().any(|cara| es_cursiva(&cara.datos)),
        })
        .collect()
}

fn encontradas() -> Arc<Vec<Familia>> {
    INSTALADAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(|| Arc::new(buscar()))
        .clone()
}

fn buscar() -> Vec<Familia> {
    let mut computadora = Database::new();
    computadora.load_system_fonts();
    let mut familias = BTreeMap::<String, Familia>::new();
    for cara in computadora.faces() {
        // Con un punto empiezan las que macOS usa para sus propias ventanas.
        if cara
            .families
            .iter()
            .any(|(nombre, _)| nombre.starts_with('.'))
        {
            continue;
        }
        let (Source::File(archivo) | Source::SharedFile(archivo, _)) = &cara.source else {
            continue;
        };
        let datos = computadora.with_face_data(cara.id, leer_datos).flatten();
        let Some(datos) = datos.filter(sirve) else {
            continue;
        };
        let nombre = datos.family.clone();
        familias
            .entry(nombre.to_lowercase())
            .or_insert_with(|| Familia {
                nombre,
                caras: Vec::new(),
            })
            .caras
            .push(Cara {
                archivo: archivo.clone(),
                lugar: cara.index,
                datos,
            });
    }
    familias.into_values().collect()
}

/// Nada, si quien hizo la letra no permite guardarla dentro de un PDF.
fn leer_datos(archivo: &[u8], lugar: u32) -> Option<FontInfo> {
    let cara = Face::parse(archivo, lugar).ok()?;
    if cara.permissions() == Some(Permissions::Restricted) {
        return None;
    }
    FontInfo::new(archivo, lugar)
}

fn sirve(datos: &FontInfo) -> bool {
    let es_incluida = || {
        INCLUIDAS
            .iter()
            .any(|letra| letra.info().family.eq_ignore_ascii_case(&datos.family))
    };
    NECESARIOS
        .chars()
        .all(|signo| datos.coverage.contains(signo.into()))
        && !es_incluida()
}

fn es_cursiva(datos: &FontInfo) -> bool {
    let ejes = StandardAxes::parse(&datos.axes);
    datos.variant.style != FontStyle::Normal || ejes.ital.is_some() || ejes.slnt.is_some()
}

fn es_negrita(datos: &FontInfo) -> bool {
    let desde = FontWeight::SEMIBOLD;
    let llega = |eje: &FontAxis| FontWeight::from_wght(eje.max) >= desde;
    datos.variant.weight >= desde || StandardAxes::parse(&datos.axes).wght.is_some_and(llega)
}

/// Las letras con las que se compone un libro.
pub(crate) struct Surtido {
    pub catalogo: LazyHash<FontBook>,
    letras: Vec<Font>,
    /// La elegida, y detrás la que tiene los signos que a esa le falten.
    pub nombres: Vec<String>,
    /// La elegida no trae negrita, y hay que engrosar la normal.
    pub sin_negrita: bool,
}

impl Surtido {
    /// Si la letra ya no está en la computadora, el libro sale con la suplente.
    pub fn con(letra: &Letra) -> Self {
        match letra {
            Letra::Libertinus => Self::incluido(SUPLENTE),
            Letra::ComputerModern => Self::incluido(COMPUTER_MODERN),
            Letra::Instalada(nombre) => {
                Self::ajeno(nombre, abrir(nombre)).unwrap_or_else(|| Self::incluido(SUPLENTE))
            }
        }
    }

    fn incluido(nombre: &str) -> Self {
        Self {
            catalogo: LazyHash::new(FontBook::from_fonts(INCLUIDAS.iter())),
            letras: INCLUIDAS.clone(),
            nombres: vec![nombre.to_string()],
            sin_negrita: false,
        }
    }

    /// Con las variantes de una letra que Tyto no trae.
    fn ajeno(nombre: &str, caras: Vec<Font>) -> Option<Self> {
        if caras.is_empty() {
            return None;
        }
        let sin_negrita = !caras.iter().any(|cara| es_negrita(cara.info()));
        // Typst pondría la normal en lugar de la cursiva, y no se notaría qué iba en cursiva.
        let prestadas: Vec<Font> = match caras.iter().any(|cara| es_cursiva(cara.info())) {
            true => Vec::new(),
            false => (INCLUIDAS.iter())
                .filter(|cara| cara.info().family == SUPLENTE && es_cursiva(cara.info()))
                .filter(|cara| !sin_negrita || !es_negrita(cara.info()))
                .cloned()
                .collect(),
        };
        let mut letras = INCLUIDAS.clone();
        let mut catalogo = FontBook::from_fonts(&letras);
        for cara in caras.into_iter().chain(prestadas) {
            catalogo.push(FontInfo {
                family: nombre.to_string(),
                ..cara.info().clone()
            });
            letras.push(cara);
        }
        Some(Self {
            catalogo: LazyHash::new(catalogo),
            letras,
            nombres: vec![nombre.to_string(), SUPLENTE.to_string()],
            sin_negrita,
        })
    }

    pub fn letra(&self, lugar: usize) -> Option<Font> {
        self.letras.get(lugar).cloned()
    }
}

/// Todas las variantes de una letra instalada. Ninguna, si ya no está.
fn abrir(nombre: &str) -> Vec<Font> {
    let familias = encontradas();
    let nombre = nombre.to_lowercase();
    let Some(familia) = (familias.iter()).find(|f| f.nombre.to_lowercase() == nombre) else {
        return Vec::new();
    };
    // Varias pueden venir en el mismo archivo.
    let mut archivos = BTreeMap::new();
    (familia.caras.iter())
        .filter_map(|cara| {
            let datos = archivos
                .entry(&cara.archivo)
                .or_insert_with(|| fs::read(&cara.archivo).ok().map(Bytes::new))
                .clone()?;
            Font::new(datos, cara.lugar)
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use typst::text::{FontStretch, FontVariant};

    use super::*;

    impl Surtido {
        /// La cara que usaría Typst.
        fn elige(&self, cursiva: bool, negrita: bool) -> Font {
            let variante = FontVariant {
                style: if cursiva {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                weight: if negrita {
                    FontWeight::BOLD
                } else {
                    FontWeight::REGULAR
                },
                stretch: FontStretch::NORMAL,
            };
            let familia = self.nombres[0].to_lowercase();
            let lugar = self.catalogo.select(&familia, variante);
            self.letra(lugar.expect("esa letra no está")).unwrap()
        }
    }

    /// Typst no avisa si le falta una letra: pone otra.
    #[test]
    fn trae_todas_las_letras() {
        for letra in [Letra::Libertinus, Letra::ComputerModern] {
            let surtido = Surtido::con(&letra);
            assert!(es_cursiva(surtido.elige(true, false).info()));
            assert!(es_negrita(surtido.elige(false, true).info()));
        }
    }

    #[test]
    fn lo_que_le_falta_a_una_letra_se_suple() {
        // Solo existe normal.
        let normal = Surtido::con(&Letra::ComputerModern).elige(false, false);
        let surtido = Surtido::ajeno("Sola", vec![normal.clone()]).unwrap();
        assert_eq!(surtido.nombres, ["Sola", SUPLENTE]);
        assert!(surtido.sin_negrita);
        for negrita in [false, true] {
            assert!(surtido.elige(false, negrita) == normal);
            let cursiva = surtido.elige(true, negrita);
            assert_eq!(cursiva.info().family, SUPLENTE);
            // La engruesa la plantilla, como a la normal.
            assert!(es_cursiva(cursiva.info()) && !es_negrita(cursiva.info()));
        }
    }

    #[test]
    fn sin_la_letra_elegida_sale_con_la_suplente() {
        let surtido = Surtido::con(&Letra::Instalada("No Existe Ésta".to_string()));
        assert_eq!(surtido.nombres, [SUPLENTE]);
    }

    /// Las de la computadora donde corre la prueba, que puede no tener ninguna.
    #[test]
    fn las_instaladas_se_pueden_abrir() {
        let letras = instaladas();
        for LetraInstalada { nombre, cursiva } in letras.into_iter().take(5) {
            let surtido = Surtido::con(&Letra::Instalada(nombre.clone()));
            assert_eq!(surtido.nombres[0], nombre);
            let suya = surtido.elige(true, false).info().family == nombre;
            assert_eq!(suya, cursiva, "{nombre}");
        }
    }
}
