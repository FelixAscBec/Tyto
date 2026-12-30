//! El libro que está en la ventana: lo leído, las correcciones y lo que ya se mostró.
//!
//! Cada cambio se guarda en la biblioteca antes de mostrarse.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use image::RgbImage;
use serde::Serialize;
use tauri::ipc::Channel;
use tyto_nucleo::biblioteca::{Biblioteca, Ficha, IdLibro};
use tyto_nucleo::busqueda::{Coincidencia, Consulta, buscar};
use tyto_nucleo::disposicion::Tipo;
use tyto_nucleo::dudas::Diccionario;
use tyto_nucleo::edicion::{self, Archivo, Capitulo, Edicion, Pieza, Portada};
use tyto_nucleo::formato::{AjustesDeExportar, Enfasis, Estilo};
use tyto_nucleo::libro::{Libro, PaginaLeida};
use tyto_nucleo::ocr::Caja;
use tyto_nucleo::original::abrir_foto;
use tyto_nucleo::parrafos::{IdPalabra, Lugar};
use tyto_nucleo::revision::{
    Accion, Detalle, Duda, ParrafoRevisado, Revision, cambios, contar_dudas,
};

use crate::estado::abrir;
use crate::fotos;

/// Lo que se le cuenta a la ventana, siempre en orden y por el mismo canal.
#[derive(Clone, Serialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Aviso {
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
        /// Dudas por resolver, y cuántas se resolvieron ya.
        dudas: usize,
        resueltas: usize,
        /// Si es la respuesta a lo que pidió la ventana, y no una página que se acaba de leer.
        pedido: bool,
    },
    PaginaFallida {
        pagina: usize,
        mensaje: String,
    },
    /// Ya está en pantalla todo lo guardado. `lugar` es donde se quedó quien revisa.
    Retomado {
        ficha: Ficha,
        lugar: Option<IdPalabra>,
    },
    /// Cambió algo de lo que se ve en la biblioteca. `leyendo` es si sigue leyendo páginas.
    Avance {
        ficha: Ficha,
        leyendo: bool,
    },
    /// No se pudo leer más. El libro sigue abierto con lo que ya tiene.
    LecturaDetenida {
        mensaje: String,
    },
    /// No se pudo abrir el libro.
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
    id: IdPalabra,
    tipo: Tipo,
    estilo: Estilo,
    palabras: Vec<PalabraEnPantalla>,
    /// Lo que se ve, si es una imagen, una tabla o una fórmula.
    recorte: Option<PathBuf>,
    /// Si no es la imagen de la foto, sino otra que se puso en su lugar.
    reemplazada: bool,
    /// Si es una imagen que no estaba en la foto.
    agregada: bool,
}

