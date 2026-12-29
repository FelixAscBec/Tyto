//! Lo que la ventana le puede pedir a Tyto.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State, Theme};
#[cfg(target_os = "macos")]
use tauri::{WebviewWindow, window::Color};
use tyto_nucleo::biblioteca::{Ficha, IdLibro};
use tyto_nucleo::busqueda::Consulta;
use tyto_nucleo::configuracion::{Apariencia, Configuracion, FormatoDeLibro};
use tyto_nucleo::formato::{AjustesDeExportar, Letra};
use tyto_nucleo::impresion::{LugarImpreso, VistaPrevia};
use tyto_nucleo::letras::{self, LetraInstalada};
use tyto_nucleo::original::{abrir_foto, es_foto, es_pdf, ordenar_por_nombre};
use tyto_nucleo::parrafos::IdPalabra;
use tyto_nucleo::revision::{Accion, Detalle};
use tyto_nucleo::{epub, impresion};

use crate::abierto::{Aviso, LibroAbierto, Resultados, Resumen};
use crate::estado::{Donde, Estado, abrir, cargar_modelos};
use crate::fotos;

/// Lo que ve la ventana si algo falla: el mensaje con sus causas.
type Respuesta<T> = Result<T, String>;

fn explicar(error: anyhow::Error) -> String {
    format!("{error:#}")
}

// Biblioteca

#[tauri::command(async)]
pub fn biblioteca(estado: State<'_, Estado>) -> Respuesta<Vec<Ficha>> {
    abrir(&estado.biblioteca).fichas().map_err(explicar)
}

#[tauri::command(async)]
pub fn crear_de_pdf(estado: State<'_, Estado>, ruta: PathBuf) -> Respuesta<IdLibro> {
    let crear = || {
        if !es_pdf(&ruta) {
            bail!("Ese archivo no es un PDF");
        }
        let id = abrir(&estado.biblioteca).crear_de_pdf(&ruta)?;
        preparar(&estado, id)?;
        Ok(id)
    };
    crear().map_err(explicar)
}

#[tauri::command(async)]
pub fn crear_de_fotos(
    estado: State<'_, Estado>,
    titulo: String,
    rutas: Vec<PathBuf>,
) -> Respuesta<IdLibro> {
    let crear = || {
        let titulo = titulo.trim();
        if titulo.is_empty() {
            bail!("El libro necesita un título");
        }
        let id = abrir(&estado.biblioteca).crear_de_fotos(titulo, &rutas)?;
        preparar(&estado, id)?;
        Ok(id)
    };
    crear().map_err(explicar)
}

/// Lo que le falta a un libro recién creado.
fn preparar(estado: &Estado, id: IdLibro) -> Result<()> {
    poner_portada(estado, id);
    let biblioteca = abrir(&estado.biblioteca);
    if !biblioteca.configuracion()?.leer_al_agregar {
        biblioteca.pausar(id, true)?;
    }
    Ok(())
}

/// Un libro sin portada sigue siendo un libro: si falla, se queda sin ella.
fn poner_portada(estado: &Estado, id: IdLibro) {
    let (original, carpeta) = {
        let biblioteca = abrir(&estado.biblioteca);
        (biblioteca.original(id), biblioteca.carpeta_de(id))
    };
    let _ = original
        .and_then(|original| original.imagen(0))
        .and_then(|foto| {
            let portada = fotos::reducir(&foto, fotos::ALTO_DE_PORTADA);
            fotos::guardar(&portada, &carpeta.join("portada.jpg"))
        });
}

#[tauri::command(async)]
pub fn cambiar_ficha(
    estado: State<'_, Estado>,
    id: IdLibro,
    titulo: String,
    autor: String,
) -> Respuesta<()> {
    abrir(&estado.biblioteca)
        .cambiar_ficha(id, &titulo, &autor)
        .map_err(explicar)
}

#[tauri::command(async)]
pub fn borrar_libro(estado: State<'_, Estado>, id: IdLibro) -> Respuesta<()> {
    let mut abierto = abrir(&estado.libro);
    let _turno;
    if abierto.as_ref().is_some_and(|libro| abrir(libro).id == id) {
        estado.detener();
        // Espera a que termine la página que se está leyendo, o la guardaría en un libro borrado.
        _turno = abrir(&estado.turno_de_leer);
        *abierto = None;
    }
    abrir(&estado.biblioteca).borrar(id).map_err(explicar)
}

// Fotos sueltas

