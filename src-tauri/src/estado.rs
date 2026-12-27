//! Lo que la app tiene en memoria, compartido entre la ventana y el hilo que lee.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager};
use tyto_nucleo::biblioteca::Biblioteca;
use tyto_nucleo::dudas::Diccionario;
use tyto_nucleo::impresion::VistaPrevia;
use tyto_nucleo::libro::LectorDeLibros;
use tyto_nucleo::ocr::Ajustes;

use crate::abierto::LibroAbierto;

pub struct Estado {
    pub biblioteca: Arc<Mutex<Biblioteca>>,
    pub libro: Mutex<Option<Arc<Mutex<LibroAbierto>>>>,
    diccionario: Mutex<Option<Arc<Diccionario>>>,
    /// Lo tiene quien está leyendo, así que nunca leen dos a la vez.
    pub turno_de_leer: Mutex<()>,
    /// Aviso para detener la lectura en curso.
    alto: Mutex<Arc<AtomicBool>>,
    vista: Mutex<Vista>,
}

/// El PDF que se ve antes de guardarlo. Un libro largo ocupa mucho: solo se guarda el último, y solo
/// mientras se ve.
#[derive(Default)]
struct Vista {
    /// Aumenta cada vez que se pide otra o se cierra.
    turno: u64,
    compuesta: Option<Arc<VistaPrevia>>,
}

impl Estado {
    pub fn nuevo(carpeta: &Path) -> Result<Self> {
        let biblioteca = Biblioteca::abrir(carpeta)?;
        biblioteca.limpiar()?;
        Ok(Self {
            biblioteca: Arc::new(Mutex::new(biblioteca)),
            libro: Mutex::default(),
            diccionario: Mutex::default(),
            turno_de_leer: Mutex::default(),
            alto: Mutex::default(),
            vista: Mutex::default(),
        })
    }

    pub fn diccionario(&self, app: &AppHandle) -> Result<Arc<Diccionario>> {
        let mut guardado = abrir(&self.diccionario);
        if let Some(diccionario) = guardado.as_ref() {
            return Ok(diccionario.clone());
        }
        let carpeta = app.path().resource_dir()?.join("recursos/diccionario");
        let diccionario = Arc::new(Diccionario::abrir(&carpeta)?);
        *guardado = Some(diccionario.clone());
        Ok(diccionario)
    }

    /// Detiene la lectura en curso y da el aviso para la que sigue.
    pub fn detener(&self) -> Arc<AtomicBool> {
        let mut alto = abrir(&self.alto);
        alto.store(true, Ordering::Relaxed);
        *alto = Arc::default();
        alto.clone()
    }

    /// Olvida la vista previa que hubiera y da el turno de la que sigue.
    pub fn otra_vista(&self) -> u64 {
        let mut vista = abrir(&self.vista);
        vista.compuesta = None;
        vista.turno += 1;
        vista.turno
    }

    /// Devuelve si se quedó. Mientras se componía, pudo cerrarse o pedirse otra.
    pub fn poner_vista(&self, turno: u64, compuesta: VistaPrevia) -> bool {
        let mut vista = abrir(&self.vista);
        let a_tiempo = vista.turno == turno;
        if a_tiempo {
            vista.compuesta = Some(Arc::new(compuesta));
        }
        a_tiempo
    }

    pub fn vista(&self, turno: u64) -> Option<Arc<VistaPrevia>> {
        let vista = abrir(&self.vista);
        vista.compuesta.clone().filter(|_| vista.turno == turno)
    }

    pub fn con_el_libro<T>(&self, hacer: impl FnOnce(&mut LibroAbierto) -> Result<T>) -> Result<T> {
        let libro = abrir(&self.libro)
            .clone()
            .context("No hay ningún libro abierto")?;
        hacer(&mut abrir(&libro))
    }
}

/// Los modelos ocupan más de un giga: se cargan para leer y se sueltan al terminar.
pub fn cargar_modelos(app: &AppHandle) -> Result<LectorDeLibros> {
    let carpeta = app.path().resource_dir()?.join("recursos/modelos");
    LectorDeLibros::abrir(&carpeta, Ajustes::default())
        .context("No se pudieron cargar los modelos de lectura")
}

/// Un fallo en otro hilo no debe dejar la app inservible.
pub fn abrir<T>(cerradura: &Mutex<T>) -> MutexGuard<'_, T> {
    cerradura.lock().unwrap_or_else(PoisonError::into_inner)
}
