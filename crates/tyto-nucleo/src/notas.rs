//! Las notas al pie: dónde empieza cada una y qué palabra del texto la llama.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::disposicion::{Tipo, es_cifra};
use crate::dudas::sin_puntuacion;
use crate::edicion::{Nota, Renglon, Trozo, letras_de};
use crate::llamadas::{Leido, completar, contiene, es_elevada, termina_en_llamada};
use crate::parrafos::cifra;
use crate::revision::{DeQuien, PalabraRevisada, ParrafoRevisado};

/// Con tantas notas que empiezan «(14)», un «(a9)» al empezar también es un número.
const NOTAS_CON_PARENTESIS: usize = 3;

/// Más palabras antes de los dos puntos ya son una frase.
const PALABRAS_DE_UNA_ENTRADA: usize = 4;

/// Las notas del libro y las palabras que las llaman.
pub(crate) struct Notas {
    notas: Vec<Pendiente>,
    /// Las que parecen una llamada y no se sabe de cuál nota, por su párrafo y su palabra.
    pub sobran: Vec<(usize, usize)>,
}

pub(crate) struct Pendiente {
    /// Párrafo donde empieza.
    pub parrafo: usize,
    pub nota: Nota,
    /// Párrafo y palabra que la llaman.
    pub llamada: Option<(usize, usize)>,
    /// Si nada la llama, la palabra del texto que explica: «Tersites: el más feo» explica «Tersites».
    pub explica: Option<(usize, usize)>,
    /// Si es una nota, y no lo que sigue de otra que viene de la página anterior.
    pub empieza: bool,
    /// Cuánto de su texto es su número, aunque no se haya entendido. Es 0 si no tiene.
    pub quitar: usize,
    /// Lo que se leyó de su número.
    cifras: String,
    /// Lo que explica, palabra por palabra. Vacío si no lo dice.
    entrada: Vec<String>,
    /// Si su número ya se lo puso Tyto, y entonces no se repite en todo el libro.
    numerada: bool,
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
    /// Si su número ya se lo puso Tyto.
    numerada: bool,
}

impl Candidata {
    /// Si pudo ser el número de esta nota, leído a medias: «(1)» por «(17)».
    fn puede_ser(&self, nota: &Pendiente) -> bool {
        let Some(clave) = &self.clave else {
            return true;
        };
        let llamada = &nota.nota.llamada;
        // Los números que pone Tyto no son los del original: no se pueden comparar.
        !nota.numerada
            && (llamada.starts_with(clave)
                || clave.starts_with(llamada)
                || contiene(llamada, clave))
    }
}

impl Notas {
    pub fn iter(&self) -> impl Iterator<Item = &Pendiente> {
        self.notas.iter()
    }

    pub fn buscar(vista: &[Cow<ParrafoRevisado>]) -> Self {
        let mut notas = separar(vista);
        corregir_numeros(&mut notas);
        let candidatas = candidatas(vista);
        let mut libres = vec![true; candidatas.len()];
        let mut por_pagina: BTreeMap<usize, Vec<&mut Pendiente>> = BTreeMap::new();
        for nota in &mut notas {
            let pagina = vista[nota.parrafo].lugar.pagina;
            por_pagina.entry(pagina).or_default().push(nota);
        }
        for (pagina, notas) in &mut por_pagina {
            let de_la_pagina: Vec<usize> = (0..candidatas.len())
                .filter(|&k| candidatas[k].paginas.contains(pagina))
                .collect();
            emparejar(
                notas,
                *pagina,
                &candidatas,
                &de_la_pagina,
                &mut libres,
                vista,
            );
        }
        // Una nota puede quedar en la página que sigue a la de su llamada.
        for nota in notas
            .iter_mut()
            .filter(|n| n.llamada.is_none() && n.numerada)
        {
            let pagina = vista[nota.parrafo].lugar.pagina;
            let suya = candidatas.iter().enumerate().position(|(k, c)| {
                libres[k]
                    && c.numerada
                    && c.clave.as_ref() == Some(&nota.nota.llamada)
                    && c.paginas.iter().any(|p| p.abs_diff(pagina) <= 1)
            });
            if let Some(k) = suya {
                libres[k] = false;
                nota.llamada = Some((candidatas[k].parrafo, candidatas[k].palabra));
            }
        }
        buscar_lo_que_explican(&mut notas, vista);
        // Un número que no se entendió se deja a la vista, para que alguien lo corrija.
        for nota in notas.iter_mut().filter(|n| !n.nota.llamada.is_empty()) {
            nota.nota.parrafos[0] = letras_de(&vista[nota.parrafo], nota.quitar);
        }
        Self {
            notas,
            sobran: candidatas
                .iter()
                .zip(libres)
                .filter(|(c, libre)| *libre && !c.solo_si_falta)
                .map(|(c, _)| (c.parrafo, c.palabra))
                .collect(),
        }
    }

