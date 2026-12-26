//! Lee un PDF en segundo plano y va avisando a la ventana página por página.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, crop_imm, resize};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tyto_nucleo::disposicion::Tipo;
use tyto_nucleo::libro::{LectorDeLibros, Libro};
use tyto_nucleo::ocr::{Ajustes, Caja};
use tyto_nucleo::parrafos::Parrafo;
use tyto_nucleo::pdf::ArchivoPdf;

/// En pantalla no hace falta la foto completa, que puede pesar varios megas.
const ALTO_EN_PANTALLA: u32 = 1600;

#[derive(Default)]
pub struct Estado {
    /// Cargar los modelos tarda: se hace la primera vez y se conservan.
    lector: Mutex<Option<Arc<LectorDeLibros>>>,
    /// Aviso para detener la lectura en curso.
    alto: Mutex<Arc<AtomicBool>>,
}

impl Estado {
    fn lector(&self, app: &AppHandle) -> Result<Arc<LectorDeLibros>> {
        let mut guardado = abrir(&self.lector);
        if let Some(lector) = guardado.as_ref() {
            return Ok(lector.clone());
        }
        let recursos = app.path().resource_dir()?.join("recursos");
        let lector = Arc::new(
            LectorDeLibros::abrir(&recursos, Ajustes::default())
                .context("No se pudieron cargar los modelos de lectura")?,
        );
        *guardado = Some(lector.clone());
        Ok(lector)
    }

    /// Detiene la lectura anterior y prepara el aviso de la nueva.
    fn empezar(&self) -> Arc<AtomicBool> {
        let mut alto = abrir(&self.alto);
        alto.store(true, Ordering::Relaxed);
        *alto = Arc::default();
        alto.clone()
    }
}

/// Un fallo en otra lectura no debe impedir la siguiente.
fn abrir<T>(cerradura: &Mutex<T>) -> MutexGuard<'_, T> {
    cerradura.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lo que se le cuenta a la ventana mientras se lee.
#[derive(Clone, Serialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Aviso {
    Abierto {
        paginas: usize,
    },
    Pagina {
        numero: usize,
        /// Fotos ya aplanadas. Son dos si la foto traía el libro abierto.
        imagenes: Vec<PathBuf>,
        /// Los párrafos desde `desde` cambiaron: se reemplazan por estos.
        desde: usize,
        parrafos: Vec<ParrafoEnPantalla>,
        renglones_perdidos: usize,
    },
    PaginaFallida {
        numero: usize,
        mensaje: String,
    },
    Terminado {
        detenido: bool,
    },
    Error {
        mensaje: String,
    },
}

#[derive(Clone, Serialize)]
pub struct ParrafoEnPantalla {
    tipo: Tipo,
    texto: String,
    /// Recorte de la foto, si es una imagen, una tabla o una fórmula.
    recorte: Option<PathBuf>,
}

#[tauri::command]
pub fn leer_pdf(app: AppHandle, estado: State<'_, Estado>, ruta: PathBuf, avisos: Channel<Aviso>) {
    let alto = estado.empezar();
    std::thread::spawn(move || {
        let ultimo = match leer(&app, &ruta, &avisos, &alto) {
            Ok(()) => Aviso::Terminado {
                detenido: alto.load(Ordering::Relaxed),
            },
            Err(error) => Aviso::Error {
                mensaje: format!("{error:#}"),
            },
        };
        // Si la ventana ya se cerró, no hay a quién avisar.
        let _ = avisos.send(ultimo);
    });
}

#[tauri::command]
pub fn detener(estado: State<'_, Estado>) {
    abrir(&estado.alto).store(true, Ordering::Relaxed);
}

