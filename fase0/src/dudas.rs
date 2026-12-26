//! Decide qué palabras se resaltan: amarillo por letra dudosa, rojo por no estar en el diccionario.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use spellbook::Dictionary;

use crate::ocr::{Palabra, Renglon};

/// Umbrales elegidos en la fase 0. Ver `README.md`.
///
/// Se resalta la palabra si alguna letra tiene menos confianza que esta.
pub const LETRA_DUDOSA: f32 = 0.95;
/// También si el modelo casi escribe una letra más.
pub const LETRA_OMITIDA: f32 = 0.1;
/// Una palabra desconocida que se repite y se lee así de segura suele ser un nombre propio.
pub const SEGURA: f32 = 0.98;

pub struct Diccionario(Dictionary);

impl Diccionario {
    pub fn abrir(carpeta: &Path) -> Result<Self> {
        let leer = |nombre: &str| {
            let ruta = carpeta.join(nombre);
            std::fs::read_to_string(&ruta).with_context(|| format!("falta {}", ruta.display()))
        };
        let diccionario = Dictionary::new(&leer("index.aff")?, &leer("index.dic")?)
            .map_err(|e| anyhow!("diccionario dañado: {e}"))?;
        Ok(Self(diccionario))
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
            .all(|parte| self.0.check(parte))
    }
}

/// Quita comillas, rayas y puntos de las orillas.
pub fn sin_puntuacion(palabra: &str) -> &str {
    palabra.trim_matches(|c: char| !c.is_alphanumeric())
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
mod pruebas {
    use super::*;
    use crate::ocr::Letra;

    fn renglon(texto: &str) -> Renglon {
        Renglon {
            esquinas: [(0.0, 0.0); 4],
            palabras: texto
                .split(' ')
                .map(|p| Palabra {
                    letras: p
                        .chars()
                        .map(|c| Letra {
                            c,
                            confianza: 1.0,
                            alternativa: None,
                            omitida_antes: 0.0,
                            desde: 0.0,
                            hasta: 1.0,
                        })
                        .collect(),
                    omitida_al_final: 0.0,
                })
                .collect(),
        }
    }

    fn diccionario() -> Diccionario {
        let aff = "SET UTF-8\n";
        let dic = "4\nmontaña\ndijo\npasa\nrespondió\n";
        Diccionario(Dictionary::new(aff, dic).unwrap())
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
}
