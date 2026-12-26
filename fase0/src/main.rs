//! Fase 0 de Tyto: medir qué tan bien lee el OCR antes de construir la aplicación.
//!
//! En pantalla solo salen cifras. El texto de los libros se guarda en `resultados/`, fuera de git.

mod degradar;
mod metricas;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use degradar::Dano;
use image::RgbImage;
use metricas::{Paso, alinear_palabras, comparar_letras, normalizar};
use serde::{Deserialize, Serialize};
use tyto_nucleo::disposicion::Tipo;
use tyto_nucleo::dudas::{
    Diccionario, LETRA_DUDOSA, LETRA_OMITIDA, SEGURA, formas_completas, sin_puntuacion,
};
use tyto_nucleo::edicion::{self, Archivo, Edicion, Pieza, Portada};
use tyto_nucleo::formato::AjustesDeExportar;
use tyto_nucleo::libro::{LectorDeLibros, Libro};
use tyto_nucleo::ocr::{Ajustes, Caja, Lector, Renglon, renglones_perdidos};
use tyto_nucleo::original::{abrir_foto, es_foto, ordenar_por_nombre};
use tyto_nucleo::parrafos::Parrafo;
use tyto_nucleo::pdf::ArchivoPdf;
use tyto_nucleo::revision::{Duda, Revision};
use tyto_nucleo::{epub, impresion};

#[derive(Parser)]
#[command(version, about)]
struct Opciones {
    #[command(subcommand)]
    orden: Orden,
    /// Carpeta con los modelos y el diccionario.
    #[arg(long, global = true, default_value = "recursos")]
    recursos: PathBuf,
}

#[derive(Subcommand)]
enum Orden {
    /// Lee fotos y guarda el texto y las dudas de cada una.
    Leer {
        carpeta: PathBuf,
        #[command(flatten)]
        ajustes: Ajustes,
        #[arg(long, default_value = "fase0/resultados/lecturas")]
        salida: PathBuf,
    },
    /// Compara la lectura con la transcripción correcta: `foto.jpg` junto a `foto.txt`.
    Medir {
        carpeta: PathBuf,
        #[command(flatten)]
        ajustes: Ajustes,
        #[arg(long, default_value = "fase0/resultados/medicion.json")]
        salida: PathBuf,
    },
    /// Arma los párrafos de un PDF o de una carpeta de fotos, como si fueran páginas seguidas.
    Libro {
        origen: PathBuf,
        /// Primera página del PDF, contando desde 1.
        #[arg(long, default_value_t = 1)]
        desde: usize,
        /// Cuántas páginas leer.
        #[arg(long)]
        paginas: Option<usize>,
        #[arg(long, default_value = "fase0/resultados/libro.txt")]
        salida: PathBuf,
        /// Guarda también el EPUB y el PDF, junto al texto.
        #[arg(long)]
        exportar: bool,
    },
    /// Hace el EPUB y el PDF de un libro ya armado, para revisar cómo quedan.
    Exportar {
        #[arg(default_value = "fase0/muestra/edicion.json")]
        edicion: PathBuf,
        #[arg(long, default_value = "fase0/resultados/muestra")]
        salida: PathBuf,
    },
    /// Compara los párrafos de cada foto con los correctos: `foto.jpg` junto a `foto.parrafos.txt`.
    Parrafos { carpeta: PathBuf },
    /// Cuenta cuántos errores se marcan y si la sugerencia es la correcta. Usa `foto.parrafos.txt`.
    Revision { carpeta: PathBuf },
    /// Prueba varios umbrales de duda con lo que guardó `medir`.
    Umbral { mediciones: Vec<PathBuf> },
    /// Crea fotos simuladas a partir de páginas limpias en PNG.
    Degradar { limpias: PathBuf, salida: PathBuf },
    /// Lee la página de muestra y falla si el resultado no es bueno. Sirve para probar cada sistema.
    Humo {
        #[arg(long, default_value = "fase0/muestra")]
        muestra: PathBuf,
        /// Error máximo aceptado, en porcentaje de letras.
        #[arg(long, default_value_t = 2.0)]
        maximo: f64,
    },
}

