//! Núcleo de Tyto: de la foto de una página al texto ordenado en párrafos.
//!
//! El recorrido es [`pdf`] → [`ocr`] → [`disposicion`] → [`parrafos`] → [`libro`]. Encima,
//! [`revision`] marca las dudas y las correcciones, y [`biblioteca`] lo guarda todo. Al final,
//! [`edicion`] arma el libro limpio, que sale por [`epub`] o por [`impresion`].

pub mod biblioteca;
pub mod busqueda;
pub mod configuracion;
pub mod disposicion;
pub mod dudas;
pub mod edicion;
pub mod epub;
mod escritura;
pub mod formato;
pub mod impresion;
pub mod letras;
pub mod libro;
mod llamadas;
mod notas;
pub mod ocr;
pub mod original;
pub mod parrafos;
pub mod pdf;
pub mod revision;
pub mod signos;
pub mod sugerencias;
