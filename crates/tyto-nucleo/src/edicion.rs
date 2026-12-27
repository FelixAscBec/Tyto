//! El libro final: capítulos, notas en su lugar e imágenes, sin rastro de cómo eran las fotos.
//!
//! De aquí salen el EPUB y el PDF, así que los dos dicen lo mismo.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::disposicion::{Tipo, es_cifra};
use crate::dudas::sin_puntuacion;
use crate::formato::{AjustesDeExportar, Alineacion, Enfasis, Estilo};
use crate::llamadas::{Leido, completar, es_elevada};
use crate::parrafos::{IdPalabra, cifra};
use crate::revision::{PalabraRevisada, ParrafoRevisado};

/// Con tantas notas que empiezan «(14)», un «(a9)» al empezar también es un número.
const NOTAS_CON_PARENTESIS: usize = 3;

/// Una portada fotografiada tiene título, autor y poco más.
const PALABRAS_DE_UNA_PORTADA: usize = 40;

/// Qué parte del ancho de la hoja ocupa el texto, sin los márgenes.
const PARTE_CON_TEXTO: f32 = 0.8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edicion {
    pub titulo: String,
    pub autor: String,
    /// Número que distingue a este libro de los demás, en hexadecimal.
    pub identificador: String,
    pub portada: Portada,
    pub capitulos: Vec<Capitulo>,
    pub imagenes: Vec<PathBuf>,
    #[serde(default)]
    pub ajustes: AjustesDeExportar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Portada {
    /// La foto de la cubierta.
    Foto { archivo: PathBuf },
    /// Solo el título y el autor.
    Letras,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Capitulo {
    /// El título en una línea, para los índices.
    #[serde(default)]
    pub nombre: String,
    /// Vacío en lo que va antes del primer título. Tiene varias líneas si había títulos seguidos.
    pub titulo: Vec<Vec<Trozo>>,
    #[serde(default)]
    pub alineacion: Option<Alineacion>,
    pub piezas: Vec<Pieza>,
    /// De qué párrafo sale cada pieza, para encontrarlo en el libro terminado.
    #[serde(default)]
    pub parrafos: Vec<IdPalabra>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Pieza {
    Subtitulo {
        /// Del 2 al 4. El 1 es el título del capítulo.
        #[serde(default = "segundo_nivel")]
        nivel: u8,
        trozos: Vec<Trozo>,
        #[serde(default)]
        estilo: Estilo,
    },
    Parrafo {
        trozos: Vec<Trozo>,
        #[serde(default)]
        estilo: Estilo,
    },
    Figura {
        /// Lugar en [`Edicion::imagenes`].
        imagen: usize,
        descripcion: String,
        /// Qué parte del ancho del texto ocupa, de 0 a 1.
        ancho: f32,
        /// El alto entre el ancho.
        proporcion: f32,
        pie: Vec<Trozo>,
        #[serde(default)]
        estilo: Estilo,
    },
    /// Una nota sin llamada en el texto, donde estaba.
    NotaSuelta { nota: Nota },
}

fn segundo_nivel() -> u8 {
    2
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Trozo {
    Texto(Letras),
    Nota { nota: Nota },
}

/// Un tramo de texto en el que todas las letras van igual.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Letras {
    pub texto: String,
    #[serde(flatten)]
    pub enfasis: Enfasis,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Nota {
    /// Distinto para cada nota del libro, para enlazarla con su llamada.
    #[serde(default)]
    pub numero: usize,
    /// Lo que se ve en el texto. Se repite en cada capítulo.
    pub llamada: String,
    pub parrafos: Vec<Vec<Letras>>,
}

/// Las notas de un capítulo, para ponerlas todas juntas al final.
#[derive(Debug, PartialEq, Serialize)]
pub struct NotasDeCapitulo<'a> {
    /// Vacío si el capítulo no tiene título.
    pub capitulo: &'a str,
    pub notas: Vec<NotaAlFinal<'a>>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct NotaAlFinal<'a> {
    pub nota: &'a Nota,
    /// Si algo en el texto la llama, y entonces se puede volver ahí.
    pub enlazada: bool,
}

impl Edicion {
    /// Todas las notas, en el orden del texto. Los capítulos que no tienen no aparecen.
    pub fn notas_al_final(&self) -> Vec<NotasDeCapitulo<'_>> {
        self.capitulos
            .iter()
            .map(|capitulo| NotasDeCapitulo {
                capitulo: &capitulo.nombre,
                notas: capitulo.notas(),
            })
            .filter(|c| !c.notas.is_empty())
            .collect()
    }
}

impl Capitulo {
    fn poner(&mut self, parrafo: IdPalabra, pieza: Pieza) {
        self.parrafos.push(parrafo);
        self.piezas.push(pieza);
    }

    fn notas(&self) -> Vec<NotaAlFinal<'_>> {
        fn llamadas(trozos: &[Trozo]) -> Vec<NotaAlFinal<'_>> {
            let notas = trozos.iter().filter_map(|trozo| match trozo {
                Trozo::Nota { nota } => Some(nota),
                Trozo::Texto(_) => None,
            });
            let enlazada = true;
            notas.map(|nota| NotaAlFinal { nota, enlazada }).collect()
        }
        let del_titulo = self.titulo.iter().flat_map(|t| llamadas(t));
        let de_las_piezas = self.piezas.iter().flat_map(|pieza| match pieza {
            Pieza::Subtitulo { trozos, .. } | Pieza::Parrafo { trozos, .. } => llamadas(trozos),
            Pieza::Figura { pie, .. } => llamadas(pie),
            Pieza::NotaSuelta { nota } => vec![NotaAlFinal {
                nota,
                enlazada: false,
            }],
        });
        del_titulo.chain(de_las_piezas).collect()
    }
}

/// Lo que dicen los trozos, sin las notas ni sus números.
pub fn sin_notas(trozos: &[Trozo]) -> String {
    trozos
        .iter()
        .filter_map(|trozo| match trozo {
            Trozo::Texto(letras) => Some(letras.texto.as_str()),
            Trozo::Nota { .. } => None,
        })
        .flat_map(str::chars)
        .filter(|c| !es_elevada(*c))
        .collect()
}

/// Escribe palabras una tras otra y junta las que van igual.
#[derive(Default)]
struct Renglon(Vec<Trozo>);

impl Renglon {
    /// `separada` es si lleva un espacio antes.
    fn escribir(&mut self, texto: &str, enfasis: Enfasis, separada: bool) {
        let normal = Enfasis::default();
        let mut espacio = if separada { " " } else { "" };
        if let Some(Trozo::Texto(anterior)) = self.0.last_mut() {
            // El espacio entre una cursiva y lo demás no va en cursiva.
            if anterior.enfasis == enfasis || anterior.enfasis == normal {
                anterior.texto.push_str(espacio);
                espacio = "";
            } else if !espacio.is_empty() && enfasis != normal {
                self.0.push(Trozo::Texto(Letras {
                    texto: std::mem::take(&mut espacio).to_string(),
                    enfasis: normal,
                }));
            }
        }
        match self.0.last_mut() {
            Some(Trozo::Texto(anterior)) if anterior.enfasis == enfasis => {
                anterior.texto.push_str(espacio);
                anterior.texto.push_str(texto);
            }
            _ if texto.is_empty() && espacio.is_empty() => {}
            _ => self.0.push(Trozo::Texto(Letras {
                texto: format!("{espacio}{texto}"),
                enfasis,
            })),
        }
    }
}

/// El texto de una nota, sin las primeras `quitar` letras, que eran su número.
fn letras_de(parrafo: &ParrafoRevisado, quitar: usize) -> Vec<Letras> {
    let mut renglon = Renglon::default();
    for (k, palabra) in parrafo.palabras.iter().enumerate() {
        renglon.escribir(&palabra.texto, palabra.enfasis, k > 0);
    }
    let mut faltan = quitar;
    let sin_numero = renglon.0.into_iter().filter_map(|trozo| {
        let Trozo::Texto(mut letras) = trozo else {
            return None;
        };
        let aqui = faltan.min(letras.texto.len());
        faltan -= aqui;
        letras.texto.drain(..aqui);
        (!letras.texto.is_empty()).then_some(letras)
    });
    sin_numero.collect()
}

/// Si la primera página es una cubierta y no la primera página del texto.
pub fn parece_portada(vista: &[ParrafoRevisado]) -> bool {
    let palabras: usize = vista
        .iter()
        .take_while(|p| p.lugar.pagina == 0)
        .map(|p| match p.tipo.es_recorte() {
            // Una imagen cuenta igual aunque alguien la describa con muchas palabras.
            true => 1,
            false => p.palabras.iter().filter(|p| de_la_primera(p)).count(),
        })
        .sum();
    // Una página en blanco o que no se pudo leer no sirve de portada.
    palabras > 0 && palabras <= PALABRAS_DE_UNA_PORTADA
}

/// La imagen que alguien puso en la cubierta, en lugar de la de la foto.
///
/// Si la cubierta tiene varias, solo cuenta la más grande: cambiar el sello de la editorial no cambia
/// la portada.
pub fn cubierta_reemplazada(vista: &[ParrafoRevisado]) -> Option<&str> {
    let principal = vista
        .iter()
        .filter(|p| p.lugar.pagina == 0 && p.tipo.es_recorte())
        .max_by(|a, b| a.lugar.caja.area().total_cmp(&b.lugar.caja.area()))?;
    let imagen = principal.imagen.as_deref()?;
    parece_portada(vista).then_some(imagen)
}

fn de_la_primera(palabra: &PalabraRevisada) -> bool {
    palabra.lugares.first().is_some_and(|l| l.pagina == 0)
}

/// Quita la primera página. Un párrafo que sigue en la segunda conserva lo de la segunda.
fn sin_la_primera(parrafo: &ParrafoRevisado) -> Option<Cow<'_, ParrafoRevisado>> {
    if parrafo.lugar.pagina > 0 {
        return Some(Cow::Borrowed(parrafo));
    }
    let mut resto = parrafo.clone();
    resto.palabras.retain(|p| !de_la_primera(p));
    resto.lugar = *resto.palabras.first()?.lugares.first()?;
    Some(Cow::Owned(resto))
}

