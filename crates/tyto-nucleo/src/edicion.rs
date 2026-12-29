//! El libro final: capítulos, notas en su lugar e imágenes, sin rastro de cómo eran las fotos.
//!
//! De aquí salen el EPUB y el PDF, así que los dos dicen lo mismo.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::disposicion::Tipo;
use crate::formato::{AjustesDeExportar, Alineacion, Enfasis, Estilo};
use crate::llamadas::es_elevada;
use crate::notas::Notas;
use crate::parrafos::IdPalabra;
use crate::revision::{PalabraRevisada, ParrafoRevisado};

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
    Nota {
        nota: Nota,
        /// El de la palabra que la llama.
        #[serde(default)]
        tamano: Option<u16>,
    },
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
                Trozo::Nota { nota, .. } => Some(nota),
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
pub(crate) struct Renglon(pub Vec<Trozo>);

impl Renglon {
    /// `separada` es si lleva un espacio antes.
    pub fn escribir(&mut self, texto: &str, enfasis: Enfasis, separada: bool) {
        let mut espacio = if separada { " " } else { "" };
        if let Some(Trozo::Texto(anterior)) = self.0.last_mut() {
            // El espacio entre una cursiva y lo demás no va en cursiva, pero sí de su tamaño.
            let del_mismo = anterior.enfasis.tamano == enfasis.tamano;
            let normal = Enfasis {
                tamano: enfasis.tamano.filter(|_| del_mismo),
                ..Enfasis::default()
            };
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
pub(crate) fn letras_de(parrafo: &ParrafoRevisado, quitar: usize) -> Vec<Letras> {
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
        .filter(|p| !p.es_imagen_agregada())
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
        .filter(|p| p.lugar.pagina == 0 && p.tipo.es_recorte() && !p.es_imagen_agregada())
        .max_by(|a, b| a.lugar.caja.area().total_cmp(&b.lugar.caja.area()))?;
    let imagen = principal.imagen.as_deref()?;
    parece_portada(vista).then_some(imagen)
}

fn de_la_primera(palabra: &PalabraRevisada) -> bool {
    palabra.lugares.first().is_some_and(|l| l.pagina == 0)
}

/// Quita la primera página. Un párrafo que sigue en la segunda conserva lo de la segunda.
fn sin_la_primera(parrafo: &ParrafoRevisado) -> Option<Cow<'_, ParrafoRevisado>> {
    // Una imagen agregada no se ve en la foto de la portada: sin esto, se perdería.
    if parrafo.lugar.pagina > 0 || parrafo.es_imagen_agregada() {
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
    let notas = Notas::buscar(&vista);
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
                let normal = match parrafo.es_imagen_agregada() {
                    // Su lugar es el de la palabra que tiene antes, así que no dice cuánto mide.
                    true => 1.0,
                    false => (ancho / (hoja * PARTE_CON_TEXTO)).clamp(0.1, 1.0),
                };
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
                    ancho: estilo.ancho.map_or(normal, |a| f32::from(a) / 100.0),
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
/// cada página, o si van con asteriscos: entonces se numeran de corrido. Si no, conservan su número.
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
            if let Trozo::Nota { nota, .. } = trozo {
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
    let distintos: HashSet<u32> = numeros.iter().flatten().copied().collect();
    if distintos.len() < numeros.len() {
        for (i, nota) in llamadas.iter_mut().enumerate() {
            nota.llamada = (i + 1).to_string();
        }
        // El número que traían ahora puede ser el de otra.
        for nota in sueltas {
            nota.llamada.clear();
        }
    }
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
                    Trozo::Nota { nota, .. } => format!("{{{}: {}}}", nota.llamada, dice(nota)),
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

    /// Una nota que se da por enlazada y no se escribe en el texto se perdería sin que nadie lo note.
    #[test]
    fn ninguna_nota_se_pierde() {
        let mut vista = crate::revision::pruebas::revisado(&[
            "Uno (1), dos (rz), tres (3), cuatro (a4), cinco (5) y nada (sic).",
            "(1) A.",
            "(2) B.",
            "(3) C.",
            "(4) D.",
            "(5) E.",
            "Sin número.",
            "(6) F.",
        ]);
        for parrafo in &mut vista[1..] {
            parrafo.tipo = Tipo::Nota;
        }
        let rara = vista[0].palabras.iter_mut().find(|p| p.texto == "(rz),");
        rara.unwrap().duda = Some(crate::revision::Duda::Desconocida);
        let (capitulos, _) = armar(&vista, &Portada::Letras, |_| 1000.0, |_| de_la_pagina(0));
        assert_eq!(
            ver(&capitulos),
            [
                "Uno{1: A.}, dos{2: B.}, tres{3: C.}, cuatro{4: D.}, cinco{5: E. / Sin número.} y \
                 nada (sic).",
                "nota 6: F."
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
                ..Enfasis::default()
            },
            Enfasis::default(),
        );
        let grande = |enfasis| Enfasis {
            tamano: Some(200),
            ..enfasis
        };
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
        // El espacio entre dos palabras grandes también es grande.
        assert_eq!(
            escribir(&[
                ("Leyó", grande(normal)),
                ("Noches", grande(cursiva)),
                ("ayer.", grande(normal)),
                ("Fin.", normal)
            ]),
            ["Leyó ", "_Noches_", " ayer.", " Fin."]
        );
    }

    #[test]
    fn una_imagen_agregada_ocupa_todo_el_ancho_y_no_es_la_portada() {
        let mut revision = Revision::default();
        let vista = crate::revision::pruebas::revisado(&["Elogio de la prueba"]);
        let accion = crate::revision::Accion::AgregarImagenes {
            despues_de: Some(vista[0].id),
            archivos: vec!["nueva-1.jpg".to_string()],
        };
        revision.aplicar(accion, &vista);
        let vista = revision.ver(
            crate::revision::pruebas::libro(&["Elogio de la prueba"]).parrafos(),
            &diccionario(),
        );
        assert!(parece_portada(&vista));
        assert_eq!(cubierta_reemplazada(&vista), None);
        let foto = Portada::Foto {
            archivo: PathBuf::new(),
        };
        // La cubierta sale de la foto, donde la imagen no está: va en el texto.
        let (capitulos, imagenes) = armar(&vista, &foto, |_| 1000.0, |_| de_la_pagina(0));
        assert_eq!(imagenes.len(), 1);
        assert!(matches!(
            capitulos[0].piezas[..],
            [Pieza::Figura { ancho, .. }] if ancho == 1.0
        ));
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
