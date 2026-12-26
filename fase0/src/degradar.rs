//! Convierte una página limpia en algo parecido a una foto de celular, siempre igual para poder comparar.

use clap::ValueEnum;
use image::{Rgb, RgbImage, imageops};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Dano {
    /// Buena foto: poca luz desigual, casi recta.
    Normal,
    /// Hoja curvada hacia el lomo, con sombra.
    Curva,
    /// Poca luz y ruido.
    Oscura,
    /// Fuera de foco.
    Borrosa,
}

struct Ajustes {
    curva: f32,
    giro_grados: f32,
    luz_en_el_lomo: f32,
    luz: f32,
    desenfoque: f32,
    ruido: f32,
}

impl Dano {
    pub const TODOS: [Dano; 4] = [Dano::Normal, Dano::Curva, Dano::Oscura, Dano::Borrosa];

    pub fn nombre(self) -> &'static str {
        match self {
            Dano::Normal => "normal",
            Dano::Curva => "curva",
            Dano::Oscura => "oscura",
            Dano::Borrosa => "borrosa",
        }
    }

    fn ajustes(self) -> Ajustes {
        let normal = Ajustes {
            curva: 0.004,
            giro_grados: 0.4,
            luz_en_el_lomo: 0.8,
            luz: 0.95,
            desenfoque: 0.6,
            ruido: 5.0,
        };
        match self {
            Dano::Normal => normal,
            Dano::Curva => Ajustes {
                curva: 0.03,
                giro_grados: 1.2,
                luz_en_el_lomo: 0.45,
                ..normal
            },
            Dano::Oscura => Ajustes {
                luz_en_el_lomo: 0.5,
                luz: 0.45,
                desenfoque: 0.9,
                ruido: 14.0,
                ..normal
            },
            Dano::Borrosa => Ajustes {
                desenfoque: 2.2,
                ruido: 8.0,
                ..normal
            },
        }
    }
}

pub fn degradar(limpia: &RgbImage, dano: Dano, semilla: u32) -> RgbImage {
    let a = dano.ajustes();
    let (ancho, alto) = limpia.dimensions();
    let (w, h) = (ancho as f32, alto as f32);
    let (seno, coseno) = a.giro_grados.to_radians().sin_cos();
    let mut foto = RgbImage::new(ancho, alto);
    for (x, y, pixel) in foto.enumerate_pixels_mut() {
        let (cx, cy) = (x as f32 - w / 2.0, y as f32 - h / 2.0);
        let gx = cx * coseno + cy * seno + w / 2.0;
        let gy = -cx * seno + cy * coseno + h / 2.0;
        // El lomo está a la izquierda: ahí la hoja sube y las letras se aprietan.
        let lomo = (1.0 - gx / w).clamp(0.0, 1.0).powi(3);
        let ox = gx - lomo * a.curva * w;
        let oy = gy + lomo * a.curva * h;
        *pixel = muestra(limpia, ox, oy);
    }
    let mut foto = imageops::blur(&foto, a.desenfoque);
    let mut azar = semilla | 1;
    for (x, _, pixel) in foto.enumerate_pixels_mut() {
        let lomo = (1.0 - x as f32 / w).powi(3);
        let luz = a.luz * (1.0 - lomo * (1.0 - a.luz_en_el_lomo));
        let ruido = (siguiente(&mut azar) + siguiente(&mut azar) - 1.0) * a.ruido;
        // Papel crema en lugar de blanco puro.
        for (canal, papel) in pixel.0.iter_mut().zip([0.96, 0.93, 0.85]) {
            *canal = (*canal as f32 * papel * luz + ruido).clamp(0.0, 255.0) as u8;
        }
    }
    foto
}

fn muestra(imagen: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    imageops::interpolate_bilinear(imagen, x, y).unwrap_or(Rgb([255, 255, 255]))
}

/// Generador xorshift: de 0 a 1 y repetible en cualquier sistema.
fn siguiente(estado: &mut u32) -> f32 {
    *estado ^= *estado << 13;
    *estado ^= *estado >> 17;
    *estado ^= *estado << 5;
    *estado as f32 / u32::MAX as f32
}