/// Dónde está una imagen del libro.
pub struct Archivo {
    pub ruta: PathBuf,
    /// El alto entre el ancho, si no es el de la foto de la página.
    pub proporcion: Option<f32>,
}

/// Arma los capítulos y la lista de sus imágenes.
///
/// `ancho_de_la_hoja` dice cuánto mide cada hoja, y `imagen`, dónde está la de un párrafo.
pub fn armar(
    vista: &[ParrafoRevisado],
    portada: &Portada,
    ancho_de_la_hoja: impl Fn(usize) -> f32,
    imagen: impl Fn(&ParrafoRevisado) -> Archivo,
) -> (Vec<Capitulo>, Vec<PathBuf>) {
    // Si la foto de la cubierta es la portada, lo que dice no se repite en el texto.
    let sin_cubierta = matches!(portada, Portada::Foto { .. }) && parece_portada(vista);
    let vista: Vec<Cow<ParrafoRevisado>> = vista
        .iter()
        .filter_map(|p| match sin_cubierta {
            true => sin_la_primera(p),
            false => Some(Cow::Borrowed(p)),
        })
        .collect();
    let mut notas = Notas::buscar(&vista);
    let mut capitulos = vec![Capitulo::default()];
    let mut imagenes = Vec::new();
    // Un pie de foto puede ir antes o después de su imagen.
    let mut pie_suelto: Option<(IdPalabra, Vec<Trozo>, Estilo)> = None;
    for (i, parrafo) in vista.iter().enumerate() {
        let ultimo = capitulos.len() - 1;
        let estilo = parrafo.estilo;
        if parrafo.tipo != Tipo::Imagen
            && let Some((id, trozos, estilo)) = pie_suelto.take()
        {
            capitulos[ultimo].poner(id, Pieza::Parrafo { trozos, estilo });
        }
        match parrafo.tipo {
            Tipo::Titulo => {
                let titulo = notas.poner(i, parrafo);
                // Con un salto en medio, dos títulos seguidos no son uno: «Primera parte» va sola.
                let otra_pagina = estilo.salto && !capitulos[ultimo].titulo.is_empty();
                if capitulos[ultimo].piezas.is_empty() && !otra_pagina {
                    capitulos[ultimo].titulo.push(titulo);
                    let primera = capitulos[ultimo].alineacion;
                    capitulos[ultimo].alineacion = primera.or(estilo.alineacion);
                } else {
                    capitulos.push(Capitulo {
                        titulo: vec![titulo],
                        alineacion: estilo.alineacion,
                        ..Capitulo::default()
                    });
                }
            }
            Tipo::Subtitulo | Tipo::Apartado | Tipo::Subapartado => {
                let trozos = notas.poner(i, parrafo);
                let nivel = parrafo.tipo.nivel().unwrap_or(2);
                let subtitulo = Pieza::Subtitulo {
                    nivel,
                    trozos,
                    estilo,
                };
                capitulos[ultimo].poner(parrafo.id, subtitulo);
            }
            Tipo::PieDeFoto => {
                let trozos = notas.poner(i, parrafo);
                match capitulos[ultimo].piezas.last_mut() {
                    Some(Pieza::Figura { pie, .. }) if pie.is_empty() && !estilo.salto => {
                        *pie = trozos;
                    }
                    _ => pie_suelto = Some((parrafo.id, trozos, estilo)),
                }
            }
            Tipo::Imagen | Tipo::Tabla | Tipo::Formula => {
                let caja = parrafo.lugar.caja;
                let (ancho, alto) = (caja.x1 - caja.x0, caja.y1 - caja.y0);
                let hoja = ancho_de_la_hoja(parrafo.lugar.pagina);
                let de_la_foto = (ancho / (hoja * PARTE_CON_TEXTO)).clamp(0.1, 1.0);
                let Archivo { ruta, proporcion } = imagen(parrafo);
                let (pie, salto) = match pie_suelto.take() {
                    Some((_, pie, del_pie)) => (pie, del_pie.salto),
                    None => (Vec::new(), false),
                };
                let figura = Pieza::Figura {
                    imagen: imagenes.len(),
                    descripcion: match parrafo.texto() {
                        vacia if vacia.is_empty() => sin_describir(parrafo.tipo).to_string(),
                        descripcion => descripcion,
                    },
                    ancho: estilo.ancho.map_or(de_la_foto, |a| f32::from(a) / 100.0),
                    proporcion: proporcion.unwrap_or(alto / ancho),
                    pie,
                    estilo: Estilo {
                        salto: salto || estilo.salto,
                        ..estilo
                    },
                };
                capitulos[ultimo].poner(parrafo.id, figura);
                imagenes.push(ruta);
            }
            Tipo::Nota => {
                if let Some(nota) = notas.suelta(i) {
                    capitulos[ultimo].poner(parrafo.id, Pieza::NotaSuelta { nota });
                }
            }
            // Lo demás es de la página y nunca llega hasta aquí.
            _ => {
                let trozos = notas.poner(i, parrafo);
                capitulos[ultimo].poner(parrafo.id, Pieza::Parrafo { trozos, estilo });
            }
        }
    }
    if let (Some((id, trozos, estilo)), Some(ultimo)) = (pie_suelto, capitulos.last_mut()) {
        ultimo.poner(id, Pieza::Parrafo { trozos, estilo });
    }
    capitulos.retain(|c| !c.titulo.is_empty() || !c.piezas.is_empty());
    let mut numero = 0;
    for capitulo in &mut capitulos {
        numerar(capitulo, &mut numero);
        let lineas: Vec<String> = capitulo.titulo.iter().map(|t| sin_notas(t)).collect();
        capitulo.nombre = lineas.join(". ").replace(".. ", ". ");
    }
    (capitulos, imagenes)
}

