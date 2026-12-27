//! Lo que la app tiene en memoria, compartido entre la ventana y el hilo que lee.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use serde::Deserialize;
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
    vistas: Mutex<Vistas>,
}

/// Dónde se ve un PDF antes de guardarlo. Puede haber uno en cada lugar al mismo tiempo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Donde {
    /// Al lado del texto.
    Lado,
    /// En una ventana aparte, encima de todo.
    Ventana,
}

#[derive(Default)]
struct Vistas {
    /// El último turno que se dio.
    turno: u64,
    abiertas: HashMap<Donde, Vista>,
}

/// Un libro largo ocupa mucho: de cada lugar solo se guarda la última, y solo mientras se ve.
#[derive(Default)]
struct Vista {
    /// El turno de la última que se pidió.
    pedida: u64,
    /// La que se ve, con su turno. Es la anterior mientras se compone otra.
    compuesta: Option<(u64, Arc<VistaPrevia>)>,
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
            vistas: Mutex::default(),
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

    /// Da el turno de una vista previa que se va a componer.
    pub fn pedir_vista(&self, donde: Donde) -> u64 {
        let mut vistas = abrir(&self.vistas);
        vistas.turno += 1;
        let turno = vistas.turno;
        vistas.abiertas.entry(donde).or_default().pedida = turno;
        turno
    }

    /// Devuelve si se quedó. Mientras se componía, pudo cerrarse o pedirse otra.
    pub fn poner_vista(&self, donde: Donde, turno: u64, compuesta: VistaPrevia) -> bool {
        let mut vistas = abrir(&self.vistas);
        let vista = vistas.abiertas.get_mut(&donde);
        let Some(vista) = vista.filter(|vista| vista.pedida == turno) else {
            return false;
        };
        vista.compuesta = Some((turno, Arc::new(compuesta)));
        true
    }

    pub fn cerrar_vista(&self, donde: Donde) {
        abrir(&self.vistas).abiertas.remove(&donde);
    }

    pub fn vista(&self, turno: u64) -> Result<Arc<VistaPrevia>> {
        let vistas = abrir(&self.vistas);
        let mut compuestas = vistas
            .abiertas
            .values()
            .filter_map(|v| v.compuesta.as_ref());
        let vista = compuestas.find(|(suyo, _)| *suyo == turno);
        Ok(vista.context("La vista previa ya se cerró")?.1.clone())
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
