//! Lee una página y entrega cada letra con su propia confianza.
//!
//! La API normal de `oar-ocr` solo da el promedio de cada renglón. Aquí se usa el
//! mismo modelo, pero se decodifica su salida cruda para saber qué letra es dudosa.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{ArgAction, Args, ValueEnum};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use ndarray::Axis;
use oar_ocr::models::detection::db::DbGeometry;
use oar_ocr::models::recognition::{CRNNModel, CRNNModelBuilder};
use oar_ocr::predictors::{
    DocumentRectificationPredictor, TextDetectionConfig, TextDetectionPredictor,
};
use oar_ocr::processors::{BoundingBox, LimitType, Point};
use oar_ocr::utils::get_rotate_crop_image;
use serde::{Deserialize, Serialize};

const RENGLONES_POR_LOTE: usize = 8;
/// Mínimo de renglones a cada lado para creer que la foto trae dos páginas.
const RENGLONES_POR_PAGINA: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modelo {
    Small,
    Medium,
}

impl Modelo {
    pub fn nombre(self) -> &'static str {
        match self {
            Modelo::Small => "small",
            Modelo::Medium => "medium",
        }
    }
}

/// Cómo leer las fotos.
#[derive(Debug, Clone, Copy, PartialEq, Args, Serialize, Deserialize)]
pub struct Ajustes {
    #[arg(long, value_enum, default_value = "small")]
    pub modelo: Modelo,
    /// Lee la foto tal como viene. Sin esto, primero se endereza la hoja.
    #[arg(long = "sin-aplanar", action = ArgAction::SetFalse)]
    pub aplanar: bool,
    /// Vuelve a intentar los renglones que el detector descartó por estar pegados a otros.
    #[arg(long)]
    pub densos: bool,
    /// Qué tan seguro debe estar el detector para aceptar un renglón. Más bajo pierde menos
    /// renglones, pero desde 0.3 empieza a leer manchas.
    #[arg(long, default_value_t = 0.5)]
    pub minimo_renglon: f32,
}

/// Una letra leída, con lo seguro que está el modelo de ella.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Letra {
    pub c: char,
    pub confianza: f32,
    /// Segunda opción del modelo para el mismo lugar.
    pub alternativa: Option<(char, f32)>,
    /// Probabilidad más alta de una letra que el modelo decidió no escribir justo antes de esta.
    pub omitida_antes: f32,
    /// Posición horizontal en el renglón, de 0 a 1.
    pub desde: f32,
    pub hasta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Palabra {
    pub letras: Vec<Letra>,
    /// Igual que `omitida_antes`, pero después de la última letra.
    pub omitida_al_final: f32,
}

impl Palabra {
    pub fn texto(&self) -> String {
        self.letras.iter().map(|l| l.c).collect()
    }

    pub fn confianza_minima(&self) -> f32 {
        self.letras.iter().map(|l| l.confianza).fold(1.0, f32::min)
    }

