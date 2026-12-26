//! El libro que está en la ventana: lo leído, las correcciones y lo que ya se mostró.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use image::RgbImage;
use image::imageops::crop_imm;
use serde::Serialize;
use tauri::ipc::Channel;
use tyto_nucleo::busqueda::{Coincidencia, Consulta, buscar};
use tyto_nucleo::disposicion::Tipo;
use tyto_nucleo::libro::{LectorDeLibros, Libro, PaginaLeida};
use tyto_nucleo::ocr::Caja;
use tyto_nucleo::parrafos::{IdPalabra, Lugar};
use tyto_nucleo::revision::{Accion, Detalle, Duda, ParrafoRevisado, Revision, cambios};

use crate::fotos;

/// Lo que se le cuenta a la ventana, siempre en orden y por el mismo canal.
#[derive(Clone, Serialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Aviso {
    Abierto {
        paginas: usize,
    },
    /// Una foto ya aplanada. Son dos si la foto original traía el libro abierto.
    Hoja {
        pagina: usize,
        imagen: PathBuf,
        ancho: u32,
        alto: u32,
        renglones_perdidos: usize,
    },
    Texto {
        version: u64,
        cambios: Vec<CambioEnPantalla>,
        deshacer: bool,
        rehacer: bool,
    },
    PaginaLeida {
        pagina: usize,
    },
    PaginaFallida {
        pagina: usize,
        mensaje: String,
    },
    Terminado {
        detenido: bool,
    },
    Error {
        mensaje: String,
    },
}

/// Se quitan `quitar` párrafos desde `desde` y se ponen estos.
#[derive(Clone, Serialize)]
pub struct CambioEnPantalla {
    desde: usize,
    quitar: usize,
    parrafos: Vec<ParrafoEnPantalla>,
}

#[derive(Clone, Serialize)]
struct ParrafoEnPantalla {
    tipo: Tipo,
    palabras: Vec<PalabraEnPantalla>,
    /// Recorte de la foto, si es una imagen, una tabla o una fórmula.
    recorte: Option<PathBuf>,
}

#[derive(Clone, Serialize)]
struct PalabraEnPantalla {
    id: IdPalabra,
    texto: String,
    lugares: Vec<LugarEnPantalla>,
    duda: Option<Duda>,
}

/// Lugar en una hoja, en fracciones de su ancho y su alto.
#[derive(Clone, Serialize)]
struct LugarEnPantalla {
    hoja: usize,
    x: f32,
    y: f32,
    ancho: f32,
    alto: f32,
}

#[derive(Serialize)]
pub struct Resultados {
    version: u64,
    coincidencias: Vec<Coincidencia>,
}

pub struct LibroAbierto {
    lector: Arc<LectorDeLibros>,
    avisos: Channel<Aviso>,
    carpeta: PathBuf,
    libro: Libro,
    revision: Revision,
    /// Lo que la ventana tiene en pantalla.
    vista: Vec<ParrafoRevisado>,
    /// Ancho y alto de cada hoja.
    hojas: Vec<(f32, f32)>,
    /// Aumenta con cada cambio del texto.
    version: u64,
}

impl LibroAbierto {
    pub fn nuevo(lector: Arc<LectorDeLibros>, avisos: Channel<Aviso>, carpeta: PathBuf) -> Self {
        Self {
            lector,
            avisos,
            carpeta,
            libro: Libro::default(),
            revision: Revision::default(),
            vista: Vec::new(),
            hojas: Vec::new(),
            version: 0,
        }
    }

    /// Suma las hojas de una foto y las muestra.
    pub fn agregar(&mut self, pagina: usize, leidas: Vec<(RgbImage, PaginaLeida)>) -> Result<()> {
        for (imagen, leida) in leidas {
            let hoja = self.hojas.len();
            let archivo = self.carpeta.join(format!("{hoja:04}.jpg"));
            fotos::guardar(&fotos::reducir(&imagen), &archivo)?;
            self.hojas.push((leida.ancho as f32, leida.alto as f32));
            self.libro.agregar(leida.bloques, &self.lector.diccionario);
            self.guardar_recortes(hoja, &imagen)?;
            // La hoja va antes que su texto, para que se pueda señalar en ella.
            self.avisos.send(Aviso::Hoja {
                pagina,
                imagen: archivo,
                ancho: leida.ancho,
                alto: leida.alto,
                renglones_perdidos: leida.renglones_perdidos,
            })?;
        }
        self.mostrar()?;
        self.avisos.send(Aviso::PaginaLeida { pagina })?;
        Ok(())
    }

