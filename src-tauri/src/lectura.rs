//! Lo que la ventana le puede pedir a Tyto. La lectura va en segundo plano, y mientras tanto se
//! puede corregir lo que ya se leyó.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tyto_nucleo::busqueda::Consulta;
use tyto_nucleo::libro::LectorDeLibros;
use tyto_nucleo::ocr::Ajustes;
use tyto_nucleo::parrafos::IdPalabra;
use tyto_nucleo::pdf::ArchivoPdf;
use tyto_nucleo::revision::{Accion, Detalle};

use crate::abierto::{Aviso, LibroAbierto, Resultados};
use crate::fotos;

#[derive(Default)]
pub struct Estado {
    /// Cargar los modelos tarda: se hace la primera vez y se conservan.
    lector: Mutex<Option<Arc<LectorDeLibros>>>,
    /// El hilo que lee y la ventana comparten el libro.
    libro: Mutex<Option<Arc<Mutex<LibroAbierto>>>>,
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

    fn con_el_libro<T>(
        &self,
        hacer: impl FnOnce(&mut LibroAbierto) -> Result<T>,
    ) -> Result<T, String> {
        let libro = abrir(&self.libro)
            .clone()
            .ok_or("No hay ningún libro abierto")?;
        let mut libro = abrir(&libro);
        hacer(&mut libro).map_err(|error| format!("{error:#}"))
    }
}

/// Un fallo en otra lectura no debe impedir la siguiente.
fn abrir<T>(cerradura: &Mutex<T>) -> MutexGuard<'_, T> {
    cerradura.lock().unwrap_or_else(PoisonError::into_inner)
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

/// Devuelve la versión del texto que ya incluye el cambio.
#[tauri::command(async)]
pub fn revisar(estado: State<'_, Estado>, accion: Accion, version: u64) -> Result<u64, String> {
    estado.con_el_libro(|libro| libro.revisar(accion, version))
}

#[tauri::command(async)]
pub fn detalle(estado: State<'_, Estado>, id: IdPalabra) -> Result<Option<Detalle>, String> {
    estado.con_el_libro(|libro| Ok(libro.detalle(id)))
}

#[tauri::command(async)]
pub fn buscar(estado: State<'_, Estado>, consulta: Consulta) -> Result<Resultados, String> {
    estado.con_el_libro(|libro| Ok(libro.buscar(&consulta)))
}

fn leer(app: &AppHandle, ruta: &Path, avisos: &Channel<Aviso>, alto: &AtomicBool) -> Result<()> {
    let pdf = ArchivoPdf::abrir(ruta)?;
    avisos.send(Aviso::Abierto {
        paginas: pdf.paginas(),
    })?;
    let estado = app.state::<Estado>();
    let lector = estado.lector(app)?;
    let carpeta = fotos::carpeta_nueva(&app.path().app_cache_dir()?.join("lectura"))?;
    let libro = LibroAbierto::nuevo(lector.clone(), avisos.clone(), carpeta);
    let libro = Arc::new(Mutex::new(libro));
    // Si ya se abrió otro PDF mientras cargaban los modelos, este no debe reemplazarlo.
    if alto.load(Ordering::Relaxed) {
        return Ok(());
    }
    *abrir(&estado.libro) = Some(libro.clone());

    for indice in 0..pdf.paginas() {
        if alto.load(Ordering::Relaxed) {
            break;
        }
        let pagina = indice + 1;
        // Leer tarda segundos: el libro queda libre mientras tanto para corregir.
        match pdf.imagen(indice).and_then(|foto| lector.leer(foto)) {
            Ok(leidas) => abrir(&libro).agregar(pagina, leidas)?,
            // Una página dañada no debe costar el libro entero.
            Err(error) => avisos.send(Aviso::PaginaFallida {
                pagina,
                mensaje: format!("{error:#}"),
            })?,
        }
    }
    Ok(())
}
