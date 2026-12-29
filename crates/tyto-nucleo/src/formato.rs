//! El aspecto del libro: cómo va cada párrafo y cómo es la página del PDF.
//!
//! Lo que no se toca queda en su valor de fábrica, y entonces decide el diseño del libro.

use serde::{Deserialize, Serialize};

/// Cómo van las letras de una palabra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Enfasis {
    pub cursiva: bool,
    pub negrita: bool,
    /// El tamaño, en porcentaje del que le toca a su párrafo. Si no se dice, es ese.
    pub tamano: Option<u16>,
}

impl Enfasis {
    pub fn cambiar_tamano(&mut self, tamano: Option<u16>) {
        self.tamano = tamano.map(|t| t.clamp(50, 300)).filter(|t| *t != 100);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alineacion {
    Izquierda,
    Centro,
    Derecha,
    Justificado,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sangria {
    /// Entra solo el primer renglón.
    Primera,
    Ninguna,
    /// Entra el párrafo completo, como una cita.
    Bloque,
}

/// Cómo va un párrafo o una imagen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Estilo {
    pub alineacion: Option<Alineacion>,
    pub sangria: Option<Sangria>,
    /// Un renglón en blanco antes.
    pub espacio: bool,
    /// Empieza en una página nueva.
    pub salto: bool,
    /// Qué parte del ancho del texto ocupa una imagen, de 10 a 100. Si no se dice, la que ocupa en
    /// la foto, o todo si la agregó quien revisa.
    pub ancho: Option<u8>,
}

/// Lo que cambia de un estilo. Lo que no se nombra se queda como está.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "cambio", content = "valor", rename_all = "snake_case")]
pub enum CambioDeEstilo {
    Alineacion(Option<Alineacion>),
    Sangria(Option<Sangria>),
    Espacio(bool),
    Salto(bool),
    Ancho(Option<u8>),
    /// Vuelve al diseño del libro. Un salto de página no es aspecto: se queda.
    Quitar,
}

impl Estilo {
    pub fn cambiar(&mut self, cambio: CambioDeEstilo) {
        match cambio {
            CambioDeEstilo::Alineacion(alineacion) => self.alineacion = alineacion,
            CambioDeEstilo::Sangria(sangria) => self.sangria = sangria,
            CambioDeEstilo::Espacio(espacio) => self.espacio = espacio,
            CambioDeEstilo::Salto(salto) => self.salto = salto,
            CambioDeEstilo::Ancho(ancho) => self.ancho = ancho.map(|a| a.clamp(10, 100)),
            CambioDeEstilo::Quitar => {
                *self = Self {
                    salto: self.salto,
                    ..Self::default()
                }
            }
        }
    }

    /// El de la segunda mitad de un párrafo que se corta: el salto se queda con la primera.
    pub fn del_corte(self) -> Self {
        Self {
            salto: false,
            ..self
        }
    }
}

/// Los márgenes del PDF, en milímetros. El interior es el del lomo, que cambia de lado en cada
/// página.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Margenes {
    pub interior: f32,
    pub exterior: f32,
    pub superior: f32,
    pub inferior: f32,
}

impl Default for Margenes {
    fn default() -> Self {
        Self {
            interior: 18.0,
            exterior: 18.0,
            superior: 21.0,
            inferior: 20.0,
        }
    }
}

impl Margenes {
    /// Con menos, el número de página se sale de la hoja. Con más, no queda lugar para el texto.
    const MINIMO: f32 = 10.0;
    const MAXIMO: f32 = 45.0;

    fn dentro_de_lo_posible(self) -> Self {
        let de_fabrica = Self::default();
        let ajustar = |margen: f32, normal: f32| match margen.is_finite() {
            true => margen.clamp(Self::MINIMO, Self::MAXIMO),
            false => normal,
        };
        Self {
            interior: ajustar(self.interior, de_fabrica.interior),
            exterior: ajustar(self.exterior, de_fabrica.exterior),
            superior: ajustar(self.superior, de_fabrica.superior),
            inferior: ajustar(self.inferior, de_fabrica.inferior),
        }
    }
}

/// El tamaño de la página del PDF.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hoja {
    /// El de muchas novelas.
    #[default]
    Libro,
    A5,
    MediaCarta,
    SeisPorNueve,
    A4,
    Carta,
}

impl Hoja {
    /// Ancho y alto, en milímetros.
    pub fn medidas(self) -> (f32, f32) {
        match self {
            Self::Libro => (140.0, 210.0),
            Self::A5 => (148.0, 210.0),
            Self::MediaCarta => (139.7, 215.9),
            Self::SeisPorNueve => (152.4, 228.6),
            Self::A4 => (210.0, 297.0),
            Self::Carta => (215.9, 279.4),
        }
    }
}

/// La del PDF. Tyto trae dos, para que el libro salga igual en cualquier computadora.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Letra {
    #[default]
    Libertinus,
    ComputerModern,
    /// Una de las instaladas en la computadora, por su nombre.
    Instalada(String),
}