/// Quien usa un lector de pantalla necesita saber al menos qué hay ahí.
fn sin_describir(tipo: Tipo) -> &'static str {
    match tipo {
        Tipo::Tabla => "Tabla",
        Tipo::Formula => "Fórmula",
        _ => "Imagen",
    }
}

/// Dos notas de un capítulo no pueden llamarse igual. Pasa cuando el original empieza otra vez en
/// cada página: entonces se numeran de corrido. Si no, conservan su número.
///
/// `numero` es el de la última nota del libro hasta aquí.
fn numerar(capitulo: &mut Capitulo, numero: &mut usize) {
    let mut llamadas: Vec<&mut Nota> = Vec::new();
    let mut sueltas: Vec<&mut Nota> = Vec::new();
    let mut anotar = |nota: &mut Nota| {
        *numero += 1;
        nota.numero = *numero;
    };
    let trozos = capitulo.titulo.iter_mut().map(|t| (t.as_mut_slice(), None));
    let piezas = capitulo.piezas.iter_mut().map(|pieza| match pieza {
        Pieza::Subtitulo { trozos, .. } | Pieza::Parrafo { trozos, .. } => {
            (trozos.as_mut_slice(), None)
        }
        Pieza::Figura { pie, .. } => (pie.as_mut_slice(), None),
        Pieza::NotaSuelta { nota } => (&mut [][..], Some(nota)),
    });
    for (trozos, suelta) in trozos.chain(piezas) {
        for trozo in trozos {
            if let Trozo::Nota { nota } = trozo {
                anotar(nota);
                llamadas.push(nota);
            }
        }
        if let Some(nota) = suelta {
            anotar(nota);
            sueltas.push(nota);
        }
    }
    let numeros: Vec<Option<u32>> = llamadas.iter().map(|n| n.llamada.parse().ok()).collect();
    let de_corrido = numeros.is_sorted_by(|a, b| a.is_some() && b.is_some() && a < b)
        && numeros.first() != Some(&None);
    if !de_corrido {
        for (i, nota) in llamadas.iter_mut().enumerate() {
            nota.llamada = (i + 1).to_string();
        }
        // El número que traían ahora puede ser el de otra.
        for nota in sueltas {
            nota.llamada.clear();
        }
    }
}