/// Deja solo las fotos, ordenadas por nombre.
#[tauri::command(async)]
pub fn ordenar_fotos(rutas: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut fotos: Vec<PathBuf> = rutas.into_iter().filter(|ruta| es_foto(ruta)).collect();
    ordenar_por_nombre(&mut fotos);
    fotos
}

/// Una copia chica en JPG: no todas las ventanas saben mostrar una foto HEIC.
#[tauri::command(async)]
pub fn miniatura(app: AppHandle, ruta: PathBuf) -> Respuesta<PathBuf> {
    let crear = || {
        let carpeta = app.path().app_cache_dir()?.join("miniaturas");
        fs::create_dir_all(&carpeta).context("No se pudo crear la carpeta de miniaturas")?;
        // Si la foto cambió, su miniatura también.
        let mut firma = DefaultHasher::new();
        ruta.hash(&mut firma);
        let datos = fs::metadata(&ruta)?;
        (datos.len(), datos.modified().ok()).hash(&mut firma);
        let archivo = carpeta.join(format!("{:016x}.jpg", firma.finish()));
        if !archivo.is_file() {
            let foto = abrir_foto(&ruta)?;
            fotos::guardar(&fotos::reducir(&foto, fotos::ALTO_DE_MINIATURA), &archivo)?;
        }
        Ok(archivo)
    };
    crear().map_err(explicar)
}

// Lectura

/// Muestra el libro y sigue leyendo lo que falte, salvo que esté en pausa.
#[tauri::command]
pub fn abrir_libro(app: AppHandle, id: IdLibro, avisos: Channel<Aviso>) {
    let alto = app.state::<Estado>().detener();
    std::thread::spawn(move || {
        let estado = app.state::<Estado>();
        let retomar = || {
            let diccionario = estado.diccionario(&app)?;
            // Si es el mismo libro que se estaba leyendo, su última página tiene que quedar guardada.
            let abierto = abrir(&estado.libro).clone();
            if abierto.is_some_and(|libro| abrir(&libro).id == id) {
                drop(abrir(&estado.turno_de_leer));
            }
            let biblioteca = estado.biblioteca.clone();
            LibroAbierto::retomar(id, biblioteca, diccionario, avisos.clone())
        };
        let libro = match retomar() {
            Ok(libro) => Arc::new(Mutex::new(libro)),
            Err(error) => {
                let mensaje = explicar(error);
                // Si la ventana ya se cerró, no hay a quién avisar.
                let _ = avisos.send(Aviso::Error { mensaje });
                return;
            }
        };
        // Si mientras cargaba se abrió otro libro, este no debe reemplazarlo.
        if alto.load(Ordering::Relaxed) {
            return;
        }
        *abrir(&estado.libro) = Some(libro.clone());
        leer(&app, &libro, &alto);
    });
}

#[tauri::command(async)]
pub fn pausar(estado: State<'_, Estado>) -> Respuesta<()> {
    estado.detener();
    estado
        .con_el_libro(|libro| abrir(&estado.biblioteca).pausar(libro.id, true))
        .map_err(explicar)
}

#[tauri::command(async)]
pub fn seguir_leyendo(app: AppHandle, estado: State<'_, Estado>) -> Respuesta<()> {
    estado
        .con_el_libro(|libro| abrir(&estado.biblioteca).pausar(libro.id, false))
        .map_err(explicar)?;
    reanudar(&app, &estado);
    Ok(())
}

#[tauri::command(async)]
pub fn agregar_fotos(
    app: AppHandle,
    estado: State<'_, Estado>,
    rutas: Vec<PathBuf>,
) -> Respuesta<()> {
    let id = estado
        .con_el_libro(|libro| Ok(libro.id))
        .map_err(explicar)?;
    abrir(&estado.biblioteca)
        .agregar_fotos(id, &rutas)
        .map_err(explicar)?;
    reanudar(&app, &estado);
    Ok(())
}

fn reanudar(app: &AppHandle, estado: &Estado) {
    let alto = estado.detener();
    let Some(libro) = abrir(&estado.libro).clone() else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || leer(&app, &libro, &alto));
}

/// Lee las páginas que faltan, una por una, y guarda cada una al terminarla.
fn leer(app: &AppHandle, libro: &Mutex<LibroAbierto>, alto: &AtomicBool) {
    let estado = app.state::<Estado>();
    // Quien leía antes termina primero su página: así ninguna se lee dos veces.
    let _turno = abrir(&estado.turno_de_leer);
    let leido = leer_lo_que_falta(app, &estado, libro, alto);
    let libro = abrir(libro);
    // Si la ventana ya se cerró, no hay a quién avisar.
    let _ = libro.avisar_avance(false);
    if let Err(error) = leido {
        libro.avisar_lectura_detenida(&error);
    }
}