fn leer(app: &AppHandle, ruta: &Path, avisos: &Channel<Aviso>, alto: &AtomicBool) -> Result<()> {
    let pdf = ArchivoPdf::abrir(ruta)?;
    avisos.send(Aviso::Abierto {
        paginas: pdf.paginas(),
    })?;
    let lector = app.state::<Estado>().lector(app)?;
    let carpeta = carpeta_nueva(&app.path().app_cache_dir()?.join("lectura"))?;

    let mut libro = Libro::default();
    let mut hojas = 0;
    for indice in 0..pdf.paginas() {
        if alto.load(Ordering::Relaxed) {
            break;
        }
        let numero = indice + 1;
        let aviso = match pdf.imagen(indice).and_then(|foto| lector.leer(foto)) {
            Ok(leidas) => {
                let mut desde = libro.parrafos().len();
                let mut imagenes = Vec::new();
                let mut renglones_perdidos = 0;
                for (imagen, pagina) in leidas {
                    let archivo = carpeta.join(format!("{hojas:04}.jpg"));
                    guardar(&reducir(&imagen), &archivo)?;
                    imagenes.push(archivo);
                    renglones_perdidos += pagina.renglones_perdidos;
                    let cambio = libro.agregar(pagina.bloques, &lector.diccionario);
                    guardar_recortes(&libro, cambio, hojas, &imagen, &carpeta)?;
                    desde = desde.min(cambio);
                    hojas += 1;
                }
                Aviso::Pagina {
                    numero,
                    imagenes,
                    desde,
                    parrafos: libro.parrafos()[desde..]
                        .iter()
                        .map(|p| ParrafoEnPantalla {
                            tipo: p.tipo,
                            texto: p.texto(),
                            recorte: p
                                .tipo
                                .es_recorte()
                                .then(|| archivo_del_recorte(p, &carpeta)),
                        })
                        .collect(),
                    renglones_perdidos,
                }
            }
            // Una página dañada no debe costar el libro entero.
            Err(error) => Aviso::PaginaFallida {
                numero,
                mensaje: format!("{error:#}"),
            },
        };
        avisos.send(aviso)?;
    }
    Ok(())
}

/// Cada lectura usa su carpeta, porque la ventana recuerda las imágenes por su nombre.
fn carpeta_nueva(base: &Path) -> Result<PathBuf> {
    // Windows no deja borrar una imagen que la ventana aún muestra: se borrará la próxima vez.
    let _ = fs::remove_dir_all(base);
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let carpeta = base.join(ahora.to_string());
    fs::create_dir_all(&carpeta).context("No se pudo crear la carpeta de trabajo")?;
    Ok(carpeta)
}

fn guardar_recortes(
    libro: &Libro,
    desde: usize,
    hoja: usize,
    imagen: &RgbImage,
    carpeta: &Path,
) -> Result<()> {
    let nuevos = libro.parrafos()[desde..]
        .iter()
        .filter(|p| p.tipo.es_recorte() && p.lugar.pagina == hoja);
    for parrafo in nuevos {
        let Caja { x0, y0, x1, y1 } = parrafo.lugar.caja;
        let (x, y) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
        let recorte = crop_imm(imagen, x, y, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
        // Una zona fuera de la foto queda vacía y no se puede guardar.
        if recorte.width() > 0 && recorte.height() > 0 {
            guardar(&recorte, &archivo_del_recorte(parrafo, carpeta))?;
        }
    }
    Ok(())
}

fn archivo_del_recorte(parrafo: &Parrafo, carpeta: &Path) -> PathBuf {
    let Caja { x0, y0, .. } = parrafo.lugar.caja;
    carpeta.join(format!(
        "{:04}-{:.0}-{:.0}.jpg",
        parrafo.lugar.pagina, x0, y0
    ))
}

fn reducir(imagen: &RgbImage) -> RgbImage {
    let (ancho, alto) = imagen.dimensions();
    if alto <= ALTO_EN_PANTALLA {
        return imagen.clone();
    }
    let nuevo_ancho = (ancho as u64 * ALTO_EN_PANTALLA as u64 / alto as u64) as u32;
    resize(
        imagen,
        nuevo_ancho.max(1),
        ALTO_EN_PANTALLA,
        FilterType::Triangle,
    )
}

fn guardar(imagen: &RgbImage, archivo: &Path) -> Result<()> {
    let mut destino = std::io::BufWriter::new(
        fs::File::create(archivo)
            .with_context(|| format!("No se pudo guardar {}", archivo.display()))?,
    );
    JpegEncoder::new_with_quality(&mut destino, 85).encode_image(imagen)?;
    Ok(())
}