#[derive(Clone, Serialize)]
struct PalabraEnPantalla {
    id: IdPalabra,
    texto: String,
    enfasis: Enfasis,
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

#[derive(Serialize)]
pub struct Resumen {
    dudas: usize,
    capitulos: Vec<String>,
    /// Notas sin una llamada en el texto.
    notas_sueltas: usize,
    /// Si la portada es la foto de la primera página.
    cubierta: bool,
    /// Cómo sale este libro, y cómo salen los que no tienen nada propio.
    ajustes: AjustesDeExportar,
    generales: AjustesDeExportar,
}

pub struct LibroAbierto {
    pub id: IdLibro,
    /// Primera página sin leer, contando desde 1.
    pub siguiente: usize,
    biblioteca: Arc<Mutex<Biblioteca>>,
    diccionario: Arc<Diccionario>,
    avisos: Channel<Aviso>,
    /// Donde están las fotos de las hojas y los recortes.
    carpeta: PathBuf,
    /// Donde están las imágenes que se agregaron o se pusieron en lugar de las de la foto.
    imagenes: PathBuf,
    libro: Libro,
    revision: Revision,
    /// Lo que la ventana tiene en pantalla.
    vista: Vec<ParrafoRevisado>,
    /// Ancho y alto de cada hoja.
    hojas: Vec<(f32, f32)>,
    /// Cuántas dudas dejó el OCR, antes de que alguien corrigiera algo.
    dudas_del_ocr: usize,
    /// La imagen de la cubierta que ya sabe la biblioteca.
    cubierta: Option<String>,
    /// Aumenta con cada cambio del texto.
    version: u64,
}

impl LibroAbierto {
    /// Carga lo guardado y lo muestra.
    pub fn retomar(
        id: IdLibro,
        biblioteca: Arc<Mutex<Biblioteca>>,
        diccionario: Arc<Diccionario>,
        avisos: Channel<Aviso>,
    ) -> Result<Self> {
        let (guardado, ficha, carpeta, imagenes) = {
            let biblioteca = abrir(&biblioteca);
            let mut guardado = biblioteca.retomar(id)?;
            let elevadas = biblioteca.configuracion()?.llamadas_elevadas;
            guardado.revision.poner_llamadas_elevadas(elevadas);
            let carpeta = biblioteca.carpeta_de(id).join("hojas");
            let imagenes = biblioteca.carpeta_de_imagenes(id);
            (guardado, biblioteca.ficha(id)?, carpeta, imagenes)
        };
        let mut abierto = Self {
            id,
            siguiente: guardado.siguiente,
            biblioteca,
            diccionario,
            avisos,
            carpeta,
            imagenes,
            libro: Libro::default(),
            revision: guardado.revision,
            vista: Vec::new(),
            hojas: Vec::new(),
            dudas_del_ocr: 0,
            cubierta: ficha.cubierta.clone(),
            version: 0,
        };
        let mut fallidas = guardado.fallidas.into_iter().peekable();
        for hoja in guardado.hojas {
            // Las páginas que fallaron se muestran en su lugar, entre las demás.
            while let Some((pagina, mensaje)) = fallidas.next_if(|(p, _)| *p < hoja.pagina) {
                abierto
                    .avisos
                    .send(Aviso::PaginaFallida { pagina, mensaje })?;
            }
            abierto.poner_hoja(hoja.pagina, hoja.imagen, hoja.leida)?;
        }
        for (pagina, mensaje) in fallidas {
            abierto
                .avisos
                .send(Aviso::PaginaFallida { pagina, mensaje })?;
        }
        abierto.contar_dudas_del_ocr();
        abierto.elevar_y_mostrar()?;
        abierto.guardar_cubierta()?;
        abierto.avisos.send(Aviso::Retomado {
            ficha,
            lugar: guardado.lugar,
        })?;
        Ok(abierto)
    }

    /// Guarda y muestra las hojas de una foto.
    pub fn agregar(&mut self, pagina: usize, leidas: Vec<(RgbImage, PaginaLeida)>) -> Result<()> {
        let desde = self.hojas.len();
        for (i, (imagen, leida)) in leidas.iter().enumerate() {
            let archivo = self.foto_de_la_hoja(desde + i);
            fotos::guardar(&fotos::reducir(imagen, fotos::ALTO_DE_HOJA), &archivo)?;
            self.guardar_recortes(desde + i, imagen, leida)?;
        }
        let hojas: Vec<&PaginaLeida> = leidas.iter().map(|(_, leida)| leida).collect();
        // Las fotos ya están en el disco: si la app se cierra ahora, no falta ninguna.
        abrir(&self.biblioteca).guardar_pagina(self.id, pagina, desde, &hojas)?;
        self.siguiente = pagina + 1;
        for (i, (_, leida)) in leidas.into_iter().enumerate() {
            self.poner_hoja(pagina, self.foto_de_la_hoja(desde + i), leida)?;
        }
        self.contar_dudas_del_ocr();
        self.elevar_y_mostrar()?;
        abrir(&self.biblioteca).guardar_dudas(self.id, contar_dudas(&self.vista))
    }

    /// Cambia cómo van las llamadas de las notas. Las que ya se elevaron se quedan así.
    pub fn poner_llamadas_elevadas(&mut self, si: bool) -> Result<()> {
        self.revision.poner_llamadas_elevadas(si);
        self.elevar_y_mostrar()
    }

    /// Eleva las llamadas de las notas que falten, y muestra lo que haya cambiado.
    fn elevar_y_mostrar(&mut self) -> Result<()> {
        let vista = self.revision.ver(self.libro.parrafos(), &self.diccionario);
        let cambios = self.revision.numerar_notas(&vista);
        self.mostrar(false)?;
        if cambios.palabras.is_empty() {
            return Ok(());
        }
        abrir(&self.biblioteca).guardar_revision(self.id, &cambios, contar_dudas(&self.vista))
    }

