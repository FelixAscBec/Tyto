//! Qué pudo decir una palabra dudosa.

use crate::dudas::{Diccionario, sin_puntuacion};
use crate::parrafos::PalabraDelLibro;

const MAXIMO: usize = 4;

/// De la más probable a la menos. Primero lo que el propio OCR estuvo cerca de leer, porque salió
/// de la foto; después, palabras parecidas del diccionario.
pub fn sugerir(palabra: &PalabraDelLibro, actual: &str, diccionario: &Diccionario) -> Vec<String> {
    let mut sugerencias: Vec<String> = Vec::new();
    let mut agregar = |texto: String| {
        if texto != actual && !sugerencias.contains(&texto) && sugerencias.len() < MAXIMO {
            sugerencias.push(texto);
        }
    };
    // Las letras del OCR ya no sirven si la palabra se corrigió a mano.
    if actual == palabra.texto {
        for texto in casi_leidas(palabra) {
            if diccionario.reconoce(&texto) {
                agregar(texto);
            }
        }
    }
    let centro = sin_puntuacion(actual);
    if !centro.is_empty() && !diccionario.reconoce(centro) {
        for parecida in diccionario.parecidas(centro) {
            agregar(actual.replacen(centro, &parecida, 1));
        }
    }
    sugerencias
}

/// Cambia una letra por su segunda opción, o agrega una que el modelo casi escribe.
fn casi_leidas(palabra: &PalabraDelLibro) -> Vec<String> {
    let letras: Vec<char> = palabra.texto.chars().collect();
    let mut variantes: Vec<(f32, String)> = Vec::new();
    for (i, letra) in palabra.letras.iter().enumerate().take(letras.len()) {
        if let Some((otra, p)) = letra.alternativa {
            let mut nueva = letras.clone();
            nueva[i] = otra;
            variantes.push((p, nueva.into_iter().collect()));
        }
        if let Some((omitida, p)) = letra.omitida_antes {
            let mut nueva = letras.clone();
            nueva.insert(i, omitida);
            variantes.push((p, nueva.into_iter().collect()));
        }
    }
    variantes.sort_by(|a, b| b.0.total_cmp(&a.0));
    variantes.into_iter().map(|(_, texto)| texto).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::disposicion::{Bloque, Tipo};
    use crate::dudas::pruebas::diccionario;
    use crate::ocr::pruebas::renglon;
    use crate::parrafos::armar;

    fn palabra(texto: &str) -> PalabraDelLibro {
        let renglon = renglon(texto, 0.0, 0.0);
        let bloque = Bloque {
            tipo: Tipo::Texto,
            caja: renglon.caja(),
            renglones: vec![renglon],
        };
        armar(&bloque, 0, 0, &diccionario())[0].palabras.remove(0)
    }

    #[test]
    fn prefiere_lo_que_el_ocr_casi_leyo() {
        let mut p = palabra("montana,");
        p.letras[5].alternativa = Some(('ñ', 0.4));
        let sugerencias = sugerir(&p, "montana,", &diccionario());
        assert_eq!(sugerencias[0], "montaña,");
    }

    #[test]
    fn completa_la_letra_que_falta() {
        let mut p = palabra("diju");
        p.letras[3].alternativa = Some(('o', 0.2));
        assert_eq!(sugerir(&p, "diju", &diccionario())[0], "dijo");
        let mut p = palabra("dio");
        p.letras[2].omitida_antes = Some(('j', 0.3));
        assert_eq!(sugerir(&p, "dio", &diccionario())[0], "dijo");
    }

    #[test]
    fn no_sugiere_nada_para_una_palabra_correcta() {
        assert!(sugerir(&palabra("dijo"), "dijo", &diccionario()).is_empty());
    }
}