/// Las notas del libro y las palabras que las llaman.
pub(crate) struct Notas {
    notas: Vec<Pendiente>,
}

pub(crate) struct Pendiente {
    /// Párrafo donde empieza.
    pub parrafo: usize,
    pub nota: Nota,
    /// Párrafo y palabra que la llaman.
    pub llamada: Option<(usize, usize)>,
    /// Cuánto de su texto es su número, aunque no se haya entendido. Es 0 si no tiene.
    pub quitar: usize,
    /// Lo que se leyó de su número.
    cifras: String,
}

/// Una palabra que puede llamar a una nota: «musas (14),» o «musas¹⁴,».
struct Candidata {
    parrafo: usize,
    palabra: usize,
    /// En qué páginas está. Son dos si venía cortada con guion.
    paginas: Vec<usize>,
    /// `None` si no se entiende lo que hay entre paréntesis: el OCR lee «(a4)», «(I)» o «()».
    clave: Option<String>,
    /// Entre los paréntesis hay letras que no son una palabra: «(rz)» pudo ser «(12)». Solo es una
    /// llamada si a una nota le falta la suya.
    solo_si_falta: bool,
}

impl Candidata {
    /// Si pudo ser el número de esta nota, leído a medias: «(1)» por «(17)».
    fn puede_ser(&self, llamada: &str) -> bool {
        self.clave
            .as_ref()
            .is_none_or(|clave| llamada.starts_with(clave) || clave.starts_with(llamada))
    }
}

impl Notas {
    pub fn iter(&self) -> impl Iterator<Item = &Pendiente> {
        self.notas.iter()
    }

    pub fn buscar(vista: &[Cow<ParrafoRevisado>]) -> Self {
        let mut notas: Vec<Pendiente> = Vec::new();
        let con_parentesis = vista
            .iter()
            .filter(|p| p.tipo == Tipo::Nota)
            .filter(|p| en_parentesis(&p.texto()).is_some_and(|(n, _)| clave(n).is_some()))
            .count()
            >= NOTAS_CON_PARENTESIS;
        for (i, parrafo) in vista.iter().enumerate() {
            if parrafo.tipo != Tipo::Nota {
                continue;
            }
            let texto = parrafo.texto();
            // «(a9) Véase» empieza una nota aunque no se sepa cuál, si las demás van así.
            let sin_entender = || {
                let (dentro, resto) = en_parentesis(&texto).filter(|_| con_parentesis)?;
                let cifras = dentro.chars().filter(|c| es_cifra(*c)).collect();
                Some((String::new(), cifras, resto))
            };
            let empieza = separar_llamada(&texto)
                .map(|(llamada, resto)| (llamada.clone(), llamada, resto))
                .or_else(sin_entender);
            match (empieza, notas.last_mut()) {
                (Some((llamada, cifras, resto)), _) => notas.push(Pendiente {
                    parrafo: i,
                    nota: Nota {
                        numero: 0,
                        llamada,
                        parrafos: vec![letras_de(parrafo, 0)],
                    },
                    llamada: None,
                    quitar: texto.len() - resto.len(),
                    cifras,
                }),
                // Un párrafo sin número sigue la nota que va justo antes.
                (None, Some(anterior))
                    if vista[anterior.parrafo..i]
                        .iter()
                        .all(|p| p.tipo == Tipo::Nota) =>
                {
                    anterior.nota.parrafos.push(letras_de(parrafo, 0));
                }
                (None, _) => notas.push(Pendiente {
                    parrafo: i,
                    nota: Nota {
                        numero: 0,
                        llamada: String::new(),
                        parrafos: vec![letras_de(parrafo, 0)],
                    },
                    llamada: None,
                    quitar: 0,
                    cifras: String::new(),
                }),
            }
        }
        corregir_numeros(&mut notas);
        let mut por_pagina: BTreeMap<usize, Vec<&mut Pendiente>> = BTreeMap::new();
        for nota in &mut notas {
            let pagina = vista[nota.parrafo].lugar.pagina;
            por_pagina.entry(pagina).or_default().push(nota);
        }
        let candidatas = candidatas(vista);
        for (pagina, mut notas) in por_pagina {
            let de_la_pagina: Vec<&Candidata> = candidatas
                .iter()
                .filter(|c| c.paginas.contains(&pagina))
                .collect();
            emparejar(&mut notas, &de_la_pagina);
        }
        // Un número que no se entendió se deja a la vista, para que alguien lo corrija.
        for nota in notas.iter_mut().filter(|n| !n.nota.llamada.is_empty()) {
            nota.nota.parrafos[0] = letras_de(&vista[nota.parrafo], nota.quitar);
        }
        Self { notas }
    }

    /// El texto del párrafo con cada nota donde se la llama.
    fn poner(&mut self, i: usize, parrafo: &ParrafoRevisado) -> Vec<Trozo> {
        let mut renglon = Renglon::default();
        for (k, palabra) in parrafo.palabras.iter().enumerate() {
            let enfasis = palabra.enfasis;
            let nota = self.notas.iter().find(|n| n.llamada == Some((i, k)));
            let partes = nota.and_then(|nota| Some((nota, partir(&palabra.texto)?)));
            let Some((nota, partes)) = partes else {
                renglon.escribir(&palabra.texto, enfasis, k > 0);
                continue;
            };
            // «musas (14)» pierde el espacio: la nota va pegada a la palabra.
            if !partes.antes.is_empty() {
                renglon.escribir(partes.antes, enfasis, k > 0);
            }
            renglon.0.push(Trozo::Nota {
                nota: nota.nota.clone(),
            });
            renglon.escribir(partes.despues, enfasis, false);
        }
        renglon.0
    }

