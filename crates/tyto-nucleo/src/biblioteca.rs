//! Los libros guardados: una base SQLite con lo leído y lo corregido, y una carpeta por libro con
//! su original y sus fotos.
//!
//! Todo se guarda en el momento. No hay un «guardar» que se pueda olvidar.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::configuracion::Configuracion;
use crate::disposicion::{Bloque, Tipo};
use crate::formato::{AjustesDeExportar, Enfasis, Estilo};
use crate::libro::PaginaLeida;
use crate::original::Original;
use crate::parrafos::IdPalabra;
use crate::revision::{Correccion, DeQuien, Guardable, Revision};

/// Lo que hizo cada versión con las tablas. Una biblioteca nueva pasa por todas, y a una vieja le
/// faltan solo las últimas: una versión publicada no se cambia, se agrega otra.
const VERSIONES: [&str; 5] = [
    "
    CREATE TABLE libro (
        -- AUTOINCREMENT: un número borrado no se repite, y su carpeta tampoco.
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        titulo TEXT NOT NULL,
        autor TEXT NOT NULL DEFAULT '',
        tiene_pdf INTEGER NOT NULL,
        paginas INTEGER NOT NULL,
        pausado INTEGER NOT NULL DEFAULT 0,
        dudas INTEGER NOT NULL DEFAULT 0,
        -- Palabra en la que se quedó quien revisa.
        lugar INTEGER,
        abierto INTEGER NOT NULL
    );
    CREATE TABLE foto (
        libro INTEGER NOT NULL REFERENCES libro ON DELETE CASCADE,
        orden INTEGER NOT NULL,
        archivo TEXT NOT NULL,
        PRIMARY KEY (libro, orden)
    ) WITHOUT ROWID;
    -- Páginas ya leídas. Si una falló, dice por qué.
    CREATE TABLE pagina (
        libro INTEGER NOT NULL REFERENCES libro ON DELETE CASCADE,
        numero INTEGER NOT NULL,
        fallo TEXT,
        PRIMARY KEY (libro, numero)
    ) WITHOUT ROWID;
    -- Una foto del libro abierto da dos hojas.
    CREATE TABLE hoja (
        libro INTEGER NOT NULL REFERENCES libro ON DELETE CASCADE,
        numero INTEGER NOT NULL,
        pagina INTEGER NOT NULL,
        ancho INTEGER NOT NULL,
        alto INTEGER NOT NULL,
        renglones_perdidos INTEGER NOT NULL,
        -- Lo que leyó el OCR, en JSON comprimido. Nunca se modifica.
        bloques BLOB NOT NULL,
        PRIMARY KEY (libro, numero)
    );
    CREATE TABLE correccion (
        libro INTEGER NOT NULL REFERENCES libro ON DELETE CASCADE,
        palabra INTEGER NOT NULL,
        texto TEXT,
        revisada INTEGER NOT NULL,
        empieza_parrafo INTEGER,
        PRIMARY KEY (libro, palabra)
    ) WITHOUT ROWID;
    CREATE TABLE vocabulario (
        libro INTEGER NOT NULL REFERENCES libro ON DELETE CASCADE,
        palabra TEXT NOT NULL,
        PRIMARY KEY (libro, palabra)
    ) WITHOUT ROWID;
    ",
    "
    -- Qué es el párrafo que empieza en esta palabra: título, nota…
    ALTER TABLE correccion ADD COLUMN tipo TEXT;
    -- Para que un lector de libros reconozca el mismo libro si se exporta otra vez.
    ALTER TABLE libro ADD COLUMN identificador TEXT NOT NULL DEFAULT '';
    UPDATE libro SET identificador = lower(hex(randomblob(16)));
    ",
    "
    -- Cursivas, alineación, sangría y la imagen que reemplaza a la de la foto, en JSON.
    ALTER TABLE correccion ADD COLUMN formato TEXT;
    -- Si la palabra se agregó, detrás de cuál va.
    ALTER TABLE correccion ADD COLUMN despues_de INTEGER;
    -- Con qué palabras empiezan los párrafos, en JSON, si alguno se cambió de lugar.
    ALTER TABLE libro ADD COLUMN orden TEXT;
    -- Lo que se eligió la última vez que se exportó, en JSON.
    ALTER TABLE libro ADD COLUMN exportar TEXT;
    ",
    "
    -- Lo que se elige una vez para toda la app, en JSON. Tiene una sola fila.
    -- Desde aquí, `libro.exportar` guarda solo lo que ese libro cambia.
    CREATE TABLE configuracion (
        fila INTEGER PRIMARY KEY CHECK (fila = 1),
        valor TEXT NOT NULL
    );
    ",
    "
    -- La imagen que se puso en la cubierta, en lugar de la de la foto.
    ALTER TABLE libro ADD COLUMN cubierta TEXT;
    ",
];

/// Lo que cabe en la columna `formato`.
#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Formato {
    #[serde(flatten)]
    enfasis: Enfasis,
    #[serde(flatten)]
    estilo: Estilo,
    #[serde(skip_serializing_if = "Option::is_none")]
    imagen: Option<String>,
    llamada: DeQuien,
}

pub struct Biblioteca {
    base: Connection,
    carpeta: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdLibro(i64);

/// Lo que se ve de cada libro en la biblioteca.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ficha {
    pub id: IdLibro,
    pub titulo: String,
    pub autor: String,
    pub paginas: usize,
    pub leidas: usize,
    /// De las leídas, las que no se pudieron leer.
    pub fallidas: usize,
    pub pausado: bool,
    pub dudas: usize,
    pub corregidas: usize,
    /// Página en la que se quedó quien revisa, contando desde 1.
    pub pagina: Option<usize>,
    pub portada: Option<PathBuf>,
    /// La imagen que se puso en la cubierta, si se cambió.
    pub cubierta: Option<String>,
}

