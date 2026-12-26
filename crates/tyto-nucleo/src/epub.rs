//! El EPUB 3: un ZIP con el texto en XHTML, las imágenes y dos índices.

use std::fmt::Write as _;
use std::fs;
use std::io::{Seek, Write};

use anyhow::{Context, Result};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::edicion::{Capitulo, Edicion, Nota, Pieza, Portada, Trozo, sin_notas};

/// Un archivo muy largo hace lentos a los lectores de tinta: el capítulo sigue en otro.
const TAMANO_DE_ARCHIVO: usize = 200_000;

const CONTENEDOR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="EPUB/libro.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

/// Escribe el libro. `portada` es la imagen en JPG.
pub fn escribir(edicion: &Edicion, portada: &[u8], destino: impl Write + Seek) -> Result<()> {
    let textos = Textos::armar(edicion);
    let mut zip = ZipWriter::new(destino);
    let comprimido = SimpleFileOptions::default();
    // Las fotos ya vienen comprimidas, y el tipo del archivo tiene que ir primero y tal cual.
    let tal_cual = comprimido.compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", tal_cual)?;
    zip.write_all(b"application/epub+zip")?;

    let mut agregar = |nombre: &str, contenido: &str| -> Result<()> {
        zip.start_file(nombre, comprimido)?;
        zip.write_all(contenido.as_bytes())?;
        Ok(())
    };
    agregar("META-INF/container.xml", CONTENEDOR)?;
    agregar("EPUB/libro.opf", &paquete(edicion, &textos)?)?;
    agregar("EPUB/indice.xhtml", &indice(edicion, &textos))?;
    agregar("EPUB/indice.ncx", &indice_antiguo(edicion, &textos))?;
    agregar("EPUB/estilo.css", include_str!("epub.css"))?;
    for (nombre, contenido) in &textos.archivos {
        agregar(&format!("EPUB/{nombre}"), contenido)?;
    }

    zip.start_file("EPUB/portada.jpg", tal_cual)?;
    zip.write_all(portada)?;
    for (i, imagen) in edicion.imagenes.iter().enumerate() {
        let datos =
            fs::read(imagen).with_context(|| format!("No se pudo abrir la imagen {}", i + 1))?;
        zip.start_file(format!("EPUB/{}", archivo_de_imagen(i)), tal_cual)?;
        zip.write_all(&datos)?;
    }
    zip.finish()?;
    Ok(())
}

/// Lo que se puede buscar en el índice.
struct Entrada {
    nombre: String,
    destino: String,
    apartados: Vec<(String, String)>,
}

#[derive(Default)]
struct Textos {
    /// Nombre y contenido, en orden de lectura.
    archivos: Vec<(String, String)>,
    entradas: Vec<Entrada>,
    /// Cuántas notas van. Cada una tiene un número único en todo el libro.
    notas: usize,
    apartados: usize,
}

/// Un archivo a medio escribir, con las notas que le tocan.
#[derive(Default)]
struct Hoja {
    cuerpo: String,
    notas: String,
}

impl Textos {
    fn armar(edicion: &Edicion) -> Self {
        let titulo = escapar(&edicion.titulo);
        let autor = escapar(&edicion.autor);
        let mut textos = Self::default();
        textos.archivos.push((
            "portada.xhtml".to_string(),
            pagina(
                &titulo,
                &format!(
                    r#"<section class="portada" epub:type="cover"><img src="portada.jpg" alt="Portada de {titulo}"/></section>"#
                ),
            ),
        ));
        // Una portada de letras ya dice el título y el autor.
        if matches!(edicion.portada, Portada::Foto { .. }) {
            let mut cuerpo = format!(
                r#"<section class="portadilla" epub:type="titlepage"><h1 class="titulo">{titulo}</h1>"#
            );
            if !autor.is_empty() {
                let _ = write!(cuerpo, "<p>{autor}</p>");
            }
            cuerpo.push_str("</section>");
            textos
                .archivos
                .push(("portadilla.xhtml".to_string(), pagina(&titulo, &cuerpo)));
        }
        for (i, capitulo) in edicion.capitulos.iter().enumerate() {
            textos.agregar_capitulo(i + 1, capitulo, &titulo);
        }
        textos
    }

