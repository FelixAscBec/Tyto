//! El libro que se va armando página por página.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use image::RgbImage;
use image::imageops::crop_imm;
use serde::{Deserialize, Serialize};

use crate::disposicion::{Bloque, Disposicion, Tipo, repartir, rescatar_notas};
use crate::dudas::{Diccionario, sin_puntuacion};
use crate::ocr::{Ajustes, Caja, Lector, renglones_perdidos};
use crate::parrafos::{PRIMER_RECORTE, Parrafo, armar, contar_palabras, contar_sangrias};

/// Todo lo necesario para leer una foto. Cargarlo tarda, así que se usa el mismo para todo el libro.
pub struct LectorDeLibros {
    lector: Lector,
    disposicion: Disposicion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginaLeida {
    pub ancho: u32,
    pub alto: u32,
    pub bloques: Vec<Bloque>,
    /// Huecos donde parece faltar un renglón.
    pub renglones_perdidos: usize,
}

impl PaginaLeida {
    /// Lo que entra al libro como imagen, con su lugar en la página.
    pub fn recortes(&self, pagina: &RgbImage) -> Vec<(Caja, RgbImage)> {
        let de_imagen = self.bloques.iter().filter(|b| b.tipo.es_recorte());
        de_imagen
            .map(|bloque| {
                let Caja { x0, y0, x1, y1 } = bloque.caja;
                let (x, y) = (x0.max(0.0) as u32, y0.max(0.0) as u32);
                let recorte = crop_imm(pagina, x, y, (x1 - x0) as u32, (y1 - y0) as u32);
                (bloque.caja, recorte.to_image())
            })
            // Una zona fuera de la foto queda vacía.
            .filter(|(_, recorte)| recorte.width() > 0 && recorte.height() > 0)
            .collect()
    }
}

impl LectorDeLibros {
    pub fn abrir(modelos: &Path, ajustes: Ajustes) -> Result<Self> {
        Ok(Self {
            lector: Lector::nuevo(modelos, ajustes)?,
            disposicion: Disposicion::nueva(modelos)?,
        })
    }

    /// Lee una foto. Devuelve cada página con la imagen ya aplanada, a la que se refieren las cajas.
    pub fn leer(&self, foto: RgbImage) -> Result<Vec<(RgbImage, PaginaLeida)>> {
        let mut paginas = Vec::new();
        for imagen in self.lector.preparar(foto)? {
            let trozos = self.lector.leer_trozos(&imagen)?;
            let bloques = repartir(trozos, self.disposicion.zonas(&imagen)?);
            let pagina = PaginaLeida {
                ancho: imagen.width(),
                alto: imagen.height(),
                renglones_perdidos: bloques
                    .iter()
                    .filter(|b| matches!(b.tipo, Tipo::Texto | Tipo::Nota))
                    .map(|b| renglones_perdidos(&b.renglones))
                    .sum(),
                bloques,
            };
            paginas.push((imagen, pagina));
        }
        Ok(paginas)
    }
}

#[derive(Default)]
pub struct Libro {
    paginas: Vec<Vec<Bloque>>,
    parrafos: Vec<Parrafo>,
    /// Cuántas páginas tienen este texto en la primera o la última línea.
    orillas: HashMap<String, usize>,
    bloques_largos: usize,
    con_sangria: usize,
}

impl Libro {
    pub fn parrafos(&self) -> &[Parrafo] {
        &self.parrafos
    }

    /// Suma una página. Devuelve desde qué párrafo cambió el libro: el último de la página
    /// anterior puede seguir en esta.
    pub fn agregar(&mut self, mut bloques: Vec<Bloque>, diccionario: &Diccionario) -> usize {
        rescatar_notas(&mut bloques);
        let (largos, con_sangria) = contar_sangrias(&bloques);
        self.bloques_largos += largos;
        self.con_sangria += con_sangria;

        let mut encabezado_nuevo = false;
        // Cuenta páginas: la primera y la última línea de una misma página pueden decir lo mismo.
        let claves: HashSet<String> = orillas(&bloques).filter_map(clave_de_encabezado).collect();
        for clave in claves {
            let veces = self.orillas.entry(clave).or_default();
            *veces += 1;
            encabezado_nuevo |= *veces == 2;
        }
        self.paginas.push(bloques);

        if encabezado_nuevo {
            // Lo que parecía un título en una página anterior resultó ser un encabezado.
            self.parrafos.clear();
            for pagina in 0..self.paginas.len() {
                self.armar_pagina(pagina, diccionario);
            }
            return 0;
        }
        self.armar_pagina(self.paginas.len() - 1, diccionario)
    }

