//! Las llamadas a las notas. En los libros viejos van entre paréntesis, «musas (14),», y aquí se
//! ponen como un número elevado: «musas¹⁴,».

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::disposicion::{Tipo, es_cifra};
use crate::edicion::{Notas, partir};
use crate::parrafos::IdPalabra;
use crate::revision::ParrafoRevisado;

const ELEVADAS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹";

/// Con tantas llamadas entre paréntesis que sí tienen su nota, un «(14)» sin nota también es una, y
/// no un número del texto.
const LLAMADAS_DE_UN_LIBRO_CON_PARENTESIS: usize = 3;

pub fn es_elevada(c: char) -> bool {
    ELEVADAS.contains(c)
}

/// «14» es «¹⁴». Un asterisco ya va elevado.
pub fn elevar(numero: &str) -> String {
    let elevada = |c: char| ELEVADAS.chars().nth(c.to_digit(10)? as usize);
    numero.chars().map(|c| elevada(c).unwrap_or(c)).collect()
}

/// Si la palabra termina en una llamada ya elevada, con o sin puntuación detrás.
fn termina_en_llamada(palabra: &str) -> bool {
    palabra
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .ends_with(es_elevada)
}

/// «(a4)», «(I)» o «()»: parece una llamada, pero no se sabe a cuál nota.
pub fn sin_entender(palabra: &str) -> bool {
    palabra.contains('(') && partir(palabra).is_some_and(|partes| partes.clave.is_none())
}

/// Cómo quedan dos palabras seguidas si la segunda es una llamada con este número: la primera con el
/// número y la segunda vacía. Sin una palabra antes, el número va solo.
fn juntar(anterior: Option<&str>, llamada: &str, numero: &str) -> Option<(Option<String>, String)> {
    let partes = partir(llamada)?;
    let elevada = format!("{}{}", elevar(numero), partes.despues);
    Some(match anterior {
        Some(anterior) if partes.antes.is_empty() && !termina_en_llamada(anterior) => {
            (Some(format!("{anterior}{elevada}")), String::new())
        }
        _ => (None, format!("{}{elevada}", partes.antes)),
    })
}

/// Eleva las llamadas de un texto que alguien escribió: «musas (14),» queda como «musas¹⁴,».
///
/// `anterior` es la palabra que va antes. Si el texto empieza con la llamada, devuelve cómo queda.
pub fn elevar_lo_escrito(texto: &str, anterior: Option<&str>) -> (Option<String>, String) {
    let mut nueva_anterior = None;
    let mut palabras: Vec<String> = Vec::new();
    for palabra in texto.split_whitespace() {
        let numero = partir(palabra)
            .filter(|_| palabra.contains('('))
            .and_then(|partes| partes.clave);
        let previa = palabras.last().map(String::as_str);
        let previa = previa.or(match palabras.is_empty() {
            true => anterior,
            false => None,
        });
        let juntas = numero.and_then(|numero| juntar(previa, palabra, &numero));
        match juntas {
            Some((Some(con_llamada), _)) => match palabras.last_mut() {
                Some(ultima) => *ultima = con_llamada,
                None => nueva_anterior = Some(con_llamada),
            },
            Some((None, sola)) => palabras.push(sola),
            None => palabras.push(palabra.to_string()),
        }
    }
    (nueva_anterior, palabras.join(" "))
}