    /// Indicio de que falta una letra dentro de la palabra o en sus orillas.
    pub fn omitida(&self) -> f32 {
        self.letras
            .iter()
            .map(|l| l.omitida_antes)
            .fold(self.omitida_al_final, f32::max)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Renglon {
    /// Esquinas en la imagen que se leyó: arriba izquierda, arriba derecha, abajo derecha, abajo izquierda.
    pub esquinas: [(f32, f32); 4],
    pub palabras: Vec<Palabra>,
}

impl Renglon {
    pub fn texto(&self) -> String {
        let palabras: Vec<String> = self.palabras.iter().map(Palabra::texto).collect();
        palabras.join(" ")
    }
}

pub struct Lector {
    detector: TextDetectionPredictor,
    reconocedor: CRNNModel,
    /// Letras que conoce el modelo. La posición 0 es el espacio en blanco del CTC.
    alfabeto: Vec<char>,
    aplanador: Option<DocumentRectificationPredictor>,
}

impl Lector {
    pub fn nuevo(modelos: &Path, ajustes: Ajustes) -> Result<Self> {
        let modelo = ajustes.modelo;
        let archivo = |nombre: String| -> Result<PathBuf> {
            let ruta = modelos.join(&nombre);
            if !ruta.is_file() {
                bail!("falta el modelo {}", ruta.display());
            }
            Ok(ruta)
        };
        // Los del preajuste PP-OCRv6 de oar-ocr, salvo `box_threshold`: con el 0.6 original se
        // perdían renglones enteros en hojas curvas.
        let config = TextDetectionConfig {
            score_threshold: 0.3,
            box_threshold: ajustes.minimo_renglon,
            unclip_ratio: 1.5,
            max_candidates: 3000,
            limit_side_len: Some(64),
            limit_type: Some(LimitType::Min),
            max_side_len: Some(4000),
        };
        let detector = TextDetectionPredictor::builder()
            .with_config(config)
            .geometry(if ajustes.densos {
                DbGeometry::DenseLines
            } else {
                DbGeometry::Standard
            })
            .build(archivo(format!("pp-ocrv6_{}_det.onnx", modelo.nombre()))?)?;

        let diccionario = std::fs::read_to_string(archivo("ppocrv6_dict.txt".into())?)?;
        let diccionario: Vec<String> = diccionario
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        let alfabeto = alfabeto(&diccionario);
        let reconocedor = CRNNModelBuilder::new()
            .character_dict(diccionario)
            .build(archivo(format!("pp-ocrv6_{}_rec.onnx", modelo.nombre()))?)?;

        let aplanador = if ajustes.aplanar {
            let modelo = archivo("uvdoc.onnx".into())?;
            Some(DocumentRectificationPredictor::builder().build(modelo)?)
        } else {
            None
        };
        Ok(Self {
            detector,
            reconocedor,
            alfabeto,
            aplanador,
        })
    }

    pub fn conoce(&self, letra: char) -> bool {
        self.alfabeto.contains(&letra)
    }

    /// Devuelve las páginas que de verdad se leen: separadas si la foto trae dos, y ya aplanadas.
    pub fn preparar(&self, foto: RgbImage) -> Result<Vec<RgbImage>> {
        let paginas = self.separar_paginas(foto)?;
        let Some(aplanador) = &self.aplanador else {
            return Ok(paginas);
        };
        paginas
            .iter()
            .map(|pagina| {
                aplanador
                    .predict_refs(&[pagina])?
                    .images
                    .pop()
                    .context("el aplanador no devolvió ninguna imagen")
            })
            .collect()
    }

    /// Una foto horizontal suele ser el libro abierto. Se corta donde menos texto se atraviesa.
    fn separar_paginas(&self, foto: RgbImage) -> Result<Vec<RgbImage>> {
        let (ancho, alto) = foto.dimensions();
        if (ancho as f32) < alto as f32 * 1.15 {
            return Ok(vec![foto]);
        }
        let detecciones = self.detector.predict_refs(&[&foto])?.detections;
        let tramos: Vec<(f32, f32)> = detecciones
            .iter()
            .flatten()
            .map(|d| (d.bbox.x_min(), d.bbox.x_max()))
            .collect();
        let Some(corte) = elegir_corte(&tramos, ancho) else {
            return Ok(vec![foto]);
        };
        let mitad = |x, w| image::imageops::crop_imm(&foto, x, 0, w, alto).to_image();
        Ok(vec![mitad(0, corte), mitad(corte, ancho - corte)])
    }

    pub fn leer(&self, imagen: &RgbImage) -> Result<Vec<Renglon>> {
        let detecciones = self
            .detector
            .predict_refs(&[imagen])?
            .detections
            .pop()
            .unwrap_or_default();
        let mut trozos = Vec::new();
        for deteccion in detecciones {
            let esquinas = cuatro_esquinas(&deteccion.bbox);
            // Un recorte inválido es una mancha en la orilla, no un renglón.
            if let Ok(recorte) = get_rotate_crop_image(imagen, &esquinas) {
                trozos.push((esquinas, recorte));
            }
        }

        // Agrupar por ancho evita rellenar renglones cortos hasta el tamaño del más largo.
        let proporcion = |i: &usize| {
            let r = &trozos[*i].1;
            r.width() as f32 / r.height().max(1) as f32
        };
        let mut orden: Vec<usize> = (0..trozos.len()).collect();
        orden.sort_by(|a, b| proporcion(a).total_cmp(&proporcion(b)));

        let mut leidos: Vec<Option<Vec<Palabra>>> = vec![None; trozos.len()];
        for lote in orden.chunks(RENGLONES_POR_LOTE) {
            let recortes: Vec<&RgbImage> = lote.iter().map(|&i| &trozos[i].1).collect();
            let entrada = self.reconocedor.preprocess_refs(&recortes)?;
            let ancho_del_lote = entrada.dim().3 as f32;
            let salida = self.reconocedor.infer(&entrada)?;
            let (_, pasos, clases) = salida.dim();
            if clases != self.alfabeto.len() {
                bail!(
                    "el modelo tiene {clases} letras y el diccionario {}",
                    self.alfabeto.len()
                );
            }
            for (fila, &i) in lote.iter().enumerate() {
                let probabilidades: Vec<f32> =
                    salida.index_axis(Axis(0), fila).iter().copied().collect();
                let ocupado = (48.0 * proporcion(&i)).ceil().min(ancho_del_lote) / ancho_del_lote;
                let (letras, final_) =
                    decodificar(&probabilidades, pasos, &self.alfabeto, ocupado.max(1e-3));
                leidos[i] = Some(separar_palabras(letras, final_));
            }
        }

        let renglones = trozos
            .iter()
            .zip(leidos)
            .filter_map(|((esquinas, _), palabras)| {
                let palabras = palabras.filter(|p| !p.is_empty())?;
                Some(Renglon {
                    esquinas: esquinas.map(|p| (p.x, p.y)),
                    palabras,
                })
            })
            .collect();
        Ok(ordenar(renglones))
    }
}

/// El modelo antepone el blanco del CTC y agrega el espacio al final.
fn alfabeto(diccionario: &[String]) -> Vec<char> {
    std::iter::once('\0')
        .chain(diccionario.iter().filter_map(|l| l.chars().next()))
        .chain(std::iter::once(' '))
        .collect()
}

fn cuatro_esquinas(caja: &BoundingBox) -> [Point; 4] {
    <[Point; 4]>::try_from(caja.points.clone()).unwrap_or_else(|_| {
        <[Point; 4]>::try_from(caja.get_min_area_rect().get_box_points())
            .expect("un rectángulo tiene cuatro esquinas")
    })
}

/// Convierte la salida cruda en letras. Devuelve también la letra omitida más probable al final.
///
/// En cada paso el modelo reparte probabilidad entre todas las letras y el blanco. Pasos
/// seguidos con la misma letra son una sola letra.
pub fn decodificar(
    probabilidades: &[f32],
    pasos: usize,
    alfabeto: &[char],
    ocupado: f32,
) -> (Vec<Letra>, f32) {
    let mut letras: Vec<Letra> = Vec::new();
    let mut anterior = 0;
    // Mejor letra vista en los blancos desde la última letra escrita.
    let mut hueco: Vec<(usize, f32)> = Vec::new();
    let mut ultima = 0;
    let posicion = |t: usize| (t as f32 / pasos as f32 / ocupado).min(1.0);

    let cerrar = |hueco: &mut Vec<(usize, f32)>, antes: usize, despues: usize| {
        // La orilla de una letra vecina no es una letra omitida.
        let mayor = hueco
            .iter()
            .filter(|(i, _)| *i != antes && *i != despues)
            .map(|(_, p)| *p)
            .fold(0.0, f32::max);
        hueco.clear();
        mayor
    };

    for (t, fila) in probabilidades.chunks_exact(alfabeto.len()).enumerate() {
        let (mejor, p) = maximo(fila, usize::MAX);
        if mejor == 0 {
            hueco.push(maximo(fila, 0));
        } else if mejor == anterior {
            let letra = letras.last_mut().expect("ya hay una letra abierta");
            letra.hasta = posicion(t + 1);
            if p > letra.confianza {
                letra.confianza = p;
                letra.alternativa = alternativa(fila, mejor, alfabeto);
            }
        } else {
            let omitida_antes = cerrar(&mut hueco, ultima, mejor);
            letras.push(Letra {
                c: alfabeto[mejor],
                confianza: p,
                alternativa: alternativa(fila, mejor, alfabeto),
                omitida_antes,
                desde: posicion(t),
                hasta: posicion(t + 1),
            });
            ultima = mejor;
        }
        anterior = mejor;
    }
    let al_final = cerrar(&mut hueco, ultima, usize::MAX);
    (letras, al_final)
}

/// Índice y valor más altos de la fila, sin contar `excepto`.
fn maximo(fila: &[f32], excepto: usize) -> (usize, f32) {
    fila.iter()
        .enumerate()
        .filter(|(i, _)| *i != excepto)
        .fold(
            (0, f32::MIN),
            |mejor, (i, &p)| {
                if p > mejor.1 { (i, p) } else { mejor }
            },
        )
}

fn alternativa(fila: &[f32], elegida: usize, alfabeto: &[char]) -> Option<(char, f32)> {
    let (i, p) = fila
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != elegida && *i != 0)
        .fold(
            (0, 0.0),
            |mejor, (i, &p)| {
                if p > mejor.1 { (i, p) } else { mejor }
            },
        );
    (p >= 0.01).then(|| (alfabeto[i], p))
}

fn separar_palabras(letras: Vec<Letra>, al_final: f32) -> Vec<Palabra> {
    let mut palabras = Vec::new();
    let mut actual: Vec<Letra> = Vec::new();
    for letra in letras {
        if letra.c.is_whitespace() {
            if !actual.is_empty() {
                palabras.push(Palabra {
                    letras: std::mem::take(&mut actual),
                    omitida_al_final: letra.omitida_antes,
                });
            }
        } else {
            actual.push(letra);
        }
    }
    if !actual.is_empty() {
        palabras.push(Palabra {
            letras: actual,
            omitida_al_final: al_final,
        });
    }
    palabras
}

/// Busca el lomo en el tercio central. `None` si ahí hay texto corrido, como en una sola página ancha.
fn elegir_corte(tramos: &[(f32, f32)], ancho: u32) -> Option<u32> {
    let (inicio, fin) = (ancho / 3, ancho * 2 / 3);
    let cruces = |x: u32| {
        tramos
            .iter()
            .filter(|(a, b)| *a < x as f32 && (x as f32) < *b)
            .count()
    };
    // Una portada o una lámina tiene poco texto y no dice dónde está el lomo.
    let por_lado = |lado: fn(f32, f32) -> bool| {
        let centro = ancho as f32 / 2.0;
        tramos
            .iter()
            .filter(|(a, b)| lado((a + b) / 2.0, centro))
            .count()
    };
    if por_lado(|x, centro| x < centro).min(por_lado(|x, centro| x > centro)) < RENGLONES_POR_PAGINA
    {
        return None;
    }
    let menor = (inicio..fin).map(cruces).min()?;
    // Se toleran un par de cruces por manchas o títulos que invaden el lomo.
    if menor * 10 > tramos.len() {
        return None;
    }
    let centro = ancho / 2;
    let mut mejor: Option<(u32, u32)> = None;
    let mut desde = None;
    for x in inicio..=fin {
        if x < fin && cruces(x) == menor {
            desde.get_or_insert(x);
        } else if let Some(a) = desde.take() {
            let largo = |(a, b): (u32, u32)| b - a;
            let lejos = |(a, b): (u32, u32)| ((a + b) / 2).abs_diff(centro);
            let tramo = (a, x);
            if mejor.is_none_or(|m| {
                largo(tramo) > largo(m) || (largo(tramo) == largo(m) && lejos(tramo) < lejos(m))
            }) {
                mejor = Some(tramo);
            }
        }
    }
    mejor.map(|(a, b)| (a + b) / 2)
}

/// Cuántos renglones parecen faltar, según los huecos entre los que sí se leyeron.
///
/// Un hueco también puede ser una separación de párrafos o una imagen: es un aviso, no una certeza.
pub fn renglones_perdidos(renglones: &[Renglon]) -> usize {
    let centro = |r: &Renglon| r.esquinas.iter().map(|p| p.1).sum::<f32>() / 4.0;
    let mut pasos: Vec<f32> = renglones
        .windows(2)
        .map(|par| centro(&par[1]) - centro(&par[0]))
        .collect();
    if pasos.len() < 4 {
        return 0;
    }
    let originales = pasos.clone();
    pasos.sort_by(f32::total_cmp);
    let normal = pasos[pasos.len() / 2].max(1.0);
    originales
        .iter()
        // Más de cuatro renglones vacíos es una imagen o un fin de capítulo.
        .filter(|paso| (1.7..5.0).contains(&(**paso / normal)))
        .map(|paso| (paso / normal).round() as usize - 1)
        .sum()
}

/// Orden de lectura para una sola columna: de arriba abajo y de izquierda a derecha.
///
/// Si el detector partió un renglón en trozos, los vuelve a juntar.
fn ordenar(mut trozos: Vec<Renglon>) -> Vec<Renglon> {
    let centro = |r: &Renglon| r.esquinas.iter().map(|p| p.1).sum::<f32>() / 4.0;
    let izquierda = |r: &Renglon| r.esquinas.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let alto = |r: &Renglon| {
        let [a, b, c, d] = r.esquinas;
        ((d.1 - a.1).abs() + (c.1 - b.1).abs()) / 2.0
    };
    if trozos.is_empty() {
        return trozos;
    }
    let mut altos: Vec<f32> = trozos.iter().map(alto).collect();
    altos.sort_by(f32::total_cmp);
    let tolerancia = altos[altos.len() / 2] * 0.5;

    trozos.sort_by(|a, b| centro(a).total_cmp(&centro(b)));
    let mut grupos: Vec<Vec<Renglon>> = Vec::new();
    for trozo in trozos {
        match grupos.last_mut() {
            Some(grupo) if (centro(&trozo) - centro(&grupo[0])).abs() < tolerancia => {
                grupo.push(trozo)
            }
            _ => grupos.push(vec![trozo]),
        }
    }
    grupos
        .into_iter()
        .map(|mut grupo| {
            grupo.sort_by(|a, b| izquierda(a).total_cmp(&izquierda(b)));
            let primero = grupo[0].esquinas;
            let ultimo = grupo[grupo.len() - 1].esquinas;
            Renglon {
                esquinas: [primero[0], ultimo[1], ultimo[2], primero[3]],
                palabras: grupo.into_iter().flat_map(|r| r.palabras).collect(),
            }
        })
        .collect()
}

/// Abre la foto y la gira según la marca que deja el celular.
pub fn abrir_foto(ruta: &Path) -> Result<RgbImage> {
    let mut lector = ImageReader::open(ruta)
        .with_context(|| format!("no pude abrir {}", ruta.display()))?
        .with_guessed_format()?;
    lector.no_limits();
    let mut decodificador = lector
        .into_decoder()
        .with_context(|| format!("formato no soportado: {}", ruta.display()))?;
    let giro = decodificador.orientation()?;
    let mut imagen = DynamicImage::from_decoder(decodificador)?;
    imagen.apply_orientation(giro);
    Ok(imagen.into_rgb8())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const ABC: [char; 4] = ['\0', 'a', 'b', ' '];

    #[test]
    fn repetidas_seguidas_son_una_letra_y_con_blanco_son_dos() {
        #[rustfmt::skip]
        let p = [
            0.1, 0.9, 0.0, 0.0,
            0.2, 0.8, 0.0, 0.0,
            0.9, 0.1, 0.0, 0.0,
            0.3, 0.7, 0.0, 0.0,
        ];
        let (letras, _) = decodificar(&p, 4, &ABC, 1.0);
        let texto: String = letras.iter().map(|l| l.c).collect();
        assert_eq!(texto, "aa");
        assert_eq!(letras[0].confianza, 0.9);
        assert_eq!((letras[0].desde, letras[0].hasta), (0.0, 0.5));
        assert_eq!(letras[1].confianza, 0.7);
    }

    #[test]
    fn avisa_de_la_letra_que_casi_escribe() {
        #[rustfmt::skip]
        let p = [
            0.0, 1.0, 0.0, 0.0,
            0.6, 0.0, 0.4, 0.0,
            0.0, 1.0, 0.0, 0.0,
        ];
        let (letras, final_) = decodificar(&p, 3, &ABC, 1.0);
        assert_eq!(letras.len(), 2);
        assert_eq!(letras[1].omitida_antes, 0.4);
        assert_eq!(final_, 0.0);
    }

    #[test]
    fn la_orilla_de_una_letra_no_cuenta_como_omitida() {
        #[rustfmt::skip]
        let p = [
            0.0, 1.0, 0.0, 0.0,
            0.6, 0.4, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
        ];
        let (letras, _) = decodificar(&p, 3, &ABC, 1.0);
        assert_eq!(letras[1].omitida_antes, 0.0);
    }

    #[test]
    fn guarda_la_segunda_opcion() {
        let p = [0.0, 0.55, 0.45, 0.0];
        let (letras, _) = decodificar(&p, 1, &ABC, 1.0);
        assert_eq!(letras[0].alternativa, Some(('b', 0.45)));
    }

    #[test]
    fn el_espacio_separa_palabras() {
        #[rustfmt::skip]
        let p = [
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
            0.0, 0.0, 1.0, 0.0,
        ];
        let (letras, final_) = decodificar(&p, 3, &ABC, 1.0);
        let palabras = separar_palabras(letras, final_);
        let textos: Vec<String> = palabras.iter().map(Palabra::texto).collect();
        assert_eq!(textos, ["a", "b"]);
    }

    fn trozo(texto: &str, x: f32, y: f32) -> Renglon {
        Renglon {
            esquinas: [(x, y), (x + 40.0, y), (x + 40.0, y + 20.0), (x, y + 20.0)],
            palabras: vec![Palabra {
                letras: texto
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
            }],
        }
    }

    #[test]
    fn corta_el_libro_abierto_por_el_lomo() {
        let tramos = [[(50.0, 450.0), (560.0, 950.0)]; 6].concat();
        assert_eq!(elegir_corte(&tramos, 1000), Some(505));
    }

    #[test]
    fn no_corta_una_pagina_ancha_con_texto_corrido() {
        let tramos = [[(50.0, 940.0), (60.0, 950.0)]; 6].concat();
        assert_eq!(elegir_corte(&tramos, 1000), None);
    }

    #[test]
    fn no_corta_una_lamina_con_poco_texto() {
        let tramos = [(100.0, 300.0), (700.0, 900.0)];
        assert_eq!(elegir_corte(&tramos, 1000), None);
    }

    #[test]
    fn nota_el_hueco_de_un_renglon_perdido() {
        let en = |ys: &[f32]| -> Vec<Renglon> { ys.iter().map(|y| trozo("a", 0.0, *y)).collect() };
        assert_eq!(renglones_perdidos(&en(&[0., 30., 60., 90., 120.])), 0);
        assert_eq!(
            renglones_perdidos(&en(&[0., 30., 90., 120., 150., 180.])),
            1
        );
    }

    #[test]
    fn junta_los_trozos_del_mismo_renglon() {
        let renglones = ordenar(vec![
            trozo("tres", 0.0, 40.0),
            trozo("dos", 60.0, 3.0),
            trozo("uno", 0.0, 0.0),
        ]);
        let textos: Vec<String> = renglones.iter().map(Renglon::texto).collect();
        assert_eq!(textos, ["uno dos", "tres"]);
    }
}