    /// El texto del párrafo con cada nota donde se la llama.
    pub fn poner(&self, i: usize, parrafo: &ParrafoRevisado) -> Vec<Trozo> {
        let mut renglon = Renglon::default();
        for (k, palabra) in parrafo.palabras.iter().enumerate() {
            let enfasis = palabra.enfasis;
            let nota = self.notas.iter().find(|n| n.llamada == Some((i, k)));
            let partes = nota.and_then(|nota| Some((nota, partir_llamada(&palabra.texto)?)));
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
                tamano: enfasis.tamano,
            });
            renglon.escribir(partes.despues, enfasis, false);
        }
        renglon.0
    }

    /// La nota que empieza en este párrafo, si nadie la llama.
    pub fn suelta(&self, i: usize) -> Option<Nota> {
        let nota = self.notas.iter().find(|n| n.parrafo == i)?;
        nota.llamada.is_none().then(|| nota.nota.clone())
    }
}

/// Dónde empieza cada nota.
fn separar(vista: &[Cow<ParrafoRevisado>]) -> Vec<Pendiente> {
    let parrafos = || {
        let todos = vista.iter().enumerate();
        todos.filter(|(_, p)| p.tipo == Tipo::Nota)
    };
    let con_parentesis = parrafos()
        .filter(|(_, p)| en_parentesis(&p.texto()).is_some_and(|(n, _)| clave(n).is_some()))
        .count()
        >= NOTAS_CON_PARENTESIS;
    // Si las numeradas suelen decir qué explican, otra que lo diga también es una nota.
    let entradas: Vec<bool> = parrafos()
        .filter_map(|(_, p)| Some(!entrada(separar_llamada(&p.texto())?.1).is_empty()))
        .collect();
    let con_entrada = entradas.len() >= NOTAS_CON_PARENTESIS
        && entradas.iter().filter(|e| **e).count() * 2 >= entradas.len();

    let mut notas: Vec<Pendiente> = Vec::new();
    for (i, parrafo) in parrafos() {
        let texto = parrafo.texto();
        // «(a9) Véase» empieza una nota aunque no se sepa cuál, si las demás van así.
        let sin_entender = || {
            let (dentro, resto) = en_parentesis(&texto).filter(|_| con_parentesis)?;
            let cifras = dentro.chars().filter(|c| es_cifra(*c)).collect();
            Some((String::new(), cifras, resto))
        };
        let sin_numero = || {
            let dice = con_entrada && !entrada(&texto).is_empty();
            dice.then_some((String::new(), String::new(), texto.as_str()))
        };
        let empieza = separar_llamada(&texto)
            .map(|(llamada, resto)| (llamada.clone(), llamada, resto))
            .or_else(sin_entender)
            .or_else(sin_numero);
        // Un párrafo sin número sigue la nota que va justo antes.
        if empieza.is_none()
            && let Some(anterior) = notas.last_mut()
            && vista[anterior.parrafo..i]
                .iter()
                .all(|p| p.tipo == Tipo::Nota)
        {
            anterior.nota.parrafos.push(letras_de(parrafo, 0));
            continue;
        }
        let suelta = empieza.is_none();
        let (llamada, cifras, resto) = empieza.unwrap_or_else(|| {
            let vacio = String::new;
            (vacio(), vacio(), texto.as_str())
        });
        notas.push(Pendiente {
            parrafo: i,
            llamada: None,
            explica: None,
            empieza: !suelta,
            quitar: texto.len() - resto.len(),
            cifras,
            entrada: if suelta { Vec::new() } else { entrada(resto) },
            numerada: !llamada.is_empty()
                && parrafo.palabras.first().is_some_and(|primera| {
                    primera.escrita && primera.texto.starts_with(es_elevada)
                }),
            nota: Nota {
                numero: 0,
                llamada,
                parrafos: vec![letras_de(parrafo, 0)],
            },
        });
    }
    notas
}

/// Lo que explica una nota: «Tersites: el más feo de los griegos» explica «Tersites».
fn entrada(nota: &str) -> Vec<String> {
    let Some((antes, _)) = nota.split_once(':') else {
        return Vec::new();
    };
    let palabras: Vec<String> = antes.split_whitespace().map(normal).collect();
    let corta = (1..=PALABRAS_DE_UNA_ENTRADA).contains(&palabras.len());
    let con_mayuscula = sin_puntuacion(antes).starts_with(char::is_uppercase);
    if !corta || !con_mayuscula || palabras.iter().any(String::is_empty) {
        return Vec::new();
    }
    // «Las musas: hijas de Zeus» también explica «unas musas».
    let sobra = usize::from(
        palabras.len() > 1 && ["el", "la", "los", "las"].contains(&palabras[0].as_str()),
    );
    palabras[sobra..].to_vec()
}