/// Las palabras que cambian al elevar las llamadas de todo el libro, y las que se quedan vacías.
///
/// Una llamada con su nota toma el número de la nota, aunque se haya leído «(a4)» o «()». Sin nota,
/// solo cambia si se entiende o si se sabe qué número falta entre dos. Lo que ya revisó alguien se
/// queda como lo dejó, salvo que su nota diga que es una llamada.
pub fn por_elevar(
    vista: &[ParrafoRevisado],
    revisada: impl Fn(IdPalabra) -> bool,
) -> Vec<(IdPalabra, String)> {
    let prestada: Vec<Cow<ParrafoRevisado>> = vista.iter().map(Cow::Borrowed).collect();
    let notas = Notas::buscar(&prestada);
    let mut numeros: BTreeMap<(usize, usize), String> = notas
        .iter()
        .filter_map(|nota| Some((nota.llamada?, nota.nota.llamada.clone())))
        .collect();
    let en_parentesis = |(i, k): &(usize, usize)| {
        let texto = &vista[*i].palabras[*k].texto;
        texto.contains('(') || termina_en_llamada(texto)
    };
    if numeros.keys().filter(|l| en_parentesis(l)).count() >= LLAMADAS_DE_UN_LIBRO_CON_PARENTESIS {
        agregar_las_que_no_tienen_nota(vista, revisada, &mut numeros);
    }

    let mut cambios: BTreeMap<(usize, usize), String> = BTreeMap::new();
    for ((i, k), numero) in &numeros {
        let palabras = &vista[*i].palabras;
        // La anterior pudo quedarse vacía, si eran dos llamadas seguidas.
        let anterior = (0..*k).rev().find_map(|j| {
            let texto = cambios.get(&(*i, j)).unwrap_or(&palabras[j].texto);
            (!texto.is_empty()).then(|| (j, texto.clone()))
        });
        let texto = &palabras[*k].texto;
        let Some((con_llamada, resto)) =
            juntar(anterior.as_ref().map(|a| a.1.as_str()), texto, numero)
        else {
            continue;
        };
        if let (Some((j, _)), Some(con_llamada)) = (anterior, con_llamada) {
            cambios.insert((*i, j), con_llamada);
        }
        if resto != *texto {
            cambios.insert((*i, *k), resto);
        }
    }
    for nota in notas.iter().filter(|n| !n.nota.llamada.is_empty()) {
        let parrafo = &vista[nota.parrafo];
        let Some(primera) = parrafo.palabras.first() else {
            continue;
        };
        let sigue = primera.texto.get(nota.quitar..).unwrap_or_default();
        let elevada = format!("{}{sigue}", elevar(&nota.nota.llamada));
        if elevada != primera.texto {
            cambios.insert((nota.parrafo, 0), elevada);
        }
    }
    cambios
        .into_iter()
        .map(|((i, k), texto)| (vista[i].palabras[k].id, texto))
        .collect()
}

/// Las que van entre paréntesis y no encontraron su nota.
fn agregar_las_que_no_tienen_nota(
    vista: &[ParrafoRevisado],
    revisada: impl Fn(IdPalabra) -> bool,
    numeros: &mut BTreeMap<(usize, usize), String>,
) {
    let mut lugares: Vec<(usize, usize)> = Vec::new();
    let mut serie: Vec<Leido> = Vec::new();
    for (i, parrafo) in vista.iter().enumerate() {
        if parrafo.tipo == Tipo::Nota || parrafo.tipo.es_recorte() {
            continue;
        }
        for (k, palabra) in parrafo.palabras.iter().enumerate() {
            let leido = match numeros.get(&(i, k)) {
                Some(numero) => Leido {
                    numero: numero.parse().ok(),
                    cifras: String::new(),
                    seguro: true,
                },
                // Un párrafo no empieza con una llamada: «(1) Los que bajan» es una lista.
                None if k == 0 || !palabra.texto.contains('(') || revisada(palabra.id) => continue,
                None => match partir(&palabra.texto) {
                    Some(partes) => Leido {
                        numero: partes.clave.and_then(|clave| clave.parse().ok()),
                        cifras: palabra.texto.chars().filter(|c| es_cifra(*c)).collect(),
                        seguro: false,
                    },
                    None => continue,
                },
            };
            lugares.push((i, k));
            serie.push(leido);
        }
    }
    completar(&mut serie);
    for (lugar, leido) in lugares.into_iter().zip(serie) {
        if let Some(numero) = leido.numero {
            numeros.entry(lugar).or_insert_with(|| numero.to_string());
        }
    }
}