    /// La nota que empieza en este párrafo, si nadie la llama.
    fn suelta(&self, i: usize) -> Option<Nota> {
        let nota = self.notas.iter().find(|n| n.parrafo == i)?;
        nota.llamada.is_none().then(|| nota.nota.clone())
    }
}

/// Entre la 2 y la 4 va la 3, aunque el OCR haya leído un 8 o no haya entendido nada.
fn corregir_numeros(notas: &mut [Pendiente]) {
    // Las que van con asterisco o sin número no cuentan.
    let (mut numeradas, mut serie): (Vec<&mut Pendiente>, Vec<Leido>) = notas
        .iter_mut()
        .filter(|n| n.quitar > 0)
        .filter_map(|nota| {
            let numero = nota.nota.llamada.parse().ok();
            let cifras = nota.cifras.clone();
            let entra = numero.is_some() || nota.nota.llamada.is_empty();
            entra.then_some((
                nota,
                Leido {
                    numero,
                    cifras,
                    seguro: false,
                },
            ))
        })
        .unzip();
    completar(&mut serie);
    for (nota, leido) in numeradas.iter_mut().zip(serie) {
        if let Some(numero) = leido.numero {
            nota.nota.llamada = numero.to_string();
        }
    }
}

/// Le busca a cada nota de la página su llamada, en el mismo orden en que van las dos.
fn emparejar(notas: &mut [&mut Pendiente], candidatas: &[&Candidata]) {
    let mut desde = 0;
    let mut lugares: Vec<Option<usize>> = Vec::new();
    for nota in notas.iter() {
        let lugar = candidatas[desde..]
            .iter()
            .position(|c| c.clave.as_ref() == Some(&nota.nota.llamada))
            .map(|k| desde + k);
        if let Some(k) = lugar {
            desde = k + 1;
        }
        lugares.push(lugar);
    }
    // Entre dos llamadas seguras, si quedan tantas notas como llamadas mal leídas, se corresponden.
    let mut i = 0;
    while i < notas.len() {
        let faltan = lugares[i..].iter().take_while(|l| l.is_none()).count();
        if faltan == 0 {
            i += 1;
            continue;
        }
        let desde = i
            .checked_sub(1)
            .and_then(|k| lugares[k])
            .map_or(0, |k| k + 1);
        let hasta = lugares.get(i + faltan).copied().flatten();
        let libres = |sirve: fn(&Candidata) -> bool| -> Vec<usize> {
            (desde..hasta.unwrap_or(candidatas.len()))
                .filter(|&k| sirve(candidatas[k]))
                .collect()
        };
        // Primero las que no se entienden. Un número distinto puede ser de otra cosa.
        let elegidas = [
            libres(|c| c.clave.is_none() && !c.solo_si_falta),
            libres(|c| !c.solo_si_falta),
            libres(|c| c.clave.is_none()),
            libres(|c| c.solo_si_falta),
        ];
        if let Some(elegidas) = elegidas.into_iter().find(|e| e.len() == faltan) {
            for (nota, k) in (i..).zip(elegidas) {
                if candidatas[k].puede_ser(&notas[nota].nota.llamada) {
                    lugares[nota] = Some(k);
                }
            }
        }
        i += faltan;
    }
    for (nota, lugar) in notas.iter_mut().zip(lugares) {
        let Some(candidata) = lugar.map(|k| candidatas[k]) else {
            continue;
        };
        nota.llamada = Some((candidata.parrafo, candidata.palabra));
        // Si la que se leyó mal fue la nota, su número es el de la llamada.
        if let (true, Some(clave)) = (nota.nota.llamada.is_empty(), &candidata.clave) {
            nota.nota.llamada.clone_from(clave);
        }
    }
}

fn candidatas(vista: &[Cow<ParrafoRevisado>]) -> Vec<Candidata> {
    vista
        .iter()
        .enumerate()
        .filter(|(_, p)| p.tipo != Tipo::Nota && !p.tipo.es_recorte())
        .flat_map(|(i, p)| p.palabras.iter().enumerate().map(move |(k, w)| (i, k, w)))
        .filter_map(|(parrafo, palabra, w)| {
            let partes = partir(&w.texto);
            // Que sea una duda dice que no es una palabra: «(oh)» no se toca.
            let solo_si_falta = partes.is_none() && w.duda.is_some() && dos_letras(&w.texto);
            if partes.is_none() && !solo_si_falta {
                return None;
            }
            Some(Candidata {
                parrafo,
                palabra,
                clave: partes.and_then(|partes| partes.clave),
                solo_si_falta,
                paginas: w.lugares.iter().map(|l| l.pagina).collect(),
            })
        })
        .collect()
}

pub(crate) struct Partes<'a> {
    pub antes: &'a str,
    /// `None` si no se entiende.
    pub clave: Option<String>,
    pub despues: &'a str,
}

/// Parte «musas(14),» en «musas», «14» y «,». Devuelve `None` si no puede ser una llamada.
pub(crate) fn partir(palabra: &str) -> Option<Partes<'_>> {
    // Entre paréntesis, la llamada puede ir sola o pegada a la palabra.
    if let Some(abre) = palabra.rfind('(')
        && let Some(cierra) = palabra[abre..].find(')').map(|k| abre + k)
    {
        let dentro = &palabra[abre + 1..cierra];
        let despues = &palabra[cierra + 1..];
        let clave = clave(dentro);
        if dentro.chars().count() <= 3
            && !despues.contains(char::is_alphanumeric)
            && (clave.is_some() || parece_numero(dentro))
        {
            return Some(Partes {
                antes: &palabra[..abre],
                clave,
                despues,
            });
        }
    }
    // Sin paréntesis tiene que ir pegada a una palabra: «humor.1» sí, «1957» y «3,14» no.
    let fin = palabra.trim_end_matches(|c: char| ".,;:»”\"’)]!?…".contains(c));
    let sin_elevar = fin.trim_end_matches(es_elevada);
    if sin_elevar.len() < fin.len() {
        return Some(Partes {
            antes: sin_elevar,
            clave: clave(&fin[sin_elevar.len()..]),
            despues: &palabra[fin.len()..],
        });
    }
    let asteriscos = fin.trim_end_matches('*');
    let antes = if asteriscos.len() < fin.len() {
        asteriscos
    } else {
        fin.trim_end_matches(es_cifra)
    };
    let llamada = &fin[antes.len()..];
    let asterisco = llamada.chars().all(|c| c == '*');
    let pegada = sin_puntuacion(antes).ends_with(char::is_alphabetic);
    let sola = antes.is_empty() && asterisco;
    ((1..=3).contains(&llamada.chars().count()) && (pegada || sola)).then(|| Partes {
        antes,
        clave: clave(llamada),
        despues: &palabra[fin.len()..],
    })
}