    pub fn agregar_fallo(&mut self, pagina: usize, mensaje: String) -> Result<()> {
        abrir(&self.biblioteca).guardar_fallo(self.id, pagina, &mensaje)?;
        self.siguiente = pagina + 1;
        self.avisos.send(Aviso::PaginaFallida { pagina, mensaje })?;
        Ok(())
    }

    fn poner_hoja(&mut self, pagina: usize, imagen: PathBuf, leida: PaginaLeida) -> Result<()> {
        self.hojas.push((leida.ancho as f32, leida.alto as f32));
        self.libro.agregar(leida.bloques, &self.diccionario);
        // La hoja va antes que su texto, para que se pueda señalar en ella.
        self.avisos.send(Aviso::Hoja {
            pagina,
            imagen,
            ancho: leida.ancho,
            alto: leida.alto,
            renglones_perdidos: leida.renglones_perdidos,
        })?;
        Ok(())
    }

    /// Hace una corrección. `version` es el texto que estaba viendo quien la pidió.
    pub fn revisar(&mut self, accion: Accion, version: u64) -> Result<u64> {
        // Las coincidencias van por su número de orden, que cambia si el texto cambió.
        if matches!(accion, Accion::Reemplazar { .. }) && version != self.version {
            bail!("El texto cambió mientras buscabas. Revisa otra vez los resultados.");
        }
        // Mientras alguien escribe no se le mueve el texto: se numeran cuando termina.
        let escribe = matches!(accion, Accion::EscribirParrafos { .. });
        let mut cambios = self.revision.aplicar(accion, &self.vista);
        if !escribe {
            let vista = self.revision.ver(self.libro.parrafos(), &self.diccionario);
            let de_las_notas = self.revision.numerar_notas(&vista);
            cambios.palabras.extend(de_las_notas.palabras);
        }
        self.mostrar(true)?;
        abrir(&self.biblioteca)
            .guardar_revision(self.id, &cambios, contar_dudas(&self.vista))
            .context("La corrección se ve en pantalla, pero no se pudo guardar")?;
        self.guardar_cubierta()?;
        Ok(self.version)
    }

    /// La biblioteca muestra la misma portada que va a llevar el libro.
    fn guardar_cubierta(&mut self) -> Result<()> {
        let cubierta = edicion::cubierta_reemplazada(&self.vista).map(str::to_string);
        if cubierta != self.cubierta {
            abrir(&self.biblioteca).guardar_cubierta(self.id, cubierta.as_deref())?;
            self.cubierta = cubierta;
        }
        Ok(())
    }

    /// Pone otra imagen en lugar de la de la foto. La elegida se copia: la original no se toca.
    pub fn reemplazar_imagen(&mut self, id: IdPalabra, ruta: &Path) -> Result<u64> {
        let archivo = Some(self.copiar_imagen(ruta, &id.numero().to_string())?);
        self.revisar(Accion::PonerImagen { id, archivo }, self.version)
    }

    /// Agrega imágenes detrás del párrafo de una palabra, o al principio del libro. Las elegidas se
    /// copian: las originales no se tocan.
    pub fn agregar_imagenes(
        &mut self,
        despues_de: Option<IdPalabra>,
        rutas: &[PathBuf],
    ) -> Result<u64> {
        // Si una no se puede abrir, no se agrega ninguna.
        let copias = rutas.iter().map(|ruta| self.copiar_imagen(ruta, "nueva"));
        let accion = Accion::AgregarImagenes {
            despues_de,
            archivos: copias.collect::<Result<_>>()?,
        };
        self.revisar(accion, self.version)
    }

    /// Devuelve el nombre de la copia, que empieza con `prefijo`.
    fn copiar_imagen(&self, ruta: &Path, prefijo: &str) -> Result<String> {
        let foto = abrir_foto(ruta)?;
        fs::create_dir_all(&self.imagenes).context("No se pudo crear la carpeta de imágenes")?;
        // Un nombre nuevo cada vez: la anterior hace falta si se deshace el cambio.
        let archivo = (1..)
            .map(|n| format!("{prefijo}-{n}.jpg"))
            .find(|archivo| !self.imagenes.join(archivo).exists())
            .context("No se pudo guardar la imagen")?;
        let foto = fotos::reducir(&foto, fotos::ALTO_DE_IMAGEN);
        fotos::guardar(&foto, &self.imagenes.join(&archivo))?;
        Ok(archivo)
    }