fn leer_lo_que_falta(
    app: &AppHandle,
    estado: &Estado,
    libro: &Mutex<LibroAbierto>,
    alto: &AtomicBool,
) -> Result<()> {
    let (id, primera) = {
        let libro = abrir(libro);
        (libro.id, libro.siguiente)
    };
    let (original, ficha) = {
        let biblioteca = abrir(&estado.biblioteca);
        (biblioteca.original(id)?, biblioteca.ficha(id)?)
    };
    if ficha.pausado || primera > original.paginas() || alto.load(Ordering::Relaxed) {
        return Ok(());
    }
    abrir(libro).avisar_avance(true)?;
    let modelos = cargar_modelos(app)?;
    for pagina in primera..=original.paginas() {
        if alto.load(Ordering::Relaxed) {
            break;
        }
        // Leer tarda segundos: el libro queda libre mientras tanto para corregir.
        let leidas = original
            .imagen(pagina - 1)
            .and_then(|foto| modelos.leer(foto));
        let mut libro = abrir(libro);
        match leidas {
            Ok(leidas) => libro.agregar(pagina, leidas)?,
            // Una página dañada no debe costar el libro entero.
            Err(error) => libro.agregar_fallo(pagina, explicar(error))?,
        }
        libro.avisar_avance(true)?;
    }
    Ok(())
}

// Revisión

/// Devuelve la versión del texto que ya incluye el cambio.
#[tauri::command(async)]
pub fn revisar(estado: State<'_, Estado>, accion: Accion, version: u64) -> Respuesta<u64> {
    estado
        .con_el_libro(|libro| libro.revisar(accion, version))
        .map_err(explicar)
}

/// Copia la imagen elegida y la pone en lugar de la de la foto.
#[tauri::command(async)]
pub fn reemplazar_imagen(
    estado: State<'_, Estado>,
    id: IdPalabra,
    ruta: PathBuf,
) -> Respuesta<u64> {
    estado
        .con_el_libro(|libro| libro.reemplazar_imagen(id, &ruta))
        .map_err(explicar)
}

/// Copia las imágenes elegidas y las pone detrás de un párrafo, o al principio del libro.
#[tauri::command(async)]
pub fn agregar_imagenes(
    estado: State<'_, Estado>,
    despues_de: Option<IdPalabra>,
    rutas: Vec<PathBuf>,
) -> Respuesta<u64> {
    estado
        .con_el_libro(|libro| libro.agregar_imagenes(despues_de, &rutas))
        .map_err(explicar)
}

#[tauri::command(async)]
pub fn detalle(estado: State<'_, Estado>, id: IdPalabra) -> Respuesta<Option<Detalle>> {
    estado
        .con_el_libro(|libro| Ok(libro.detalle(id)))
        .map_err(explicar)
}

#[tauri::command(async)]
pub fn buscar(estado: State<'_, Estado>, consulta: Consulta) -> Respuesta<Resultados> {
    estado
        .con_el_libro(|libro| Ok(libro.buscar(&consulta)))
        .map_err(explicar)
}

/// Recuerda en qué palabra se quedó quien revisa.
#[tauri::command(async)]
pub fn recordar_lugar(estado: State<'_, Estado>, id: IdPalabra) -> Respuesta<()> {
    estado
        .con_el_libro(|libro| abrir(&estado.biblioteca).guardar_lugar(libro.id, id))
        .map_err(explicar)
}

// Exportar

#[tauri::command(async)]
pub fn resumen(estado: State<'_, Estado>, cubierta: Option<bool>) -> Respuesta<Resumen> {
    estado
        .con_el_libro(|libro| libro.resumen(cubierta))
        .map_err(explicar)
}

/// Guarda el libro y devuelve la ruta en la que quedó.
#[tauri::command(async)]
pub fn exportar(
    estado: State<'_, Estado>,
    ruta: PathBuf,
    formato: FormatoDeLibro,
    ajustes: AjustesDeExportar,
) -> Respuesta<PathBuf> {
    let exportar = || {
        // Componer tarda: el libro queda libre mientras tanto para seguir leyendo y corrigiendo.
        let edicion = estado.con_el_libro(|libro| {
            let edicion = libro.edicion(Some(ajustes))?;
            libro.recordar_ajustes(&edicion.ajustes)?;
            Ok(edicion)
        })?;
        let (datos, extension) = match formato {
            FormatoDeLibro::Epub => {
                let mut destino = Cursor::new(Vec::new());
                epub::escribir(&edicion, &impresion::portada(&edicion)?, &mut destino)?;
                (destino.into_inner(), "epub")
            }
            FormatoDeLibro::Pdf => (impresion::pdf(&edicion)?, "pdf"),
        };
        let ruta = con_extension(ruta, extension);
        guardar_completo(&ruta, &datos)
            .with_context(|| format!("No se pudo guardar {}", ruta.display()))?;
        Ok(ruta)
    };
    exportar().map_err(explicar)
}

