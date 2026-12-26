//! Núcleo de Tyto: de la foto de una página al texto ordenado en párrafos.
//!
//! El recorrido es [`pdf`] → [`ocr`] → [`disposicion`] → [`parrafos`]. [`dudas`] tiene el
//! diccionario y los umbrales para saber qué palabras conviene revisar.

pub mod disposicion;
pub mod dudas;
pub mod libro;
pub mod ocr;
pub mod parrafos;
pub mod pdf;
