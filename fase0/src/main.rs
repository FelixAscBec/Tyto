//! Fase 0 de Tyto: medir qué tan bien lee el OCR antes de construir la aplicación.
//!
//! En pantalla solo salen cifras. El texto de los libros se guarda en `resultados/`, fuera de git.

mod degradar;
mod dudas;
mod metricas;
mod ocr;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use degradar::Dano;
use dudas::{Diccionario, LETRA_DUDOSA, LETRA_OMITIDA, SEGURA, formas_completas, sin_puntuacion};
use metricas::{Paso, alinear_palabras, comparar_letras, normalizar};
use ocr::{Ajustes, Lector, Modelo, Renglon, abrir_foto, renglones_perdidos};
use serde::{Deserialize, Serialize};

#[derive(Parser)]
#[command(version, about)]
struct Opciones {
    #[command(subcommand)]
    orden: Orden,
    #[arg(long, global = true, default_value = "modelos")]
    modelos: PathBuf,
    #[arg(long, global = true, default_value = "diccionario")]
    diccionario: PathBuf,
}

#[derive(Subcommand)]
enum Orden {
    /// Lee fotos y guarda el texto y las dudas de cada una.
    Leer {
        carpeta: PathBuf,
        #[command(flatten)]
        ajustes: Ajustes,
        #[arg(long, default_value = "resultados/lecturas")]
        salida: PathBuf,
    },
    /// Compara la lectura con la transcripción correcta: `foto.jpg` junto a `foto.txt`.
    Medir {
        carpeta: PathBuf,
        #[command(flatten)]
        ajustes: Ajustes,
        #[arg(long, default_value = "resultados/medicion.json")]
        salida: PathBuf,
    },
    /// Prueba varios umbrales de duda con lo que guardó `medir`.
    Umbral { mediciones: Vec<PathBuf> },
    /// Crea fotos simuladas a partir de páginas limpias en PNG.
    Degradar { limpias: PathBuf, salida: PathBuf },
    /// Lee la página de muestra y falla si el resultado no es bueno. Sirve para probar cada sistema.
    Humo {
        #[arg(long, default_value = "muestra")]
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
        Orden::Umbral { mediciones } => umbral(mediciones),
        Orden::Degradar { limpias, salida } => simular(limpias, salida),
        Orden::Humo { muestra, maximo } => {
            let ajustes = Ajustes {
                modelo: Modelo::Small,
                aplanar: true,
                densos: false,
                minimo_renglon: 0.5,
            };
            let paginas = medir(&opciones, muestra, ajustes)?;
            let error = porcentaje(
                paginas.iter().map(|p| p.errores).sum(),
                paginas.iter().map(|p| p.letras).sum(),
            );
            if error > *maximo {
                bail!("error de {error:.2} %, el máximo es {maximo:.2} %");
            }
            println!(
                "\nEl OCR funciona en {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            Ok(())
        }
    }
}

fn leer(opciones: &Opciones, carpeta: &Path, ajustes: Ajustes, salida: &Path) -> Result<()> {
    let lector = Lector::nuevo(&opciones.modelos, ajustes)?;
    let diccionario = Diccionario::abrir(&opciones.diccionario)?;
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
    let lector = Lector::nuevo(&opciones.modelos, ajustes)?;
    let diccionario = Diccionario::abrir(&opciones.diccionario)?;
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
        let tipo = ruta
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase();
        match tipo.as_str() {
            "jpg" | "jpeg" | "png" | "webp" => rutas.push(ruta),
            "heic" | "heif" => println!("{} es HEIC: conviértela a JPG primero", nombre(&ruta)),
            _ => {}
        }
    }
    rutas.sort();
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