/// Un número de una serie que va de uno en uno, como se leyó.
pub(crate) struct Leido {
    /// `None` si no se entendió.
    pub numero: Option<u32>,
    /// Las cifras que sí se leyeron. «(a9)» tiene el 9.
    pub cifras: String,
    /// Si no hay que corregirlo aunque no quepa entre sus vecinos.
    pub seguro: bool,
}

/// Pone los que no se entendieron y corrige los que no caben entre sus vecinos, si solo pueden ser uno.
pub(crate) fn completar(serie: &mut [Leido]) {
    let mut i = 1;
    while i < serie.len() {
        let Some(antes) = serie[i - 1].numero else {
            i += 1;
            continue;
        };
        // Cuántos seguidos hay que averiguar. Uno que se entendió solo se corrige si va solo.
        let sin_entender = serie[i..].iter().take_while(|l| l.numero.is_none()).count();
        let faltan = sin_entender.max(1);
        let despues = serie.get(i + faltan).and_then(|l| l.numero);
        let Some(despues) = despues.filter(|d| *d > antes + 1) else {
            i += faltan;
            continue;
        };
        let cabe = |n: u32| antes < n && n < despues;
        if sin_entender == 0
            && (serie[i].seguro || despues > antes + 2 && serie[i].numero.is_some_and(cabe))
        {
            i += 1;
            continue;
        }
        if despues == antes + faltan as u32 + 1 {
            // Entre la 14 y la 16 solo puede ir la 15.
            for (numero, leido) in (antes + 1..).zip(&mut serie[i..i + faltan]) {
                leido.numero = Some(numero);
            }
        } else if faltan == 1 {
            // Entre la 65 y la 68, un 7 solo puede ser la 67.
            let cifras = &serie[i].cifras;
            let mut posibles = (antes + 1..despues).filter(|n| contiene(&n.to_string(), cifras));
            if let (Some(unico), None) = (posibles.next(), posibles.next()) {
                serie[i].numero = Some(unico);
            }
        }
        i += faltan;
    }
}