impl From<String> for Letra {
    fn from(nombre: String) -> Self {
        match nombre.as_str() {
            "" | "libertinus" => Self::Libertinus,
            "computer_modern" => Self::ComputerModern,
            _ => Self::Instalada(nombre),
        }
    }
}

impl From<Letra> for String {
    fn from(letra: Letra) -> Self {
        match letra {
            Letra::Libertinus => "libertinus".to_string(),
            Letra::ComputerModern => "computer_modern".to_string(),
            Letra::Instalada(nombre) => nombre,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interlineado {
    Compacto,
    #[default]
    Normal,
    Amplio,
    Doble,
}

impl Interlineado {
    /// Lo que queda libre entre dos renglones, según el tamaño de la letra.
    pub fn espacio(self) -> f32 {
        match self {
            Self::Compacto => 0.5,
            Self::Normal => 0.62,
            Self::Amplio => 0.85,
            Self::Doble => 1.3,
        }
    }
}

/// Cómo se nota dónde empieza cada párrafo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Separacion {
    #[default]
    Sangria,
    Espacio,
}

/// Lo que se elige al exportar. Hay unos ajustes para todos los libros, y cada libro puede cambiar
/// los suyos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjustesDeExportar {
    /// Todas las notas juntas al final del libro, y no al pie de cada página.
    pub notas_al_final: bool,
    /// Si la portada es la foto de la primera página. Si no se dice, decide Tyto.
    pub cubierta: Option<bool>,

    // Lo demás es solo del PDF. En un EPUB lo decide quien lee.
    pub hoja: Hoja,
    pub margenes: Margenes,
    pub letra: Letra,
    /// El tamaño de la letra, en puntos.
    pub tamano: f32,
    pub interlineado: Interlineado,
    pub separacion: Separacion,
    /// Los dos lados del texto, parejos.
    pub justificar: bool,
    /// Parte las palabras al final del renglón.
    pub guiones: bool,
    pub numeros_de_pagina: bool,
    /// El título del libro y el del capítulo, arriba de cada página.
    pub encabezados: bool,
    pub indice: bool,
    /// Cada capítulo empieza en una página derecha, aunque la anterior quede en blanco.
    pub capitulos_a_la_derecha: bool,
}

impl Default for AjustesDeExportar {
    fn default() -> Self {
        Self {
            notas_al_final: true,
            cubierta: None,
            hoja: Hoja::default(),
            margenes: Margenes::default(),
            letra: Letra::default(),
            tamano: Self::TAMANO,
            interlineado: Interlineado::default(),
            separacion: Separacion::default(),
            justificar: true,
            guiones: true,
            numeros_de_pagina: true,
            encabezados: true,
            indice: true,
            capitulos_a_la_derecha: false,
        }
    }
}

impl AjustesDeExportar {
    const TAMANO: f32 = 10.5;

    /// Con cualquier medida que llegue, el libro se puede componer.
    pub fn dentro_de_lo_posible(self) -> Self {
        Self {
            margenes: self.margenes.dentro_de_lo_posible(),
            tamano: match self.tamano.is_finite() {
                true => self.tamano.clamp(8.0, 18.0),
                false => Self::TAMANO,
            },
            ..self
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_margenes_siempre_dejan_lugar_al_texto() {
        let locos = Margenes {
            interior: 200.0,
            exterior: -3.0,
            superior: f32::NAN,
            inferior: 12.0,
        };
        let buenos = locos.dentro_de_lo_posible();
        assert_eq!((buenos.interior, buenos.exterior), (45.0, 10.0));
        assert_eq!((buenos.superior, buenos.inferior), (21.0, 12.0));
    }

    #[test]
    fn el_tamano_normal_no_se_anota() {
        let con = |tamano| {
            let mut enfasis = Enfasis::default();
            enfasis.cambiar_tamano(tamano);
            enfasis.tamano
        };
        assert_eq!(con(Some(150)), Some(150));
        assert_eq!(con(Some(9000)), Some(300));
        assert_eq!((con(Some(100)), con(None)), (None, None));
        // Lo que se guardó antes de que hubiera tamaños se sigue abriendo.
        let vieja: Enfasis = serde_json::from_str(r#"{"cursiva":true,"negrita":false}"#).unwrap();
        assert!(vieja.cursiva && vieja.tamano.is_none());
    }

    #[test]
    fn la_letra_se_guarda_por_su_nombre() {
        for (letra, nombre) in [
            (Letra::Libertinus, "libertinus"),
            (Letra::ComputerModern, "computer_modern"),
            (Letra::Instalada("EB Garamond".to_string()), "EB Garamond"),
        ] {
            let guardada = serde_json::to_value(&letra).unwrap();
            assert_eq!(guardada, nombre);
            assert_eq!(serde_json::from_value::<Letra>(guardada).unwrap(), letra);
        }
    }
}