    /// Hace una corrección. `version` es el texto que estaba viendo quien la pidió.
    pub fn revisar(&mut self, accion: Accion, version: u64) -> Result<u64> {
        // Las coincidencias van por su número de orden, que cambia si el texto cambió.
        if matches!(accion, Accion::Reemplazar { .. }) && version != self.version {
            bail!("El texto cambió mientras buscabas. Revisa otra vez los resultados.");
        }
        self.revision.aplicar(accion, &self.vista);
        self.mostrar()?;
        Ok(self.version)
    }

    pub fn detalle(&self, id: IdPalabra) -> Option<Detalle> {
        self.revision.detalle(
            id,
            self.libro.parrafos(),
            &self.vista,
            &self.lector.diccionario,
        )
    }

    pub fn buscar(&self, consulta: &Consulta) -> Resultados {
        Resultados {
            version: self.version,
            coincidencias: buscar(&self.vista, consulta),
        }
    }

    /// Le manda a la ventana lo que cambió desde la última vez.
    fn mostrar(&mut self) -> Result<()> {
        let ahora = self
            .revision
            .ver(self.libro.parrafos(), &self.lector.diccionario);
        let cambios = cambios(&self.vista, &ahora)
            .into_iter()
            .map(|c| CambioEnPantalla {
                desde: c.desde,
                quitar: c.quitar,
                parrafos: c.parrafos.iter().map(|p| self.en_pantalla(p)).collect(),
            })
            .collect();
        self.version += 1;
        self.avisos.send(Aviso::Texto {
            version: self.version,
            cambios,
            deshacer: self.revision.se_puede_deshacer(),
            rehacer: self.revision.se_puede_rehacer(),
        })?;
        self.vista = ahora;
        Ok(())
    }

    fn en_pantalla(&self, parrafo: &ParrafoRevisado) -> ParrafoEnPantalla {
        ParrafoEnPantalla {
            tipo: parrafo.tipo,
            recorte: parrafo
                .tipo
                .es_recorte()
                .then(|| archivo_del_recorte(&parrafo.lugar, &self.carpeta)),
            palabras: parrafo
                .palabras
                .iter()
                .map(|p| PalabraEnPantalla {
                    id: p.id,
                    texto: p.texto.clone(),
                    lugares: p.lugares.iter().filter_map(|l| self.fraccion(l)).collect(),
                    duda: p.duda.clone(),
                })
                .collect(),
        }
    }

    fn fraccion(&self, lugar: &Lugar) -> Option<LugarEnPantalla> {
        let (ancho, alto) = *self.hojas.get(lugar.pagina)?;
        // Cuatro decimales son menos de un píxel, y el mensaje pesa la mitad.
        let corto = |v: f32| (v * 10_000.0).round() / 10_000.0;
        let Caja { x0, y0, x1, y1 } = lugar.caja;
        Some(LugarEnPantalla {
            hoja: lugar.pagina,
            x: corto(x0 / ancho),
            y: corto(y0 / alto),
            ancho: corto((x1 - x0) / ancho),
            alto: corto((y1 - y0) / alto),
        })
    }

    fn guardar_recortes(&self, hoja: usize, imagen: &RgbImage) -> Result<()> {
        let nuevos = self
            .libro
            .parrafos()
            .iter()
            .rev()
            .take_while(|p| p.lugar.pagina == hoja)
            .filter(|p| p.tipo.es_recorte());
        for parrafo in nuevos {
            let Caja { x0, y0, x1, y1 } = parrafo.lugar.caja;
            let (x, y) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
            let recorte = crop_imm(imagen, x, y, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
            // Una zona fuera de la foto queda vacía y no se puede guardar.
            if recorte.width() > 0 && recorte.height() > 0 {
                fotos::guardar(
                    &recorte,
                    &archivo_del_recorte(&parrafo.lugar, &self.carpeta),
                )
                .context("No se pudo guardar una imagen del libro")?;
            }
        }
        Ok(())
    }
}

fn archivo_del_recorte(lugar: &Lugar, carpeta: &Path) -> PathBuf {
    let Caja { x0, y0, .. } = lugar.caja;
    carpeta.join(format!("{:04}-{x0:.0}-{y0:.0}.jpg", lugar.pagina))
}