    fn agregar_capitulo(&mut self, numero: usize, capitulo: &Capitulo, libro: &str) {
        let nombre_de_parte = |parte: usize| match parte {
            1 => format!("capitulo-{numero:03}.xhtml"),
            _ => format!("capitulo-{numero:03}-{parte}.xhtml"),
        };
        let titulo = match capitulo.nombre.as_str() {
            "" => libro.to_string(),
            nombre => escapar(nombre),
        };
        let mut parte = 1;
        let mut hoja = Hoja::default();
        // Un índice no puede ir vacío: si el libro no tiene capítulos, lleva al principio.
        if !capitulo.titulo.is_empty() || self.entradas.is_empty() {
            self.entradas.push(Entrada {
                nombre: titulo.clone(),
                destino: nombre_de_parte(1),
                apartados: Vec::new(),
            });
        }
        if !capitulo.titulo.is_empty() {
            let lineas: Vec<String> = capitulo
                .titulo
                .iter()
                .map(|linea| self.trozos(linea, &mut hoja.notas))
                .collect();
            let _ = writeln!(hoja.cuerpo, "<h1>{}</h1>", lineas.join("<br/>"));
        }
        for pieza in &capitulo.piezas {
            if hoja.cuerpo.len() + hoja.notas.len() > TAMANO_DE_ARCHIVO {
                self.cerrar(nombre_de_parte(parte), &titulo, std::mem::take(&mut hoja));
                parte += 1;
            }
            self.agregar_pieza(pieza, &nombre_de_parte(parte), &mut hoja);
        }
        self.cerrar(nombre_de_parte(parte), &titulo, hoja);
    }

