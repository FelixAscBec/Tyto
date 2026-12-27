//! Busca y reemplaza en todo el libro, también entre varias palabras.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::llamadas::es_elevada;
use crate::parrafos::IdPalabra;
use crate::revision::ParrafoRevisado;

/// Cuánto texto se muestra a cada lado.
const CONTEXTO: usize = 40;

#[derive(Debug, Clone, Deserialize)]
pub struct Consulta {
    pub buscar: String,
    pub reemplazar: String,
    pub distinguir_mayusculas: bool,
    pub palabra_completa: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coincidencia {
    /// Palabras que toca, en orden.
    pub palabras: Vec<IdPalabra>,
    pub antes: String,
    pub encontrado: String,
    pub reemplazo: String,
    pub despues: String,
}

struct Lugar {
    parrafo: usize,
    /// Rango en las letras del párrafo.
    letras: Range<usize>,
}

/// Todas las veces que aparece, en orden de lectura.
pub fn buscar(parrafos: &[ParrafoRevisado], consulta: &Consulta) -> Vec<Coincidencia> {
    lugares(parrafos, consulta)
        .into_iter()
        .map(|lugar| {
            let parrafo = &parrafos[lugar.parrafo];
            let letras: Vec<char> = parrafo.texto().chars().collect();
            let Range { start, end } = lugar.letras;
            let texto = |rango: Range<usize>| letras[rango].iter().collect::<String>();
            let encontrado = texto(start..end);
            Coincidencia {
                palabras: tocadas(parrafo, &(start..end))
                    .map(|(i, _)| parrafo.palabras[i].id)
                    .collect(),
                antes: texto(start.saturating_sub(CONTEXTO)..start),
                reemplazo: con_las_mayusculas_de(&encontrado, &consulta.reemplazar),
                encontrado,
                despues: texto(end..(end + CONTEXTO).min(letras.len())),
            }
        })
        .collect()
}

/// Texto nuevo de cada palabra que cambia al reemplazar las coincidencias elegidas.
///
/// Si una coincidencia abarca varias palabras, la primera se queda con todo y las demás se vacían.
pub fn reemplazar(
    parrafos: &[ParrafoRevisado],
    consulta: &Consulta,
    elegidas: &[usize],
) -> Vec<(IdPalabra, String)> {
    let mut nuevos: BTreeMap<IdPalabra, String> = BTreeMap::new();
    let lugares = lugares(parrafos, consulta);
    // De atrás hacia adelante, para que un cambio no mueva a los que faltan.
    for lugar in lugares
        .iter()
        .enumerate()
        .rev()
        .filter(|(i, _)| elegidas.contains(i))
        .map(|(_, lugar)| lugar)
    {
        let parrafo = &parrafos[lugar.parrafo];
        let tocadas: Vec<(usize, usize)> = tocadas(parrafo, &lugar.letras).collect();
        let (Some(&(primera, inicio)), Some(&(ultima, inicio_ultima))) =
            (tocadas.first(), tocadas.last())
        else {
            continue;
        };
        let letras = |i: usize| -> Vec<char> { parrafo.palabras[i].texto.chars().collect() };
        let original: String = parrafo
            .texto()
            .chars()
            .skip(lugar.letras.start)
            .take(lugar.letras.len())
            .collect();
        let principio: String = letras(primera)[..lugar.letras.start - inicio]
            .iter()
            .collect();
        // Lo que sigue a la coincidencia puede tener ya otro reemplazo.
        let corte = lugar.letras.end - inicio_ultima;
        let id_ultima = parrafo.palabras[ultima].id;
        let final_: String = match nuevos.get(&id_ultima) {
            Some(cambiada) => cambiada.chars().skip(corte).collect(),
            None => letras(ultima)[corte..].iter().collect(),
        };
        for &(i, _) in &tocadas {
            nuevos.insert(parrafo.palabras[i].id, String::new());
        }
        nuevos.insert(
            parrafo.palabras[primera].id,
            format!(
                "{principio}{}{final_}",
                con_las_mayusculas_de(&original, &consulta.reemplazar)
            ),
        );
    }
    nuevos.into_iter().collect()
}

fn lugares(parrafos: &[ParrafoRevisado], consulta: &Consulta) -> Vec<Lugar> {
    // Una letra por una letra, para que los rangos sirvan en el texto original.
    let plegar = |c: char| match consulta.distinguir_mayusculas {
        true => c,
        false => c.to_lowercase().next().unwrap_or(c),
    };
    let buscado: Vec<char> = consulta.buscar.chars().map(plegar).collect();
    if buscado.is_empty() {
        return Vec::new();
    }
    let mut lugares = Vec::new();
    for (parrafo, contenido) in parrafos.iter().enumerate() {
        // La descripción de una imagen no es texto del libro.
        if contenido.tipo.es_recorte() {
            continue;
        }
        let letras: Vec<char> = contenido.texto().chars().map(plegar).collect();
        let mut i = 0;
        while i + buscado.len() <= letras.len() {
            let fin = i + buscado.len();
            let pegada =
                |lado: Option<&char>| lado.is_some_and(|c| c.is_alphanumeric() && !es_elevada(*c));
            let completa =
                !pegada(i.checked_sub(1).and_then(|k| letras.get(k))) && !pegada(letras.get(fin));
            if letras[i..fin] == buscado[..] && (completa || !consulta.palabra_completa) {
                lugares.push(Lugar {
                    parrafo,
                    letras: i..fin,
                });
                i = fin;
            } else {
                i += 1;
            }
        }
    }
    lugares
}

/// Índice de cada palabra que toca el rango, y en qué letra del párrafo empieza.
fn tocadas(
    parrafo: &ParrafoRevisado,
    rango: &Range<usize>,
) -> impl Iterator<Item = (usize, usize)> {
    let mut inicio = 0;
    parrafo
        .palabras
        .iter()
        .enumerate()
        .map(move |(i, palabra)| {
            let desde = inicio;
            inicio += palabra.texto.chars().count() + 1;
            (i, desde, inicio - 1)
        })
        .filter(move |(_, desde, hasta)| *desde < rango.end && rango.start < *hasta)
        .map(|(i, desde, _)| (i, desde))
}

/// «Cuadermo» se cambia por «Cuaderno», y «CUADERMO» por «CUADERNO».
pub fn con_las_mayusculas_de(modelo: &str, texto: &str) -> String {
    let letras: Vec<char> = modelo.chars().filter(|c| c.is_alphabetic()).collect();
    match letras.as_slice() {
        [_, _, ..] if letras.iter().all(|c| c.is_uppercase()) => texto.to_uppercase(),
        [primera, ..] if primera.is_uppercase() => {
            let mut resto = texto.chars();
            resto
                .next()
                .map(|c| c.to_uppercase().chain(resto).collect())
                .unwrap_or_default()
        }
        _ => texto.to_string(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::revision::pruebas::revisado;

    fn consulta(buscar: &str, reemplazar: &str) -> Consulta {
        Consulta {
            buscar: buscar.into(),
            reemplazar: reemplazar.into(),
            distinguir_mayusculas: false,
            palabra_completa: false,
        }
    }

    fn aplicar(parrafos: &[ParrafoRevisado], c: &Consulta, elegidas: &[usize]) -> Vec<String> {
        let nuevos: BTreeMap<_, _> = reemplazar(parrafos, c, elegidas).into_iter().collect();
        parrafos
            .iter()
            .map(|p| {
                let textos: Vec<&str> = p
                    .palabras
                    .iter()
                    .map(|p| nuevos.get(&p.id).unwrap_or(&p.texto).as_str())
                    .filter(|t| !t.is_empty())
                    .collect();
                textos.join(" ")
            })
            .collect()
    }

    #[test]
    fn encuentra_sin_distinguir_mayusculas_y_muestra_el_contexto() {
        let libro = revisado(&["El cuadermo azul.", "Cuadermo rojo."]);
        let encontradas = buscar(&libro, &consulta("cuadermo", "cuaderno"));
        assert_eq!(encontradas.len(), 2);
        assert_eq!(encontradas[0].antes, "El ");
        assert_eq!(encontradas[0].despues, " azul.");
        assert_eq!(encontradas[1].reemplazo, "Cuaderno");
    }

    #[test]
    fn reemplaza_solo_las_elegidas() {
        let libro = revisado(&["uno dos uno.", "uno"]);
        let c = consulta("uno", "tres");
        assert_eq!(aplicar(&libro, &c, &[1]), ["uno dos tres.", "uno"]);
        assert_eq!(aplicar(&libro, &c, &[0, 1, 2]), ["tres dos tres.", "tres"]);
    }

    #[test]
    fn reemplaza_entre_varias_palabras() {
        let libro = revisado(&["(a veces) sí, a veces no"]);
        let c = consulta("a veces", "nunca");
        assert_eq!(aplicar(&libro, &c, &[0, 1]), ["(nunca) sí, nunca no"]);
    }

    #[test]
    fn dos_cambios_en_la_misma_palabra() {
        let libro = revisado(&["banana"]);
        assert_eq!(aplicar(&libro, &consulta("an", "en"), &[0, 1]), ["benena"]);
    }

    #[test]
    fn dos_coincidencias_seguidas_que_comparten_palabra() {
        let libro = revisado(&["ab ab ab"]);
        assert_eq!(aplicar(&libro, &consulta("b a", "-"), &[0, 1]), ["a--b"]);
    }

    #[test]
    fn palabra_completa_no_encuentra_pedazos() {
        let libro = revisado(&["mar amar mar, mares"]);
        let mut c = consulta("mar", "río");
        c.palabra_completa = true;
        assert_eq!(buscar(&libro, &c).len(), 2);
    }

    #[test]
    fn respeta_las_mayusculas() {
        assert_eq!(con_las_mayusculas_de("CASA", "mesa"), "MESA");
        assert_eq!(con_las_mayusculas_de("Casa", "mesa"), "Mesa");
        assert_eq!(con_las_mayusculas_de("A", "de"), "De");
        assert_eq!(con_las_mayusculas_de("casa", "Mesa"), "Mesa");
    }
}