    pub fn detalle(&self, id: IdPalabra) -> Option<Detalle> {
        self.revision
            .detalle(id, self.libro.parrafos(), &self.vista, &self.diccionario)
    }

    pub fn buscar(&self, consulta: &Consulta) -> Resultados {
        Resultados {
            version: self.version,
            coincidencias: buscar(&self.vista, consulta),
        }
    }

    pub fn avisar_avance(&self, leyendo: bool) -> Result<()> {
        let ficha = abrir(&self.biblioteca).ficha(self.id)?;
        self.avisos.send(Aviso::Avance { ficha, leyendo })?;
        Ok(())
    }

    pub fn avisar_lectura_detenida(&self, error: &anyhow::Error) {
        // Si la ventana ya se cerró, no hay a quién avisar.
        let _ = self.avisos.send(Aviso::LecturaDetenida {
            mensaje: format!("{error:#}"),
        });
    }

    /// Solo cambia al llegar una página.
    fn contar_dudas_del_ocr(&mut self) {
        let sin_corregir = Revision::default().ver(self.libro.parrafos(), &self.diccionario);
        self.dudas_del_ocr = contar_dudas(&sin_corregir);
    }

    /// Le manda a la ventana lo que cambió desde la última vez.
    fn mostrar(&mut self, pedido: bool) -> Result<()> {
        let ahora = self.revision.ver(self.libro.parrafos(), &self.diccionario);
        let cambios = cambios(&self.vista, &ahora)
            .into_iter()
            .map(|c| CambioEnPantalla {
                desde: c.desde,
                quitar: c.quitar,
                parrafos: c.parrafos.iter().map(|p| self.en_pantalla(p)).collect(),
            })
            .collect();
        self.version += 1;
        let dudas = contar_dudas(&ahora);
        self.avisos.send(Aviso::Texto {
            version: self.version,
            cambios,
            deshacer: self.revision.se_puede_deshacer(),
            rehacer: self.revision.se_puede_rehacer(),
            dudas,
            // Al cortar un párrafo puede aparecer alguna que no estaba.
            resueltas: self.dudas_del_ocr.saturating_sub(dudas),
            pedido,
        })?;
        self.vista = ahora;
        Ok(())
    }

