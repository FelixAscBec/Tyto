//! Lo que se elige una vez para toda la app.

use serde::{Deserialize, Serialize};

use crate::formato::AjustesDeExportar;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Configuracion {
    /// Cómo salen los libros, salvo en lo que cada uno haya cambiado.
    pub exportar: AjustesDeExportar,
    /// El que aparece elegido al exportar.
    pub formato: FormatoDeLibro,
    pub apariencia: Apariencia,
    /// El tamaño del texto en la ventana, en píxeles.
    pub letra: u8,
    pub al_abrir: Modo,
    /// Si un libro nuevo se empieza a leer sin esperar a que se pida.
    pub leer_al_agregar: bool,
    /// Las llamadas de las notas como un número elevado, «musas¹⁴», y no entre paréntesis.
    pub llamadas_elevadas: bool,
}

impl Default for Configuracion {
    fn default() -> Self {
        Self {
            exportar: AjustesDeExportar::default(),
            formato: FormatoDeLibro::default(),
            apariencia: Apariencia::default(),
            letra: 18,
            al_abrir: Modo::default(),
            leer_al_agregar: true,
            llamadas_elevadas: true,
        }
    }
}

impl Configuracion {
    pub fn dentro_de_lo_posible(self) -> Self {
        Self {
            exportar: AjustesDeExportar {
                // La portada es de cada libro.
                cubierta: None,
                ..self.exportar.dentro_de_lo_posible()
            },
            letra: self.letra.clamp(12, 32),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatoDeLibro {
    #[default]
    Epub,
    Pdf,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Apariencia {
    /// La que tenga la computadora en ese momento.
    #[default]
    Sistema,
    Clara,
    Oscura,
}

/// Qué se hace con el texto de un libro.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modo {
    #[default]
    Revisar,
    Editar,
}