    fn agregar_pieza(&mut self, pieza: &Pieza, archivo: &str, hoja: &mut Hoja) {
        // Escribir en un texto no puede fallar.
        let _ = match pieza {
            Pieza::Parrafo { trozos } => {
                let texto = self.trozos(trozos, &mut hoja.notas);
                writeln!(hoja.cuerpo, "<p>{texto}</p>")
            }
            Pieza::Subtitulo { trozos } => {
                self.apartados += 1;
                let id = format!("apartado-{}", self.apartados);
                if let Some(entrada) = self.entradas.last_mut() {
                    let nombre = escapar(&sin_notas(trozos));
                    entrada.apartados.push((nombre, format!("{archivo}#{id}")));
                }
                let texto = self.trozos(trozos, &mut hoja.notas);
                writeln!(hoja.cuerpo, r#"<h2 id="{id}">{texto}</h2>"#)
            }
            Pieza::Figura {
                imagen,
                descripcion,
                ancho,
                pie,
                ..
            } => {
                let pie = match pie.is_empty() {
                    true => String::new(),
                    false => format!(
                        "<figcaption>{}</figcaption>",
                        self.trozos(pie, &mut hoja.notas)
                    ),
                };
                writeln!(
                    hoja.cuerpo,
                    r#"<figure><img src="{}" alt="{}" style="width: {:.0}%"/>{pie}</figure>"#,
                    archivo_de_imagen(*imagen),
                    escapar(descripcion),
                    ancho * 100.0
                )
            }
            Pieza::NotaSuelta { nota } => {
                let mut texto = parrafos_de(nota, &escapar(&nota.llamada));
                texto.insert_str(0, r#"<aside class="nota-suelta">"#);
                writeln!(hoja.cuerpo, "{texto}</aside>")
            }
        };
    }

    /// El texto en XHTML. Las notas que aparezcan se escriben en `notas`.
    fn trozos(&mut self, trozos: &[Trozo], notas: &mut String) -> String {
        let mut salida = String::new();
        for trozo in trozos {
            match trozo {
                Trozo::Texto { texto } => salida.push_str(&escapar(texto)),
                Trozo::Nota { nota } => {
                    self.notas += 1;
                    let n = self.notas;
                    let llamada = escapar(&nota.llamada);
                    let _ = write!(
                        salida,
                        r##"<a class="llamada" epub:type="noteref" role="doc-noteref" id="llamada-{n}" href="#nota-{n}">{llamada}</a>"##
                    );
                    let vuelta =
                        format!(r##"<a role="doc-backlink" href="#llamada-{n}">{llamada}</a>"##);
                    let _ = writeln!(
                        notas,
                        r#"<aside epub:type="footnote" role="doc-footnote" id="nota-{n}">{}</aside>"#,
                        parrafos_de(nota, &vuelta)
                    );
                }
            }
        }
        salida
    }

    fn cerrar(&mut self, nombre: String, titulo: &str, hoja: Hoja) {
        let mut cuerpo = format!("<section epub:type=\"chapter\">\n{}", hoja.cuerpo);
        if !hoja.notas.is_empty() {
            let _ = write!(cuerpo, "<div class=\"notas\">\n{}</div>\n", hoja.notas);
        }
        cuerpo.push_str("</section>");
        self.archivos.push((nombre, pagina(titulo, &cuerpo)));
    }
}

fn parrafos_de(nota: &Nota, llamada: &str) -> String {
    let mut salida = String::new();
    for (i, parrafo) in nota.parrafos.iter().enumerate() {
        let antes = match i == 0 && !llamada.is_empty() {
            true => format!("{llamada} "),
            false => String::new(),
        };
        let _ = write!(salida, "<p>{antes}{}</p>", escapar(parrafo));
    }
    salida
}

fn pagina(titulo: &str, cuerpo: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="es" xml:lang="es">
<head>
<title>{titulo}</title>
<link rel="stylesheet" type="text/css" href="estilo.css"/>
</head>
<body>
{cuerpo}
</body>
</html>
"#
    )
}

fn indice(edicion: &Edicion, textos: &Textos) -> String {
    let mut lista = String::new();
    for entrada in &textos.entradas {
        let _ = write!(
            lista,
            r#"<li><a href="{}">{}</a>"#,
            entrada.destino, entrada.nombre
        );
        if !entrada.apartados.is_empty() {
            lista.push_str("\n<ol>\n");
            for (nombre, destino) in &entrada.apartados {
                let _ = writeln!(lista, r#"<li><a href="{destino}">{nombre}</a></li>"#);
            }
            lista.push_str("</ol>\n");
        }
        lista.push_str("</li>\n");
    }
    pagina(
        &escapar(&edicion.titulo),
        &format!(
            "<nav epub:type=\"toc\" role=\"doc-toc\" id=\"indice\">\n<h1>Índice</h1>\n<ol>\n{lista}</ol>\n</nav>"
        ),
    )
}

/// El índice de EPUB 2, que todavía usan algunos lectores.
fn indice_antiguo(edicion: &Edicion, textos: &Textos) -> String {
    let mut puntos = String::new();
    let mut n = 0;
    let mut abrir = |puntos: &mut String, nombre: &str, destino: &str| {
        n += 1;
        let _ = write!(
            puntos,
            r#"<navPoint id="punto-{n}" playOrder="{n}"><navLabel><text>{nombre}</text></navLabel><content src="{destino}"/>"#
        );
    };
    for entrada in &textos.entradas {
        abrir(&mut puntos, &entrada.nombre, &entrada.destino);
        for (nombre, destino) in &entrada.apartados {
            abrir(&mut puntos, nombre, destino);
            puntos.push_str("</navPoint>\n");
        }
        puntos.push_str("</navPoint>\n");
    }
    let hondo = match textos.entradas.iter().all(|e| e.apartados.is_empty()) {
        true => 1,
        false => 2,
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1" xml:lang="es">
<head>
<meta name="dtb:uid" content="{}"/>
<meta name="dtb:depth" content="{hondo}"/>
<meta name="dtb:totalPageCount" content="0"/>
<meta name="dtb:maxPageNumber" content="0"/>
</head>
<docTitle><text>{}</text></docTitle>
<navMap>
{puntos}</navMap>
</ncx>
"#,
        identificador(&edicion.identificador),
        escapar(&edicion.titulo)
    )
}

fn paquete(edicion: &Edicion, textos: &Textos) -> Result<String> {
    let ahora = OffsetDateTime::now_utc()
        .replace_nanosecond(0)?
        .format(&Rfc3339)?;
    let mut autor = String::new();
    if !edicion.autor.is_empty() {
        autor = format!("<dc:creator>{}</dc:creator>\n", escapar(&edicion.autor));
    }
    let mut manifiesto = String::new();
    let mut orden = String::new();
    for (nombre, contenido) in &textos.archivos {
        let id = nombre.trim_end_matches(".xhtml");
        debug_assert!(!contenido.is_empty());
        let _ = writeln!(
            manifiesto,
            r#"<item id="{id}" href="{nombre}" media-type="application/xhtml+xml"/>"#
        );
        let _ = writeln!(orden, r#"<itemref idref="{id}"/>"#);
        // El índice va después de la portada, como en un libro impreso.
        if id == "portada" {
            orden.push_str("<itemref idref=\"indice\"/>\n");
        }
    }
    for i in 0..edicion.imagenes.len() {
        let _ = writeln!(
            manifiesto,
            r#"<item id="imagen-{i}" href="{}" media-type="image/jpeg"/>"#,
            archivo_de_imagen(i)
        );
    }
    let ver = match edicion.imagenes.is_empty() {
        true => "",
        false => "<meta property=\"schema:accessMode\">visual</meta>\n",
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="identificador" xml:lang="es">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="identificador">{}</dc:identifier>
<dc:title>{}</dc:title>
{autor}<dc:language>es</dc:language>
<meta property="dcterms:modified">{ahora}</meta>
<meta name="cover" content="imagen-de-portada"/>
<meta property="schema:accessMode">textual</meta>
{ver}<meta property="schema:accessibilityFeature">tableOfContents</meta>
<meta property="schema:accessibilityFeature">readingOrder</meta>
<meta property="schema:accessibilityHazard">none</meta>
</metadata>
<manifest>
<item id="indice" href="indice.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="ncx" href="indice.ncx" media-type="application/x-dtbncx+xml"/>
<item id="estilo" href="estilo.css" media-type="text/css"/>
<item id="imagen-de-portada" href="portada.jpg" media-type="image/jpeg" properties="cover-image"/>
{manifiesto}</manifest>
<spine toc="ncx">
{orden}</spine>
</package>
"#,
        identificador(&edicion.identificador),
        escapar(&edicion.titulo)
    ))
}

/// Los 32 dígitos como UUID de la versión 4, que es la que dice «número al azar».
fn identificador(hex: &str) -> String {
    let parte = |desde: usize, hasta: usize| hex.get(desde..hasta).unwrap_or_default();
    format!(
        "urn:uuid:{}-{}-4{}-a{}-{}",
        parte(0, 8),
        parte(8, 12),
        parte(13, 16),
        parte(17, 20),
        parte(20, 32)
    )
}

fn archivo_de_imagen(i: usize) -> String {
    format!("imagen-{:04}.jpg", i + 1)
}

/// Deja el texto listo para XML, que no admite casi ninguna letra de control.
fn escapar(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => salida.push_str("&amp;"),
            '<' => salida.push_str("&lt;"),
            '>' => salida.push_str("&gt;"),
            '"' => salida.push_str("&quot;"),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => salida.push(' '),
            c => salida.push(c),
        }
    }
    salida
}

#[cfg(test)]
mod pruebas {
    use std::io::{Cursor, Read};

