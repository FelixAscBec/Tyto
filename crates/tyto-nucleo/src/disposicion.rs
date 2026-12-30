//! Reconoce qué es cada zona de la página y reparte en ellas lo que leyó el OCR.

use std::path::Path;

use anyhow::{Result, bail};
use image::RgbImage;
use oar_ocr::predictors::{LayoutDetectionConfig, LayoutDetectionPredictor};
use serde::{Deserialize, Serialize};

use crate::ocr::{Caja, Palabra, Renglon, ordenar, preparar_motor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tipo {
    /// Título de capítulo, el de primer nivel.
    Titulo,
    Subtitulo,
    /// Título de tercer nivel. Tyto no lo reconoce solo: lo elige quien revisa.
    Apartado,
    /// Título de cuarto nivel, que también elige quien revisa.
    Subapartado,
    Texto,
    Nota,
    PieDeFoto,
    Encabezado,
    PieDePagina,
    NumeroDePagina,
    Imagen,
    Tabla,
    Formula,
}

impl Tipo {
    /// Como se guarda en la biblioteca.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Titulo => "titulo",
            Self::Subtitulo => "subtitulo",
            Self::Apartado => "apartado",
            Self::Subapartado => "subapartado",
            Self::Texto => "texto",
            Self::Nota => "nota",
            Self::PieDeFoto => "pie_de_foto",
            Self::Encabezado => "encabezado",
            Self::PieDePagina => "pie_de_pagina",
            Self::NumeroDePagina => "numero_de_pagina",
            Self::Imagen => "imagen",
            Self::Tabla => "tabla",
            Self::Formula => "formula",
        }
    }

    /// Los que puede llevar un párrafo que cambió quien revisa.
    pub fn de_nombre(nombre: &str) -> Option<Self> {
        [
            Self::Titulo,
            Self::Subtitulo,
            Self::Apartado,
            Self::Subapartado,
            Self::Texto,
            Self::Nota,
            Self::PieDeFoto,
            Self::Imagen,
        ]
        .into_iter()
        .find(|tipo| tipo.nombre() == nombre)
    }

    /// Si un párrafo puede pasar a ser esto. Una imagen se agrega, pero un texto no se vuelve una.
    pub fn se_puede_elegir(self) -> bool {
        !self.es_recorte() && !self.es_de_la_pagina()
    }

    /// El nivel de un título, del 1 al 4. `None` si no es un título.
    pub fn nivel(self) -> Option<u8> {
        match self {
            Self::Titulo => Some(1),
            Self::Subtitulo => Some(2),
            Self::Apartado => Some(3),
            Self::Subapartado => Some(4),
            _ => None,
        }
    }

    fn de_la_etiqueta(etiqueta: &str) -> Self {
        match etiqueta {
            "doc_title" => Self::Titulo,
            "paragraph_title" => Self::Subtitulo,
            "figure_title" => Self::PieDeFoto,
            "footnote" | "vision_footnote" => Self::Nota,
            "header" | "header_image" => Self::Encabezado,
            "footer" | "footer_image" => Self::PieDePagina,
            "number" => Self::NumeroDePagina,
            "image" | "chart" | "seal" => Self::Imagen,
            "table" => Self::Tabla,
            "display_formula" | "formula_number" => Self::Formula,
            _ => Self::Texto,
        }
    }

    /// Lo que se repite en cada página y no es parte del texto del libro.
    pub fn es_de_la_pagina(self) -> bool {
        matches!(
            self,
            Self::Encabezado | Self::PieDePagina | Self::NumeroDePagina
        )
    }

    /// Lo que entra al libro como recorte de la foto y no como texto.
    pub fn es_recorte(self) -> bool {
        matches!(self, Self::Imagen | Self::Tabla | Self::Formula)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Zona {
    pub tipo: Tipo,
    pub caja: Caja,
}

/// Una zona con los renglones que le tocaron, en orden de lectura.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bloque {
    pub tipo: Tipo,
    pub caja: Caja,
    pub renglones: Vec<Renglon>,
}

impl Bloque {
    fn texto(&self) -> String {
        let renglones: Vec<String> = self.renglones.iter().map(Renglon::texto).collect();
        renglones.join(" ")
    }
}

pub struct Disposicion(LayoutDetectionPredictor);

impl Disposicion {
    pub fn nueva(modelos: &Path) -> Result<Self> {
        let modelo = modelos.join("pp-doclayoutv4.onnx");
        if !modelo.is_file() {
            bail!("falta el modelo {}", modelo.display());
        }
        preparar_motor()?;
        Ok(Self(
            LayoutDetectionPredictor::builder()
                .model_name("pp-doclayoutv4")
                .with_config(LayoutDetectionConfig::with_pp_doclayoutv4_defaults())
                .build(modelo)?,
        ))
    }