    fn armar_pagina(&mut self, pagina: usize, diccionario: &Diccionario) -> usize {
        let bloques = &self.paginas[pagina];
        let usa_sangria = self.con_sangria * 2 > self.bloques_largos;
        let inicio = self.parrafos.len();
        let mut cambio = inicio;
        let mut vistos: Vec<Tipo> = Vec::new();
        let mut siguiente = 0;
        let mut recortes = PRIMER_RECORTE..;
        for bloque in bloques {
            // Se cuentan también las del encabezado, para que el número de cada palabra no cambie
            // si más adelante se descubre que lo era.
            let mut orden = siguiente;
            siguiente += contar_palabras(&bloque.renglones);
            if bloque.tipo.es_recorte() {
                orden = recortes.next().unwrap_or(orden);
            }
            if bloque.tipo.es_de_la_pagina() || self.es_encabezado(bloque) {
                continue;
            }
            let mut nuevos = armar(bloque, pagina, orden, diccionario);
            if bloque.tipo == Tipo::Subtitulo && (vistos.is_empty() || anuncia_capitulo(bloque)) {
                nuevos.iter_mut().for_each(|p| p.tipo = Tipo::Titulo);
            }
            let mut nuevos = nuevos.into_iter();
            let primero_de_su_tipo = !vistos.contains(&bloque.tipo);
            let anterior = self
                .parrafos
                .iter()
                .rposition(|p| p.tipo == bloque.tipo || p.tipo == Tipo::Titulo)
                .filter(|&i| {
                    let p = &self.parrafos[i];
                    p.tipo == bloque.tipo && p.ultima_pagina() + 1 >= pagina
                });
            if let Some(i) = anterior {
                let sigue = if primero_de_su_tipo && self.parrafos[i].ultima_pagina() < pagina {
                    self.parrafos[i].sigue_en(bloque, usa_sangria)
                } else {
                    self.parrafos[i].sigue_en_la_misma_pagina(bloque)
                };
                if sigue && let Some(trozo) = nuevos.next() {
                    self.parrafos[i].continuar(trozo, diccionario);
                    cambio = cambio.min(i);
                }
            }
            if !bloque.tipo.es_recorte() {
                vistos.push(bloque.tipo);
            }
            self.parrafos.extend(nuevos);
        }
        cambio
    }