    use zip::ZipArchive;

    use super::*;

    fn texto(texto: &str) -> Trozo {
        Trozo::Texto {
            texto: texto.to_string(),
        }
    }

    fn libro(capitulos: Vec<Capitulo>) -> Edicion {
        Edicion {
            titulo: "Tú & <yo>".to_string(),
            autor: String::new(),
            identificador: "0123456789abcdef0123456789abcdef".to_string(),
            portada: Portada::Letras,
            capitulos,
            imagenes: Vec::new(),
        }
    }

    fn abrir(edicion: &Edicion) -> ZipArchive<Cursor<Vec<u8>>> {
        let mut destino = Cursor::new(Vec::new());
        escribir(edicion, b"jpg", &mut destino).unwrap();
        ZipArchive::new(destino).unwrap()
    }

    fn leer(zip: &mut ZipArchive<Cursor<Vec<u8>>>, nombre: &str) -> String {
        let mut contenido = String::new();
        let mut archivo = zip.by_name(nombre).unwrap();
        archivo.read_to_string(&mut contenido).unwrap();
        contenido
    }

    #[test]
    fn el_tipo_va_primero_y_sin_comprimir() {
        let mut zip = abrir(&libro(Vec::new()));
        let primero = zip.by_index(0).unwrap();
        assert_eq!(primero.name().unwrap(), "mimetype");
        assert_eq!(primero.compression(), zip::CompressionMethod::Stored);
    }

    #[test]
    fn enlaza_la_nota_con_su_llamada() {
        let nota = Nota {
            llamada: "14".to_string(),
            parrafos: vec!["Hijas de Zeus.".to_string()],
        };
        let mut zip = abrir(&libro(vec![Capitulo {
            nombre: "Uno".to_string(),
            titulo: vec![vec![texto("Uno")]],
            piezas: vec![Pieza::Parrafo {
                trozos: vec![texto("Las musas"), Trozo::Nota { nota }, texto(".")],
            }],
        }]));
        let capitulo = leer(&mut zip, "EPUB/capitulo-001.xhtml");
        assert!(capitulo.contains(r##"id="llamada-1" href="#nota-1">14</a>.</p>"##));
        assert!(capitulo.contains(r##"id="nota-1"><p><a role="doc-backlink" href="#llamada-1">"##));
        let indice = leer(&mut zip, "EPUB/indice.xhtml");
        assert!(indice.contains(r#"<li><a href="capitulo-001.xhtml">Uno</a></li>"#));
    }

    #[test]
    fn un_capitulo_enorme_sigue_en_otro_archivo() {
        let parrafo = Pieza::Parrafo {
            trozos: vec![texto(&"palabra ".repeat(1000))],
        };
        let mut zip = abrir(&libro(vec![Capitulo {
            piezas: vec![parrafo; 40],
            ..Capitulo::default()
        }]));
        assert!(zip.by_name("EPUB/capitulo-001-2.xhtml").is_ok());
        // Sin capítulos con título, el índice lleva al principio y se llama como el libro.
        let indice = leer(&mut zip, "EPUB/indice.xhtml");
        assert_eq!(indice.matches("<li>").count(), 1);
        assert!(indice.contains("Tú &amp; &lt;yo&gt;</a>"));
    }
}