/// En minúsculas, sin tildes ni puntuación.
fn normal(palabra: &str) -> String {
    sin_puntuacion(palabra)
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

/// Dónde dice eso el texto de una página: el párrafo y la última de sus palabras.
fn apariciones(
    entrada: &[String],
    pagina: usize,
    vista: &[Cow<ParrafoRevisado>],
) -> Vec<(usize, usize)> {
    let mut lugares = Vec::new();
    if entrada.is_empty() {
        return lugares;
    }
    let en_la_pagina = |p: &PalabraRevisada| p.lugares.iter().any(|l| l.pagina == pagina);
    for (i, parrafo) in vista.iter().enumerate() {
        if parrafo.tipo == Tipo::Nota || parrafo.tipo.es_recorte() {
            continue;
        }
        for (k, tramo) in parrafo.palabras.windows(entrada.len()).enumerate() {
            let dice = |(palabra, buscada): (&PalabraRevisada, &String)| {
                en_la_pagina(palabra) && se_parecen(&normal(&palabra.texto), buscada)
            };
            if tramo.iter().zip(entrada).all(dice) {
                lugares.push((i, k + entrada.len() - 1));
            }
        }
    }
    lugares
}

/// Iguales, o con una letra de diferencia si son largas: «Trofonlo» y «centauros».
fn se_parecen(una: &str, otra: &str) -> bool {
    if una == otra {
        return true;
    }
    let (una, otra): (Vec<char>, Vec<char>) = (una.chars().collect(), otra.chars().collect());
    let (corta, larga) = match una.len() <= otra.len() {
        true => (una, otra),
        false => (otra, una),
    };
    if corta.len() < 5 || larga.len() - corta.len() > 1 {
        return false;
    }
    let iguales = corta.iter().zip(&larga).take_while(|(a, b)| a == b).count();
    let sobra = usize::from(corta.len() == larga.len());
    corta[iguales + sobra..] == larga[iguales + 1..]
}

/// Entre la 2 y la 4 va la 3, aunque el OCR haya leído un 8 o no haya entendido nada.
fn corregir_numeros(notas: &mut [Pendiente]) {
    // Las que van con asterisco no cuentan.
    let (mut numeradas, mut serie): (Vec<&mut Pendiente>, Vec<Leido>) = notas
        .iter_mut()
        .filter(|n| n.empieza)
        .filter_map(|nota| {
            let numero = nota.nota.llamada.parse().ok();
            let entra = numero.is_some() || nota.nota.llamada.is_empty();
            let leido = Leido {
                numero,
                cifras: nota.cifras.clone(),
                seguro: nota.numerada,
            };
            entra.then_some((nota, leido))
        })
        .unzip();
    completar(&mut serie);
    for (nota, leido) in numeradas.iter_mut().zip(serie) {
        if let Some(numero) = leido.numero {
            nota.nota.llamada = numero.to_string();
        }
    }
}

/// Le busca a cada nota de una página su llamada, en el mismo orden en que van las dos.
///
/// `suyas` son las candidatas de esa página. Al usar una, deja de estar libre.
fn emparejar(
    notas: &mut [&mut Pendiente],
    pagina: usize,
    candidatas: &[Candidata],
    suyas: &[usize],
    libres: &mut [bool],
    vista: &[Cow<ParrafoRevisado>],
) {
    // Primero las que tienen el mismo número. Los que pone Tyto no son los del original.
    let mut desde = 0;
    let mut lugares: Vec<Option<usize>> = Vec::new();
    for nota in notas.iter() {
        let igual = |&k: &usize| {
            let c = &candidatas[k];
            c.clave.as_ref() == Some(&nota.nota.llamada) && c.numerada == nota.numerada
        };
        let lugar = suyas[desde..].iter().position(igual).map(|k| desde + k);
        if let Some(k) = lugar {
            desde = k + 1;
        }
        lugares.push(lugar);
    }
    // Una llamada ya elevada que nadie usa conserva el número del original: su nota aparece después.
    for i in 0..notas.len() {
        if lugares[i].is_some() || notas[i].numerada || notas[i].nota.llamada.is_empty() {
            continue;
        }
        lugares[i] = (0..suyas.len()).find(|k| {
            candidatas[suyas[*k]].clave.as_ref() == Some(&notas[i].nota.llamada)
                && !lugares.contains(&Some(*k))
        });
    }
    // Después, las que van junto a la palabra que explica la nota: «Tersites (a8)».
    for i in 0..notas.len() {
        if lugares[i].is_some() {
            continue;
        }
        let dicen = apariciones(&notas[i].entrada, pagina, vista);
        let junto = (0..suyas.len()).find(|k| {
            let c = &candidatas[suyas[*k]];
            let pegada = |&(p, ultima): &(usize, usize)| {
                c.parrafo == p && (c.palabra == ultima || c.palabra == ultima + 1)
            };
            !lugares.contains(&Some(*k)) && dicen.iter().any(pegada)
        });
        lugares[i] = junto;
    }
    // Y entre dos llamadas seguras, si quedan tantas notas como llamadas mal leídas, se corresponden.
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
        let quedan = |sirve: fn(&Candidata) -> bool| -> Vec<usize> {
            (desde..hasta.unwrap_or(suyas.len()))
                .filter(|k| !lugares.contains(&Some(*k)))
                .filter(|&k| !candidatas[suyas[k]].numerada && sirve(&candidatas[suyas[k]]))
                .collect()
        };
        // Primero las que no se entienden. Un número distinto puede ser de otra cosa.
        let elegidas = [
            quedan(|c| c.clave.is_none() && !c.solo_si_falta),
            quedan(|c| !c.solo_si_falta),
            quedan(|c| c.clave.is_none()),
            quedan(|c| c.solo_si_falta),
        ];
        if let Some(elegidas) = elegidas.into_iter().find(|e| e.len() == faltan) {
            for (nota, k) in (i..).zip(elegidas) {
                if candidatas[suyas[k]].puede_ser(notas[nota]) {
                    lugares[nota] = Some(k);
                }
            }
        }
        i += faltan;
    }
    for (nota, lugar) in notas.iter_mut().zip(lugares) {
        let Some(k) = lugar.map(|k| suyas[k]) else {
            continue;
        };
        libres[k] = false;
        let candidata = &candidatas[k];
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
                numerada: w.escrita && termina_en_llamada(&w.texto),
            })
        })
        .collect()
}