/// En Linux el diálogo de guardar no agrega la extensión, así que tampoco avisó si ya existía.
fn con_extension(ruta: PathBuf, extension: &str) -> PathBuf {
    if ruta
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        return ruta;
    }
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|n| match n {
            1 => ruta.with_file_name(format!("{nombre}.{extension}")),
            _ => ruta.with_file_name(format!("{nombre} ({n}).{extension}")),
        })
        .find(|ruta| !ruta.exists())
        .unwrap_or(ruta)
}

/// Lo escribe aparte y luego lo pone en su lugar: si algo falla, el archivo anterior sigue intacto.
fn guardar_completo(ruta: &Path, datos: &[u8]) -> Result<()> {
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let provisional = ruta.with_file_name(format!(".{nombre}.parcial"));
    let guardado = fs::write(&provisional, datos).and_then(|()| fs::rename(&provisional, ruta));
    if guardado.is_err() {
        let _ = fs::remove_file(&provisional);
    }
    Ok(guardado?)
}

#[tauri::command(async)]
pub fn mostrar_en_carpeta(ruta: PathBuf) -> Respuesta<()> {
    tauri_plugin_opener::reveal_item_in_dir(ruta).map_err(|e| e.to_string())
}

// Vista previa

/// Qué PDF se quiere ver. Lo que no se dice va como está guardado.
#[derive(Deserialize)]
pub struct PedidoDeVista {
    ajustes: Option<AjustesDeExportar>,
    titulo: Option<String>,
    autor: Option<String>,
    /// La palabra en la que se está trabajando, para mostrar dónde quedó.
    lugar: Option<IdPalabra>,
}

#[derive(Serialize)]
pub struct VistaCompuesta {
    /// Con qué número se piden sus páginas.
    turno: u64,
    paginas: usize,
    /// De cada página, en milímetros.
    ancho: f32,
    alto: f32,
    lugar: LugarImpreso,
}

/// Compone el PDF sin guardarlo. No devuelve nada si se cerró mientras tanto.
#[tauri::command(async)]
pub fn componer_vista(
    estado: State<'_, Estado>,
    donde: Donde,
    pedido: PedidoDeVista,
) -> Respuesta<Option<VistaCompuesta>> {
    let componer = || {
        let turno = estado.pedir_vista(donde);
        // Componer tarda: el libro queda libre mientras tanto para seguir leyendo.
        let (mut edicion, cerca) = estado.con_el_libro(|libro| {
            let cerca = pedido
                .lugar
                .map(|lugar| libro.cerca_de(lugar))
                .transpose()?;
            Ok((libro.edicion(pedido.ajustes)?, cerca.unwrap_or_default()))
        })?;
        if let Some(titulo) = pedido.titulo.filter(|titulo| !titulo.is_empty()) {
            edicion.titulo = titulo;
        }
        if let Some(autor) = pedido.autor {
            edicion.autor = autor;
        }
        let vista = VistaPrevia::componer(&edicion)?;
        let (ancho, alto) = edicion.ajustes.hoja.medidas();
        let compuesta = VistaCompuesta {
            turno,
            paginas: vista.paginas(),
            ancho,
            alto,
            lugar: el_primero(&vista, &cerca),
        };
        let se_quedo = estado.poner_vista(donde, turno, vista);
        Ok(se_quedo.then_some(compuesta))
    };
    componer().map_err(explicar)
}

fn el_primero(vista: &VistaPrevia, parrafos: &[IdPalabra]) -> LugarImpreso {
    let mut lugares = parrafos.iter().filter_map(|id| vista.lugar_de(*id));
    lugares.next().unwrap_or(LugarImpreso::PRINCIPIO)
}

/// Dónde quedó el párrafo de esta palabra.
#[tauri::command(async)]
pub fn lugar_en_vista(
    estado: State<'_, Estado>,
    turno: u64,
    palabra: IdPalabra,
) -> Respuesta<LugarImpreso> {
    let buscar = || {
        let cerca = estado.con_el_libro(|libro| libro.cerca_de(palabra))?;
        Ok(el_primero(&*estado.vista(turno)?, &cerca))
    };
    buscar().map_err(explicar)
}