/// Si lo que hay entre paréntesis pudo ser un número: «(a4)», «(I)» o «()». «(sic)» no.
fn parece_numero(dentro: &str) -> bool {
    dentro.contains(es_cifra) || dentro.chars().all(|c| "lIi|!Oo".contains(c))
}

/// Una o dos letras entre paréntesis, solas en su palabra.
fn dos_letras(palabra: &str) -> bool {
    let limpia = palabra.trim_end_matches(['.', ',', ';', ':']);
    limpia.starts_with('(') && en_parentesis(limpia).is_some_and(|(d, _)| d.chars().count() <= 2)
}

/// Lo que va entre paréntesis al principio, si es tan corto como un número, y lo que sigue.
fn en_parentesis(texto: &str) -> Option<(&str, &str)> {
    let (dentro, resto) = texto.strip_prefix(['(', '['])?.split_once([')', ']'])?;
    let resto = resto.trim_start_matches(['.', '-', '—', '–', ':']);
    let corto = dentro.chars().count() <= 3 && !dentro.contains(char::is_whitespace);
    corto.then_some((dentro, resto.trim_start()))
}

/// «(14) Las Musas» es la nota 14 y dice «Las Musas».
pub(crate) fn separar_llamada(texto: &str) -> Option<(String, &str)> {
    if let Some((dentro, sigue)) = en_parentesis(texto)
        && let Some(clave) = clave(dentro)
        && !sigue.is_empty()
    {
        return Some((clave, sigue));
    }
    let sin_abrir = texto.trim_start_matches(['(', '[']);
    let resto = sin_abrir.trim_start_matches(|c| es_cifra(c) || c == '*');
    let clave = clave(&sin_abrir[..sin_abrir.len() - resto.len()])?;
    let sin_cerrar = resto.trim_start_matches([')', ']', '.', '-', '—', '–', ':']);
    let sigue = sin_cerrar.trim_start();
    // «1ª edición» no es la nota 1.
    let separada = sin_cerrar.len() < resto.len() || sigue.len() < sin_cerrar.len();
    let pegada = sigue.starts_with(|c: char| c.is_uppercase() || "¿¡«“\"".contains(c));
    (clave.chars().count() <= 3 && !sigue.is_empty() && (separada || pegada))
        .then_some((clave, sigue))
}