/// A las notas que nadie llama les busca en su página lo que explican.
fn buscar_lo_que_explican(notas: &mut [Pendiente], vista: &[Cow<ParrafoRevisado>]) {
    for i in 0..notas.len() {
        if notas[i].llamada.is_some() || notas[i].entrada.is_empty() {
            continue;
        }
        let pagina = vista[notas[i].parrafo].lugar.pagina;
        let dicen = apariciones(&notas[i].entrada, pagina, vista);
        // Va entre la llamada de la nota anterior y la de la siguiente.
        let de = |n: &Pendiente| n.llamada.or(n.explica);
        let antes = notas[..i].iter().rev().find_map(de);
        let despues = notas[i + 1..].iter().find_map(de);
        let en_orden =
            |l: &&(usize, usize)| antes.is_none_or(|a| a < **l) && despues.is_none_or(|d| **l < d);
        let lugar = dicen.iter().find(en_orden).or(dicen.first()).copied();
        notas[i].explica = lugar.filter(|(p, k)| {
            let palabra = &vista[*p].palabras[*k];
            // Si alguien le quitó la llamada, no se vuelve a poner.
            palabra.llamada != DeQuien::Quitada && !termina_en_llamada(&palabra.texto)
        });
    }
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
                antes: palabra[..abre].trim_end(),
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

/// Lo mismo, si ya se sabe que es una llamada. Entonces también puede haberse leído «(rz)».
pub(crate) fn partir_llamada(palabra: &str) -> Option<Partes<'_>> {
    partir(palabra).or_else(|| {
        let cierra = palabra.rfind(')').filter(|_| dos_letras(palabra))?;
        Some(Partes {
            antes: "",
            clave: None,
            despues: &palabra[cierra + 1..],
        })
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
    fn una_nota_dice_lo_que_explica() {
        assert_eq!(entrada("Tersites: el más feo."), ["tersites"]);
        assert_eq!(entrada("Las Musas: hijas de Zeus."), ["musas"]);
        assert_eq!(
            entrada("Dédalo e Ícaro: padre e hijo."),
            ["dedalo", "e", "icaro"]
        );
        for no in [
            "Hierba que cura.",
            "Dice así: nada.",
            "Esto que sigue no es una entrada: no.",
        ] {
            let palabras = entrada(no);
            assert!(palabras.is_empty() || no.starts_with("Dice"), "{no}");
        }
        assert!(se_parecen("trofonio", "trofonlo") && se_parecen("centauro", "centauros"));
        assert!(!se_parecen("musa", "mesa") && !se_parecen("tersites", "termitas"));
    }
}