/// Todo lo guardado de un libro, para retomarlo.
pub struct LibroGuardado {
    pub hojas: Vec<HojaGuardada>,
    pub revision: Revision,
    /// Páginas que no se pudieron leer, y por qué.
    pub fallidas: Vec<(usize, String)>,
    /// Primera página sin leer, contando desde 1.
    pub siguiente: usize,
    pub lugar: Option<IdPalabra>,
}

pub struct HojaGuardada {
    pub pagina: usize,
    pub imagen: PathBuf,
    pub leida: PaginaLeida,
}

impl Biblioteca {
    pub fn abrir(carpeta: &Path) -> Result<Self> {
        fs::create_dir_all(carpeta)
            .with_context(|| format!("No se pudo crear la carpeta {}", carpeta.display()))?;
        let base = Connection::open(carpeta.join("biblioteca.sqlite"))
            .context("No se pudo abrir la biblioteca")?;
        // WAL: si la app se cierra de golpe, queda lo último que se guardó completo.
        base.pragma_update(None, "journal_mode", "wal")?;
        base.pragma_update(None, "foreign_keys", true)?;
        let version: usize = base.pragma_query_value(None, "user_version", |f| f.get(0))?;
        let Some(pendientes) = VERSIONES.get(version..) else {
            bail!("Esta biblioteca es de una versión más nueva de Tyto. Actualiza la app.");
        };
        for (i, tablas) in pendientes.iter().enumerate() {
            let nueva = version + i + 1;
            base.execute_batch(&format!(
                "BEGIN; {tablas} PRAGMA user_version = {nueva}; COMMIT;"
            ))
            .context("No se pudo preparar la biblioteca")?;
        }
        Ok(Self {
            base,
            carpeta: carpeta.to_path_buf(),
        })
    }

    /// Del último que se abrió al más antiguo.
    pub fn fichas(&self) -> Result<Vec<Ficha>> {
        let mut consulta = self
            .base
            .prepare(&format!("{FICHA} ORDER BY abierto DESC, id DESC"))?;
        let fichas = consulta.query_map([], |fila| self.leer_ficha(fila))?;
        Ok(fichas.collect::<Result<_, _>>()?)
    }

    pub fn ficha(&self, id: IdLibro) -> Result<Ficha> {
        self.base
            .query_row(&format!("{FICHA} WHERE id = ?1"), [id.0], |fila| {
                self.leer_ficha(fila)
            })
            .optional()?
            .context("Ese libro ya no está en la biblioteca")
    }

    fn leer_ficha(&self, fila: &rusqlite::Row<'_>) -> rusqlite::Result<Ficha> {
        let id = IdLibro(fila.get("id")?);
        let cubierta: Option<String> = fila.get("cubierta")?;
        let puesta = cubierta
            .as_ref()
            .map(|cubierta| self.carpeta_de_imagenes(id).join(cubierta))
            .filter(|cubierta| cubierta.is_file());
        let portada = puesta.unwrap_or_else(|| self.carpeta_de(id).join("portada.jpg"));
        Ok(Ficha {
            id,
            titulo: fila.get("titulo")?,
            autor: fila.get("autor")?,
            paginas: fila.get("paginas")?,
            leidas: fila.get("leidas")?,
            fallidas: fila.get("fallidas")?,
            pausado: fila.get("pausado")?,
            dudas: fila.get("dudas")?,
            corregidas: fila.get("corregidas")?,
            pagina: fila.get("donde")?,
            portada: portada.is_file().then_some(portada),
            cubierta,
        })
    }

    /// Crea un libro con una copia del PDF. El archivo original no se toca.
    pub fn crear_de_pdf(&mut self, pdf: &Path) -> Result<IdLibro> {
        let paginas = Original::abrir(Some(pdf), Vec::new())?.paginas();
        self.crear(&titulo_de(pdf), true, paginas, |_, carpeta| {
            fs::copy(pdf, carpeta.join("original.pdf"))
                .context("No se pudo copiar el PDF a la biblioteca")?;
            Ok(())
        })
    }

    /// Crea un libro con una copia de las fotos, en el orden dado.
    pub fn crear_de_fotos(&mut self, titulo: &str, fotos: &[PathBuf]) -> Result<IdLibro> {
        if fotos.is_empty() {
            bail!("Elige al menos una foto");
        }
        self.crear(titulo, false, fotos.len(), |transaccion, carpeta| {
            copiar_fotos(transaccion, carpeta, fotos)
        })
    }

