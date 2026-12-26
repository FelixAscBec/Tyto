//! Lee una página y entrega cada letra con su propia confianza.
//!
//! La API normal de `oar-ocr` solo da el promedio de cada renglón. Aquí se usa el
//! mismo modelo, pero se decodifica su salida cruda para saber qué letra es dudosa.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use image::RgbImage;
use ndarray::Axis;
use oar_ocr::core::inference::set_ort_environment;
use oar_ocr::models::detection::db::DbGeometry;
use oar_ocr::models::recognition::{CRNNModel, CRNNModelBuilder};
use oar_ocr::predictors::{
    DocumentRectificationPredictor, TextDetectionConfig, TextDetectionPredictor,
};
use oar_ocr::processors::{BoundingBox, LimitType, Point};
use oar_ocr::utils::get_rotate_crop_image;
use ort::logging::LogLevel;
use serde::{Deserialize, Serialize};

const RENGLONES_POR_LOTE: usize = 8;
/// Una segunda opción menos probable que esto no ayuda a corregir.
const PROBABILIDAD_MINIMA: f32 = 0.01;
/// Mínimo de renglones a cada lado para creer que la foto trae dos páginas.
const RENGLONES_POR_PAGINA: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "cli", derive(clap::Args))]
pub struct Ajustes {
    #[cfg_attr(feature = "cli", arg(long, value_enum, default_value = "small"))]
    pub modelo: Modelo,
    /// Lee la foto tal como viene. Sin esto, primero se endereza la hoja.
    #[cfg_attr(feature = "cli", arg(long = "sin-aplanar", action = clap::ArgAction::SetFalse))]
    pub aplanar: bool,
    /// Vuelve a intentar los renglones que el detector descartó por estar pegados a otros.
    #[cfg_attr(feature = "cli", arg(long))]
    pub densos: bool,
    /// Qué tan seguro debe estar el detector para aceptar un renglón. Más bajo pierde menos
    /// renglones, pero desde 0.3 empieza a leer manchas.
    #[cfg_attr(feature = "cli", arg(long, default_value_t = 0.5))]
    pub minimo_renglon: f32,
}

impl Default for Ajustes {
    /// Los que mejor resultaron en la fase 0.
    fn default() -> Self {
        Self {
            modelo: Modelo::Small,
            aplanar: true,
            densos: false,
            minimo_renglon: 0.5,
        }
    }
}

/// Va antes de cargar cualquier modelo.
///
/// `ort` pide de fábrica que ONNX Runtime le cuente a Microsoft cómo se usa. La versión que descarga
/// no trae con qué enviarlo, pero aquí se apaga de todos modos: Tyto no manda nada a nadie.
pub(crate) fn preparar_motor() -> Result<()> {
    static LISTO: Mutex<bool> = Mutex::new(false);
    let mut listo = LISTO.lock().unwrap_or_else(PoisonError::into_inner);
    if !*listo {
        let entorno = ort::init().with_telemetry(false).build()?;
        entorno.set_log_level(LogLevel::Error);
        set_ort_environment(entorno)?;
        *listo = true;
    }
    Ok(())
}

/// Una letra leída, con lo seguro que está el modelo de ella.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Letra {
    pub c: char,
    pub confianza: f32,
    /// Segunda opción del modelo para el mismo lugar.
    pub alternativa: Option<(char, f32)>,
    /// La letra que el modelo estuvo más cerca de escribir justo antes de esta, y no escribió.
    pub omitida_antes: Option<(char, f32)>,
    /// Posición horizontal en el renglón, de 0 a 1.
    pub desde: f32,
    pub hasta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Palabra {
    pub letras: Vec<Letra>,
    /// Igual que `omitida_antes`, pero después de la última letra.
    pub omitida_al_final: Option<(char, f32)>,
    /// Lugar en la imagen.
    pub caja: Caja,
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
            .chain([self.omitida_al_final])
            .flatten()
            .map(|(_, p)| p)
            .fold(0.0, f32::max)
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

    /// Orilla izquierda, arriba, orilla derecha y abajo.
    pub fn caja(&self) -> Caja {
        Caja::que_rodea(&self.esquinas)
    }

    /// Altura del renglón, aunque esté inclinado.
    pub fn alto(&self) -> f32 {
        let [a, b, c, d] = self.esquinas;
        ((d.1 - a.1).abs() + (c.1 - b.1).abs()) / 2.0
    }
}

