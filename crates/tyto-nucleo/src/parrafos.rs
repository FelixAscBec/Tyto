//! Junta los renglones en párrafos, también de una página a la siguiente.

use serde::{Deserialize, Serialize};

use crate::disposicion::{Bloque, Tipo, empieza_con_llamada, es_cifra, mediana};
use crate::dudas::{Diccionario, sin_puntuacion};
use crate::ocr::{Caja, Letra, Palabra, Renglon};

/// Número de una palabra, el mismo mientras el libro exista: página y lugar dentro de ella.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdPalabra(u64);

/// Las imágenes y las tablas también tienen número, a partir de este, para poder quitarlas o
/// describirlas como si fueran una palabra. Ninguna página llega a tantas palabras.
pub const PRIMER_RECORTE: usize = 90_000;

/// Las palabras que agrega quien revisa van a partir de este, en la página donde se escribieron.
const PRIMERA_AGREGADA: usize = 95_000;
const PALABRAS_POR_PAGINA: usize = 100_000;

impl IdPalabra {
    fn nuevo(pagina: usize, orden: usize) -> Self {
        // Cabe en los números de JavaScript, que son exactos hasta 2^53.
        Self((pagina * PALABRAS_POR_PAGINA + orden) as u64)
    }

    /// `None` si en esa página ya no caben más.
    pub fn agregada(pagina: usize, orden: usize) -> Option<Self> {
        let orden = PRIMERA_AGREGADA + orden;
        (orden < PALABRAS_POR_PAGINA).then(|| Self::nuevo(pagina, orden))
    }

    /// Qué lugar tiene entre las agregadas de su página, si es una de ellas.
    pub fn orden_de_agregada(self) -> Option<usize> {
        (self.0 as usize % PALABRAS_POR_PAGINA).checked_sub(PRIMERA_AGREGADA)
    }

    pub fn pagina(self) -> usize {
        self.0 as usize / PALABRAS_POR_PAGINA
    }

    pub fn numero(self) -> u64 {
        self.0
    }

    pub fn de_numero(numero: u64) -> Self {
        Self(numero)
    }
}