    /// Zonas de la página en orden de lectura.
    pub fn zonas(&self, imagen: &RgbImage) -> Result<Vec<Zona>> {
        let elementos = self.0.predict_refs(&[imagen])?.elements.pop();
        Ok(elementos
            .unwrap_or_default()
            .into_iter()
            // Una fórmula dentro de un renglón ya viene en el texto.
            .filter(|e| e.element_type != "inline_formula")
            .map(|e| Zona {
                tipo: Tipo::de_la_etiqueta(&e.element_type),
                caja: Caja {
                    x0: e.bbox.x_min(),
                    y0: e.bbox.y_min(),
                    x1: e.bbox.x_max(),
                    y1: e.bbox.y_max(),
                },
            })
            .collect())
    }
}

/// Reparte los trozos de renglón en las zonas, sin perder ninguno.
pub fn repartir(trozos: Vec<Renglon>, mut zonas: Vec<Zona>) -> Vec<Bloque> {
    quitar_zonas_que_envuelven(&mut zonas);
    let alto = mediana(trozos.iter().map(Renglon::alto));
    let mut por_zona: Vec<Vec<Renglon>> = vec![Vec::new(); zonas.len()];
    let mut sueltos = Vec::new();
    for trozo in trozos {
        for parte in separar_numero_de_pagina(trozo, &zonas) {
            match zona_de(&parte.caja(), &zonas, alto) {
                Some(i) => por_zona[i].push(parte),
                None => sueltos.push(parte),
            }
        }
    }
    let mut bloques: Vec<Bloque> = zonas
        .into_iter()
        .zip(por_zona)
        // Una zona de texto vacía es una mancha; una imagen no necesita texto.
        .filter(|(zona, renglones)| zona.tipo.es_recorte() || !renglones.is_empty())
        .map(|(zona, renglones)| Bloque {
            tipo: zona.tipo,
            caja: zona.caja,
            renglones: ordenar(renglones),
        })
        .collect();
    for renglon in ordenar(sueltos) {
        let caja = renglon.caja();
        let lugar = bloques
            .iter()
            .position(|b| b.caja.y0 > caja.centro().1 && se_cruzan(&b.caja, &caja))
            .unwrap_or(bloques.len());
        bloques.insert(
            lugar,
            Bloque {
                tipo: Tipo::Texto,
                caja,
                renglones: vec![renglon],
            },
        );
    }
    corregir_tipos(&mut bloques);
    bloques
}

/// A veces el modelo agrega una zona gigante encima de los párrafos que ya encontró.
fn quitar_zonas_que_envuelven(zonas: &mut Vec<Zona>) {
    let copia = zonas.clone();
    zonas.retain(|grande| {
        let dentro = copia
            .iter()
            .filter(|z| {
                z.tipo == Tipo::Texto
                    && z.caja != grande.caja
                    && z.caja.area() < grande.caja.area() * 0.8
                    && cubierta(&z.caja, &grande.caja) > 0.8
            })
            .count();
        grande.tipo != Tipo::Texto || dentro < 2
    });
}

/// Qué parte de `caja` queda dentro de `otra`, de 0 a 1.
fn cubierta(caja: &Caja, otra: &Caja) -> f32 {
    let comun = Caja {
        x0: caja.x0.max(otra.x0),
        y0: caja.y0.max(otra.y0),
        x1: caja.x1.min(otra.x1),
        y1: caja.y1.min(otra.y1),
    };
    comun.area() / caja.area().max(1.0)
}

fn se_cruzan(a: &Caja, b: &Caja) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1
}