/// Un rectángulo derecho dentro de la imagen de la página.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Caja {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Caja {
    pub fn que_rodea(puntos: &[(f32, f32)]) -> Self {
        let de = |lado: fn(&(f32, f32)) -> f32, mejor: fn(f32, f32) -> f32| {
            puntos.iter().map(lado).reduce(mejor).unwrap_or_default()
        };
        Self {
            x0: de(|p| p.0, f32::min),
            y0: de(|p| p.1, f32::min),
            x1: de(|p| p.0, f32::max),
            y1: de(|p| p.1, f32::max),
        }
    }

    pub fn contiene(&self, (x, y): (f32, f32)) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }

    pub fn area(&self) -> f32 {
        (self.x1 - self.x0).max(0.0) * (self.y1 - self.y0).max(0.0)
    }

    pub fn centro(&self) -> (f32, f32) {
        ((self.x0 + self.x1) / 2.0, (self.y0 + self.y1) / 2.0)
    }

    pub fn unir(&self, otra: &Caja) -> Caja {
        Caja {
            x0: self.x0.min(otra.x0),
            y0: self.y0.min(otra.y0),
            x1: self.x1.max(otra.x1),
            y1: self.y1.max(otra.y1),
        }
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
        preparar_motor()?;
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

    /// Lee una página de una sola columna, de arriba abajo.
    pub fn leer(&self, imagen: &RgbImage) -> Result<Vec<Renglon>> {
        self.leer_trozos(imagen).map(ordenar)
    }

    /// Lee los trozos de renglón tal como los encuentra el detector, sin ordenarlos.
    pub fn leer_trozos(&self, imagen: &RgbImage) -> Result<Vec<Renglon>> {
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
                leidos[i] = Some(separar_palabras(letras, final_, &esquinas_de(&trozos[i].0)));
            }
        }

        Ok(trozos
            .iter()
            .zip(leidos)
            .filter_map(|((esquinas, _), palabras)| {
                let palabras = palabras.filter(|p| !p.is_empty())?;
                Some(Renglon {
                    esquinas: esquinas_de(esquinas),
                    palabras,
                })
            })
            .collect())
    }
}

/// El modelo antepone el blanco del CTC y agrega el espacio al final.
fn alfabeto(diccionario: &[String]) -> Vec<char> {
    std::iter::once('\0')
        .chain(diccionario.iter().filter_map(|l| l.chars().next()))
        .chain(std::iter::once(' '))
        .collect()
}

fn esquinas_de(puntos: &[Point; 4]) -> [(f32, f32); 4] {
    puntos.each_ref().map(|p| (p.x, p.y))
}

/// Lugar de una letra dentro de su trozo, que puede estar inclinado.
fn caja_de_la_letra(letra: &Letra, [a, b, c, d]: &[(f32, f32); 4]) -> Caja {
    let entre =
        |p: &(f32, f32), q: &(f32, f32), t: f32| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
    Caja::que_rodea(&[
        entre(a, b, letra.desde),
        entre(a, b, letra.hasta),
        entre(d, c, letra.desde),
        entre(d, c, letra.hasta),
    ])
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
) -> (Vec<Letra>, Option<(char, f32)>) {
    let mut letras: Vec<Letra> = Vec::new();
    let mut anterior = 0;
    // Mejor letra vista en los blancos desde la última letra escrita.
    let mut hueco: Vec<(usize, f32)> = Vec::new();
    let mut ultima = 0;
    let posicion = |t: usize| (t as f32 / pasos as f32 / ocupado).min(1.0);

    let cerrar = |hueco: &mut Vec<(usize, f32)>, antes: usize, despues: usize| {
        // La orilla de una letra vecina no es una letra omitida.
        hueco
            .drain(..)
            .filter(|(i, p)| *i != antes && *i != despues && *p >= PROBABILIDAD_MINIMA)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, p)| (alfabeto[i], p))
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
    (p >= PROBABILIDAD_MINIMA).then(|| (alfabeto[i], p))
}