    fn crear(
        &mut self,
        titulo: &str,
        tiene_pdf: bool,
        paginas: usize,
        copiar: impl FnOnce(&Copia<'_>, &Path) -> Result<()>,
    ) -> Result<IdLibro> {
        let carpetas = self.carpeta.join("libros");
        let transaccion = self.base.transaction()?;
        transaccion.execute(
            "INSERT INTO libro (titulo, tiene_pdf, paginas, abierto, identificador)
             VALUES (?1, ?2, ?3, ?4, lower(hex(randomblob(16))))",
            params![titulo, tiene_pdf, paginas, ahora()],
        )?;
        let id = IdLibro(transaccion.last_insert_rowid());
        let carpeta = carpetas.join(id.0.to_string());
        let copia = Copia {
            transaccion: &transaccion,
            libro: id,
            desde: 0,
        };
        let copiado = fs::create_dir_all(carpeta.join("hojas"))
            .context("No se pudo crear la carpeta del libro")
            .and_then(|()| copiar(&copia, &carpeta));
        if let Err(error) = copiado {
            // Sin el original no hay libro: no se deja nada a medias.
            let _ = fs::remove_dir_all(&carpeta);
            return Err(error);
        }
        transaccion.commit()?;
        Ok(id)
    }

    /// Agrega fotos al final del libro.
    pub fn agregar_fotos(&mut self, id: IdLibro, fotos: &[PathBuf]) -> Result<()> {
        let carpeta = self.carpeta_de(id);
        let transaccion = self.base.transaction()?;
        let desde = transaccion.query_row(
            "SELECT count(*) FROM foto WHERE libro = ?1",
            [id.0],
            |fila| fila.get(0),
        )?;
        let copia = Copia {
            transaccion: &transaccion,
            libro: id,
            desde,
        };
        copiar_fotos(&copia, &carpeta, fotos)?;
        transaccion.execute(
            "UPDATE libro SET paginas = paginas + ?2, pausado = 0 WHERE id = ?1",
            params![id.0, fotos.len()],
        )?;
        transaccion.commit()?;
        Ok(())
    }

    /// Un número que no cambia aunque cambien el título o el autor.
    pub fn identificador(&self, id: IdLibro) -> Result<String> {
        self.base
            .query_row(
                "SELECT identificador FROM libro WHERE id = ?1",
                [id.0],
                |f| f.get(0),
            )
            .optional()?
            .context("Ese libro ya no está en la biblioteca")
    }

    pub fn cambiar_ficha(&self, id: IdLibro, titulo: &str, autor: &str) -> Result<()> {
        let titulo = titulo.trim();
        if titulo.is_empty() {
            bail!("El libro necesita un título");
        }
        self.base.execute(
            "UPDATE libro SET titulo = ?2, autor = ?3 WHERE id = ?1",
            params![id.0, titulo, autor.trim()],
        )?;
        Ok(())
    }

    /// Borra el libro, sus correcciones y sus copias. No se puede deshacer.
    pub fn borrar(&self, id: IdLibro) -> Result<()> {
        self.base
            .execute("DELETE FROM libro WHERE id = ?1", [id.0])?;
        // Windows no deja borrar una imagen que la ventana aún muestra. El libro ya no está en la
        // lista, así que lo que quede se limpia al abrir la app.
        let _ = fs::remove_dir_all(self.carpeta_de(id));
        Ok(())
    }

    /// Borra las carpetas que quedaron de libros que ya no existen.
    pub fn limpiar(&self) -> Result<()> {
        let Ok(carpetas) = fs::read_dir(self.carpeta.join("libros")) else {
            return Ok(());
        };
        for carpeta in carpetas.flatten() {
            let id: Option<i64> = carpeta.file_name().to_str().and_then(|n| n.parse().ok());
            let Some(id) = id else { continue };
            let existe = self
                .base
                .query_row("SELECT 1 FROM libro WHERE id = ?1", [id], |_| Ok(()))
                .optional()?
                .is_some();
            if !existe {
                let _ = fs::remove_dir_all(carpeta.path());
            }
        }
        Ok(())
    }

    /// Borra las imágenes que se pusieron y ya no usa nadie. Al abrir un libro ya no se pueden
    /// recuperar con «Deshacer».
    fn limpiar_imagenes(&self, id: IdLibro, revision: &Revision) {
        let Ok(archivos) = fs::read_dir(self.carpeta_de_imagenes(id)) else {
            return;
        };
        let en_uso: HashSet<&str> = revision.imagenes().collect();
        for archivo in archivos.flatten() {
            let nombre = archivo.file_name();
            if !nombre.to_str().is_some_and(|n| en_uso.contains(n)) {
                let _ = fs::remove_file(archivo.path());
            }
        }
    }

    /// Las páginas tal como se importaron.
    pub fn original(&self, id: IdLibro) -> Result<Original> {
        let carpeta = self.carpeta_de(id);
        let tiene_pdf: bool = self
            .base
            .query_row("SELECT tiene_pdf FROM libro WHERE id = ?1", [id.0], |f| {
                f.get(0)
            })
            .optional()?
            .context("Ese libro ya no está en la biblioteca")?;
        let mut consulta = self
            .base
            .prepare("SELECT archivo FROM foto WHERE libro = ?1 ORDER BY orden")?;
        let fotos = consulta
            .query_map([id.0], |fila| fila.get::<_, String>(0))?
            .map(|archivo| Ok(carpeta.join("original").join(archivo?)))
            .collect::<Result<_>>()?;
        let pdf = carpeta.join("original.pdf");
        Original::abrir(tiene_pdf.then_some(pdf.as_path()), fotos)
    }

    /// Carga el libro y lo pone primero en la biblioteca.
    pub fn retomar(&self, id: IdLibro) -> Result<LibroGuardado> {
        self.base.execute(
            "UPDATE libro SET abierto = ?2 WHERE id = ?1",
            params![id.0, ahora()],
        )?;
        let (lugar, orden): (Option<u64>, Option<String>) = self.base.query_row(
            "SELECT lugar, orden FROM libro WHERE id = ?1",
            [id.0],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )?;
        let orden: Vec<IdPalabra> = match orden {
            Some(orden) => {
                serde_json::from_str(&orden).context("El orden del libro está dañado")?
            }
            None => Vec::new(),
        };

        let mut consulta = self.base.prepare(
            "SELECT numero, pagina, ancho, alto, renglones_perdidos, bloques
             FROM hoja WHERE libro = ?1 ORDER BY numero",
        )?;
        let mut filas = consulta.query([id.0])?;
        let mut hojas = Vec::new();
        while let Some(fila) = filas.next()? {
            let numero: usize = fila.get(0)?;
            let bloques: Vec<u8> = fila.get(5)?;
            hojas.push(HojaGuardada {
                pagina: fila.get(1)?,
                imagen: self.foto_de_la_hoja(id, numero),
                leida: PaginaLeida {
                    ancho: fila.get(2)?,
                    alto: fila.get(3)?,
                    renglones_perdidos: fila.get(4)?,
                    bloques: descomprimir(&bloques)
                        .with_context(|| format!("La hoja {} está dañada", numero + 1))?,
                },
            });
        }

        let mut consulta = self
            .base
            .prepare("SELECT numero, fallo FROM pagina WHERE libro = ?1 ORDER BY numero")?;
        let paginas: Vec<(usize, Option<String>)> = consulta
            .query_map([id.0], |fila| Ok((fila.get(0)?, fila.get(1)?)))?
            .collect::<Result<_, _>>()?;

        let mut consulta = self.base.prepare(
            "SELECT palabra, texto, revisada, empieza_parrafo, tipo, formato, despues_de
             FROM correccion WHERE libro = ?1",
        )?;
        let correcciones: Vec<(IdPalabra, Correccion)> = consulta
            .query_map([id.0], |fila| {
                // Perder una cursiva no es motivo para no abrir el libro.
                let formato: Formato = fila
                    .get::<_, Option<String>>(5)?
                    .and_then(|formato| serde_json::from_str(&formato).ok())
                    .unwrap_or_default();
                let correccion = Correccion {
                    texto: fila.get(1)?,
                    revisada: fila.get(2)?,
                    empieza_parrafo: fila.get(3)?,
                    tipo: fila
                        .get::<_, Option<String>>(4)?
                        .and_then(|nombre| Tipo::de_nombre(&nombre)),
                    estilo: formato.estilo,
                    enfasis: formato.enfasis,
                    imagen: formato.imagen,
                    llamada: formato.llamada,
                    despues_de: fila.get::<_, Option<u64>>(6)?.map(IdPalabra::de_numero),
                };
                Ok((IdPalabra::de_numero(fila.get(0)?), correccion))
            })?
            .collect::<Result<_, _>>()?;

        let mut consulta = self
            .base
            .prepare("SELECT palabra FROM vocabulario WHERE libro = ?1")?;
        let vocabulario: Vec<String> = consulta
            .query_map([id.0], |fila| fila.get(0))?
            .collect::<Result<_, _>>()?;

        let revision = Revision::restaurar(correcciones, vocabulario, orden);
        self.limpiar_imagenes(id, &revision);
        Ok(LibroGuardado {
            hojas,
            revision,
            siguiente: paginas.last().map_or(1, |(numero, _)| numero + 1),
            fallidas: paginas
                .into_iter()
                .filter_map(|(numero, fallo)| Some((numero, fallo?)))
                .collect(),
            lugar: lugar.map(IdPalabra::de_numero),
        })
    }

    /// Guarda una página leída con sus hojas, todo o nada. `desde` es el número de la primera hoja.
    pub fn guardar_pagina(
        &mut self,
        id: IdLibro,
        pagina: usize,
        desde: usize,
        hojas: &[&PaginaLeida],
    ) -> Result<()> {
        let transaccion = self.base.transaction()?;
        for (i, hoja) in hojas.iter().enumerate() {
            transaccion.execute(
                "INSERT INTO hoja VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id.0,
                    desde + i,
                    pagina,
                    hoja.ancho,
                    hoja.alto,
                    hoja.renglones_perdidos,
                    comprimir(&hoja.bloques)?
                ],
            )?;
        }
        transaccion.execute(
            "INSERT INTO pagina (libro, numero) VALUES (?1, ?2)",
            params![id.0, pagina],
        )?;
        transaccion.commit()?;
        Ok(())
    }

