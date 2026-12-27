//! Propone los signos que el OCR confunde: no conoce `¡` y a veces lee la raya como un guion.
//!
//! Solo propone. Quien revisa decide, porque el libro pudo imprimirse así.

use serde::{Deserialize, Serialize};

use crate::llamadas::es_elevada;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signo {
    Exclamacion,
    Raya,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Propuesta {
    pub signo: Signo,
    pub texto: String,
}

/// Una propuesta, o ninguna, por cada palabra del párrafo.
pub fn proponer(palabras: &[&str]) -> Vec<Option<Propuesta>> {
    let mut propuestas = proponer_rayas(palabras);
    for (i, texto) in proponer_exclamaciones(palabras, &propuestas) {
        propuestas[i] = Some(Propuesta {
            signo: Signo::Exclamacion,
            texto,
        });
    }
    propuestas
}

fn es_guion(c: char) -> bool {
    matches!(c, '-' | '–')
}

fn proponer_rayas(palabras: &[&str]) -> Vec<Option<Propuesta>> {
    // Una raya que abre un inciso: «dijo —en voz baja— que no».
    let mut abierta = false;
    palabras
        .iter()
        .enumerate()
        .map(|(i, palabra)| {
            let letras: Vec<char> = palabra.chars().collect();
            let mut nueva = String::new();
            for (j, &c) in letras.iter().enumerate() {
                let antes = j.checked_sub(1).map(|k| letras[k]);
                let despues = letras.get(j + 1).copied();
                let abre = despues.is_some_and(|d| d.is_alphabetic() || "¿¡«“\"".contains(d));
                let tras_un_cierre = antes.is_some_and(|a| "?!.…»”".contains(a));
                let cierra = antes.is_some_and(|a| a.is_alphanumeric() || "?!.…»”".contains(a))
                    && match despues {
                        None => abierta,
                        Some(d) => ".,;:".contains(d),
                    };
                match c {
                    // «funciona?—preguntó» perdió el espacio.
                    _ if (es_guion(c) || c == '—') && tras_un_cierre && abre => {
                        nueva.push_str(" —");
                    }
                    _ if es_guion(c) && (j == 0 && abre || cierra) => nueva.push('—'),
                    _ => nueva.push(c),
                }
            }
            let empieza = palabra.starts_with(|c| es_guion(c) || c == '—');
            let termina = palabra
                .trim_end_matches(['.', ',', ';', ':'])
                .ends_with(|c| es_guion(c) || c == '—');
            abierta = (abierta || empieza && i > 0) && !(termina && palabra.len() > 1);
            (nueva != *palabra).then_some(Propuesta {
                signo: Signo::Raya,
                texto: nueva,
            })
        })
        .collect()
}

/// Dónde falta un `¡`: en la «i» que lo reemplazó, o al empezar la frase.
fn proponer_exclamaciones(palabras: &[&str], rayas: &[Option<Propuesta>]) -> Vec<(usize, String)> {
    let texto = |i: usize| rayas[i].as_ref().map_or(palabras[i], |p| p.texto.as_str());
    let mut encontradas = Vec::new();
    let mut inicio = 0;
    let mut abierta = false;
    for (i, palabra) in palabras.iter().enumerate() {
        abierta |= palabra.contains(['¡', '¿']);
        if palabra.contains('!') && !abierta {
            let confundida = (inicio..=i).find_map(|j| Some((j, abrir_en_la_i(texto(j))?)));
            encontradas
                .push(confundida.unwrap_or_else(|| (inicio, abrir_al_principio(texto(inicio)))));
        }
        let fin = palabra.trim_end_matches(|c| "»”\")—-".contains(c) || es_elevada(c));
        if palabra.contains('!') || fin.ends_with(['.', '?', '…', ':']) {
            inicio = i + 1;
            abierta = false;
        }
    }
    encontradas.dedup_by_key(|(i, _)| *i);
    encontradas
}

/// «iMamá» y «—iQué»: una i minúscula seguida de mayúscula no existe en español.
fn abrir_en_la_i(palabra: &str) -> Option<String> {
    let (lugar, _) = palabra.char_indices().find(|(_, c)| c.is_alphabetic())?;
    let resto = palabra[lugar..].strip_prefix(['i', 'l'])?;
    resto
        .starts_with(char::is_uppercase)
        .then(|| format!("{}¡{resto}", &palabra[..lugar]))
}

fn abrir_al_principio(palabra: &str) -> String {
    let resto = palabra.trim_start_matches(['—', '–', '-', '«', '“', '"', '(']);
    let abre = &palabra[..palabra.len() - resto.len()];
    format!("{abre}¡{resto}")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn corregir(texto: &str) -> String {
        let palabras: Vec<&str> = texto.split(' ').collect();
        let corregidas: Vec<String> = proponer(&palabras)
            .into_iter()
            .zip(&palabras)
            .map(|(p, original)| p.map_or(original.to_string(), |p| p.texto))
            .collect();
        corregidas.join(" ")
    }

    #[test]
    fn abre_la_exclamacion() {
        assert_eq!(
            corregir("—Qué optimista! —exclamó Ibáñez—. ¿Y no?"),
            "—¡Qué optimista! —exclamó Ibáñez—. ¿Y no?"
        );
        assert_eq!(corregir("Se fue. Oh, prodigio!"), "Se fue. ¡Oh, prodigio!");
        assert_eq!(corregir("gritó: Socorro!"), "gritó: ¡Socorro!");
    }

    #[test]
    fn reconoce_la_i_que_era_una_exclamacion() {
        assert_eq!(
            corregir("—iMamá! —gritó—. iMamá, ven pronto!"),
            "—¡Mamá! —gritó—. ¡Mamá, ven pronto!"
        );
    }

    #[test]
    fn cambia_guiones_por_rayas() {
        assert_eq!(
            corregir("-Tres gotas -dijo-, y ni una más."),
            "—Tres gotas —dijo—, y ni una más."
        );
        assert_eq!(
            corregir("«Quien mira -escribió una vez- no necesita"),
            "«Quien mira —escribió una vez— no necesita"
        );
    }

    #[test]
    fn separa_lo_que_quedo_pegado() {
        assert_eq!(
            corregir("—¿Cuál funciona?—preguntó la niña."),
            "—¿Cuál funciona? —preguntó la niña."
        );
        assert_eq!(corregir("-iMamá!-gritó-. Nadie"), "—¡Mamá! —gritó—. Nadie");
    }

    #[test]
    fn deja_en_paz_lo_que_esta_bien() {
        for bien in [
            "—¡Mamá! —gritó—. ¡Mamá, ven pronto!",
            "págs. 201-214 del rojo-azul",
            "el franco- prusiano",
            "¿Qué dices!",
            "la mon-",
            "hace -5 grados",
        ] {
            assert_eq!(corregir(bien), bien);
        }
    }
}
