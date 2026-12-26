//! El aspecto que le da al texto quien revisa: cursivas, alineación, sangría y márgenes.
//!
//! Lo que no se toca queda en su valor de fábrica, y entonces decide el diseño del libro.

use serde::{Deserialize, Serialize};

/// Cómo van las letras de una palabra.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Enfasis {
    pub cursiva: bool,
    pub negrita: bool,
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
    /// Qué parte del ancho del texto ocupa una imagen, de 10 a 100. Si no se dice, la de la foto.
    pub ancho: Option<u8>,
}

/// Lo que cambia de un estilo. Lo que no se nombra se queda como está.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "cambio", content = "valor", rename_all = "snake_case")]
pub enum CambioDeEstilo {
    Alineacion(Option<Alineacion>),
    Sangria(Option<Sangria>),
    Espacio(bool),
    Ancho(Option<u8>),
    /// Vuelve al diseño del libro.
    Quitar,
}

impl Estilo {
    pub fn cambiar(&mut self, cambio: CambioDeEstilo) {
        match cambio {
            CambioDeEstilo::Alineacion(alineacion) => self.alineacion = alineacion,
            CambioDeEstilo::Sangria(sangria) => self.sangria = sangria,
            CambioDeEstilo::Espacio(espacio) => self.espacio = espacio,
            CambioDeEstilo::Ancho(ancho) => self.ancho = ancho.map(|a| a.clamp(10, 100)),
            CambioDeEstilo::Quitar => *self = Self::default(),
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

    pub fn dentro_de_lo_posible(self) -> Self {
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

/// Lo que se elige al exportar. Cada libro recuerda lo último que se eligió.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjustesDeExportar {
    /// Todas las notas juntas al final del libro, y no al pie de cada página.
    pub notas_al_final: bool,
    pub margenes: Margenes,
}

impl Default for AjustesDeExportar {
    fn default() -> Self {
        Self {
            notas_al_final: true,
            margenes: Margenes::default(),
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
}