#[derive(Serialize, Deserialize)]
struct Pagina {
    foto: String,
    ajustes: Ajustes,
    segundos: f64,
    letras: usize,
    errores: usize,
    /// Palabras del libro que el OCR no vio. No se pueden resaltar porque no están en el texto.
    perdidas: usize,
    palabras: Vec<PalabraMedida>,
    /// Pares «correcta» y «leída», con las veces que pasó.
    confusiones: Vec<(Option<char>, Option<char>, usize)>,
}

#[derive(Serialize, Deserialize)]
struct PalabraMedida {
    leida: String,
    correcta: Option<String>,
    /// Lo único que falta es el signo `¡`, que el modelo no conoce. Se resuelve aparte.
    solo_falta_admiracion: bool,
    confianza: f32,
    omitida: f32,
    en_diccionario: bool,
}

impl PalabraMedida {
    fn mal(&self) -> bool {
        self.correcta.as_deref() != Some(&self.leida) && !self.solo_falta_admiracion
    }
}

/// Una página leída. Una foto del libro abierto trae dos.
#[derive(Serialize)]
struct Lectura {
    ancho: u32,
    alto: u32,
    renglones: Vec<Renglon>,
}

fn main() -> Result<()> {
    let opciones = Opciones::parse();
    match &opciones.orden {
        Orden::Leer {
            carpeta,
            ajustes,
            salida,
        } => leer(&opciones, carpeta, *ajustes, salida),
        Orden::Medir {
            carpeta,
            ajustes,
            salida,
        } => {
            let paginas = medir(&opciones, carpeta, *ajustes)?;
            guardar(salida, &paginas)?;
            println!("\nDetalle en {}", salida.display());
            Ok(())
        }
        Orden::Libro {
            origen,
            desde,
            paginas,
            salida,
            exportar,
        } => libro(&opciones, origen, *desde, *paginas, salida, *exportar),
        Orden::Exportar { edicion, salida } => {
            let mut libro: Edicion = serde_json::from_str(&fs::read_to_string(edicion)?)?;
            let carpeta = edicion.parent().unwrap_or(Path::new(""));
            for imagen in &mut libro.imagenes {
                *imagen = carpeta.join(&*imagen);
            }
            exportar(&libro, salida)
        }
        Orden::Parrafos { carpeta } => parrafos(&opciones, carpeta).map(|_| ()),
        Orden::Revision { carpeta } => revision(&opciones, carpeta),
        Orden::Umbral { mediciones } => umbral(mediciones),
        Orden::Degradar { limpias, salida } => simular(limpias, salida),
        Orden::Humo { muestra, maximo } => {
            let paginas = medir(&opciones, muestra, Ajustes::default())?;
            let error = porcentaje(
                paginas.iter().map(|p| p.errores).sum(),
                paginas.iter().map(|p| p.letras).sum(),
            );
            if error > *maximo {
                bail!("error de {error:.2} %, el máximo es {maximo:.2} %");
            }
            println!();
            if !parrafos(&opciones, muestra)? {
                bail!("los párrafos de la muestra no salieron como se espera");
            }
            println!(
                "\nLa lectura funciona en {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            Ok(())
        }
    }
}

fn leer(opciones: &Opciones, carpeta: &Path, ajustes: Ajustes, salida: &Path) -> Result<()> {
    let lector = Lector::nuevo(&opciones.recursos.join("modelos"), ajustes)?;
    let diccionario = Diccionario::abrir(&opciones.recursos.join("diccionario"))?;
    fs::create_dir_all(salida)?;
    println!(
        "{:<20} {:>7} {:>9} {:>8} {:>14} {:>12} {:>9} {:>8}",
        "foto",
        "páginas",
        "renglones",
        "palabras",
        "no reconocidas",
        "letra dudosa",
        "huecos",
        "segundos"
    );
    let mut total = [0usize; 6];
    let mut tiempo = 0.0;
    let fila = |titulo: &str, n: [usize; 6], segundos: f64| {
        println!(
            "{titulo:<20} {:>7} {:>9} {:>8} {:>6} {:>5.1} % {:>4} {:>5.1} % {:>9} {segundos:>8.1}",
            n[0],
            n[1],
            n[2],
            n[3],
            porcentaje(n[3], n[2]),
            n[4],
            porcentaje(n[4], n[2]),
            n[5],
        );
    };
    for ruta in fotos(carpeta)? {
        let nombre = nombre(&ruta);
        let (lecturas, segundos) = leer_foto(&lector, &ruta)?;
        let mut cuenta = [lecturas.len(), 0, 0, 0, 0, 0];
        let mut textos = Vec::new();
        for lectura in &lecturas {
            let formas = formas_completas(&lectura.renglones);
            cuenta[1] += lectura.renglones.len();
            cuenta[2] += formas.len();
            cuenta[3] += formas
                .iter()
                .filter(|(_, f)| !diccionario.reconoce(f))
                .count();
            cuenta[4] += formas
                .iter()
                .filter(|(p, _)| p.confianza_minima() < LETRA_DUDOSA || p.omitida() > LETRA_OMITIDA)
                .count();
            cuenta[5] += renglones_perdidos(&lectura.renglones);
            textos.extend(lectura.renglones.iter().map(Renglon::texto));
        }
        fila(&nombre, cuenta, segundos);
        for (suma, n) in total.iter_mut().zip(cuenta) {
            *suma += n;
        }
        tiempo += segundos;
        fs::write(salida.join(format!("{nombre}.txt")), textos.join("\n"))?;
        guardar(&salida.join(format!("{nombre}.json")), &lecturas)?;
    }
    fila("TOTAL", total, tiempo);
    println!("\nTextos en {}", salida.display());
    Ok(())
}

fn abrir(opciones: &Opciones) -> Result<(LectorDeLibros, Diccionario)> {
    let recursos = &opciones.recursos;
    Ok((
        LectorDeLibros::abrir(&recursos.join("modelos"), Ajustes::default())?,
        Diccionario::abrir(&recursos.join("diccionario"))?,
    ))
}

fn leer_foto(lector: &Lector, ruta: &Path) -> Result<(Vec<Lectura>, f64)> {
    let foto = abrir_foto(ruta)?;
    let inicio = Instant::now();
    let mut lecturas = Vec::new();
    for pagina in lector.preparar(foto)? {
        lecturas.push(Lectura {
            ancho: pagina.width(),
            alto: pagina.height(),
            renglones: lector.leer(&pagina)?,
        });
    }
    Ok((lecturas, inicio.elapsed().as_secs_f64()))
}

fn medir(opciones: &Opciones, carpeta: &Path, ajustes: Ajustes) -> Result<Vec<Pagina>> {
    let inicio = Instant::now();
    let lector = Lector::nuevo(&opciones.recursos.join("modelos"), ajustes)?;
    let diccionario = Diccionario::abrir(&opciones.recursos.join("diccionario"))?;
    println!(
        "Modelo {}, cargado en {:.1} s. Signo ¡ en su alfabeto: {}",
        ajustes.modelo.nombre(),
        inicio.elapsed().as_secs_f64(),
        if lector.conoce('¡') { "sí" } else { "no" }
    );
    println!(
        "{:<28} {:>7} {:>8} {:>8} {:>9} {:>9} {:>9}",
        "foto", "letras", "error", "sin ¡", "mal", "perdidas", "segundos"
    );
    let mut paginas = Vec::new();
    for ruta in fotos(carpeta)? {
        let transcripcion = ruta.with_extension("txt");
        if !transcripcion.is_file() {
            println!("{:<28} sin transcripción, la salto", nombre(&ruta));
            continue;
        }
        let correcto = fs::read_to_string(&transcripcion)?;
        let (lecturas, segundos) = leer_foto(&lector, &ruta)?;
        let renglones: Vec<Renglon> = lecturas.into_iter().flat_map(|l| l.renglones).collect();
        let pagina = comparar(
            nombre(&ruta),
            &correcto,
            &renglones,
            &diccionario,
            (ajustes, segundos),
        );
        imprimir_fila(&pagina.foto, std::slice::from_ref(&pagina));
        paginas.push(pagina);
    }
    if paginas.is_empty() {
        bail!(
            "no hay fotos con transcripción en {}. Pon foto.txt junto a foto.jpg",
            carpeta.display()
        );
    }
    imprimir_fila("TOTAL", &paginas);

    let mut confusiones: BTreeMap<_, usize> = BTreeMap::new();
    for (correcta, leida, veces) in paginas.iter().flat_map(|p| &p.confusiones) {
        *confusiones.entry((*correcta, *leida)).or_default() += veces;
    }
    let mut confusiones: Vec<_> = confusiones.into_iter().collect();
    confusiones.sort_by_key(|(_, veces)| std::cmp::Reverse(*veces));
    let ver = |c: Option<char>| c.map_or("nada".into(), |c| format!("«{c}»"));
    let lista: Vec<String> = confusiones
        .iter()
        .take(12)
        .map(|((a, b), n)| format!("{} → {} ×{n}", ver(*a), ver(*b)))
        .collect();
    println!("Confusiones: {}", lista.join(", "));
    Ok(paginas)
}

fn comparar(
    foto: String,
    correcto: &str,
    renglones: &[Renglon],
    diccionario: &Diccionario,
    (ajustes, segundos): (Ajustes, f64),
) -> Pagina {
    let leido: Vec<String> = renglones.iter().map(Renglon::texto).collect();
    let letras = comparar_letras(correcto, &leido.join("\n"));

    let formas = formas_completas(renglones);
    let correctas: Vec<String> = correcto.split_whitespace().map(normalizar).collect();
    let leidas: Vec<String> = formas.iter().map(|(p, _)| normalizar(&p.texto())).collect();
    let mut perdidas = 0;
    let mut palabras = Vec::new();
    for paso in alinear_palabras(&correctas, &leidas) {
        let (correcta, j) = match paso {
            Paso::Falta(_) => {
                perdidas += 1;
                continue;
            }
            Paso::Pareja(i, j) => (Some(correctas[i].clone()), j),
            Paso::Sobra(j) => (None, j),
        };
        let (palabra, forma) = &formas[j];
        palabras.push(PalabraMedida {
            solo_falta_admiracion: correcta
                .as_ref()
                .is_some_and(|c| c.contains('¡') && c.replace('¡', "") == leidas[j]),
            leida: leidas[j].clone(),
            correcta,
            confianza: palabra.confianza_minima(),
            omitida: palabra.omitida(),
            en_diccionario: diccionario.reconoce(forma),
        });
    }
    Pagina {
        foto,
        ajustes,
        segundos,
        letras: letras.total,
        errores: letras.errores,
        perdidas,
        palabras,
        confusiones: letras
            .confusiones
            .into_iter()
            .map(|((a, b), n)| (a, b, n))
            .collect(),
    }
}

fn imprimir_fila(titulo: &str, paginas: &[Pagina]) {
    let suma = |f: fn(&Pagina) -> usize| paginas.iter().map(f).sum::<usize>();
    let letras = suma(|p| p.letras);
    let errores = suma(|p| p.errores);
    let admiracion = suma(|p| {
        p.confusiones
            .iter()
            .filter(|(correcta, _, _)| *correcta == Some('¡'))
            .map(|(_, _, n)| n)
            .sum()
    });
    println!(
        "{titulo:<28} {letras:>7} {:>6.2} % {:>6.2} % {:>4}/{:<4} {:>9} {:>9.1}",
        porcentaje(errores, letras),
        porcentaje(errores - admiracion, letras),
        suma(|p| p.palabras.iter().filter(|p| p.mal()).count()),
        suma(|p| p.palabras.len()),
        suma(|p| p.perdidas),
        paginas.iter().map(|p| p.segundos).sum::<f64>(),
    );
}

/// Para cada umbral: cuántos errores se resaltan y cuántas palabras buenas se marcan de más.
fn umbral(mediciones: &[PathBuf]) -> Result<()> {
    let mut palabras = Vec::new();
    for ruta in mediciones {
        let texto = fs::read_to_string(ruta)
            .with_context(|| format!("no pude abrir {}", ruta.display()))?;
        let paginas: Vec<Pagina> = serde_json::from_str(&texto)?;
        palabras.extend(paginas.into_iter().flat_map(|p| p.palabras));
    }
    let malas = palabras.iter().filter(|p| p.mal()).count();
    let buenas = palabras.len() - malas;
    println!("{} palabras, {malas} mal leídas\n", palabras.len());

    let fila = |titulo: &str, marca: &dyn Fn(&PalabraMedida) -> bool| {
        let aciertos = palabras.iter().filter(|p| p.mal() && marca(p)).count();
        let de_mas = palabras.iter().filter(|p| !p.mal() && marca(p)).count();
        println!(
            "{titulo:<44} {aciertos:>4}/{malas:<4} {:>5.1} % {de_mas:>6} {:>5.1} %",
            porcentaje(aciertos, malas),
            porcentaje(de_mas, buenas)
        );
    };
    println!(
        "{:<44} {:>9} {:>7} {:>6} {:>7}",
        "señal", "errores", "", "de más", ""
    );
    fila("solo diccionario (rojo)", &|p| !p.en_diccionario);
    for u in [0.5, 0.7, 0.8, 0.85, 0.9, 0.95, 0.98, 0.99] {
        fila(&format!("solo confianza de letra < {u}"), &|p| {
            p.confianza < u
        });
    }
    for o in [0.02, 0.05, 0.1, 0.2, 0.3] {
        fila(&format!("solo letra omitida > {o}"), &|p| p.omitida > o);
    }
    println!();
    for u in [0.8, 0.85, 0.9, 0.95, 0.98] {
        for o in [1.0, 0.1] {
            let titulo = if o == 1.0 {
                format!("diccionario o confianza < {u}")
            } else {
                format!("diccionario o confianza < {u} u omitida > {o}")
            };
            fila(&titulo, &|p| {
                !p.en_diccionario || p.confianza < u || p.omitida > o
            });
        }
    }

    // Un nombre propio no está en el diccionario, pero se repite y se lee con seguridad.
    let mut veces: BTreeMap<&str, usize> = BTreeMap::new();
    for p in palabras.iter().filter(|p| !p.en_diccionario) {
        *veces.entry(sin_puntuacion(&p.leida)).or_default() += 1;
    }
    println!("\nReglas elegidas, y sin marcar las desconocidas que se repiten y se leen bien:");
    for minimo in [2, 3, 4] {
        fila(&format!("se repiten {minimo} veces o más"), &|p| {
            let nombre =
                p.confianza >= SEGURA && veces.get(sin_puntuacion(&p.leida)) >= Some(&minimo);
            (!p.en_diccionario && !nombre)
                || p.confianza < LETRA_DUDOSA
                || p.omitida > LETRA_OMITIDA
        });
    }
    Ok(())
}

fn libro(
    opciones: &Opciones,
    origen: &Path,
    desde: usize,
    cuantas: Option<usize>,
    salida: &Path,
    con_archivos: bool,
) -> Result<()> {
    let (lector, diccionario) = abrir(opciones)?;
    let mut libro = Libro::default();
    let mut anchos: Vec<f32> = Vec::new();
    let recortes = salida.with_extension("imagenes");
    let archivo = |hoja: usize, caja: &Caja| {
        recortes.join(format!("{hoja}-{:.0}-{:.0}.jpg", caja.x0, caja.y0))
    };
    if con_archivos {
        fs::create_dir_all(&recortes)?;
    }
    let mut leer = |titulo: String, foto: RgbImage| -> Result<()> {
        let inicio = Instant::now();
        let antes = libro.parrafos().len();
        for (imagen, pagina) in lector.leer(foto)? {
            if con_archivos {
                for (caja, recorte) in pagina.recortes(&imagen) {
                    recorte.save(archivo(anchos.len(), &caja))?;
                }
            }
            anchos.push(pagina.ancho as f32);
            let tipos: Vec<String> = pagina
                .bloques
                .iter()
                .map(|b| format!("{:?}", b.tipo))
                .collect();
            let huecos = pagina.renglones_perdidos;
            let cambio = libro.agregar(pagina.bloques, &diccionario);
            println!(
                "{titulo:<16} párrafos {antes:>3} → {:<3} cambia desde {cambio:>3}  huecos {huecos}  {:>4.1} s  {}",
                libro.parrafos().len(),
                inicio.elapsed().as_secs_f64(),
                resumir(&tipos)
            );
        }
        Ok(())
    };
    if origen.is_dir() {
        for ruta in fotos(origen)?
            .into_iter()
            .skip(desde - 1)
            .take(cuantas.unwrap_or(usize::MAX))
        {
            leer(nombre(&ruta), abrir_foto(&ruta)?)?;
        }
    } else {
        let pdf = ArchivoPdf::abrir(origen)?;
        let hasta = cuantas.map_or(pdf.paginas(), |n| (desde - 1 + n).min(pdf.paginas()));
        for i in desde - 1..hasta {
            leer(format!("página {}", i + 1), pdf.imagen(i)?)?;
        }
    }
    if let Some(carpeta) = salida.parent() {
        fs::create_dir_all(carpeta)?;
    }
    fs::write(salida, escribir(libro.parrafos()))?;
    println!(
        "\n{} párrafos en {}",
        libro.parrafos().len(),
        salida.display()
    );

    let inicio = Instant::now();
    let vista = Revision::default().ver(libro.parrafos(), &diccionario);
    let tardo = inicio.elapsed().as_millis();
    let palabras: Vec<_> = vista.iter().flat_map(|p| &p.palabras).collect();
    let cuenta = |es: fn(&Duda) -> bool| {
        palabras
            .iter()
            .filter(|p| p.duda.as_ref().is_some_and(es))
            .count()
    };
    println!(
        "{} palabras: {} desconocidas, {} con letras dudosas y {} signos por proponer ({tardo} ms)",
        palabras.len(),
        cuenta(|d| matches!(d, Duda::Desconocida)),
        cuenta(|d| matches!(d, Duda::Letras { .. })),
        cuenta(|d| matches!(d, Duda::Signo(_))),
    );

    let (capitulos, imagenes) = edicion::armar(
        &vista,
        &Portada::Letras,
        |hoja| anchos[hoja],
        |parrafo| Archivo {
            ruta: archivo(parrafo.lugar.pagina, &parrafo.lugar.caja),
            proporcion: None,
        },
    );
    let notas = vista.iter().filter(|p| p.tipo == Tipo::Nota).count();
    let sueltas = capitulos
        .iter()
        .flat_map(|c| &c.piezas)
        .filter(|p| matches!(p, Pieza::NotaSuelta { .. }))
        .count();
    println!(
        "{} capítulos con título, {} imágenes y {notas} párrafos de notas: {sueltas} notas sin su llamada",
        capitulos.iter().filter(|c| !c.titulo.is_empty()).count(),
        imagenes.len(),
    );
    if con_archivos {
        let edicion = Edicion {
            titulo: "Prueba".to_string(),
            autor: String::new(),
            identificador: "0".repeat(32),
            portada: Portada::Letras,
            capitulos,
            imagenes,
            ajustes: AjustesDeExportar::default(),
        };
        exportar(&edicion, salida)?;
    }
    Ok(())
}

fn exportar(edicion: &Edicion, salida: &Path) -> Result<()> {
    if let Some(carpeta) = salida.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let inicio = Instant::now();
    let archivo = salida.with_extension("epub");
    let portada = impresion::portada(edicion)?;
    epub::escribir(edicion, &portada, fs::File::create(&archivo)?)?;
    println!(
        "{} en {:.1} s",
        archivo.display(),
        inicio.elapsed().as_secs_f64()
    );
    let inicio = Instant::now();
    let archivo = salida.with_extension("pdf");
    fs::write(&archivo, impresion::pdf(edicion)?)?;
    println!(
        "{} en {:.1} s",
        archivo.display(),
        inicio.elapsed().as_secs_f64()
    );
    Ok(())
}

/// «Texto Texto Texto Nota» se ve como «Texto×3 Nota».
fn resumir(tipos: &[String]) -> String {
    let grupos: Vec<String> = tipos
        .chunk_by(|a, b| a == b)
        .map(|g| match g.len() {
            1 => g[0].clone(),
            n => format!("{}×{n}", g[0]),
        })
        .collect();
    grupos.join(" ")
}

fn escribir(parrafos: &[Parrafo]) -> String {
    parrafos
        .iter()
        .map(|p| format!("[{}] {}\n", nombre_del_tipo(p.tipo), p.texto()))
        .collect()
}

fn nombre_del_tipo(tipo: Tipo) -> String {
    match serde_json::to_value(tipo) {
        Ok(serde_json::Value::String(nombre)) => nombre,
        _ => format!("{tipo:?}"),
    }
}

/// Un párrafo está bien si tiene el mismo tipo y empieza y termina donde debe.
///
/// Devuelve si todos salieron bien.
fn parrafos(opciones: &Opciones, carpeta: &Path) -> Result<bool> {
    let (lector, diccionario) = abrir(opciones)?;
    println!(
        "{:<20} {:>8} {:>8} {:>8}",
        "foto", "bien", "esperados", "de más"
    );
    let (mut bien, mut esperados, mut de_mas) = (0, 0, 0);
    for ruta in fotos(carpeta)? {
        let esperado = ruta.with_extension("parrafos.txt");
        if !esperado.is_file() {
            continue;
        }
        let mut libro = Libro::default();
        for (_, pagina) in lector.leer(abrir_foto(&ruta)?)? {
            libro.agregar(pagina.bloques, &diccionario);
        }
        let leido = escribir(libro.parrafos());
        let salida = Path::new("fase0/resultados/parrafos");
        fs::create_dir_all(salida)?;
        fs::write(salida.join(format!("{}.txt", nombre(&ruta))), &leido)?;
        let esperado = fs::read_to_string(esperado)?;
        let leidos: Vec<&str> = leido.lines().collect();
        // Se toleran los errores del OCR: aquí solo importa dónde se corta.
        let aciertos = esperado
            .lines()
            .filter(|e| {
                leidos.iter().any(|l| {
                    let (tipo, texto) = e.split_once("] ").unwrap_or_default();
                    let (otro_tipo, otro) = l.split_once("] ").unwrap_or_default();
                    let r = comparar_letras(texto, otro);
                    // En una línea corta, dos letras mal ya pasan del 5 %.
                    tipo == otro_tipo && (r.errores <= 3 || porcentaje(r.errores, r.total) < 5.0)
                })
            })
            .count();
        let total = esperado.lines().count();
        println!(
            "{:<20} {aciertos:>8} {total:>8} {:>8}",
            nombre(&ruta),
            leidos.len() - aciertos
        );
        bien += aciertos;
        esperados += total;
        de_mas += leidos.len() - aciertos;
    }
    println!("{:<20} {bien:>8} {esperados:>8} {de_mas:>8}", "TOTAL");
    Ok(bien == esperados && de_mas == 0)
}

fn revision(opciones: &Opciones, carpeta: &Path) -> Result<()> {
    let (lector, diccionario) = abrir(opciones)?;
    println!(
        "{:<20} {:>8} {:>5} {:>9} {:>9} {:>9} {:>7}",
        "foto", "palabras", "mal", "marcadas", "primera", "alguna", "de más"
    );
    let mut total = [0usize; 6];
    let mostrar = |titulo: &str, n: [usize; 6]| {
        println!(
            "{titulo:<20} {:>8} {:>5} {:>9} {:>9} {:>9} {:>7}",
            n[0], n[1], n[2], n[3], n[4], n[5]
        );
    };
    let mut lento = 0.0f64;
    for ruta in fotos(carpeta)? {
        let correcto = ruta.with_extension("parrafos.txt");
        if !correcto.is_file() {
            continue;
        }
        let mut libro = Libro::default();
        for (_, pagina) in lector.leer(abrir_foto(&ruta)?)? {
            libro.agregar(pagina.bloques, &diccionario);
        }
        let revision = Revision::default();
        let vista = revision.ver(libro.parrafos(), &diccionario);
        let leidas: Vec<_> = vista.iter().flat_map(|p| &p.palabras).collect();
        let correctas: Vec<String> = fs::read_to_string(correcto)?
            .lines()
            .filter_map(|l| l.split_once("] "))
            .flat_map(|(_, texto)| texto.split_whitespace())
            .map(normalizar)
            .collect();
        let textos: Vec<String> = leidas.iter().map(|p| normalizar(&p.texto)).collect();
        let mut n = [leidas.len(), 0, 0, 0, 0, 0];
        for paso in alinear_palabras(&correctas, &textos) {
            let (correcta, j) = match paso {
                Paso::Falta(_) => continue,
                Paso::Pareja(i, j) => (correctas[i].as_str(), j),
                Paso::Sobra(j) => ("", j),
            };
            let marcada = leidas[j].duda.is_some();
            if correcta == textos[j] {
                n[5] += usize::from(marcada);
                continue;
            }
            n[1] += 1;
            n[2] += usize::from(marcada);
            let inicio = Instant::now();
            let detalle = revision.detalle(leidas[j].id, libro.parrafos(), &vista, &diccionario);
            lento = lento.max(inicio.elapsed().as_secs_f64());
            // Una sugerencia puede separar dos palabras que el OCR pegó.
            let sirve = |s: &String| s.split(' ').next() == Some(correcta);
            let sugerencias = detalle.map(|d| d.sugerencias).unwrap_or_default();
            n[3] += usize::from(sugerencias.first().is_some_and(sirve));
            n[4] += usize::from(sugerencias.iter().any(sirve));
        }
        mostrar(&nombre(&ruta), n);
        for (suma, n) in total.iter_mut().zip(n) {
            *suma += n;
        }
    }
    mostrar("TOTAL", total);
    println!("La sugerencia más lenta tardó {:.0} ms", lento * 1000.0);
    Ok(())
}

fn simular(limpias: &Path, salida: &Path) -> Result<()> {
    for ruta in fotos(limpias)? {
        let limpia = abrir_foto(&ruta)?;
        for (i, dano) in Dano::TODOS.into_iter().enumerate() {
            let carpeta = salida.join(dano.nombre());
            fs::create_dir_all(&carpeta)?;
            let destino = carpeta.join(format!("{}.jpg", nombre(&ruta)));
            let foto = degradar::degradar(&limpia, dano, 7919 * (i as u32 + 1));
            let mut archivo = std::io::BufWriter::new(fs::File::create(&destino)?);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut archivo, 80)
                .encode_image(&foto)?;
            let transcripcion = ruta.with_extension("txt");
            if transcripcion.is_file() {
                fs::copy(transcripcion, destino.with_extension("txt"))?;
            }
        }
    }
    println!("Fotos simuladas en {}", salida.display());
    Ok(())
}

fn fotos(carpeta: &Path) -> Result<Vec<PathBuf>> {
    let mut rutas = Vec::new();
    for entrada in
        fs::read_dir(carpeta).with_context(|| format!("no pude abrir {}", carpeta.display()))?
    {
        let ruta = entrada?.path();
        if es_foto(&ruta) {
            rutas.push(ruta);
        }
    }
    ordenar_por_nombre(&mut rutas);
    if rutas.is_empty() {
        bail!("no hay fotos en {}", carpeta.display());
    }
    Ok(rutas)
}

fn nombre(ruta: &Path) -> String {
    ruta.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn porcentaje(parte: usize, total: usize) -> f64 {
    100.0 * parte as f64 / total.max(1) as f64
}

fn guardar(ruta: &Path, datos: &impl Serialize) -> Result<()> {
    if let Some(carpeta) = ruta.parent() {
        fs::create_dir_all(carpeta)?;
    }
    fs::write(ruta, serde_json::to_string_pretty(datos)?)?;
    Ok(())
}