fn zona_de(trozo: &Caja, zonas: &[Zona], alto: f32) -> Option<usize> {
    let mejor = zonas
        .iter()
        .enumerate()
        .map(|(i, z)| (i, cubierta(trozo, &z.caja), z.caja.area()))
        .filter(|(_, parte, _)| *parte > 0.3)
        // En un empate gana la zona más pequeña, que es la más precisa.
        .max_by(|a, b| {
            let redondo = |p: f32| (p * 10.0).round() as i32;
            redondo(a.1).cmp(&redondo(b.1)).then(b.2.total_cmp(&a.2))
        });
    if let Some((i, ..)) = mejor {
        return Some(i);
    }
    // Un renglón que asoma fuera de su párrafo sigue siendo de ese párrafo.
    zonas
        .iter()
        .enumerate()
        .filter(|(_, z)| matches!(z.tipo, Tipo::Texto | Tipo::Nota) && se_cruzan(&z.caja, trozo))
        .map(|(i, z)| {
            let y = trozo.centro().1;
            (i, (z.caja.y0 - y).max(y - z.caja.y1))
        })
        .filter(|(_, lejos)| *lejos < alto)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// El número del margen suele quedar pegado al renglón de al lado: «46medad.».
fn separar_numero_de_pagina(trozo: Renglon, zonas: &[Zona]) -> Vec<Renglon> {
    let es_del_numero = |punto: (f32, f32)| {
        zonas
            .iter()
            .any(|z| z.tipo == Tipo::NumeroDePagina && z.caja.contiene(punto))
    };
    // Lo normal es que no haya nada que separar, y así se conserva la inclinación del renglón.
    let toca_un_numero = |palabra: &Palabra| {
        zonas
            .iter()
            .any(|z| z.tipo == Tipo::NumeroDePagina && cubierta(&palabra.caja, &z.caja) > 0.0)
    };
    if !trozo.palabras.iter().any(toca_un_numero) {
        return vec![trozo];
    }
    let mut del_numero = Vec::new();
    let mut del_texto = Vec::new();
    for palabra in trozo.palabras {
        let ancho = palabra.caja.x1 - palabra.caja.x0;
        let (desde, hasta) = match (palabra.letras.first(), palabra.letras.last()) {
            (Some(a), Some(b)) => (a.desde, b.hasta),
            _ => continue,
        };
        // Las letras guardan su lugar dentro del trozo; aquí hace falta dentro de la palabra.
        let x = |t: f32| palabra.caja.x0 + ancho * (t - desde) / (hasta - desde).max(1e-6);
        let y = palabra.caja.centro().1;
        let (numero, texto): (Vec<_>, Vec<_>) = palabra.letras.iter().cloned().partition(|l| {
            l.c.is_ascii_digit() && es_del_numero((x((l.desde + l.hasta) / 2.0), y))
        });
        for (letras, destino) in [(numero, &mut del_numero), (texto, &mut del_texto)] {
            if let (Some(a), Some(b)) = (letras.first(), letras.last()) {
                let caja = Caja {
                    x0: x(a.desde),
                    x1: x(b.hasta),
                    ..palabra.caja
                };
                destino.push(Palabra {
                    letras,
                    caja,
                    omitida_al_final: palabra.omitida_al_final,
                });
            }
        }
    }
    [del_numero, del_texto]
        .into_iter()
        .filter(|palabras| !palabras.is_empty())
        .map(|palabras| {
            let caja = palabras.iter().map(|p| p.caja).reduce(|a, b| a.unir(&b));
            let c = caja.expect("hay al menos una palabra");
            Renglon {
                esquinas: [(c.x0, c.y0), (c.x1, c.y0), (c.x1, c.y1), (c.x0, c.y1)],
                palabras,
            }
        })
        .collect()
}

/// Corrige lo que el modelo confunde más en libros.
fn corregir_tipos(bloques: &mut [Bloque]) {
    let ultimo = bloques.len().saturating_sub(1);
    // Letra de cada renglón de texto visto hasta ahora: las notas siempre van después.
    let mut cuerpo: Vec<f32> = Vec::new();
    let mut en_notas = false;
    for (i, bloque) in bloques.iter_mut().enumerate() {
        let texto = bloque.texto();
        let en_la_orilla = i == 0 || i == ultimo;
        if en_la_orilla && !bloque.tipo.es_recorte() && es_numero_de_pagina(&texto) {
            bloque.tipo = Tipo::NumeroDePagina;
        }
        if bloque.tipo == Tipo::Texto {
            // La letra de las notas es más chica y cada una empieza con su llamada.
            let normal = mediana(cuerpo.iter().copied());
            let chica = ancho_de_letra(&bloque.renglones).is_some_and(|a| a < normal * 0.95);
            let llamada = empieza_con_llamada(&texto);
            if llamada && chica || en_notas && (llamada || chica) {
                bloque.tipo = Tipo::Nota;
            } else {
                let letras = |r| ancho_de_letra(std::slice::from_ref(r));
                cuerpo.extend(bloque.renglones.iter().filter_map(letras));
            }
        }
        en_notas |= bloque.tipo == Tipo::Nota;
    }
}

/// Con menos palabras, «20 Elogio de la locura» es un pie de página con su número.
const PALABRAS_DE_UNA_NOTA: usize = 8;

/// Devuelve a las notas las que se tomaron por otra cosa: las cortas parecen un pie de página, y ahí
/// se perderían.
///
/// Se hace al armar el libro y no al leer la foto, para que sirva también en los que ya se leyeron.
pub(crate) fn rescatar_notas(bloques: &mut [Bloque]) {
    for i in 0..bloques.len() {
        let texto = bloques[i].texto();
        let Some(llamada) = texto.split_whitespace().next() else {
            continue;
        };
        let palabras = texto.split_whitespace().count();
        let empieza = empieza_con_llamada(&texto) || es_llamada_mal_leida(llamada);
        let es_nota = match bloques[i].tipo {
            Tipo::PieDePagina => {
                let normal = llamada.starts_with(|c: char| c.is_ascii_digit());
                empieza && palabras > 2 && (!normal || palabras >= PALABRAS_DE_UNA_NOTA)
            }
            // Al final de la página, y con la misma llamada en el texto de arriba.
            Tipo::Texto => {
                let del_final = bloques[i + 1..]
                    .iter()
                    .all(|b| b.tipo == Tipo::Nota || b.tipo.es_de_la_pagina());
                let numero = llamada.split_inclusive(')').next().unwrap_or(llamada);
                llamada.starts_with('(')
                    && empieza
                    && palabras > 2
                    && del_final
                    && bloques[..i].iter().any(|b| b.texto().contains(numero))
            }
            _ => false,
        };
        if es_nota {
            bloques[i].tipo = Tipo::Nota;
        }
    }
}

/// «(a8)»: entre paréntesis, tan corto como un número y con alguna cifra.
fn es_llamada_mal_leida(palabra: &str) -> bool {
    let dentro = palabra.strip_prefix('(').and_then(|p| p.split_once(')'));
    dentro.is_some_and(|(d, _)| d.chars().count() <= 3 && d.contains(es_cifra))
}

/// Ancho promedio de una letra. Dice mejor que la altura si la letra es chica: la altura crece
/// cuando el renglón está inclinado.
fn ancho_de_letra(renglones: &[Renglon]) -> Option<f32> {
    let (ancho, letras) = renglones
        .iter()
        .flat_map(|r| &r.palabras)
        // Una letra sola mide lo que mide: «i» o «y» no dicen nada del tamaño.
        .filter(|p| p.letras.len() > 1)
        .fold((0.0, 0), |(ancho, letras), p| {
            (ancho + p.caja.x1 - p.caja.x0, letras + p.letras.len())
        });
    (letras > 0).then_some(ancho / letras as f32)
}

fn es_numero_de_pagina(texto: &str) -> bool {
    let limpio = texto.trim_matches(|c: char| !c.is_alphanumeric());
    let romano = |c: char| "ivxlcIVXLC".contains(c);
    !limpio.is_empty()
        && limpio.chars().count() <= 6
        && (limpio.chars().all(|c| c.is_ascii_digit()) || limpio.chars().all(romano))
}

/// «(14) Las Musas», «14 Las Musas», «¹⁴ Las Musas» o «* Las Musas».
pub fn empieza_con_llamada(texto: &str) -> bool {
    let Some(primera) = texto.split_whitespace().next() else {
        return false;
    };
    let centro = primera.trim_matches(|c| "()[].".contains(c));
    !centro.is_empty()
        && (centro.chars().all(es_cifra) || centro.chars().all(|c| c == '*'))
        && centro.chars().count() <= 3
}

/// Cifra normal o elevada.
pub fn es_cifra(c: char) -> bool {
    c.is_ascii_digit() || "⁰¹²³⁴⁵⁶⁷⁸⁹".contains(c)
}

pub(crate) fn mediana(valores: impl Iterator<Item = f32>) -> f32 {
    let mut valores: Vec<f32> = valores.collect();
    valores.sort_by(f32::total_cmp);
    valores.get(valores.len() / 2).copied().unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::ocr::pruebas::renglon;

    fn zona(tipo: Tipo, x0: f32, y0: f32, x1: f32, y1: f32) -> Zona {
        Zona {
            tipo,
            caja: Caja { x0, y0, x1, y1 },
        }
    }

    fn ver(bloques: &[Bloque]) -> Vec<(Tipo, String)> {
        bloques
            .iter()
            .map(|b| {
                let textos: Vec<String> = b.renglones.iter().map(Renglon::texto).collect();
                (b.tipo, textos.join("/"))
            })
            .collect()
    }

    #[test]
    fn rescata_las_notas_que_parecen_otra_cosa() {
        let tipos = |bloques: &[(Tipo, &str)]| -> Vec<Tipo> {
            let mut bloques: Vec<Bloque> = bloques
                .iter()
                .enumerate()
                .map(|(i, (tipo, texto))| {
                    let renglon = renglon(texto, 0.0, i as f32 * 50.0);
                    Bloque {
                        tipo: *tipo,
                        caja: renglon.caja(),
                        renglones: vec![renglon],
                    }
                })
                .collect();
            rescatar_notas(&mut bloques);
            bloques.into_iter().map(|b| b.tipo).collect()
        };
        let texto = (Tipo::Texto, "Dijo Trofonio (57), y nada.");
        for nota in ["(57) Trofonio: un griego.", "(a7) Trofonio: un griego."] {
            let pie = (Tipo::PieDePagina, nota);
            assert_eq!(tipos(&[texto, pie]), [Tipo::Texto, Tipo::Nota], "{nota}");
        }
        for pie in ["20 Elogio de la locura", "Editorial Prueba, 1957", "(20)"] {
            let pie = (Tipo::PieDePagina, pie);
            assert_eq!(tipos(&[texto, pie]), [Tipo::Texto, Tipo::PieDePagina]);
        }
        // Al final del texto, solo si algo la llama.
        let numero = (Tipo::NumeroDePagina, "36");
        let final_ = |n| tipos(&[texto, (Tipo::Texto, n), numero])[1];
        assert_eq!(final_("(57) Trofonio: un griego."), Tipo::Nota);
        assert_eq!(final_("(5) Los que bajan de la sierra."), Tipo::Texto);
    }

    #[test]
    fn despega_el_numero_del_margen() {
        // Cada letra mide 10: el número ocupa de 0 a 20 y el texto empieza en 20.
        let bloques = repartir(
            vec![
                renglon("la enfer-", 30.0, 0.0),
                renglon("46medad.", 0.0, 30.0),
            ],
            vec![
                zona(Tipo::Texto, 20.0, 0.0, 120.0, 50.0),
                zona(Tipo::NumeroDePagina, 0.0, 28.0, 20.0, 52.0),
            ],
        );
        assert_eq!(
            ver(&bloques),
            [
                (Tipo::Texto, "la enfer-/medad.".into()),
                (Tipo::NumeroDePagina, "46".into())
            ]
        );
    }

    #[test]
    fn no_pierde_renglones_fuera_de_las_zonas() {
        let bloques = repartir(
            vec![
                renglon("uno", 0.0, 0.0),
                renglon("dos", 0.0, 100.0),
                renglon("tres", 0.0, 200.0),
            ],
            vec![
                zona(Tipo::Texto, 0.0, 0.0, 100.0, 20.0),
                zona(Tipo::Texto, 0.0, 200.0, 100.0, 220.0),
            ],
        );
        let textos: Vec<String> = ver(&bloques).into_iter().map(|b| b.1).collect();
        assert_eq!(textos, ["uno", "dos", "tres"]);
    }

    #[test]
    fn quita_la_zona_que_envuelve_a_las_demas() {
        let mut zonas = vec![
            zona(Tipo::Texto, 0.0, 0.0, 100.0, 40.0),
            zona(Tipo::Texto, 0.0, 0.0, 105.0, 100.0),
            zona(Tipo::Texto, 0.0, 50.0, 100.0, 100.0),
        ];
        quitar_zonas_que_envuelven(&mut zonas);
        assert_eq!(zonas.len(), 2);
    }

    #[test]
    fn reconoce_notas_por_su_llamada_y_su_letra_chica() {
        let mut nota = renglon("(14) Las Musas", 0.0, 100.0);
        for palabra in &mut nota.palabras {
            palabra.caja.x1 -= (palabra.caja.x1 - palabra.caja.x0) * 0.2;
        }
        let bloques = repartir(
            vec![
                renglon("de las Musas", 0.0, 0.0),
                renglon("(14) sigue", 0.0, 30.0),
                nota,
            ],
            vec![
                zona(Tipo::Texto, 0.0, 0.0, 200.0, 55.0),
                zona(Tipo::Texto, 0.0, 95.0, 200.0, 125.0),
            ],
        );
        let tipos: Vec<Tipo> = bloques.iter().map(|b| b.tipo).collect();
        assert_eq!(tipos, [Tipo::Texto, Tipo::Nota]);
    }

    #[test]
    fn distingue_llamadas_de_texto() {
        for si in ["(14) Las", "14 Las", "¹⁴ Las", "* Las", "1. Las"] {
            assert!(empieza_con_llamada(si), "{si}");
        }
        for no in ["Las Musas", "1957 fue", "a) los", ""] {
            assert!(!empieza_con_llamada(no), "{no}");
        }
    }
}