    fn es_encabezado(&self, bloque: &Bloque) -> bool {
        clave_de_encabezado(bloque)
            .and_then(|clave| self.orillas.get(&clave))
            .is_some_and(|veces| *veces > 1)
    }
}

/// Los capítulos casi siempre empiezan página. Si no, lo dicen.
fn anuncia_capitulo(bloque: &Bloque) -> bool {
    let Some(renglon) = bloque.renglones.first() else {
        return false;
    };
    let texto = renglon.texto().to_lowercase();
    let primera = texto.split_whitespace().next().unwrap_or_default();
    ["capítulo", "capitulo", "prólogo", "epílogo"].contains(&sin_puntuacion(primera))
}

/// Primer y último bloque de la página, sin contar el número.
fn orillas(bloques: &[Bloque]) -> impl Iterator<Item = &Bloque> {
    let mut resto = bloques.iter().filter(|b| b.tipo != Tipo::NumeroDePagina);
    [resto.next(), resto.next_back()].into_iter().flatten()
}

/// El texto sin espacios ni números: «E R A S M O 20» y «ERASMO» son el mismo encabezado.
fn clave_de_encabezado(bloque: &Bloque) -> Option<String> {
    if bloque.renglones.len() != 1 || matches!(bloque.tipo, Tipo::Nota) {
        return None;
    }
    let clave: String = bloque.renglones[0]
        .texto()
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    (clave.chars().count() > 2).then_some(clave)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::dudas::pruebas::diccionario;
    use crate::ocr::pruebas::renglon;

    fn bloque(tipo: Tipo, textos: &[&str]) -> Bloque {
        let renglones: Vec<_> = textos
            .iter()
            .enumerate()
            .map(|(i, t)| renglon(t, 0.0, i as f32 * 30.0))
            .collect();
        Bloque {
            tipo,
            caja: renglones[0].caja(),
            renglones,
        }
    }

    fn textos(libro: &Libro) -> Vec<String> {
        libro.parrafos().iter().map(Parrafo::texto).collect()
    }

    #[test]
    fn une_el_parrafo_entre_paginas_saltando_notas_y_numeros() {
        let d = diccionario();
        let mut libro = Libro::default();
        libro.agregar(
            vec![
                bloque(Tipo::Texto, &["Subió a la mon-"]),
                bloque(Tipo::Nota, &["(1) Una nota."]),
                bloque(Tipo::NumeroDePagina, &["20"]),
            ],
            &d,
        );
        let cambio = libro.agregar(
            vec![
                bloque(Tipo::Texto, &["taña azul."]),
                bloque(Tipo::Nota, &["(2) Otra."]),
            ],
            &d,
        );
        assert_eq!(cambio, 0);
        assert_eq!(
            textos(&libro),
            ["Subió a la montaña azul.", "(1) Una nota.", "(2) Otra."]
        );
    }

    #[test]
    fn un_titulo_corta_el_parrafo() {
        let d = diccionario();
        let mut libro = Libro::default();
        libro.agregar(vec![bloque(Tipo::Texto, &["Sin punto final"])], &d);
        let cambio = libro.agregar(
            vec![
                bloque(Tipo::Titulo, &["CAPÍTULO II"]),
                bloque(Tipo::Texto, &["otra cosa."]),
            ],
            &d,
        );
        assert_eq!(cambio, 1);
        assert_eq!(libro.parrafos().len(), 3);
    }

    #[test]
    fn el_subtitulo_que_abre_pagina_es_un_capitulo() {
        let mut libro = Libro::default();
        libro.agregar(
            vec![
                bloque(Tipo::Subtitulo, &["Primera noche"]),
                bloque(Tipo::Texto, &["Pasa."]),
                bloque(Tipo::Subtitulo, &["Un apartado"]),
                bloque(Tipo::Subtitulo, &["CAPÍTULO II."]),
            ],
            &diccionario(),
        );
        let tipos: Vec<Tipo> = libro.parrafos().iter().map(|p| p.tipo).collect();
        assert_eq!(
            tipos,
            [Tipo::Titulo, Tipo::Texto, Tipo::Subtitulo, Tipo::Titulo]
        );
    }

    #[test]
    fn las_imagenes_tienen_numero_y_no_mueven_el_de_las_palabras() {
        let mut libro = Libro::default();
        let imagen = |texto| bloque(Tipo::Imagen, &[texto]);
        libro.agregar(
            vec![
                imagen("texto dentro"),
                bloque(Tipo::Texto, &["Pasa."]),
                imagen("otro letrero"),
            ],
            &diccionario(),
        );
        let numeros: Vec<u64> = libro
            .parrafos()
            .iter()
            .map(|p| p.palabras[0].id.numero())
            .collect();
        assert_eq!(numeros, [90_000, 2, 90_001]);
        // Dos imágenes seguidas en páginas distintas no se juntan.
        libro.agregar(vec![imagen("un tercero")], &diccionario());
        assert_eq!(libro.parrafos().len(), 4);
    }

    #[test]
    fn dos_lineas_iguales_en_una_pagina_no_son_encabezado() {
        let mut libro = Libro::default();
        let linea = || bloque(Tipo::Texto, &["Pasa."]);
        libro.agregar(vec![linea(), linea()], &diccionario());
        assert_eq!(textos(&libro), ["Pasa.", "Pasa."]);
    }

    #[test]
    fn descubre_el_encabezado_cuando_se_repite() {
        let d = diccionario();
        let mut libro = Libro::default();
        let pagina = |texto: &str| {
            vec![
                bloque(Tipo::Subtitulo, &["E R A S M O"]),
                bloque(Tipo::Texto, &[texto]),
            ]
        };
        libro.agregar(pagina("Uno."), &d);
        assert_eq!(textos(&libro), ["E R A S M O", "Uno."]);
        assert_eq!(libro.agregar(pagina("Dos."), &d), 0);
        assert_eq!(textos(&libro), ["Uno.", "Dos."]);
    }
}