    pub fn guardar_fallo(&self, id: IdLibro, pagina: usize, fallo: &str) -> Result<()> {
        self.base.execute(
            "INSERT INTO pagina (libro, numero, fallo) VALUES (?1, ?2, ?3)",
            params![id.0, pagina, fallo],
        )?;
        Ok(())
    }

    /// Guarda lo que cambió en la revisión y cuántas dudas quedan.
    pub fn guardar_revision(
        &mut self,
        id: IdLibro,
        cambios: &Guardable,
        dudas: usize,
    ) -> Result<()> {
        let transaccion = self.base.transaction()?;
        for (palabra, correccion) in &cambios.palabras {
            match correccion {
                Some(c) => {
                    let formato = Formato {
                        enfasis: c.enfasis,
                        estilo: c.estilo,
                        imagen: c.imagen.clone(),
                        llamada: c.llamada,
                    };
                    let formato = (formato != Formato::default())
                        .then(|| serde_json::to_string(&formato))
                        .transpose()?;
                    transaccion
                        .prepare_cached(
                            "INSERT OR REPLACE INTO correccion
                             (libro, palabra, texto, revisada, empieza_parrafo, tipo, formato,
                              despues_de)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        )?
                        .execute(params![
                            id.0,
                            palabra.numero(),
                            c.texto,
                            c.revisada,
                            c.empieza_parrafo,
                            c.tipo.map(Tipo::nombre),
                            formato,
                            c.despues_de.map(IdPalabra::numero),
                        ])?
                }
                None => transaccion
                    .prepare_cached("DELETE FROM correccion WHERE libro = ?1 AND palabra = ?2")?
                    .execute(params![id.0, palabra.numero()])?,
            };
        }
        for (palabra, agregada) in &cambios.vocabulario {
            let orden = match agregada {
                true => "INSERT OR IGNORE INTO vocabulario VALUES (?1, ?2)",
                false => "DELETE FROM vocabulario WHERE libro = ?1 AND palabra = ?2",
            };
            transaccion.execute(orden, params![id.0, palabra])?;
        }
        if let Some(orden) = &cambios.orden {
            let orden = (!orden.is_empty())
                .then(|| serde_json::to_string(orden))
                .transpose()?;
            transaccion.execute(
                "UPDATE libro SET orden = ?2 WHERE id = ?1",
                params![id.0, orden],
            )?;
        }
        transaccion.execute(
            "UPDATE libro SET dudas = ?2 WHERE id = ?1",
            params![id.0, dudas],
        )?;
        transaccion.commit()?;
        Ok(())
    }

    pub fn configuracion(&self) -> Result<Configuracion> {
        let guardada: Option<String> = self
            .base
            .query_row("SELECT valor FROM configuracion", [], |f| f.get(0))
            .optional()?;
        // Perder lo que se eligió no es motivo para no abrir la app.
        Ok(guardada
            .and_then(|valor| serde_json::from_str(&valor).ok())
            .unwrap_or_default())
    }

