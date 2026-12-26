//! Núcleo de Tyto: de la foto de una página al texto ordenado en párrafos.
//!
//! El recorrido es [`pdf`] → [`ocr`] → [`disposicion`] → [`parrafos`] → [`libro`]. Encima,
//! [`revision`] marca las dudas y guarda las correcciones.

pub mod busqueda;
pub mod disposicion;
pub mod dudas;
pub mod libro;
pub mod ocr;
pub mod parrafos;
pub mod pdf;
pub mod revision;
pub mod signos;
pub mod sugerencias;