fn separar_palabras(
    letras: Vec<Letra>,
    al_final: Option<(char, f32)>,
    esquinas: &[(f32, f32); 4],
) -> Vec<Palabra> {
    let mut palabras = Vec::new();
    let mut actual: Vec<Letra> = Vec::new();
    let mut cerrar = |letras: Vec<Letra>, omitida_al_final| {
        let caja = letras
            .iter()
            .map(|l| caja_de_la_letra(l, esquinas))
            .reduce(|a, b| a.unir(&b));
        if let Some(caja) = caja {
            palabras.push(Palabra {
                letras,
                omitida_al_final,
                caja,
            });
        }
    };
    for letra in letras {
        if letra.c.is_whitespace() {
            cerrar(std::mem::take(&mut actual), letra.omitida_antes);
        } else {
            actual.push(letra);
        }
    }
    cerrar(actual, al_final);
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
/// Si el detector partió un renglón en trozos, los vuelve a juntar. En una foto inclinada el final
/// de un renglón queda a la altura del principio del siguiente, así que no basta con comparar la
/// altura: un trozo sigue a otro si empieza donde el otro termina.
pub fn ordenar(mut trozos: Vec<Renglon>) -> Vec<Renglon> {
    let medio = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let inicio = |r: &Renglon| medio(r.esquinas[0], r.esquinas[3]);
    let fin = |r: &Renglon| medio(r.esquinas[1], r.esquinas[2]);
    let mediana = |mut valores: Vec<f32>| {
        valores.sort_by(f32::total_cmp);
        valores.get(valores.len() / 2).copied().unwrap_or_default()
    };
    let alto = mediana(trozos.iter().map(Renglon::alto).collect());

    trozos.sort_by(|a, b| inicio(a).0.total_cmp(&inicio(b).0));
    let mut filas: Vec<Vec<Renglon>> = Vec::new();
    for trozo in trozos {
        let (x, y) = inicio(&trozo);
        let vecina = filas
            .iter_mut()
            .filter_map(|fila| {
                let (fin_x, fin_y) = fin(fila.last()?);
                let salto = (y - fin_y).abs();
                (fin_x < x + alto && salto < alto * 0.5).then_some((salto, fila))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match vecina {
            Some((_, fila)) => fila.push(trozo),
            None => filas.push(vec![trozo]),
        }
    }

    // Se compara la altura que tendría cada fila en la orilla izquierda.
    let inclinacion = mediana(
        filas
            .iter()
            .flatten()
            .filter(|r| fin(r).0 - inicio(r).0 > alto * 3.0)
            .map(|r| (fin(r).1 - inicio(r).1) / (fin(r).0 - inicio(r).0))
            .collect(),
    );
    let altura = |fila: &[Renglon]| {
        let (x, y) = inicio(&fila[0]);
        y - x * inclinacion
    };
    filas.sort_by(|a, b| altura(a).total_cmp(&altura(b)));
    filas
        .into_iter()
        .map(|fila| {
            let primero = fila[0].esquinas;
            let ultimo = fila[fila.len() - 1].esquinas;
            Renglon {
                esquinas: [primero[0], ultimo[1], ultimo[2], primero[3]],
                palabras: fila.into_iter().flat_map(|r| r.palabras).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;

    const ABC: [char; 4] = ['\0', 'a', 'b', ' '];

    #[test]
    fn el_motor_se_prepara_una_sola_vez() {
        preparar_motor().unwrap();
        // Si lo volviera a crear, fallaría: solo puede haber uno.
        preparar_motor().unwrap();
    }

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
        assert_eq!(letras[1].omitida_antes, Some(('b', 0.4)));
        assert_eq!(final_, None);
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
        assert_eq!(letras[1].omitida_antes, None);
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
        let esquinas = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (0.0, 10.0)];
        let palabras = separar_palabras(letras, final_, &esquinas);
        let textos: Vec<String> = palabras.iter().map(Palabra::texto).collect();
        assert_eq!(textos, ["a", "b"]);
        assert_eq!(palabras[1].caja.x0, 20.0);
    }

    /// Un renglón de prueba: cada letra mide 10 de ancho y 20 de alto.
    pub(crate) fn renglon(texto: &str, x: f32, y: f32) -> Renglon {
        let total = texto.chars().count() as f32;
        let esquinas = [
            (x, y),
            (x + total * 10.0, y),
            (x + total * 10.0, y + 20.0),
            (x, y + 20.0),
        ];
        let letras = texto
            .chars()
            .enumerate()
            .map(|(i, c)| Letra {
                c,
                confianza: 1.0,
                alternativa: None,
                omitida_antes: None,
                desde: i as f32 / total,
                hasta: (i + 1) as f32 / total,
            })
            .collect();
        Renglon {
            esquinas,
            palabras: separar_palabras(letras, None, &esquinas),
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
        let en =
            |ys: &[f32]| -> Vec<Renglon> { ys.iter().map(|y| renglon("a", 0.0, *y)).collect() };
        assert_eq!(renglones_perdidos(&en(&[0., 30., 60., 90., 120.])), 0);
        assert_eq!(
            renglones_perdidos(&en(&[0., 30., 90., 120., 150., 180.])),
            1
        );
    }

    #[test]
    fn junta_los_trozos_del_mismo_renglon() {
        let renglones = ordenar(vec![
            renglon("tres", 0.0, 40.0),
            renglon("dos", 60.0, 3.0),
            renglon("uno", 0.0, 0.0),
        ]);
        let textos: Vec<String> = renglones.iter().map(Renglon::texto).collect();
        assert_eq!(textos, ["uno dos", "tres"]);
    }

    #[test]
    fn no_mezcla_renglones_de_una_foto_inclinada() {
        // Baja 1 por cada 10 a la derecha: «b» queda a la misma altura que «c».
        let inclinado = |texto: &str, x: f32, y: f32| {
            let mut r = renglon(texto, x, y + x * 0.1);
            let caida = (r.esquinas[1].0 - x) * 0.1;
            r.esquinas[1].1 += caida;
            r.esquinas[2].1 += caida;
            r
        };
        let renglones = ordenar(vec![
            inclinado("cccccccccccccc", 0.0, 30.0),
            inclinado("bbbbbbbbbbbbbb", 200.0, 0.0),
            inclinado("dddddddddddddd", 200.0, 30.0),
            inclinado("aaaaaaaaaaaaaa", 40.0, 0.0),
        ]);
        let textos: Vec<String> = renglones
            .iter()
            .map(|r| r.texto().chars().filter(|c| *c != ' ').collect::<String>())
            .map(|t| [&t[..1], &t[t.len() - 1..]].concat())
            .collect();
        assert_eq!(textos, ["ab", "cd"]);
    }
}
