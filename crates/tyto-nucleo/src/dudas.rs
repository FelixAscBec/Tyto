//! Decide qué palabras se resaltan: amarillo por letra dudosa, rojo por no estar en el diccionario.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result, anyhow};
use spellbook::Dictionary;

use crate::llamadas::es_elevada;
use crate::ocr::{Palabra, Renglon};

/// Umbrales elegidos en la fase 0. Ver `README.md`.
///
/// Se resalta la palabra si alguna letra tiene menos confianza que esta.
pub const LETRA_DUDOSA: f32 = 0.95;
/// También si el modelo casi escribe una letra más.
pub const LETRA_OMITIDA: f32 = 0.1;
/// Una palabra desconocida que se repite y se lee así de segura suele ser un nombre propio.
pub const SEGURA: f32 = 0.98;

pub struct Diccionario {
    palabras: Dictionary,
    /// Las que ya se buscaron. El libro se revisa entero con cada cambio, y casi todo se repite.
    buscadas: Mutex<HashMap<String, bool>>,
}

impl Diccionario {
    fn nuevo(palabras: Dictionary) -> Self {
        Self {
            palabras,
            buscadas: Mutex::default(),
        }
    }

    pub fn abrir(carpeta: &Path) -> Result<Self> {
        let leer = |nombre: &str| {
            let ruta = carpeta.join(nombre);
            std::fs::read_to_string(&ruta).with_context(|| format!("falta {}", ruta.display()))
        };
        let diccionario = Dictionary::new(&leer("index.aff")?, &leer("index.dic")?)
            .map_err(|e| anyhow!("diccionario dañado: {e}"))?;
        Ok(Self::nuevo(diccionario))
    }

    /// Lo que no tiene letras, como un número o una raya, no es asunto del diccionario.
    pub fn reconoce(&self, palabra: &str) -> bool {
        let limpia = sin_puntuacion(palabra);
        if !limpia.chars().any(char::is_alphabetic) {
            return true;
        }
        // «dijo—respondió» y «rojo-azul» son dos palabras cada una.
        limpia
            .split(|c: char| !c.is_alphanumeric())
            .filter(|parte| !parte.is_empty())
            .all(|parte| es_romano(parte) || self.esta(parte))
    }

    fn esta(&self, palabra: &str) -> bool {
        let mut buscadas = self.buscadas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(esta) = buscadas.get(palabra) {
            return *esta;
        }
        let esta = self.palabras.check(palabra);
        buscadas.insert(palabra.to_string(), esta);
        esta
    }

    /// Palabras del diccionario que se le parecen. Puede tardar decenas de milisegundos.
    pub fn parecidas(&self, palabra: &str) -> Vec<String> {
        let mut parecidas = Vec::new();
        self.palabras.suggest(palabra, &mut parecidas);
        parecidas
    }
}

/// «III» y «XIV» no están en el diccionario, pero son números. «MIL» parece uno y no lo es.
fn es_romano(palabra: &str) -> bool {
    const CIFRAS: [(&str, usize); 13] = [
        ("M", 1000),
        ("CM", 900),
        ("D", 500),
        ("CD", 400),
        ("C", 100),
        ("XC", 90),
        ("L", 50),
        ("XL", 40),
        ("X", 10),
        ("IX", 9),
        ("V", 5),
        ("IV", 4),
        ("I", 1),
    ];
    // En un número bien escrito las cifras van de mayor a menor, y cada una las veces justas.
    let mut resto = palabra;
    for (cifra, valor) in CIFRAS {
        let veces = match valor.to_string().starts_with('1') {
            true => 3,
            false => 1,
        };
        for _ in 0..veces {
            resto = resto.strip_prefix(cifra).unwrap_or(resto);
        }
    }
    !palabra.is_empty() && resto.is_empty()
}

/// Quita comillas, rayas y puntos de las orillas, y la llamada de una nota: «musas¹⁴,» es «musas».
pub fn sin_puntuacion(palabra: &str) -> &str {
    palabra.trim_matches(|c: char| !c.is_alphanumeric() || es_elevada(c))
}

/// Palabras de la página en orden, con la forma que hay que buscar en el diccionario.
///
/// Una palabra cortada con guion al final del renglón se busca completa.
pub fn formas_completas(renglones: &[Renglon]) -> Vec<(&Palabra, String)> {
    let mut formas: Vec<(&Palabra, String)> = Vec::new();
    for renglon in renglones {
        for (i, palabra) in renglon.palabras.iter().enumerate() {
            let texto = palabra.texto();
            if i == 0
                && let Some((_, anterior)) = formas.last_mut()
                && let Some(inicio) = anterior.strip_suffix('-')
                && inicio.ends_with(char::is_alphabetic)
                && texto.starts_with(char::is_lowercase)
            {
                let completa = format!("{inicio}{texto}");
                *anterior = completa.clone();
                formas.push((palabra, completa));
                continue;
            }
            formas.push((palabra, texto));
        }
    }
    formas
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    fn renglon(texto: &str) -> Renglon {
        crate::ocr::pruebas::renglon(texto, 0.0, 0.0)
    }

    pub(crate) fn diccionario() -> Diccionario {
        let aff = "SET UTF-8\n";
        let dic = "4\nmontaña\ndijo\npasa\nrespondió\n";
        Diccionario::nuevo(Dictionary::new(aff, dic).unwrap())
    }

    #[test]
    fn une_la_palabra_cortada_con_guion() {
        let renglones = [renglon("la mon-"), renglon("taña azul")];
        let formas: Vec<String> = formas_completas(&renglones)
            .into_iter()
            .map(|(_, f)| f)
            .collect();
        assert_eq!(formas, ["la", "montaña", "montaña", "azul"]);
    }

    #[test]
    fn no_une_un_guion_seguido_de_mayuscula() {
        let renglones = [renglon("Castilla-"), renglon("León")];
        let formas: Vec<String> = formas_completas(&renglones)
            .into_iter()
            .map(|(_, f)| f)
            .collect();
        assert_eq!(formas, ["Castilla-", "León"]);
    }

    #[test]
    fn ignora_la_puntuacion_pegada_y_los_numeros() {
        let d = diccionario();
        assert!(d.reconoce("—Pasa,"));
        assert!(d.reconoce("dijo—respondió"));
        assert!(d.reconoce("1984."));
        assert!(d.reconoce("—"));
        assert!(!d.reconoce("montana"));
    }

    #[test]
    fn los_numeros_romanos_son_numeros() {
        let d = diccionario();
        for si in ["III", "XIV.", "MCMLVII", "(II)"] {
            assert!(d.reconoce(si), "{si}");
        }
        for no in ["IIII", "VV", "iii", "MIL"] {
            assert!(!d.reconoce(no), "{no}");
        }
    }
}