    fn en_pantalla(&self, parrafo: &ParrafoRevisado) -> ParrafoEnPantalla {
        ParrafoEnPantalla {
            id: parrafo.id,
            tipo: parrafo.tipo,
            estilo: parrafo.estilo,
            recorte: parrafo
                .tipo
                .es_recorte()
                .then(|| self.archivo_de_la_imagen(parrafo)),
            reemplazada: parrafo.imagen.is_some() && !parrafo.es_imagen_agregada(),
            agregada: parrafo.es_imagen_agregada(),
            palabras: parrafo
                .palabras
                .iter()
                .map(|p| PalabraEnPantalla {
                    id: p.id,
                    texto: p.texto.clone(),
                    enfasis: p.enfasis,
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

    fn archivo_de_la_imagen(&self, parrafo: &ParrafoRevisado) -> PathBuf {
        let Lugar { pagina, caja } = parrafo.lugar;
        match &parrafo.imagen {
            Some(archivo) => self.imagenes.join(archivo),
            None => archivo_del_recorte(pagina, &caja, &self.carpeta),
        }
    }

    fn foto_de_la_hoja(&self, hoja: usize) -> PathBuf {
        abrir(&self.biblioteca).foto_de_la_hoja(self.id, hoja)
    }

    fn guardar_recortes(&self, hoja: usize, imagen: &RgbImage, leida: &PaginaLeida) -> Result<()> {
        for (caja, recorte) in leida.recortes(imagen) {
            fotos::guardar(&recorte, &archivo_del_recorte(hoja, &caja, &self.carpeta))?;
        }
        Ok(())
    }

    /// Lo que conviene saber antes de exportar. Sin `cubierta`, va la portada de la última vez.
    pub fn resumen(&self, cubierta: Option<bool>) -> Result<Resumen> {
        let (ajustes, generales) = {
            let biblioteca = abrir(&self.biblioteca);
            let ajustes = biblioteca.ajustes_de_exportar(self.id)?;
            (ajustes, biblioteca.configuracion()?.exportar)
        };
        let cubierta = self.con_cubierta(cubierta.or(ajustes.cubierta));
        let (capitulos, _) = self.capitulos(&self.portada(cubierta));
        let piezas = capitulos.iter().flat_map(|c| &c.piezas);
        Ok(Resumen {
            notas_sueltas: piezas
                .filter(|p| matches!(p, Pieza::NotaSuelta { .. }))
                .count(),
            capitulos: capitulos
                .into_iter()
                .map(|c| c.nombre)
                .filter(|nombre| !nombre.is_empty())
                .collect(),
            dudas: contar_dudas(&self.vista),
            cubierta,
            ajustes,
            generales,
        })
    }

    /// Si nadie lo ha dicho, decide Tyto si la primera foto sirve de portada.
    fn con_cubierta(&self, elegida: Option<bool>) -> bool {
        elegida.unwrap_or_else(|| edicion::parece_portada(&self.vista))
    }

    /// El libro final, como está ahora mismo. Sin `ajustes`, van los guardados.
    pub fn edicion(&self, ajustes: Option<AjustesDeExportar>) -> Result<Edicion> {
        if self.vista.is_empty() {
            bail!("Todavía no hay ninguna página leída");
        }
        let (ficha, identificador, guardados) = {
            let biblioteca = abrir(&self.biblioteca);
            (
                biblioteca.ficha(self.id)?,
                biblioteca.identificador(self.id)?,
                biblioteca.ajustes_de_exportar(self.id)?,
            )
        };
        let ajustes = ajustes.unwrap_or(guardados).dentro_de_lo_posible();
        let portada = self.portada(self.con_cubierta(ajustes.cubierta));
        let (capitulos, imagenes) = self.capitulos(&portada);
        Ok(Edicion {
            titulo: ficha.titulo,
            autor: ficha.autor,
            identificador,
            portada,
            capitulos,
            imagenes,
            ajustes,
        })
    }

    /// Para que la próxima vez salga igual.
    pub fn recordar_ajustes(&self, ajustes: &AjustesDeExportar) -> Result<()> {
        abrir(&self.biblioteca).guardar_ajustes_de_exportar(self.id, ajustes)
    }

    /// Los párrafos en los que buscar esta palabra en el PDF: desde el suyo hasta el último, y luego
    /// los de antes, del más cercano al más lejano.
    pub fn cerca_de(&self, palabra: IdPalabra) -> Result<Vec<IdPalabra>> {
        let aqui = self
            .vista
            .iter()
            .position(|p| p.palabras.iter().any(|p| p.id == palabra))
            .unwrap_or(0);
        let (antes, despues) = self.vista.split_at(aqui);
        // Lo de la cubierta no sale en el texto, porque ya está en la portada.
        if let Some(suyo) = despues.first().filter(|p| p.lugar.pagina == 0)
            && edicion::parece_portada(&self.vista)
            && self.con_cubierta(
                abrir(&self.biblioteca)
                    .ajustes_de_exportar(self.id)?
                    .cubierta,
            )
        {
            return Ok(vec![suyo.id]);
        }
        let parrafos = despues.iter().chain(antes.iter().rev());
        Ok(parrafos.map(|p| p.id).collect())
    }

    fn portada(&self, cubierta: bool) -> Portada {
        match cubierta {
            true => Portada::Foto {
                archivo: match edicion::cubierta_reemplazada(&self.vista) {
                    Some(imagen) => self.imagenes.join(imagen),
                    None => self.foto_de_la_hoja(0),
                },
            },
            false => Portada::Letras,
        }
    }

    fn capitulos(&self, portada: &Portada) -> (Vec<Capitulo>, Vec<PathBuf>) {
        edicion::armar(
            &self.vista,
            portada,
            |hoja| self.hojas.get(hoja).map_or(1.0, |(ancho, _)| *ancho),
            |parrafo| {
                let ruta = self.archivo_de_la_imagen(parrafo);
                let medidas = match parrafo.imagen {
                    Some(_) => image::image_dimensions(&ruta).ok(),
                    None => None,
                };
                Archivo {
                    ruta,
                    proporcion: medidas.map(|(ancho, alto)| alto as f32 / ancho as f32),
                }
            },
        )
    }
}

fn archivo_del_recorte(hoja: usize, caja: &Caja, carpeta: &Path) -> PathBuf {
    carpeta.join(format!("{hoja:04}-{:.0}-{:.0}.jpg", caja.x0, caja.y0))
}