    /// La guarda con sus medidas dentro de lo posible, y la devuelve como quedó.
    pub fn guardar_configuracion(&self, nueva: Configuracion) -> Result<Configuracion> {
        let nueva = nueva.dentro_de_lo_posible();
        self.base.execute(
            "INSERT OR REPLACE INTO configuracion VALUES (1, ?1)",
            [serde_json::to_string(&nueva)?],
        )?;
        Ok(nueva)
    }

    /// Cómo sale este libro: como todos, salvo en lo que se le cambió.
    pub fn ajustes_de_exportar(&self, id: IdLibro) -> Result<AjustesDeExportar> {
        let propios: Option<String> = self
            .base
            .query_row("SELECT exportar FROM libro WHERE id = ?1", [id.0], |f| {
                f.get(0)
            })
            .optional()?
            .context("Ese libro ya no está en la biblioteca")?;
        let generales = self.configuracion()?.exportar;
        let propios: Map<String, Value> = propios
            .and_then(|ajustes| serde_json::from_str(&ajustes).ok())
            .unwrap_or_default();
        let mut todos = en_partes(&generales)?;
        todos.extend(propios);
        Ok(serde_json::from_value(Value::Object(todos)).unwrap_or(generales))
    }

    /// Guarda solo en qué se distingue de los demás libros. Así, lo que no se le cambió sigue a la
    /// configuración aunque esta cambie después.
    pub fn guardar_ajustes_de_exportar(
        &self,
        id: IdLibro,
        ajustes: &AjustesDeExportar,
    ) -> Result<()> {
        let generales = en_partes(&self.configuracion()?.exportar)?;
        let mut propios = en_partes(ajustes)?;
        propios.retain(|nombre, valor| generales.get(nombre) != Some(valor));
        let propios = (!propios.is_empty())
            .then(|| serde_json::to_string(&propios))
            .transpose()?;
        self.base.execute(
            "UPDATE libro SET exportar = ?2 WHERE id = ?1",
            params![id.0, propios],
        )?;
        Ok(())
    }

    /// Dónde van las imágenes con las que se reemplazan las de la foto.
    pub fn carpeta_de_imagenes(&self, id: IdLibro) -> PathBuf {
        self.carpeta_de(id).join("imagenes")
    }

    /// Qué imagen de [`Biblioteca::carpeta_de_imagenes`] se ve en la biblioteca. Sin ninguna, la foto
    /// de la primera página.
    pub fn guardar_cubierta(&self, id: IdLibro, cubierta: Option<&str>) -> Result<()> {
        self.base.execute(
            "UPDATE libro SET cubierta = ?2 WHERE id = ?1",
            params![id.0, cubierta],
        )?;
        Ok(())
    }

    pub fn guardar_dudas(&self, id: IdLibro, dudas: usize) -> Result<()> {
        self.base.execute(
            "UPDATE libro SET dudas = ?2 WHERE id = ?1",
            params![id.0, dudas],
        )?;
        Ok(())
    }

    pub fn guardar_lugar(&self, id: IdLibro, lugar: IdPalabra) -> Result<()> {
        self.base.execute(
            "UPDATE libro SET lugar = ?2 WHERE id = ?1",
            params![id.0, lugar.numero()],
        )?;
        Ok(())
    }

    pub fn pausar(&self, id: IdLibro, pausado: bool) -> Result<()> {
        self.base.execute(
            "UPDATE libro SET pausado = ?2 WHERE id = ?1",
            params![id.0, pausado],
        )?;
        Ok(())
    }

    pub fn carpeta_de(&self, id: IdLibro) -> PathBuf {
        self.carpeta.join("libros").join(id.0.to_string())
    }

    pub fn foto_de_la_hoja(&self, id: IdLibro, hoja: usize) -> PathBuf {
        self.carpeta_de(id)
            .join("hojas")
            .join(format!("{hoja:04}.jpg"))
    }
}

const FICHA: &str = "
    SELECT libro.*,
        (SELECT count(*) FROM pagina WHERE pagina.libro = libro.id) AS leidas,
        (SELECT count(fallo) FROM pagina WHERE pagina.libro = libro.id) AS fallidas,
        (SELECT count(*) FROM correccion WHERE correccion.libro = libro.id AND revisada)
            AS corregidas,
        (SELECT pagina FROM hoja WHERE hoja.libro = libro.id
            AND hoja.numero = libro.lugar / 100000) AS donde
    FROM libro";

struct Copia<'a> {
    transaccion: &'a Transaction<'a>,
    libro: IdLibro,
    /// Cuántas fotos tiene ya el libro.
    desde: usize,
}

fn copiar_fotos(copia: &Copia<'_>, carpeta: &Path, fotos: &[PathBuf]) -> Result<()> {
    let destino = carpeta.join("original");
    fs::create_dir_all(&destino).context("No se pudo crear la carpeta del libro")?;
    for (i, foto) in fotos.iter().enumerate() {
        let orden = copia.desde + i;
        let extension = foto.extension().unwrap_or_default().to_string_lossy();
        let archivo = format!("{orden:04}.{}", extension.to_lowercase());
        fs::copy(foto, destino.join(&archivo))
            .with_context(|| format!("No se pudo copiar la foto {}", foto.display()))?;
        copia.transaccion.execute(
            "INSERT INTO foto VALUES (?1, ?2, ?3)",
            params![copia.libro.0, orden, archivo],
        )?;
    }
    Ok(())
}

/// Cada ajuste con su nombre, para compararlos uno por uno.
fn en_partes(ajustes: &AjustesDeExportar) -> Result<Map<String, Value>> {
    match serde_json::to_value(ajustes)? {
        Value::Object(partes) => Ok(partes),
        _ => bail!("Los ajustes de exportar no tienen nombre"),
    }
}

