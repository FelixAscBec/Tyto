//! Las llamadas a las notas. En los libros viejos van entre paréntesis, «musas (14),», y aquí se
//! ponen como un número elevado: «musas¹⁴,».

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::notas::{Notas, partir, partir_llamada};
use crate::parrafos::IdPalabra;
use crate::revision::{DeQuien, ParrafoRevisado};

const ELEVADAS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹";

/// Con tantas llamadas que sí tienen su nota, un «(14)» sin nota también es una, y no un número del
/// texto.
const LLAMADAS_DE_UN_LIBRO_CON_NOTAS: usize = 3;

pub fn es_elevada(c: char) -> bool {
    ELEVADAS.contains(c)
}

/// «14» es «¹⁴». Un asterisco ya va elevado.
pub fn elevar(numero: &str) -> String {
    let elevada = |c: char| ELEVADAS.chars().nth(c.to_digit(10)? as usize);
    numero.chars().map(|c| elevada(c).unwrap_or(c)).collect()
}

/// Si la palabra termina en una llamada ya elevada, con o sin puntuación detrás.
pub fn termina_en_llamada(palabra: &str) -> bool {
    palabra
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .ends_with(es_elevada)
}

/// «musas¹⁴,» vuelve a ser «musas (14),».
fn bajar(texto: &str) -> String {
    let Some(partes) = partir(texto) else {
        return texto.to_string();
    };
    let numero = partes.clave.unwrap_or_default();
    let espacio = if partes.antes.is_empty() { "" } else { " " };
    format!("{}{espacio}({numero}){}", partes.antes, partes.despues)
}