/// La llamada con cifras normales, o sus asteriscos. `None` si no es ni una cosa ni la otra.
fn clave(llamada: &str) -> Option<String> {
    if !llamada.is_empty() && llamada.chars().all(|c| c == '*') {
        return Some(llamada.to_string());
    }
    let mut numero = String::new();
    for c in llamada.chars() {
        // Dentro de un número, estas letras son cifras mal leídas.
        let c = match c {
            'l' | 'I' | 'i' | '|' if llamada.contains(es_cifra) => '1',
            'O' | 'o' if llamada.contains(es_cifra) => '0',
            c => c,
        };
        numero.push(char::from_digit(cifra(c)?, 10)?);
    }
    let sin_ceros = numero.trim_start_matches('0');
    (!sin_ceros.is_empty()).then(|| sin_ceros.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::disposicion::Bloque;
    use crate::dudas::pruebas::diccionario;
    use crate::libro::Libro;
    use crate::ocr::pruebas::renglon;
    use crate::revision::Revision;

    /// Una página con un renglón por bloque.
    fn armar_paginas(paginas: &[&[(Tipo, &str)]]) -> (Vec<Capitulo>, Vec<PathBuf>) {
        let mut libro = Libro::default();
        for pagina in paginas {
            let bloques = pagina.iter().enumerate().map(|(i, (tipo, texto))| {
                let renglon = renglon(texto, 0.0, i as f32 * 100.0);
                Bloque {
                    tipo: *tipo,
                    caja: renglon.caja(),
                    renglones: vec![renglon],
                }
            });
            libro.agregar(bloques.collect(), &diccionario());
        }
        let vista = Revision::default().ver(libro.parrafos(), &diccionario());
        armar(
            &vista,
            &Portada::Letras,
            |_| 1000.0,
            |parrafo| de_la_pagina(parrafo.lugar.pagina),
        )
    }

    fn de_la_pagina(pagina: usize) -> Archivo {
        Archivo {
            ruta: format!("{pagina}.jpg").into(),
            proporcion: None,
        }
    }

    /// El texto de la nota, con «/» entre sus párrafos.
    fn dice(nota: &Nota) -> String {
        let parrafos = nota.parrafos.iter();
        let textos = parrafos.map(|p| p.iter().map(|l| l.texto.as_str()).collect());
        textos.collect::<Vec<String>>().join(" / ")
    }

    /// Una línea por pieza, con las notas entre llaves.
    fn ver(capitulos: &[Capitulo]) -> Vec<String> {
        let unir = |trozos: &[Trozo]| -> String {
            trozos
                .iter()
                .map(|t| match t {
                    Trozo::Texto(letras) => match letras.enfasis.cursiva {
                        true => format!("_{}_", letras.texto),
                        false => letras.texto.clone(),
                    },
                    Trozo::Nota { nota } => format!("{{{}: {}}}", nota.llamada, dice(nota)),
                })
                .collect()
        };
        capitulos
            .iter()
            .flat_map(|c| {
                let titulo = c.titulo.iter().map(|t| format!("# {}", unir(t)));
                let piezas = c.piezas.iter().map(|p| match p {
                    Pieza::Subtitulo { nivel, trozos, .. } => {
                        format!("{} {}", "#".repeat(usize::from(*nivel)), unir(trozos))
                    }
                    Pieza::Parrafo { trozos, .. } => unir(trozos),
                    Pieza::Figura { imagen, pie, .. } => format!("[{imagen}] {}", unir(pie)),
                    Pieza::NotaSuelta { nota } => {
                        format!("nota {}: {}", nota.llamada, dice(nota))
                    }
                });
                titulo.chain(piezas).collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn cada_titulo_empieza_capitulo_y_los_seguidos_son_uno() {
        let (capitulos, _) = armar_paginas(&[&[
            (Tipo::Texto, "Antes."),
            (Tipo::Titulo, "CAPÍTULO I"),
            (Tipo::Titulo, "El relojero"),
            (Tipo::Texto, "Pasa."),
            (Tipo::Subtitulo, "Un apartado"),
            (Tipo::Titulo, "Epílogo"),
        ]]);
        let nombres: Vec<String> = capitulos.iter().map(|c| c.nombre.clone()).collect();
        assert_eq!(nombres, ["", "CAPÍTULO I. El relojero", "Epílogo"]);
        assert_eq!(capitulos[1].piezas.len(), 2);
    }

    #[test]
    fn un_salto_separa_dos_titulos_seguidos() {
        let mut vista =
            crate::revision::pruebas::revisado(&["Primera parte", "Capítulo uno", "Pasa."]);
        vista[0].tipo = Tipo::Titulo;
        vista[1].tipo = Tipo::Titulo;
        let nombres = |vista: &[ParrafoRevisado]| -> Vec<String> {
            let (capitulos, _) = armar(vista, &Portada::Letras, |_| 1000.0, |_| de_la_pagina(0));
            capitulos.into_iter().map(|c| c.nombre).collect()
        };
        assert_eq!(nombres(&vista), ["Primera parte. Capítulo uno"]);
        vista[1].estilo.salto = true;
        assert_eq!(nombres(&vista), ["Primera parte", "Capítulo uno"]);
    }

    #[test]
    fn el_salto_de_un_pie_es_el_de_su_imagen() {
        let mut vista = crate::revision::pruebas::revisado(&["La plaza.", "Pasa."]);
        vista[0].tipo = Tipo::PieDeFoto;
        vista[0].estilo.salto = true;
        vista[1].tipo = Tipo::Imagen;
        let (capitulos, _) = armar(&vista, &Portada::Letras, |_| 1000.0, |_| de_la_pagina(0));
        assert!(matches!(
            capitulos[0].piezas[..],
            [Pieza::Figura { estilo, .. }] if estilo.salto
        ));
        assert_eq!(capitulos[0].parrafos, [vista[1].id]);
    }

    #[test]
    fn pone_cada_nota_donde_se_la_llama() {
        let (capitulos, _) = armar_paginas(&[&[
            (
                Tipo::Texto,
                "Las musas (14), con humor.15 Y nada (en rigor) más.",
            ),
            (Tipo::Nota, "(14) Hijas de Zeus."),
            (Tipo::Nota, "15 Véase el apéndice."),
            (Tipo::Nota, "Sigue la quince."),
            (Tipo::Nota, "(16) Nadie la llama."),
        ]]);
        assert_eq!(
            ver(&capitulos),
            [
                "Las musas{14: Hijas de Zeus.}, con humor.{15: Véase el apéndice. / Sigue la \
                 quince.} Y nada (en rigor) más.",
                "nota 16: Nadie la llama."
            ]
        );
    }

    #[test]
    fn entiende_una_llamada_mal_leida_si_solo_puede_ser_esa() {
        let (capitulos, _) = armar_paginas(&[&[
            (Tipo::Texto, "Uno (11), dos (), tres (13) y cuatro (1)."),
            (Tipo::Nota, "(11) A."),
            // El OCR también se equivoca en la nota: entre la 11 y la 13 va la 12.
            (Tipo::Nota, "(72) B."),
            (Tipo::Nota, "(13) C."),
            (Tipo::Nota, "(14) D."),
        ]]);
        assert_eq!(
            ver(&capitulos),
            ["Uno{11: A.}, dos{12: B.}, tres{13: C.} y cuatro{14: D.}."]
        );
    }

    #[test]
    fn no_inventa_llamadas_si_hay_mas_de_una_posible() {
        let (capitulos, _) = armar_paginas(&[&[
            (
                Tipo::Texto,
                "Hay dos cosas: (a) una y (b) otra. Y (3) nada.",
            ),
            (Tipo::Nota, "(1) A."),
        ]]);
        assert_eq!(
            ver(&capitulos),
            [
                "Hay dos cosas: (a) una y (b) otra. Y (3) nada.",
                "nota 1: A."
            ]
        );
    }

    #[test]
    fn numera_de_corrido_si_el_original_repite_numeros() {
        let (capitulos, _) = armar_paginas(&[
            &[(Tipo::Texto, "Uno.1"), (Tipo::Nota, "1 A.")],
            &[(Tipo::Texto, "Dos.1"), (Tipo::Nota, "1 B.")],
        ]);
        assert_eq!(ver(&capitulos), ["Uno.{1: A.}", "Dos.{2: B.}"]);
    }

    #[test]
    fn junta_las_notas_al_final_con_un_numero_unico() {
        let (capitulos, imagenes) = armar_paginas(&[
            &[
                (Tipo::Titulo, "Uno"),
                (Tipo::Texto, "Dijo.1"),
                (Tipo::Nota, "1 A."),
                (Tipo::Nota, "2 Nadie la llama."),
            ],
            &[(Tipo::Titulo, "Dos"), (Tipo::Texto, "Pasa.")],
            &[
                (Tipo::Titulo, "Tres"),
                (Tipo::Texto, "Dijo.1"),
                (Tipo::Nota, "1 C."),
            ],
        ]);
        let edicion = Edicion {
            titulo: String::new(),
            autor: String::new(),
            identificador: String::new(),
            portada: Portada::Letras,
            capitulos,
            imagenes,
            ajustes: AjustesDeExportar::default(),
        };
        let notas: Vec<(&str, usize, String, bool)> = edicion
            .notas_al_final()
            .iter()
            .flat_map(|c| {
                c.notas
                    .iter()
                    .map(|n| (c.capitulo, n.nota.numero, dice(n.nota), n.enlazada))
            })
            .collect();
        assert_eq!(
            notas,
            [
                ("Uno", 1, "A.".to_string(), true),
                ("Uno", 2, "Nadie la llama.".to_string(), false),
                ("Tres", 3, "C.".to_string(), true),
            ]
        );
    }

    #[test]
    fn junta_las_palabras_que_van_igual() {
        let (cursiva, normal) = (
            Enfasis {
                cursiva: true,
                negrita: false,
            },
            Enfasis::default(),
        );
        let escribir = |palabras: &[(&str, Enfasis)]| {
            let mut renglon = Renglon::default();
            for (k, (texto, enfasis)) in palabras.iter().enumerate() {
                renglon.escribir(texto, *enfasis, k > 0);
            }
            let tramos = renglon.0.into_iter().map(|t| match t {
                Trozo::Texto(l) if l.enfasis.cursiva => format!("_{}_", l.texto),
                Trozo::Texto(l) => l.texto,
                Trozo::Nota { .. } => unreachable!(),
            });
            tramos.collect::<Vec<_>>()
        };
        assert_eq!(
            escribir(&[
                ("Leyó", normal),
                ("Noches", cursiva),
                ("blancas", cursiva),
                ("ayer.", normal)
            ]),
            ["Leyó ", "_Noches blancas_", " ayer."]
        );
    }

    #[test]
    fn el_numero_de_la_nota_se_quita_aunque_siga_una_cursiva() {
        let mut vista = crate::revision::pruebas::revisado(&["(14) Las Musas, de Homero."]);
        vista[0].palabras[1].enfasis.cursiva = true;
        vista[0].palabras[2].enfasis.cursiva = true;
        let letras = letras_de(&vista[0], "(14) ".len());
        let textos: Vec<&str> = letras.iter().map(|l| l.texto.as_str()).collect();
        assert_eq!(textos, ["Las Musas,", " de Homero."]);
    }

    #[test]
    fn los_numeros_del_texto_no_son_llamadas() {
        for no in [
            "hola", "1957", "1957.", "201-214.", "c)", "3,14", "(1957)", "Luis",
        ] {
            assert!(partir(no).is_none(), "{no}");
        }
        for (si, clave) in [
            ("(14)", "14"),
            ("musas(14),", "14"),
            ("humor.1", "1"),
            ("casa¹⁴", "14"),
            ("fin»*.", "*"),
        ] {
            assert_eq!(partir(si).unwrap().clave.as_deref(), Some(clave), "{si}");
        }
        assert!(separar_llamada("1ª edición").is_none());
    }

    #[test]
    fn la_imagen_lleva_su_pie_este_antes_o_despues() {
        for orden in [
            [Tipo::Imagen, Tipo::PieDeFoto],
            [Tipo::PieDeFoto, Tipo::Imagen],
        ] {
            let pagina = orden.map(|tipo| (tipo, "La plaza."));
            let (capitulos, imagenes) = armar_paginas(&[&pagina]);
            assert_eq!(ver(&capitulos), ["[0] La plaza."]);
            assert_eq!(imagenes.len(), 1);
        }
    }

    #[test]
    fn la_imagen_que_se_pone_en_la_cubierta_es_la_portada() {
        let mut vista = crate::revision::pruebas::revisado(&["Sello", "Dibujo", "Elogio"]);
        for (i, alto) in [(0, 50.0), (1, 900.0)] {
            vista[i].tipo = Tipo::Imagen;
            let caja = &mut vista[i].lugar.caja;
            caja.y1 = caja.y0 + alto;
        }
        assert_eq!(cubierta_reemplazada(&vista), None);
        vista[0].imagen = Some("sello.jpg".to_string());
        assert_eq!(cubierta_reemplazada(&vista), None);
        vista[1].imagen = Some("dibujo.jpg".to_string());
        assert_eq!(cubierta_reemplazada(&vista), Some("dibujo.jpg"));
        // Una imagen en la primera página del texto no es una portada.
        let palabra = vista[2].palabras[0].clone();
        vista[2].palabras = vec![palabra; PALABRAS_DE_UNA_PORTADA];
        assert_eq!(cubierta_reemplazada(&vista), None);
    }

    #[test]
    fn la_cubierta_fotografiada_no_se_repite() {
        let mut libro = Libro::default();
        for texto in ["Elogio de la prueba", "Empieza el texto."] {
            let renglon = renglon(texto, 0.0, 0.0);
            let bloque = Bloque {
                tipo: Tipo::Texto,
                caja: renglon.caja(),
                renglones: vec![renglon],
            };
            libro.agregar(vec![bloque], &diccionario());
        }
        let vista = Revision::default().ver(libro.parrafos(), &diccionario());
        let con = |portada: Portada| {
            let (capitulos, _) = armar(&vista, &portada, |_| 1000.0, |_| de_la_pagina(0));
            ver(&capitulos).join("|")
        };
        let foto = Portada::Foto {
            archivo: PathBuf::new(),
        };
        // La cubierta no termina en punto, así que Tyto la unió con lo que sigue.
        assert_eq!(con(foto), "Empieza el texto.");
        assert_eq!(
            con(Portada::Letras),
            "Elogio de la prueba Empieza el texto."
        );
    }
}
