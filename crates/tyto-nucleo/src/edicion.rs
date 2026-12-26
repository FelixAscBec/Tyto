//! El libro final: capítulos, notas en su lugar e imágenes, sin rastro de cómo eran las fotos.
//!
//! De aquí salen el EPUB y el PDF, así que los dos dicen lo mismo.

use std::borrow::Cow;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::disposicion::{Tipo, es_cifra};
use crate::dudas::sin_puntuacion;
use crate::parrafos::{Lugar, cifra};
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
    pub piezas: Vec<Pieza>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Pieza {
    Subtitulo {
        trozos: Vec<Trozo>,
    },
    Parrafo {
        trozos: Vec<Trozo>,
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
    },
    /// Una nota sin llamada en el texto, donde estaba.
    NotaSuelta {
        nota: Nota,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Trozo {
    Texto { texto: String },
    Nota { nota: Nota },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Nota {
    pub llamada: String,
    pub parrafos: Vec<String>,
}

/// Lo que dicen los trozos, sin las notas.
pub fn sin_notas(trozos: &[Trozo]) -> String {
    trozos
        .iter()
        .filter_map(|trozo| match trozo {
            Trozo::Texto { texto } => Some(texto.as_str()),
            Trozo::Nota { .. } => None,
        })
        .collect()
}

/// Si la primera página es una cubierta y no la primera página del texto.
pub fn parece_portada(vista: &[ParrafoRevisado]) -> bool {
    let palabras = vista
        .iter()
        .take_while(|p| p.lugar.pagina == 0)
        .flat_map(|p| &p.palabras)
        .filter(|p| de_la_primera(p))
        .count();
    // Una página en blanco o que no se pudo leer no sirve de portada.
    palabras > 0 && palabras <= PALABRAS_DE_UNA_PORTADA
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

/// Arma los capítulos y la lista de sus imágenes.
///
/// `ancho_de_la_hoja` y `recorte` dicen cuánto mide cada hoja y dónde está la foto de una imagen.
pub fn armar(
    vista: &[ParrafoRevisado],
    portada: &Portada,
    ancho_de_la_hoja: impl Fn(usize) -> f32,
    recorte: impl Fn(&Lugar) -> PathBuf,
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
    let mut pie_suelto: Option<Vec<Trozo>> = None;
    for (i, parrafo) in vista.iter().enumerate() {
        let ultimo = capitulos.len() - 1;
        if parrafo.tipo != Tipo::Imagen
            && let Some(trozos) = pie_suelto.take()
        {
            capitulos[ultimo].piezas.push(Pieza::Parrafo { trozos });
        }
        match parrafo.tipo {
            Tipo::Titulo => {
                let titulo = notas.poner(i, parrafo);
                if capitulos[ultimo].piezas.is_empty() {
                    capitulos[ultimo].titulo.push(titulo);
                } else {
                    capitulos.push(Capitulo {
                        titulo: vec![titulo],
                        ..Capitulo::default()
                    });
                }
            }
            Tipo::Subtitulo => {
                let trozos = notas.poner(i, parrafo);
                capitulos[ultimo].piezas.push(Pieza::Subtitulo { trozos });
            }
            Tipo::PieDeFoto => {
                let trozos = notas.poner(i, parrafo);
                match capitulos[ultimo].piezas.last_mut() {
                    Some(Pieza::Figura { pie, .. }) if pie.is_empty() => *pie = trozos,
                    _ => pie_suelto = Some(trozos),
                }
            }
            Tipo::Imagen | Tipo::Tabla | Tipo::Formula => {
                let caja = parrafo.lugar.caja;
                let (ancho, alto) = (caja.x1 - caja.x0, caja.y1 - caja.y0);
                let hoja = ancho_de_la_hoja(parrafo.lugar.pagina);
                capitulos[ultimo].piezas.push(Pieza::Figura {
                    imagen: imagenes.len(),
                    descripcion: match parrafo.texto() {
                        vacia if vacia.is_empty() => sin_describir(parrafo.tipo).to_string(),
                        descripcion => descripcion,
                    },
                    ancho: (ancho / (hoja * PARTE_CON_TEXTO)).clamp(0.1, 1.0),
                    proporcion: alto / ancho,
                    pie: pie_suelto.take().unwrap_or_default(),
                });
                imagenes.push(recorte(&parrafo.lugar));
            }
            Tipo::Nota => {
                if let Some(nota) = notas.suelta(i) {
                    capitulos[ultimo].piezas.push(Pieza::NotaSuelta { nota });
                }
            }
            // Lo demás es de la página y nunca llega hasta aquí.
            _ => {
                let trozos = notas.poner(i, parrafo);
                capitulos[ultimo].piezas.push(Pieza::Parrafo { trozos });
            }
        }
    }
    if let (Some(trozos), Some(ultimo)) = (pie_suelto, capitulos.last_mut()) {
        ultimo.piezas.push(Pieza::Parrafo { trozos });
    }
    capitulos.retain(|c| !c.titulo.is_empty() || !c.piezas.is_empty());
    for capitulo in &mut capitulos {
        numerar(capitulo);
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
fn numerar(capitulo: &mut Capitulo) {
    let mut llamadas: Vec<&mut String> = capitulo
        .titulo
        .iter_mut()
        .chain(capitulo.piezas.iter_mut().flat_map(|pieza| match pieza {
            Pieza::Subtitulo { trozos } | Pieza::Parrafo { trozos } => Some(trozos),
            Pieza::Figura { pie, .. } => Some(pie),
            Pieza::NotaSuelta { .. } => None,
        }))
        .flatten()
        .filter_map(|trozo| match trozo {
            Trozo::Nota { nota } => Some(&mut nota.llamada),
            Trozo::Texto { .. } => None,
        })
        .collect();
    let numeros: Vec<Option<u32>> = llamadas.iter().map(|l| l.parse().ok()).collect();
    let de_corrido = numeros.is_sorted_by(|a, b| a.is_some() && b.is_some() && a < b)
        && numeros.first() != Some(&None);
    if !de_corrido {
        for (i, llamada) in llamadas.iter_mut().enumerate() {
            **llamada = (i + 1).to_string();
        }
    }
}

/// Las notas del libro y las palabras que las llaman.
struct Notas {
    notas: Vec<Pendiente>,
}

struct Pendiente {
    /// Párrafo donde empieza.
    parrafo: usize,
    nota: Nota,
    /// Párrafo y palabra que la llaman.
    llamada: Option<(usize, usize)>,
}

/// Una palabra que puede llamar a una nota: «musas (14),» o «musas¹⁴,».
struct Candidata {
    parrafo: usize,
    palabra: usize,
    /// `None` si no se entiende lo que hay entre paréntesis: el OCR lee «(a4)», «(I)» o «()».
    clave: Option<String>,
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
    fn buscar(vista: &[Cow<ParrafoRevisado>]) -> Self {
        let mut notas: Vec<Pendiente> = Vec::new();
        for (i, parrafo) in vista.iter().enumerate() {
            if parrafo.tipo != Tipo::Nota {
                continue;
            }
            let texto = parrafo.texto();
            match (separar_llamada(&texto), notas.last_mut()) {
                (Some((llamada, resto)), _) => notas.push(Pendiente {
                    parrafo: i,
                    nota: Nota {
                        llamada,
                        parrafos: vec![resto],
                    },
                    llamada: None,
                }),
                // Un párrafo sin número sigue la nota que va justo antes.
                (None, Some(anterior))
                    if vista[anterior.parrafo..i]
                        .iter()
                        .all(|p| p.tipo == Tipo::Nota) =>
                {
                    anterior.nota.parrafos.push(texto);
                }
                (None, _) => notas.push(Pendiente {
                    parrafo: i,
                    nota: Nota {
                        llamada: String::new(),
                        parrafos: vec![texto],
                    },
                    llamada: None,
                }),
            }
        }
        corregir_numeros(&mut notas);
        let paginas = vista.iter().map(|p| p.lugar.pagina).max().unwrap_or(0);
        for pagina in 0..=paginas {
            let mut de_la_pagina: Vec<&mut Pendiente> = notas
                .iter_mut()
                .filter(|n| vista[n.parrafo].lugar.pagina == pagina)
                .collect();
            if !de_la_pagina.is_empty() {
                emparejar(&mut de_la_pagina, &candidatas(vista, pagina));
            }
        }
        Self { notas }
    }

    /// El texto del párrafo con cada nota donde se la llama.
    fn poner(&mut self, i: usize, parrafo: &ParrafoRevisado) -> Vec<Trozo> {
        let mut trozos = Vec::new();
        let mut texto = String::new();
        for (k, palabra) in parrafo.palabras.iter().enumerate() {
            let nota = self.notas.iter().find(|n| n.llamada == Some((i, k)));
            let partes = nota.and_then(|nota| Some((nota, partir(&palabra.texto)?)));
            let Some((nota, partes)) = partes else {
                if k > 0 {
                    texto.push(' ');
                }
                texto.push_str(&palabra.texto);
                continue;
            };
            // «musas (14)» pierde el espacio: la nota va pegada a la palabra.
            if !partes.antes.is_empty() {
                if k > 0 {
                    texto.push(' ');
                }
                texto.push_str(partes.antes);
            }
            if !texto.is_empty() {
                trozos.push(Trozo::Texto {
                    texto: std::mem::take(&mut texto),
                });
            }
            trozos.push(Trozo::Nota {
                nota: nota.nota.clone(),
            });
            texto.push_str(partes.despues);
        }
        if !texto.is_empty() {
            trozos.push(Trozo::Texto { texto });
        }
        trozos
    }

    /// La nota que empieza en este párrafo, si nadie la llama.
    fn suelta(&self, i: usize) -> Option<Nota> {
        let nota = self.notas.iter().find(|n| n.parrafo == i)?;
        nota.llamada.is_none().then(|| nota.nota.clone())
    }
}

/// Entre la 2 y la 4 va la 3, aunque el OCR haya leído un 8.
fn corregir_numeros(notas: &mut [Pendiente]) {
    let mut numeros: Vec<Option<u32>> = notas.iter().map(|n| n.nota.llamada.parse().ok()).collect();
    for i in 1..numeros.len().saturating_sub(1) {
        if let (Some(antes), Some(despues)) = (numeros[i - 1], numeros[i + 1])
            && despues == antes + 2
        {
            numeros[i] = Some(antes + 1);
            notas[i].nota.llamada = (antes + 1).to_string();
        }
    }
}

/// Le busca a cada nota de la página su llamada, en el mismo orden en que van las dos.
fn emparejar(notas: &mut [&mut Pendiente], candidatas: &[Candidata]) {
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
        let libres = || desde..hasta.unwrap_or(candidatas.len());
        // Primero las que no se entienden. Un número distinto puede ser de otra cosa.
        let raras: Vec<usize> = libres()
            .filter(|&k| candidatas[k].clave.is_none())
            .collect();
        let elegidas = match raras.len() == faltan {
            true => raras,
            false => libres().collect(),
        };
        if elegidas.len() == faltan {
            for (nota, k) in (i..).zip(elegidas) {
                if candidatas[k].puede_ser(&notas[nota].nota.llamada) {
                    lugares[nota] = Some(k);
                }
            }
        }
        i += faltan;
    }
    for (nota, lugar) in notas.iter_mut().zip(lugares) {
        nota.llamada = lugar.map(|k| (candidatas[k].parrafo, candidatas[k].palabra));
    }
}

fn candidatas(vista: &[Cow<ParrafoRevisado>], pagina: usize) -> Vec<Candidata> {
    vista
        .iter()
        .enumerate()
        .filter(|(_, p)| p.tipo != Tipo::Nota && !p.tipo.es_recorte())
        .flat_map(|(i, p)| p.palabras.iter().enumerate().map(move |(k, w)| (i, k, w)))
        .filter(|(_, _, palabra)| palabra.lugares.iter().any(|l| l.pagina == pagina))
        .filter_map(|(parrafo, palabra, w)| {
            Some(Candidata {
                parrafo,
                palabra,
                clave: partir(&w.texto)?.clave,
            })
        })
        .collect()
}

struct Partes<'a> {
    antes: &'a str,
    clave: Option<String>,
    despues: &'a str,
}

/// Parte «musas(14),» en «musas», «14» y «,». Devuelve `None` si no puede ser una llamada.
fn partir(palabra: &str) -> Option<Partes<'_>> {
    // Entre paréntesis, la llamada puede ir sola o pegada a la palabra.
    if let Some(abre) = palabra.rfind('(')
        && let Some(cierra) = palabra[abre..].find(')').map(|k| abre + k)
    {
        let dentro = &palabra[abre + 1..cierra];
        let despues = &palabra[cierra + 1..];
        if dentro.chars().count() <= 3 && !despues.contains(char::is_alphanumeric) {
            return Some(Partes {
                antes: &palabra[..abre],
                clave: clave(dentro),
                despues,
            });
        }
    }
    // Sin paréntesis tiene que ir pegada a una palabra: «humor.1» sí, «1957» y «3,14» no.
    let fin = palabra.trim_end_matches(|c: char| ".,;:»”\"’)]!?…".contains(c));
    let asteriscos = fin.trim_end_matches('*');
    let antes = if asteriscos.len() < fin.len() {
        asteriscos
    } else {
        fin.trim_end_matches(es_cifra)
    };
    let llamada = &fin[antes.len()..];
    let elevada = llamada.chars().all(|c| !c.is_ascii_digit());
    let pegada = sin_puntuacion(antes).ends_with(char::is_alphabetic);
    let sola = antes.is_empty() && elevada;
    ((1..=3).contains(&llamada.chars().count()) && (pegada || sola)).then(|| Partes {
        antes,
        clave: clave(llamada),
        despues: &palabra[fin.len()..],
    })
}

/// «(14) Las Musas» es la nota 14 y dice «Las Musas».
fn separar_llamada(texto: &str) -> Option<(String, String)> {
    let sin_abrir = texto.trim_start_matches(['(', '[']);
    let resto = sin_abrir.trim_start_matches(|c| es_cifra(c) || c == '*');
    let clave = clave(&sin_abrir[..sin_abrir.len() - resto.len()])?;
    let sin_cerrar = resto.trim_start_matches([')', ']', '.', '-', '—', '–', ':']);
    let sigue = sin_cerrar.trim_start();
    // «1ª edición» no es la nota 1.
    let separada = sin_cerrar.len() < resto.len() || sigue.len() < sin_cerrar.len();
    let pegada = sigue.starts_with(|c: char| c.is_uppercase() || "¿¡«“\"".contains(c));
    (clave.chars().count() <= 3 && !sigue.is_empty() && (separada || pegada))
        .then(|| (clave, sigue.to_string()))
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
            |lugar| format!("{}.jpg", lugar.pagina).into(),
        )
    }

    /// Una línea por pieza, con las notas entre llaves.
    fn ver(capitulos: &[Capitulo]) -> Vec<String> {
        let unir = |trozos: &[Trozo]| -> String {
            trozos
                .iter()
                .map(|t| match t {
                    Trozo::Texto { texto } => texto.clone(),
                    Trozo::Nota { nota } => {
                        format!("{{{}: {}}}", nota.llamada, nota.parrafos.join(" / "))
                    }
                })
                .collect()
        };
        capitulos
            .iter()
            .flat_map(|c| {
                let titulo = c.titulo.iter().map(|t| format!("# {}", unir(t)));
                let piezas = c.piezas.iter().map(|p| match p {
                    Pieza::Subtitulo { trozos } => format!("## {}", unir(trozos)),
                    Pieza::Parrafo { trozos } => unir(trozos),
                    Pieza::Figura { imagen, pie, .. } => format!("[{imagen}] {}", unir(pie)),
                    Pieza::NotaSuelta { nota } => {
                        format!("nota {}: {}", nota.llamada, nota.parrafos.join(" / "))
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
            let (capitulos, _) = armar(&vista, &portada, |_| 1000.0, |_| PathBuf::new());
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