/// Una palabra del libro. Si venía cortada con guion, tiene un lugar por cada pedazo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PalabraDelLibro {
    pub id: IdPalabra,
    pub texto: String,
    pub letras: Vec<Letra>,
    pub lugares: Vec<Lugar>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Lugar {
    pub pagina: usize,
    pub caja: Caja,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Parrafo {
    pub tipo: Tipo,
    pub palabras: Vec<PalabraDelLibro>,
    /// Dónde empieza. En una imagen o una tabla, es el recorte que hay que mostrar.
    pub lugar: Lugar,
    /// Su último renglón llega hasta la orilla derecha, así que puede seguir en otra página.
    renglon_lleno: bool,
}

impl Parrafo {
    pub fn texto(&self) -> String {
        let palabras: Vec<&str> = self.palabras.iter().map(|p| p.texto.as_str()).collect();
        palabras.join(" ")
    }

    /// `orden` es el lugar de la primera palabra dentro de la página.
    fn agregar(
        &mut self,
        renglones: &[Renglon],
        pagina: usize,
        mut orden: usize,
        diccionario: &Diccionario,
    ) {
        for renglon in renglones {
            for (i, palabra) in renglon.palabras.iter().enumerate() {
                let nueva = PalabraDelLibro::nueva(palabra, pagina, orden);
                orden += 1;
                match self.palabras.last_mut() {
                    Some(anterior) if i == 0 && anterior.va_cortada(&nueva) => {
                        anterior.pegar(nueva, diccionario)
                    }
                    _ => self.palabras.push(nueva),
                }
            }
        }
    }

    fn termina_frase(&self) -> bool {
        self.palabras.last().is_none_or(|p| termina_frase(&p.texto))
    }

    /// El recorte de una imagen o una tabla: una sola palabra sin texto.
    fn recorte(bloque: &Bloque, pagina: usize, orden: usize) -> Self {
        let lugar = Lugar {
            pagina,
            caja: bloque.caja,
        };
        Self {
            tipo: bloque.tipo,
            palabras: vec![PalabraDelLibro {
                id: IdPalabra::nuevo(pagina, orden),
                texto: String::new(),
                letras: Vec::new(),
                lugares: vec![lugar],
            }],
            lugar,
            renglon_lleno: false,
        }
    }

    /// Si `siguiente`, el primer bloque de otra página, es la continuación de este párrafo.
    pub fn sigue_en(&self, siguiente: &Bloque, el_libro_usa_sangria: bool) -> bool {
        let Some(primera) = siguiente.renglones.first().map(Renglon::texto) else {
            return false;
        };
        if self.tipo != siguiente.tipo || !matches!(self.tipo, Tipo::Texto | Tipo::Nota) {
            return false;
        }
        if self.tipo == Tipo::Nota {
            return !empieza_con_llamada(&primera);
        }
        if !self.termina_frase() {
            return !empieza_dialogo(&primera);
        }
        // Terminó justo en un punto: la sangría dice si lo que sigue es otro párrafo.
        self.renglon_lleno
            && el_libro_usa_sangria
            && siguiente.renglones.len() > 1
            && !tiene_sangria(&siguiente.renglones, 0)
            && !empieza_dialogo(&primera)
    }

    /// El modelo a veces parte un párrafo en dos zonas de la misma página.
    pub fn sigue_en_la_misma_pagina(&self, siguiente: &Bloque) -> bool {
        self.tipo == siguiente.tipo
            && self.tipo == Tipo::Texto
            && !self.termina_frase()
            && siguiente
                .renglones
                .first()
                .map(Renglon::texto)
                .is_some_and(|t| t.starts_with(char::is_lowercase) && !es_inciso(&t))
    }

    /// Página donde termina.
    pub fn ultima_pagina(&self) -> usize {
        self.palabras
            .last()
            .and_then(|p| p.lugares.last())
            .map_or(self.lugar.pagina, |l| l.pagina)
    }

    pub fn continuar(&mut self, trozo: Parrafo, diccionario: &Diccionario) {
        self.renglon_lleno = trozo.renglon_lleno;
        let mut nuevas = trozo.palabras.into_iter();
        if let (Some(anterior), Some(primera)) = (self.palabras.last_mut(), nuevas.next()) {
            if anterior.va_cortada(&primera) {
                anterior.pegar(primera, diccionario);
            } else {
                self.palabras.push(primera);
            }
        }
        self.palabras.extend(nuevas);
    }
}

impl PalabraDelLibro {
    fn nueva(palabra: &Palabra, pagina: usize, orden: usize) -> Self {
        Self {
            id: IdPalabra::nuevo(pagina, orden),
            texto: unificar_cifras(&palabra.texto()),
            letras: palabra.letras.clone(),
            lugares: vec![Lugar {
                pagina,
                caja: palabra.caja,
            }],
        }
    }

    fn va_cortada(&self, siguiente: &PalabraDelLibro) -> bool {
        self.texto
            .strip_suffix('-')
            .is_some_and(|inicio| inicio.ends_with(char::is_alphabetic))
            && siguiente.texto.starts_with(char::is_lowercase)
    }

    fn pegar(&mut self, resto: PalabraDelLibro, diccionario: &Diccionario) {
        let inicio = self.texto.trim_end_matches('-');
        let junta = format!("{inicio}{}", resto.texto);
        // «franco-» y «prusiano» conservan el guion: son dos palabras y juntas no existen.
        let compuesta = sin_puntuacion(inicio).chars().count() > 3
            && !diccionario.reconoce(&junta)
            && diccionario.reconoce(inicio)
            && diccionario.reconoce(&resto.texto);
        if compuesta {
            self.texto.push_str(&resto.texto);
        } else {
            self.texto = junta;
            self.letras.pop();
        }
        self.letras.extend(resto.letras);
        self.lugares.extend(resto.lugares);
    }
}

/// Arma los párrafos de un bloque. El modelo a veces junta varios en una sola zona.
///
/// `orden` es el lugar en la página de la primera palabra del bloque. En un recorte, cuenta desde
/// [`PRIMER_RECORTE`].
pub fn armar(
    bloque: &Bloque,
    pagina: usize,
    orden: usize,
    diccionario: &Diccionario,
) -> Vec<Parrafo> {
    let nuevo = |desde: usize, hasta: usize| {
        let renglones = &bloque.renglones[desde..hasta];
        let orden = orden + contar_palabras(&bloque.renglones[..desde]);
        let caja = renglones
            .iter()
            .map(Renglon::caja)
            .reduce(|a, b| a.unir(&b))
            .unwrap_or(bloque.caja);
        let mut parrafo = Parrafo {
            tipo: bloque.tipo,
            palabras: Vec::new(),
            lugar: Lugar { pagina, caja },
            renglon_lleno: renglones
                .last()
                .is_some_and(|r| !es_corto(&r.caja(), &bloque.renglones)),
        };
        parrafo.agregar(renglones, pagina, orden, diccionario);
        parrafo
    };
    if bloque.tipo.es_recorte() {
        return vec![Parrafo::recorte(bloque, pagina, orden)];
    }
    let mut parrafos = Vec::new();
    let mut desde = 0;
    for i in 1..bloque.renglones.len() {
        if empieza_parrafo(bloque, i) {
            parrafos.push(nuevo(desde, i));
            desde = i;
        }
    }
    parrafos.push(nuevo(desde, bloque.renglones.len()));
    parrafos
}

pub fn contar_palabras(renglones: &[Renglon]) -> usize {
    renglones.iter().map(|r| r.palabras.len()).sum()
}

/// Si el renglón `i` empieza un párrafo nuevo dentro de su bloque.
fn empieza_parrafo(bloque: &Bloque, i: usize) -> bool {
    let anterior = bloque.renglones[i - 1].texto();
    let actual = bloque.renglones[i].texto();
    match bloque.tipo {
        Tipo::Texto => {}
        Tipo::Nota => {
            return empieza_con_llamada(&actual)
                && termina_frase(&anterior)
                && (tiene_sangria(&bloque.renglones, i)
                    || es_corto(&bloque.renglones[i - 1].caja(), &bloque.renglones));
        }
        // Un título de varios renglones es un solo título.
        _ => return false,
    }
    let abre = |c: char| c.is_uppercase() || "—–-«“\"¿¡(".contains(c) || c.is_ascii_digit();
    if !termina_frase(&anterior) || !actual.starts_with(|c| abre(c) || c.is_alphabetic()) {
        return false;
    }
    let mayuscula = actual.starts_with(abre);
    tiene_sangria(&bloque.renglones, i) && (mayuscula || es_inciso(&actual))
        || mayuscula
            && (empieza_dialogo(&actual)
                || es_corto(&bloque.renglones[i - 1].caja(), &bloque.renglones))
}

/// «a) los que anuncian lluvia».
fn es_inciso(texto: &str) -> bool {
    let mut letras = texto.chars();
    letras.next().is_some_and(char::is_alphanumeric) && letras.next() == Some(')')
}

/// Una raya seguida de mayúscula o signo de apertura. «—dijo él» sigue en el mismo párrafo.
fn empieza_dialogo(texto: &str) -> bool {
    let sin_raya = texto.trim_start_matches(['—', '–', '-']);
    sin_raya.len() < texto.len()
        && sin_raya
            .trim_start()
            .starts_with(|c: char| c.is_uppercase() || "¿¡«".contains(c))
}

/// Punto, signo de cierre o dos puntos, aunque después venga una comilla o una llamada de nota.
fn termina_frase(texto: &str) -> bool {
    texto
        .trim_end_matches(|c: char| "»”\"’')]".contains(c) || es_cifra(c) || c == '(')
        .trim_end()
        .ends_with(['.', '!', '?', '…', ':', ';'])
        || texto.trim_end().ends_with(['.', '!', '?', '…', ':', ';'])
}

/// Si el renglón empieza más a la derecha que sus vecinos.
fn tiene_sangria(renglones: &[Renglon], i: usize) -> bool {
    // Solo los vecinos: en una foto inclinada el margen se va corriendo de arriba abajo.
    let cerca = &renglones[i.saturating_sub(3)..(i + 4).min(renglones.len())];
    let margen = cerca.iter().map(|r| r.caja().x0).fold(f32::MAX, f32::min);
    let alto = mediana(cerca.iter().map(Renglon::alto));
    renglones[i].caja().x0 - margen > alto * 0.5
}

/// Si el renglón termina bastante antes que el margen derecho.
fn es_corto(caja: &Caja, renglones: &[Renglon]) -> bool {
    let derecha = renglones.iter().map(|r| r.caja().x1).fold(0.0, f32::max);
    let izquierda = renglones
        .iter()
        .map(|r| r.caja().x0)
        .fold(f32::MAX, f32::min);
    derecha - caja.x1 > (derecha - izquierda) * 0.1
}

/// Bloques de varios renglones, y cuántos de ellos empiezan con sangría.
pub fn contar_sangrias(bloques: &[Bloque]) -> (usize, usize) {
    let largos: Vec<&Bloque> = bloques
        .iter()
        .filter(|b| b.tipo == Tipo::Texto && b.renglones.len() > 1)
        .collect();
    let con_sangria = largos
        .iter()
        .filter(|b| tiene_sangria(&b.renglones, 0))
        .count();
    (largos.len(), con_sangria)
}

/// Valor de una cifra, normal o elevada.
pub fn cifra(c: char) -> Option<u32> {
    let elevada = || "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|e| e == c);
    c.to_digit(10).or_else(|| elevada().map(|v| v as u32))
}

/// El OCR mezcla cifras normales y elevadas en una misma llamada: «(1⁴)» es «(14)».
fn unificar_cifras(texto: &str) -> String {
    let elevada = |c: char| !c.is_ascii_digit() && cifra(c).is_some();
    let hay_normales = texto.contains(|c: char| c.is_ascii_digit());
    if !hay_normales || !texto.contains(elevada) {
        return texto.to_string();
    }
    texto
        .chars()
        .map(|c| cifra(c).and_then(|v| char::from_digit(v, 10)).unwrap_or(c))
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::dudas::pruebas::diccionario;
    use crate::ocr::pruebas::renglon;

    fn bloque(tipo: Tipo, renglones: &[(&str, f32)]) -> Bloque {
        Bloque {
            tipo,
            caja: Caja::que_rodea(&[]),
            renglones: renglones
                .iter()
                .enumerate()
                .map(|(i, (texto, x))| renglon(texto, *x, i as f32 * 30.0))
                .collect(),
        }
    }

    fn textos(bloque: &Bloque) -> Vec<String> {
        armar(bloque, 0, 0, &diccionario())
            .iter()
            .map(Parrafo::texto)
            .collect()
    }

    #[test]
    fn une_renglones_y_palabras_cortadas() {
        let b = bloque(
            Tipo::Texto,
            &[("  Subió a la mon-", 0.0), ("taña y no volvió.", 0.0)],
        );
        assert_eq!(textos(&b), ["Subió a la montaña y no volvió."]);
        let palabras = &armar(&b, 0, 0, &diccionario())[0].palabras;
        assert_eq!(palabras[3].lugares.len(), 2);
        assert_eq!(palabras[3].letras.len(), 7);
    }

    #[test]
    fn conserva_el_guion_de_las_palabras_compuestas() {
        let b = bloque(Tipo::Texto, &[("la montaña-", 0.0), ("dijo", 0.0)]);
        assert_eq!(textos(&b), ["la montaña-dijo"]);
    }

    #[test]
    fn separa_por_sangria_y_por_renglon_corto() {
        let b = bloque(
            Tipo::Texto,
            &[
                ("Uno dos tres cuatro cinco seis.", 0.0),
                ("Siete ocho nueve diez on", 30.0),
                ("ce doce.", 0.0),
                ("Trece catorce quince dieciséis.", 0.0),
            ],
        );
        assert_eq!(
            textos(&b),
            [
                "Uno dos tres cuatro cinco seis.",
                "Siete ocho nueve diez on ce doce.",
                "Trece catorce quince dieciséis."
            ]
        );
    }

    #[test]
    fn un_punto_en_la_orilla_no_corta_el_parrafo() {
        let b = bloque(
            Tipo::Texto,
            &[
                ("Uno dos tres cuatro cinco.", 0.0),
                ("Seis siete ocho nueve die.", 0.0),
            ],
        );
        assert_eq!(textos(&b).len(), 1);
    }

    #[test]
    fn cada_dialogo_es_un_parrafo_pero_el_inciso_no() {
        let b = bloque(
            Tipo::Texto,
            &[
                ("—¿Cuál de todos funciona?", 0.0),
                ("—preguntó la niña al oído.", 0.0),
                ("—Todos —contestó el viejo.", 0.0),
            ],
        );
        assert_eq!(
            textos(&b),
            [
                "—¿Cuál de todos funciona? —preguntó la niña al oído.",
                "—Todos —contestó el viejo."
            ]
        );
    }

    #[test]
    fn sigue_en_la_otra_pagina() {
        let d = diccionario();
        let mut parrafo =
            armar(&bloque(Tipo::Texto, &[("Subió a la mon-", 0.0)]), 0, 0, &d).remove(0);
        let siguiente = bloque(Tipo::Texto, &[("taña azul.", 0.0)]);
        assert!(parrafo.sigue_en(&siguiente, true));
        parrafo.continuar(armar(&siguiente, 1, 0, &d).remove(0), &d);
        assert_eq!(parrafo.texto(), "Subió a la montaña azul.");
        assert_eq!(parrafo.palabras[3].lugares[1].pagina, 1);
    }

    #[test]
    fn la_sangria_decide_cuando_la_pagina_termina_en_punto() {
        let d = diccionario();
        let parrafo = armar(&bloque(Tipo::Texto, &[("Terminó aquí.", 0.0)]), 0, 0, &d).remove(0);
        let sin = bloque(Tipo::Texto, &[("Otra frase", 0.0), ("más larga.", 0.0)]);
        let con = bloque(Tipo::Texto, &[("Otra frase", 30.0), ("más larga.", 0.0)]);
        assert!(parrafo.sigue_en(&sin, true));
        assert!(!parrafo.sigue_en(&con, true));
        assert!(!parrafo.sigue_en(&sin, false));
    }

    #[test]
    fn una_nota_sigue_si_no_trae_llamada() {
        let d = diccionario();
        let nota = armar(&bloque(Tipo::Nota, &[("(18) Pluto: dios.", 0.0)]), 0, 0, &d).remove(0);
        assert!(nota.sigue_en(&bloque(Tipo::Nota, &[("tribución", 0.0)]), true));
        assert!(!nota.sigue_en(&bloque(Tipo::Nota, &[("(19) Otra", 0.0)]), true));
    }

    #[test]
    fn unifica_las_cifras_de_las_llamadas() {
        assert_eq!(unificar_cifras("(1⁴)."), "(14).");
        assert_eq!(unificar_cifras("humor.⁵"), "humor.⁵");
        assert_eq!(unificar_cifras("1884"), "1884");
    }

    #[test]
    fn reconoce_el_fin_de_una_frase() {
        for si in ["fin.", "¿no?»", "las Musas (14).", "humor.1", "dijo:"] {
            assert!(termina_frase(si), "{si}");
        }
        for no in ["los", "mon-", "Musas (14)", "coma,"] {
            assert!(!termina_frase(no), "{no}");
        }
    }
}