/// «noches_blancas.pdf» se llama «noches blancas» hasta que alguien le ponga su título.
fn titulo_de(ruta: &Path) -> String {
    let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let limpio = nombre.replace('_', " ");
    match limpio.trim() {
        "" => "Libro sin título".to_string(),
        titulo => titulo.to_string(),
    }
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn comprimir(bloques: &[Bloque]) -> Result<Vec<u8>> {
    let mut destino = DeflateEncoder::new(Vec::new(), Compression::default());
    destino.write_all(&serde_json::to_vec(bloques)?)?;
    Ok(destino.finish()?)
}

fn descomprimir(datos: &[u8]) -> Result<Vec<Bloque>> {
    let mut texto = Vec::new();
    DeflateDecoder::new(datos).read_to_end(&mut texto)?;
    Ok(serde_json::from_slice(&texto)?)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::dudas::pruebas::diccionario;
    use crate::formato::{Alineacion, CambioDeEstilo};
    use crate::libro::Libro;
    use crate::ocr::pruebas::renglon;
    use crate::revision::{Accion, ParrafoRevisado, Sentido};

    /// Una carpeta que se borra al terminar la prueba.
    struct Temporal(PathBuf);

    impl Temporal {
        fn nueva(nombre: &str) -> Self {
            let carpeta =
                std::env::temp_dir().join(format!("tyto-{nombre}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&carpeta);
            fs::create_dir_all(&carpeta).unwrap();
            Self(carpeta)
        }

        fn foto(&self, nombre: &str) -> PathBuf {
            let ruta = self.0.join(nombre);
            image::RgbImage::new(4, 6).save(&ruta).unwrap();
            ruta
        }

        fn biblioteca(&self) -> Biblioteca {
            Biblioteca::abrir(&self.0.join("biblioteca")).unwrap()
        }
    }

    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pagina(texto: &str) -> PaginaLeida {
        let renglon = renglon(texto, 0.0, 0.0);
        PaginaLeida {
            ancho: 400,
            alto: 600,
            renglones_perdidos: 0,
            bloques: vec![Bloque {
                tipo: Tipo::Texto,
                caja: renglon.caja(),
                renglones: vec![renglon],
            }],
        }
    }

    fn textos(guardado: LibroGuardado) -> Vec<String> {
        let mut libro = Libro::default();
        for hoja in guardado.hojas {
            libro.agregar(hoja.leida.bloques, &diccionario());
        }
        guardado
            .revision
            .ver(libro.parrafos(), &diccionario())
            .iter()
            .map(ParrafoRevisado::texto)
            .collect()
    }

    #[test]
    fn cerrar_a_la_mitad_no_pierde_nada() {
        let t = Temporal::nueva("cerrar");
        let fotos = [t.foto("1.png"), t.foto("2.png"), t.foto("3.png")];
        let id;
        {
            let mut b = t.biblioteca();
            id = b.crear_de_fotos("Prueba", &fotos).unwrap();
            b.guardar_pagina(id, 1, 0, &[&pagina("dijo montana.")])
                .unwrap();
            b.guardar_fallo(id, 2, "Se dañó").unwrap();

            let mut guardado = b.retomar(id).unwrap();
            let mut libro = Libro::default();
            for hoja in &guardado.hojas {
                libro.agregar(hoja.leida.bloques.clone(), &diccionario());
            }
            let vista = guardado.revision.ver(libro.parrafos(), &diccionario());
            let palabra = vista[0].palabras[1].id;
            let cambios = guardado.revision.aplicar(
                Accion::Escribir {
                    id: palabra,
                    texto: "montaña.".into(),
                },
                &vista,
            );
            b.guardar_revision(id, &cambios, 0).unwrap();
            b.guardar_lugar(id, palabra).unwrap();
        }
        // Otra sesión, sin haber cerrado nada con cuidado.
        let b = t.biblioteca();
        let ficha = b.ficha(id).unwrap();
        assert_eq!((ficha.paginas, ficha.leidas, ficha.corregidas), (3, 2, 1));
        assert_eq!(ficha.fallidas, 1);
        assert_eq!(ficha.pagina, Some(1));
        let guardado = b.retomar(id).unwrap();
        assert_eq!(guardado.siguiente, 3);
        assert_eq!(guardado.fallidas, [(2, "Se dañó".to_string())]);
        assert!(guardado.lugar.is_some());
        assert_eq!(textos(guardado), ["dijo montaña."]);
        assert_eq!(b.original(id).unwrap().paginas(), 3);
    }

    #[test]
    fn actualiza_una_biblioteca_vieja_sin_perder_nada() {
        let t = Temporal::nueva("vieja");
        let carpeta = t.0.join("biblioteca");
        fs::create_dir_all(&carpeta).unwrap();
        let base = Connection::open(carpeta.join("biblioteca.sqlite")).unwrap();
        base.execute_batch(&format!(
            "{} PRAGMA user_version = 1;
             INSERT INTO libro (titulo, tiene_pdf, paginas, abierto) VALUES ('Viejo', 0, 1, 0);
             INSERT INTO correccion VALUES (1, 7, 'montaña', 1, NULL);",
            VERSIONES[0]
        ))
        .unwrap();
        drop(base);
        let b = t.biblioteca();
        let ficha = &b.fichas().unwrap()[0];
        assert_eq!((ficha.titulo.as_str(), ficha.corregidas), ("Viejo", 1));
        assert_eq!(b.identificador(ficha.id).unwrap().len(), 32);
        assert!(b.retomar(ficha.id).is_ok());
    }

    #[test]
    fn recuerda_que_un_parrafo_es_titulo() {
        let t = Temporal::nueva("tipo");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        b.guardar_pagina(id, 1, 0, &[&pagina("Primera noche")])
            .unwrap();
        let ver = |guardado: &LibroGuardado| {
            let mut libro = Libro::default();
            libro.agregar(guardado.hojas[0].leida.bloques.clone(), &diccionario());
            guardado.revision.ver(libro.parrafos(), &diccionario())
        };
        let mut guardado = b.retomar(id).unwrap();
        let vista = ver(&guardado);
        let cambio = Accion::CambiarTipo {
            ids: vec![vista[0].palabras[1].id],
            tipo: Tipo::Titulo,
        };
        let cambios = guardado.revision.aplicar(cambio, &vista);
        b.guardar_revision(id, &cambios, 0).unwrap();
        assert_eq!(ver(&b.retomar(id).unwrap())[0].tipo, Tipo::Titulo);
    }

    #[test]
    fn recuerda_lo_que_se_hizo_en_el_editor() {
        let t = Temporal::nueva("editor");
        let mut b = t.biblioteca();
        let id = b
            .crear_de_fotos("Prueba", &[t.foto("1.png"), t.foto("2.png")])
            .unwrap();
        b.guardar_pagina(id, 1, 0, &[&pagina("dijo montaña.")])
            .unwrap();
        b.guardar_pagina(id, 2, 1, &[&pagina("Pasa.")]).unwrap();
        let ver = |guardado: &LibroGuardado| {
            let mut libro = Libro::default();
            for hoja in &guardado.hojas {
                libro.agregar(hoja.leida.bloques.clone(), &diccionario());
            }
            guardado.revision.ver(libro.parrafos(), &diccionario())
        };
        let mut guardado = b.retomar(id).unwrap();
        // El número del párrafo es el de su primera palabra.
        let primera = ver(&guardado)[0].id;
        for accion in [
            Accion::EscribirParrafos {
                desde: primera,
                hasta: primera,
                textos: vec!["dijo montaña.".into(), "Un párrafo nuevo.".into()],
            },
            Accion::DarEstilo {
                ids: vec![primera],
                estilo: CambioDeEstilo::Alineacion(Some(Alineacion::Centro)),
            },
            Accion::DarEnfasis {
                ids: vec![primera],
                cursiva: Some(true),
                negrita: None,
            },
            Accion::DarTamano {
                ids: vec![primera],
                tamano: Some(125),
            },
            Accion::AgregarImagenes {
                despues_de: Some(primera),
                archivos: vec!["nueva-1.jpg".into()],
            },
            Accion::MoverParrafos {
                ids: vec![primera],
                sentido: Sentido::Abajo,
            },
        ] {
            let vista = ver(&guardado);
            let cambios = guardado.revision.aplicar(accion, &vista);
            b.guardar_revision(id, &cambios, 0).unwrap();
        }
        let antes = ver(&guardado);
        let textos: Vec<String> = antes.iter().map(ParrafoRevisado::texto).collect();
        assert_eq!(textos, ["", "dijo montaña.", "Un párrafo nuevo.", "Pasa."]);
        assert_eq!(antes[1].estilo.alineacion, Some(Alineacion::Centro));
        assert!(antes[1].palabras[0].enfasis.cursiva);
        assert_eq!(antes[1].palabras[0].enfasis.tamano, Some(125));
        assert_eq!(antes[0].tipo, Tipo::Imagen);
        assert_eq!(antes[0].imagen.as_deref(), Some("nueva-1.jpg"));
        drop(b);
        assert_eq!(ver(&t.biblioteca().retomar(id).unwrap()), antes);
    }

    #[test]
    fn cada_libro_recuerda_solo_lo_que_se_le_cambio() {
        let t = Temporal::nueva("exportar");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        let mut ajustes = b.ajustes_de_exportar(id).unwrap();
        assert_eq!(ajustes, AjustesDeExportar::default());
        ajustes.margenes.interior = 25.3;
        ajustes.cubierta = Some(false);
        b.guardar_ajustes_de_exportar(id, &ajustes).unwrap();
        assert_eq!(t.biblioteca().ajustes_de_exportar(id).unwrap(), ajustes);

        // Lo que no se le cambió sigue a la configuración.
        let mut general = b.configuracion().unwrap();
        general.exportar.tamano = 12.0;
        general.exportar.margenes.interior = 30.0;
        b.guardar_configuracion(general.clone()).unwrap();
        let esperados = AjustesDeExportar {
            tamano: 12.0,
            ..ajustes
        };
        assert_eq!(b.ajustes_de_exportar(id).unwrap(), esperados);

        // Y si vuelve a ser como todos, la sigue en todo.
        b.guardar_ajustes_de_exportar(id, &general.exportar)
            .unwrap();
        general.exportar.margenes.interior = 15.0;
        b.guardar_configuracion(general.clone()).unwrap();
        assert_eq!(b.ajustes_de_exportar(id).unwrap(), general.exportar);
    }

    #[test]
    fn guarda_la_configuracion_con_medidas_posibles() {
        let t = Temporal::nueva("configuracion");
        let b = t.biblioteca();
        assert_eq!(b.configuracion().unwrap(), Configuracion::default());
        let mut nueva = Configuracion {
            letra: 200,
            leer_al_agregar: false,
            ..Configuracion::default()
        };
        nueva.exportar.tamano = f32::INFINITY;
        nueva.exportar.margenes.superior = 1.0;
        nueva.exportar.cubierta = Some(true);
        let guardada = b.guardar_configuracion(nueva).unwrap();
        assert_eq!((guardada.letra, guardada.exportar.tamano), (32, 10.5));
        assert_eq!(guardada.exportar.margenes.superior, 10.0);
        assert_eq!(guardada.exportar.cubierta, None);
        assert_eq!(t.biblioteca().configuracion().unwrap(), guardada);
    }

    /// Una biblioteca de la versión anterior guardaba todos los ajustes del libro, no solo los suyos.
    #[test]
    fn entiende_los_ajustes_de_antes() {
        let t = Temporal::nueva("ajustes-de-antes");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        let antes = r#"{"notas_al_final":false,"margenes":{"interior":25.0,"exterior":15.0,"superior":20.0,"inferior":20.0}}"#;
        b.base
            .execute("UPDATE libro SET exportar = ?1", [antes])
            .unwrap();
        let ajustes = b.ajustes_de_exportar(id).unwrap();
        assert!(!ajustes.notas_al_final && ajustes.indice);
        assert_eq!(ajustes.margenes.interior, 25.0);
    }

    #[test]
    fn la_portada_es_la_imagen_que_se_puso() {
        let t = Temporal::nueva("cubierta");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        fs::write(b.carpeta_de(id).join("portada.jpg"), "foto").unwrap();
        let nombre = |b: &Biblioteca| {
            let portada = b.ficha(id).unwrap().portada.unwrap();
            portada.file_name().unwrap().to_str().unwrap().to_string()
        };
        b.guardar_cubierta(id, Some("1-1.jpg")).unwrap();
        // Si la imagen se perdió, queda la foto.
        assert_eq!(nombre(&b), "portada.jpg");
        fs::create_dir_all(b.carpeta_de_imagenes(id)).unwrap();
        fs::write(b.carpeta_de_imagenes(id).join("1-1.jpg"), "otra").unwrap();
        assert_eq!(nombre(&t.biblioteca()), "1-1.jpg");
        b.guardar_cubierta(id, None).unwrap();
        assert_eq!(nombre(&b), "portada.jpg");
    }

    #[test]
    fn deshacer_tambien_se_guarda() {
        let t = Temporal::nueva("deshacer");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        b.guardar_pagina(id, 1, 0, &[&pagina("dijo Ibáñez.")])
            .unwrap();
        let mut guardado = b.retomar(id).unwrap();
        let mut libro = Libro::default();
        libro.agregar(guardado.hojas.remove(0).leida.bloques, &diccionario());
        let vista = guardado.revision.ver(libro.parrafos(), &diccionario());
        let palabra = vista[0].palabras[1].id;
        for accion in [
            Accion::AgregarAlVocabulario { id: palabra },
            Accion::Deshacer,
        ] {
            let cambios = guardado.revision.aplicar(accion, &vista);
            b.guardar_revision(id, &cambios, 1).unwrap();
        }
        let filas = |tabla: &str| -> i64 {
            b.base
                .query_row(&format!("SELECT count(*) FROM {tabla}"), [], |f| f.get(0))
                .unwrap()
        };
        assert_eq!((filas("correccion"), filas("vocabulario")), (0, 0));
    }

    #[test]
    fn agrega_fotos_al_final() {
        let t = Temporal::nueva("agregar");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        b.pausar(id, true).unwrap();
        b.agregar_fotos(id, &[t.foto("2.png"), t.foto("3.png")])
            .unwrap();
        assert_eq!(b.original(id).unwrap().paginas(), 3);
        assert!(!b.ficha(id).unwrap().pausado);
    }

    #[test]
    fn si_no_se_puede_copiar_no_queda_nada() {
        let t = Temporal::nueva("copiar");
        let mut b = t.biblioteca();
        let fotos = [t.foto("1.png"), t.0.join("no-existe.png")];
        assert!(b.crear_de_fotos("Prueba", &fotos).is_err());
        assert!(b.fichas().unwrap().is_empty());
        let libros = fs::read_dir(t.0.join("biblioteca/libros")).map_or(0, |c| c.count());
        assert_eq!(libros, 0);
    }

    #[test]
    fn borra_el_libro_y_no_repite_su_numero() {
        let t = Temporal::nueva("borrar");
        let mut b = t.biblioteca();
        let foto = t.foto("1.png");
        let id = b
            .crear_de_fotos("Prueba", std::slice::from_ref(&foto))
            .unwrap();
        b.guardar_pagina(id, 1, 0, &[&pagina("Pasa.")]).unwrap();
        b.borrar(id).unwrap();
        assert!(b.ficha(id).is_err());
        assert!(!b.carpeta_de(id).exists());
        assert!(foto.exists(), "la foto de quien usa Tyto no se toca");
        assert_ne!(b.crear_de_fotos("Otro", &[foto]).unwrap(), id);
    }

    #[test]
    fn limpia_las_carpetas_sin_libro() {
        let t = Temporal::nueva("limpiar");
        let mut b = t.biblioteca();
        let id = b.crear_de_fotos("Prueba", &[t.foto("1.png")]).unwrap();
        let huerfana = t.0.join("biblioteca/libros/99");
        fs::create_dir_all(&huerfana).unwrap();
        b.limpiar().unwrap();
        assert!(!huerfana.exists());
        assert!(b.carpeta_de(id).exists());
    }

    #[test]
    fn el_ultimo_abierto_va_primero() {
        let t = Temporal::nueva("orden");
        let mut b = t.biblioteca();
        let foto = [t.foto("1.png")];
        let uno = b.crear_de_fotos("Uno", &foto).unwrap();
        b.crear_de_fotos("Dos", &foto).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        b.retomar(uno).unwrap();
        let titulos: Vec<String> = b.fichas().unwrap().into_iter().map(|f| f.titulo).collect();
        assert_eq!(titulos, ["Uno", "Dos"]);
    }

    #[test]
    fn el_titulo_sale_del_nombre_del_archivo() {
        assert_eq!(
            titulo_de(Path::new("/x/noches_blancas.pdf")),
            "noches blancas"
        );
        assert_eq!(titulo_de(Path::new(" .pdf")), "Libro sin título");
    }

    #[test]
    fn no_abre_una_biblioteca_mas_nueva() {
        let t = Temporal::nueva("version");
        t.biblioteca()
            .base
            .pragma_update(None, "user_version", VERSIONES.len() + 1)
            .unwrap();
        assert!(Biblioteca::abrir(&t.0.join("biblioteca")).is_err());
    }
}