/// Si están todas esas cifras, en su orden. Sin ninguna no se sabe nada.
fn contiene(numero: &str, cifras: &str) -> bool {
    let mut numero = numero.chars();
    !cifras.is_empty() && cifras.chars().all(|c| numero.any(|n| n == c))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::revision::pruebas::revisado;

    /// Cómo queda cada párrafo. Los que empiezan con «nota:» son notas.
    fn elevado(textos: &[&str]) -> Vec<String> {
        let limpios: Vec<&str> = textos
            .iter()
            .map(|t| t.trim_start_matches("nota:"))
            .collect();
        let mut vista = revisado(&limpios);
        assert_eq!(vista.len(), textos.len(), "cada texto es un párrafo");
        for (parrafo, texto) in vista.iter_mut().zip(textos) {
            if texto.starts_with("nota:") {
                parrafo.tipo = Tipo::Nota;
            }
        }
        for (id, texto) in por_elevar(&vista, |_| false) {
            let palabras = vista.iter_mut().flat_map(|p| &mut p.palabras);
            palabras.into_iter().find(|p| p.id == id).unwrap().texto = texto;
        }
        for parrafo in &mut vista {
            parrafo.palabras.retain(|p| !p.texto.is_empty());
        }
        assert!(
            por_elevar(&vista, |_| false).is_empty(),
            "hacerlo otra vez no cambia nada"
        );
        vista.iter().map(ParrafoRevisado::texto).collect()
    }

    #[test]
    fn quita_los_parentesis_y_pega_el_numero() {
        assert_eq!(
            elevado(&[
                "Las musas (14), con humor.(15) Y nada (en rigor) más.",
                "nota:(14) Hijas de Zeus.",
                "nota:15 Véase el apéndice.",
            ]),
            [
                "Las musas¹⁴, con humor.¹⁵ Y nada (en rigor) más.",
                "¹⁴ Hijas de Zeus.",
                "¹⁵ Véase el apéndice.",
            ]
        );
    }

    #[test]
    fn toma_el_numero_de_la_nota_si_se_leyo_mal() {
        assert_eq!(
            elevado(&[
                "Uno (11), dos (), tres (a3) y nada.",
                "nota:(11) A.",
                "nota:(72) B.",
                "nota:(13) C."
            ]),
            ["Uno¹¹, dos¹², tres¹³ y nada.", "¹¹ A.", "¹² B.", "¹³ C."]
        );
    }

    #[test]
    fn deduce_la_que_no_tiene_nota() {
        let notas = ["nota:(1) A.", "nota:(2) B.", "nota:(3) C.", "nota:(6) F."];
        let con = |texto: &str| elevado(&[&[texto][..], &notas].concat()).swap_remove(0);
        // La 4 se entiende, y la 5 es la que falta.
        assert_eq!(
            con("Uno (1) dos (2) tres (3) cuatro (4) cinco (I) seis (6)."),
            "Uno¹ dos² tres³ cuatro⁴ cinco⁵ seis⁶."
        );
        // Lo que dice el autor no se toca.
        assert_eq!(
            con("Uno (1) dos (2) tres (3) seis (6) en (1957) y (a) o (sic)."),
            "Uno¹ dos² tres³ seis⁶ en (1957) y (a) o (sic)."
        );
    }

    #[test]
    fn una_nota_mal_leida_toma_el_numero_de_su_llamada() {
        assert_eq!(
            elevado(&[
                "Uno (1), dos (2), tres (3), cinco (5) y ocho (8).",
                "nota:(1) A.",
                "nota:(2) B.",
                "nota:(3) C.",
                "nota:(rz) D.",
                "nota:(8) E.",
            ])[4],
            "⁵ D."
        );
    }

    #[test]
    fn completa_una_serie() {
        let completa = |textos: &str| -> Vec<u32> {
            let mut serie: Vec<Leido> = textos
                .split(' ')
                .map(|t| Leido {
                    numero: t.parse().ok(),
                    cifras: t.chars().filter(char::is_ascii_digit).collect(),
                    seguro: false,
                })
                .collect();
            completar(&mut serie);
            serie.iter().map(|l| l.numero.unwrap_or_default()).collect()
        };
        assert_eq!(completa("48 4 50"), [48, 49, 50]);
        assert_eq!(completa("65 7 68"), [65, 67, 68]);
        assert_eq!(completa("65 a 68"), [65, 0, 68]);
        assert_eq!(completa("46 a b 49 a5 52"), [46, 47, 48, 49, 0, 52]);
        assert_eq!(
            completa("8 9 1 2 3"),
            [8, 9, 1, 2, 3],
            "cada capítulo puede empezar en 1"
        );
        assert_eq!(completa("20 22 25"), [20, 22, 25], "puede faltar alguna");
    }

    #[test]
    fn sin_notas_un_numero_entre_parentesis_es_del_texto() {
        let textos = ["Son tres (3) o cuatro (4), según (I)."];
        assert_eq!(elevado(&textos), textos);
    }

    #[test]
    fn eleva_lo_que_alguien_escribe() {
        let escrito = |texto, anterior| {
            let (anterior, texto) = elevar_lo_escrito(texto, anterior);
            (anterior.unwrap_or_default(), texto)
        };
        let son = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(escrito("(14),", Some("musas")), son("musas¹⁴,", ""));
        assert_eq!(escrito("musas (14),", Some("Las")), son("", "musas¹⁴,"));
        assert_eq!(escrito("(14)", None), son("", "¹⁴"));
        assert_eq!(escrito("(15)", Some("musas¹⁴")), son("", "¹⁵"));
        assert_eq!(escrito("(en rigor)", Some("nada")), son("", "(en rigor)"));
    }
}