/// Cómo quedan dos palabras seguidas si la segunda es una llamada con este número: la primera con el
/// número y la segunda vacía. Sin una palabra antes, el número va solo.
fn juntar(anterior: Option<&str>, llamada: &str, numero: &str) -> Option<(Option<String>, String)> {
    let partes = partir_llamada(llamada)?;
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

/// Una palabra que cambia al numerar las notas.
pub struct Cambio {
    pub id: IdPalabra,
    /// Vacío si su llamada se juntó con la palabra anterior.
    pub texto: String,
    /// Si alguien tiene que volver a verla.
    pub dudar: bool,
    pub llamada: DeQuien,
}

/// Lo que cambia al numerar las notas de corrido, del 1 en adelante, y poner sus llamadas elevadas.
///
/// Una llamada toma el número de su nota, aunque se haya leído «(a4)» o «()». Si a una nota nada la
/// llama, su número se pone en la palabra que explica. Una llamada que se queda sin nota vuelve a sus
/// paréntesis, porque su número ya es el de otra.
pub fn por_elevar(vista: &[ParrafoRevisado]) -> Vec<Cambio> {
    enum Que {
        Llama(String),
        SePone(String),
        SeQuita,
    }
    let prestada: Vec<Cow<ParrafoRevisado>> = vista.iter().map(Cow::Borrowed).collect();
    let notas = Notas::buscar(&prestada);
    let mut cambios: BTreeMap<(usize, usize), Cambio> = BTreeMap::new();
    let cambio = |(i, k): (usize, usize), texto: String| {
        let palabra = &vista[i].palabras[k];
        Cambio {
            id: palabra.id,
            texto,
            dudar: false,
            llamada: palabra.llamada,
        }
    };
    let mut lugares: BTreeMap<(usize, usize), Que> = BTreeMap::new();
    for (nota, numero) in notas.iter().filter(|n| n.empieza).zip(1..) {
        let numero = numero.to_string();
        if let Some(primera) = vista[nota.parrafo].palabras.first() {
            let sigue = primera.texto.get(nota.quitar..).unwrap_or_default();
            let texto = format!("{}{sigue}", elevar(&numero));
            // Aunque diga lo mismo, queda anotado que ese número lo puso Tyto.
            if texto != primera.texto || !primera.escrita {
                cambios.insert((nota.parrafo, 0), cambio((nota.parrafo, 0), texto));
            }
        }
        if let Some(lugar) = nota.llamada {
            lugares.insert(lugar, Que::Llama(numero));
        } else if let Some(lugar) = nota.explica {
            lugares.entry(lugar).or_insert(Que::SePone(numero));
        }
    }
    for lugar in &notas.sobran {
        let palabra = &vista[lugar.0].palabras[lugar.1];
        if palabra.escrita && termina_en_llamada(&palabra.texto) {
            lugares.entry(*lugar).or_insert(Que::SeQuita);
        }
    }
    for ((i, k), que) in lugares {
        let palabras = &vista[i].palabras;
        let palabra = &palabras[k];
        let texto = &palabra.texto;
        let numero = match que {
            Que::Llama(numero) => numero,
            Que::SePone(numero) => {
                // Antes de la puntuación, como pide la ortografía.
                let sin_punto = texto.trim_end_matches(['.', ',', ';', ':']);
                let punto = &texto[sin_punto.len()..];
                let texto = format!("{sin_punto}{}{punto}", elevar(&numero));
                let puesta = Cambio {
                    llamada: DeQuien::Puesta,
                    ..cambio((i, k), texto)
                };
                cambios.insert((i, k), puesta);
                continue;
            }
            Que::SeQuita => {
                // Si la puso Tyto, no estaba en la foto.
                let del_libro = palabra.llamada != DeQuien::Puesta;
                let texto = match del_libro {
                    true => bajar(texto),
                    false => texto.chars().filter(|c| !es_elevada(*c)).collect(),
                };
                let quitada = Cambio {
                    dudar: del_libro,
                    llamada: DeQuien::DelLibro,
                    ..cambio((i, k), texto)
                };
                cambios.insert((i, k), quitada);
                continue;
            }
        };
        // La anterior pudo quedarse vacía, si eran dos llamadas seguidas.
        let anterior = (0..k).rev().find_map(|j| {
            let texto = cambios
                .get(&(i, j))
                .map_or(&palabras[j].texto, |c| &c.texto);
            (!texto.is_empty()).then(|| (j, texto.clone()))
        });
        let previa = anterior.as_ref().map(|(_, texto)| texto.as_str());
        let Some((con_llamada, resto)) = juntar(previa, texto, &numero) else {
            continue;
        };
        if let (Some((j, _)), Some(con_llamada)) = (anterior, con_llamada) {
            cambios.insert((i, j), cambio((i, j), con_llamada));
        }
        if resto != *texto || !palabra.escrita {
            cambios.insert((i, k), cambio((i, k), resto));
        }
    }
    cambios.into_values().collect()
}

/// Las palabras que parecen la llamada de una nota, y no se sabe de cuál.
pub fn sin_nota(vista: &[ParrafoRevisado]) -> Vec<(usize, usize)> {
    let prestada: Vec<Cow<ParrafoRevisado>> = vista.iter().map(Cow::Borrowed).collect();
    let notas = Notas::buscar(&prestada);
    let con_llamada = notas.iter().filter(|n| n.llamada.is_some()).count();
    if con_llamada < LLAMADAS_DE_UN_LIBRO_CON_NOTAS {
        return Vec::new();
    }
    // Un párrafo no empieza con una llamada: «(1) Los que bajan» es una lista.
    let parece = |(i, k): &(usize, usize)| *k > 0 && vista[*i].palabras[*k].texto.contains('(');
    notas.sobran.into_iter().filter(parece).collect()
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
pub(crate) fn contiene(numero: &str, cifras: &str) -> bool {
    let mut numero = numero.chars();
    !cifras.is_empty() && cifras.chars().all(|c| numero.any(|n| n == c))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::disposicion::Tipo;
    use crate::revision::pruebas::revisado;

    /// Una vista donde los párrafos que empiezan con «nota:» son notas.
    fn libro(textos: &[&str]) -> Vec<ParrafoRevisado> {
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
        vista
    }

    fn elevar_todo(vista: &mut [ParrafoRevisado]) -> usize {
        let cambios = por_elevar(vista);
        let cuantos = cambios.len();
        for cambio in cambios {
            let mut palabras = vista.iter_mut().flat_map(|p| &mut p.palabras);
            let palabra = palabras.find(|p| p.id == cambio.id).unwrap();
            palabra.texto = cambio.texto;
            palabra.escrita = true;
            palabra.llamada = cambio.llamada;
        }
        for parrafo in vista {
            parrafo.palabras.retain(|p| !p.texto.is_empty());
        }
        cuantos
    }

    fn textos(vista: &[ParrafoRevisado]) -> Vec<String> {
        vista.iter().map(ParrafoRevisado::texto).collect()
    }

    fn elevado(textos_: &[&str]) -> Vec<String> {
        let mut vista = libro(textos_);
        elevar_todo(&mut vista);
        assert_eq!(
            elevar_todo(&mut vista),
            0,
            "hacerlo otra vez no cambia nada"
        );
        textos(&vista)
    }

    #[test]
    fn numera_de_corrido_y_quita_los_parentesis() {
        assert_eq!(
            elevado(&[
                "Las musas (14), con humor.(15) Y nada (en rigor) más.",
                "nota:(14) Hijas de Zeus.",
                "nota:15 Véase el apéndice.",
                "Otro capítulo (1).",
                "nota:(1) Empieza otra vez.",
            ]),
            [
                "Las musas¹, con humor.² Y nada (en rigor) más.",
                "¹ Hijas de Zeus.",
                "² Véase el apéndice.",
                "Otro capítulo³.",
                "³ Empieza otra vez.",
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
            ["Uno¹, dos², tres³ y nada.", "¹ A.", "² B.", "³ C."]
        );
        assert_eq!(
            elevado(&[
                "Uno (1), dos (2), tres (3), cinco (5) y ocho (8).",
                "nota:(1) A.",
                "nota:(2) B.",
                "nota:(3) C.",
                "nota:(rz) D.",
                "nota:(8) E.",
            ])[0],
            "Uno¹, dos², tres³, cinco⁴ y ocho⁵."
        );
    }

    #[test]
    fn sin_llamada_la_pone_en_la_palabra_que_explica() {
        let notas = [
            "nota:(1) Tersites: el más feo.",
            "nota:(2) Las Furias: diosas.",
            "nota:(3) Midas: un rey.",
        ];
        let con = |texto: &str| elevado(&[&[texto][..], &notas].concat()).swap_remove(0);
        assert_eq!(
            con("Ni Tersites, ni las furias. Ni Midas (3) ni Tersites."),
            "Ni Tersites¹, ni las furias². Ni Midas³ ni Tersites."
        );
        // Si junto a la palabra hay algo que parece llamada, es esa.
        assert_eq!(
            con("Tersites (a7) y Furias. Y Midas(3)."),
            "Tersites¹ y Furias². Y Midas³."
        );
    }

    #[test]
    fn una_llamada_que_se_queda_sin_nota_vuelve_a_sus_parentesis() {
        let mut vista = libro(&[
            "Uno (1), dos (2) y tres (3).",
            "nota:(1) A.",
            "nota:(2) B.",
            "nota:(3) C.",
        ]);
        elevar_todo(&mut vista);
        vista.remove(2);
        assert!(por_elevar(&vista).iter().any(|c| c.dudar));
        elevar_todo(&mut vista);
        assert_eq!(textos(&vista), ["Uno¹, dos (2) y tres².", "¹ A.", "² C."]);
        // Y no se confunde con la que ahora tiene su número.
        assert_eq!(elevar_todo(&mut vista), 0);
    }

    #[test]
    fn la_que_puso_tyto_se_va_con_su_nota() {
        let mut vista = libro(&[
            "Ni Tersites, ni Midas (2) ni Furias (3).",
            "nota:(1) Tersites: el más feo.",
            "nota:(2) Midas: un rey.",
            "nota:(3) Furias: diosas.",
        ]);
        elevar_todo(&mut vista);
        assert_eq!(textos(&vista)[0], "Ni Tersites¹, ni Midas² ni Furias³.");
        vista.remove(1);
        elevar_todo(&mut vista);
        assert_eq!(textos(&vista)[0], "Ni Tersites, ni Midas¹ ni Furias².");
    }

    #[test]
    fn avisa_de_las_que_no_tienen_nota() {
        let notas = ["nota:(1) A.", "nota:(2) B.", "nota:(3) C."];
        let vista = libro(
            &[
                &["Uno (1) dos (2) tres (3) y (9) en (1957) o (sic)."][..],
                &notas,
            ]
            .concat(),
        );
        let palabras = sin_nota(&vista).into_iter();
        let dicen: Vec<&str> = palabras
            .map(|(i, k)| vista[i].palabras[k].texto.as_str())
            .collect();
        assert_eq!(dicen, ["(9)"]);
        let textos_ = ["Son tres (3) o cuatro (4), según (I)."];
        assert_eq!(elevado(&textos_), textos_);
        assert!(sin_nota(&libro(&textos_)).is_empty());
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