/// Una página de la vista previa, en PNG.
#[tauri::command(async)]
pub fn pagina_de_vista(
    estado: State<'_, Estado>,
    turno: u64,
    numero: usize,
    ancho: u32,
) -> Respuesta<Response> {
    let dibujar = || Ok(Response::new(estado.vista(turno)?.pagina(numero, ancho)?));
    dibujar().map_err(explicar)
}

#[tauri::command(async)]
pub fn cerrar_vista(estado: State<'_, Estado>, donde: Donde) {
    estado.cerrar_vista(donde);
}

// Configuración

#[tauri::command(async)]
pub fn configuracion(estado: State<'_, Estado>) -> Respuesta<Configuracion> {
    abrir(&estado.biblioteca).configuracion().map_err(explicar)
}

#[tauri::command]
pub fn configuracion_de_fabrica() -> Configuracion {
    Configuracion::default()
}

/// Las letras de la computadora que se pueden usar en el PDF.
#[tauri::command(async)]
pub fn letras_instaladas() -> Vec<LetraInstalada> {
    letras::instaladas()
}

/// Unos renglones con esa letra, en PNG.
#[tauri::command(async)]
pub fn muestra_de_letra(letra: Letra, ancho: u32) -> Respuesta<Response> {
    impresion::muestra(&letra, ancho)
        .map(Response::new)
        .map_err(explicar)
}

/// Guarda la configuración y la devuelve como quedó.
#[tauri::command(async)]
pub fn configurar(
    app: AppHandle,
    estado: State<'_, Estado>,
    nueva: Configuracion,
) -> Respuesta<Configuracion> {
    let guardada = abrir(&estado.biblioteca)
        .guardar_configuracion(nueva)
        .map_err(explicar)?;
    vestir(&app, guardada.apariencia);
    if abrir(&estado.libro).is_some() {
        estado
            .con_el_libro(|libro| libro.poner_llamadas_elevadas(guardada.llamadas_elevadas))
            .map_err(explicar)?;
    }
    Ok(guardada)
}

/// Pone clara u oscura la ventana entera, también su barra.
pub fn vestir(app: &AppHandle, apariencia: Apariencia) {
    let tema = match apariencia {
        Apariencia::Sistema => None,
        Apariencia::Clara => Some(Theme::Light),
        Apariencia::Oscura => Some(Theme::Dark),
    };
    app.set_theme(tema);
    #[cfg(target_os = "macos")]
    if let Some(ventana) = app.get_webview_window("main") {
        // La ventana lleva su propia cuenta: sin esto diría el tema de antes.
        match ventana.set_theme(tema).and_then(|()| ventana.theme()) {
            Ok(tema) => pintar_barra(&ventana, tema),
            Err(error) => eprintln!("No se supo si la ventana es clara u oscura: {error}"),
        }
    }
}

/// En macOS la barra del título es transparente y deja ver el fondo de la ventana.
#[cfg(target_os = "macos")]
pub fn pintar_barra(ventana: &WebviewWindow, tema: Theme) {
    let color = match tema {
        Theme::Dark => Color(0x16, 0x19, 0x1f, 0xff),
        _ => Color(0xec, 0xea, 0xe4, 0xff),
    };
    if let Err(error) = ventana.set_background_color(Some(color)) {
        eprintln!("No se pudo pintar la barra de la ventana: {error}");
    }
}

/// Abre la carpeta de la biblioteca, para copiarla a otro lado.
#[tauri::command(async)]
pub fn mostrar_biblioteca(app: AppHandle) -> Respuesta<()> {
    let carpeta = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri_plugin_opener::open_path(carpeta, None::<&str>).map_err(|e| e.to_string())
}

// Acerca de Tyto

/// La licencia de Tyto y las de todo lo que lleva dentro.
#[tauri::command(async)]
pub fn licencias(app: AppHandle) -> Respuesta<String> {
    let leer = || {
        let carpeta = app.path().resource_dir()?.join("recursos/licencias");
        let textos = [
            "permiso.txt",
            "LICENSE",
            "componentes.txt",
            "onnxruntime.txt",
        ]
        .iter()
        .map(|archivo| fs::read_to_string(carpeta.join(archivo)))
        .collect::<Result<Vec<_>, _>>()
        .context("No se encontraron las licencias")?;
        Ok(textos.join("\n\n"))
    };
    leer().map_err(explicar)
}

#[tauri::command(async)]
pub fn ver_codigo() -> Respuesta<()> {
    tauri_plugin_opener::open_url(env!("CARGO_PKG_REPOSITORY"), None::<&str>)
        .map_err(|e| e.to_string())
}
