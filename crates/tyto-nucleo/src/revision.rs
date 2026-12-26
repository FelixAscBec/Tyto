//! Las correcciones de quien revisa, aparte de lo que leyó el OCR.
//!
//! Cada corrección va ligada al número de su palabra. Así se puede corregir mientras siguen
//! llegando páginas, deshacer siempre y volver a ver lo que decía el OCR.

use std::collections::{HashMap, HashSet};
use std::mem;

use serde::{Deserialize, Serialize};

use crate::busqueda::{Consulta, con_las_mayusculas_de, reemplazar};
use crate::disposicion::Tipo;
use crate::dudas::{Diccionario, LETRA_DUDOSA, LETRA_OMITIDA, SEGURA, sin_puntuacion};
use crate::ocr::Letra;
use crate::parrafos::{IdPalabra, Lugar, PalabraDelLibro, Parrafo, cifra};
use crate::signos::{Propuesta, Signo, proponer};
use crate::sugerencias::sugerir;

/// Una palabra desconocida que se repite tantas veces suele ser un nombre propio.
const REPETICIONES_DE_UN_NOMBRE: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParrafoRevisado {
    /// La palabra con la que empezaba, aunque ya se haya quitado.
    pub id: IdPalabra,
    pub tipo: Tipo,
    pub lugar: Lugar,
    pub palabras: Vec<PalabraRevisada>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PalabraRevisada {
    pub id: IdPalabra,
    pub texto: String,
    pub lugares: Vec<Lugar>,
    pub duda: Option<Duda>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "clase", rename_all = "snake_case")]
pub enum Duda {
    /// No está en el diccionario ni en el vocabulario del libro.
    Desconocida,
    /// Se leyó, pero estas letras no son seguras.
    Letras { letras: Vec<usize> },
    /// Parece faltar un signo que el OCR confunde.
    Signo(Propuesta),
}

impl ParrafoRevisado {
    pub fn texto(&self) -> String {
        let textos: Vec<&str> = self.palabras.iter().map(|p| p.texto.as_str()).collect();
        textos.join(" ")
    }
}

/// Lo que se puede hacer con el texto.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "accion", rename_all = "snake_case")]
pub enum Accion {
    /// Cambia una palabra. Vacía la quita, y con espacios agrega palabras.
    Escribir {
        id: IdPalabra,
        texto: String,
    },
    /// Cambia esta palabra y todas las iguales.
    EscribirEnTodas {
        id: IdPalabra,
        texto: String,
    },
    /// Está bien como está.
    Aceptar {
        id: IdPalabra,
    },
    /// Es una palabra de este libro: deja de marcarse en todas partes.
    AgregarAlVocabulario {
        id: IdPalabra,
    },
    /// Acepta todas las propuestas del mismo signo.
    AceptarSignos {
        signo: Signo,
    },
    SepararParrafo {
        id: IdPalabra,
    },
    UnirParrafo {
        id: IdPalabra,
    },
    /// Dice qué es el párrafo de esta palabra: título, texto, nota…
    CambiarTipo {
        id: IdPalabra,
        tipo: Tipo,
    },
    Reemplazar {
        consulta: Consulta,
        elegidas: Vec<usize>,
    },
    Deshacer,
    Rehacer,
}

/// Lo que hace falta para decidir sobre una palabra.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Detalle {
    /// Lo que leyó el OCR, si ya se cambió.
    pub original: Option<String>,
    pub sugerencias: Vec<String>,
    /// Cuántas palabras iguales hay, contando esta.
    pub iguales: usize,
    /// Cuántas propuestas del mismo signo hay, contando esta.
    pub signos_iguales: usize,
    pub empieza_parrafo: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Correccion {
    pub texto: Option<String>,
    pub revisada: bool,
    /// Si empieza párrafo, cuando no es lo que decidió Tyto.
    pub empieza_parrafo: Option<bool>,
    /// Qué es el párrafo que empieza en esta palabra, cuando no es lo que decidió Tyto.
    pub tipo: Option<Tipo>,
}

/// Cómo quedó lo que tocó una acción. `None` es que la palabra volvió a como la leyó el OCR.
#[derive(Debug, Default, PartialEq)]
pub struct Guardable {
    pub palabras: Vec<(IdPalabra, Option<Correccion>)>,
    /// Cada palabra, y si está en el vocabulario.
    pub vocabulario: Vec<(String, bool)>,
}

/// Un cambio que se puede deshacer: guarda cómo estaba lo que tocó.
#[derive(Debug, Default)]
struct Paso {
    palabras: Vec<(IdPalabra, Option<Correccion>)>,
    vocabulario: Vec<(String, bool)>,
}

#[derive(Debug, Default)]
pub struct Revision {
    correcciones: HashMap<IdPalabra, Correccion>,
    /// En minúsculas y sin puntuación.
    vocabulario: HashSet<String>,
    hechos: Vec<Paso>,
    deshechos: Vec<Paso>,
}

impl Revision {
    /// La revisión de otra sesión. Lo que se deshace empieza de cero.
    pub fn restaurar(
        correcciones: impl IntoIterator<Item = (IdPalabra, Correccion)>,
        vocabulario: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            correcciones: correcciones.into_iter().collect(),
            vocabulario: vocabulario.into_iter().collect(),
            ..Self::default()
        }
    }

    pub fn se_puede_deshacer(&self) -> bool {
        !self.hechos.is_empty()
    }

    pub fn se_puede_rehacer(&self) -> bool {
        !self.deshechos.is_empty()
    }

    /// El libro con las correcciones puestas y las dudas marcadas.
    pub fn ver(&self, parrafos: &[Parrafo], diccionario: &Diccionario) -> Vec<ParrafoRevisado> {
        let armados = self.armar(parrafos);
        let conocida =
            |texto: &str| diccionario.reconoce(texto) || self.vocabulario.contains(&clave(texto));
        let mut veces: HashMap<String, usize> = HashMap::new();
        let de_texto = |p: &&Armado| !p.tipo.es_recorte();
        for (_, texto) in armados.iter().filter(de_texto).flat_map(|p| &p.palabras) {
            if !conocida(texto) {
                *veces.entry(clave(texto)).or_default() += 1;
            }
        }
        let es_nombre = |palabra: &PalabraDelLibro, texto: &str| {
            veces.get(&clave(texto)) >= Some(&REPETICIONES_DE_UN_NOMBRE)
                && palabra.letras.iter().all(|l| l.confianza >= SEGURA)
        };
        armados
            .iter()
            .map(|armado| {
                let textos: Vec<&str> = armado.palabras.iter().map(|(_, t)| t.as_str()).collect();
                let palabras = armado
                    .palabras
                    .iter()
                    .zip(proponer(&textos))
                    .map(|((palabra, texto), propuesta)| {
                        let correccion = self.correcciones.get(&palabra.id);
                        // El texto de una imagen es su descripción, no algo que se haya leído.
                        let duda =
                            if armado.tipo.es_recorte() || correccion.is_some_and(|c| c.revisada) {
                                None
                            } else {
                                // Con el signo puesto, «iMamá!» ya es una palabra conocida.
                                let corregida = propuesta.as_ref().map_or(texto, |p| &p.texto);
                                if !conocida(corregida) && !es_nombre(palabra, texto) {
                                    Some(Duda::Desconocida)
                                } else if let Some(propuesta) = propuesta {
                                    Some(Duda::Signo(propuesta))
                                } else {
                                    letras_dudosas(palabra)
                                }
                            };
                        PalabraRevisada {
                            id: palabra.id,
                            texto: texto.clone(),
                            lugares: palabra.lugares.clone(),
                            duda,
                        }
                    })
                    .collect();
                ParrafoRevisado {
                    id: armado.id,
                    tipo: armado.tipo,
                    lugar: armado.lugar,
                    palabras,
                }
            })
            .collect()
    }

    /// Pone los textos corregidos y mueve los cortes de párrafo.
    fn armar<'a>(&self, parrafos: &'a [Parrafo]) -> Vec<Armado<'a>> {
        let mut armados: Vec<Armado> = Vec::new();
        for parrafo in parrafos {
            let Some(primera) = parrafo.palabras.first() else {
                continue;
            };
            let tipo_elegido = |id| self.correcciones.get(&id).and_then(|c| c.tipo);
            let mut actual = Armado {
                id: primera.id,
                tipo: tipo_elegido(primera.id).unwrap_or(parrafo.tipo),
                lugar: parrafo.lugar,
                palabras: Vec::new(),
            };
            // Al unir, lo que sigue va al final de un párrafo que ya se guardó.
            let mut unido: Option<usize> = None;
            for (i, palabra) in parrafo.palabras.iter().enumerate() {
                let correccion = self.correcciones.get(&palabra.id);
                match correccion.and_then(|c| c.empieza_parrafo) {
                    Some(true) if i > 0 => {
                        // Lo que se separa sigue siendo lo que era, salvo que se diga otra cosa.
                        let siguiente = Armado {
                            id: palabra.id,
                            tipo: tipo_elegido(palabra.id).unwrap_or(actual.tipo),
                            lugar: palabra.lugares.first().copied().unwrap_or(actual.lugar),
                            palabras: Vec::new(),
                        };
                        let anterior = mem::replace(&mut actual, siguiente);
                        if !anterior.palabras.is_empty() {
                            armados.push(anterior);
                        }
                        unido = None;
                    }
                    Some(false) if i == 0 => {
                        unido = armados.iter().rposition(|a| a.tipo == actual.tipo);
                    }
                    _ => {}
                }
                let texto = match correccion.and_then(|c| c.texto.as_ref()) {
                    Some(corregido) if corregido.is_empty() => continue,
                    Some(corregido) => corregido.clone(),
                    None => palabra.texto.clone(),
                };
                match unido {
                    Some(k) => armados[k].palabras.push((palabra, texto)),
                    None => actual.palabras.push((palabra, texto)),
                }
            }
            // Un párrafo al que se le quitaron todas las palabras desaparece.
            if !actual.palabras.is_empty() {
                armados.push(actual);
            }
        }
        armados
    }

    /// Hace el cambio y devuelve lo que hay que guardar. `vista` es el libro como lo devolvió
    /// [`Revision::ver`].
    pub fn aplicar(&mut self, accion: Accion, vista: &[ParrafoRevisado]) -> Guardable {
        let paso = match accion {
            Accion::Deshacer => {
                let Some(paso) = self.hechos.pop() else {
                    return Guardable::default();
                };
                let inverso = self.intercambiar(paso);
                let cambios = self.guardable(&inverso);
                self.deshechos.push(inverso);
                return cambios;
            }
            Accion::Rehacer => {
                let Some(paso) = self.deshechos.pop() else {
                    return Guardable::default();
                };
                let inverso = self.intercambiar(paso);
                let cambios = self.guardable(&inverso);
                self.hechos.push(inverso);
                return cambios;
            }
            Accion::Escribir { id, texto } => self.escribir([(id, texto)]),
            Accion::EscribirEnTodas { id, texto } => self.escribir(iguales_a(id, &texto, vista)),
            Accion::Aceptar { id } => self.cambiar(id, |c| c.revisada = true).into(),
            Accion::AgregarAlVocabulario { id } => Paso {
                palabras: vec![self.cambiar(id, |c| c.revisada = true)],
                vocabulario: buscar_palabra(vista, id)
                    .map(|p| (clave(&p.texto), true))
                    .into_iter()
                    .collect(),
            },
            Accion::AceptarSignos { signo } => {
                let propuestas = palabras(vista).filter_map(|p| match &p.duda {
                    Some(Duda::Signo(propuesta)) if propuesta.signo == signo => {
                        Some((p.id, propuesta.texto.clone()))
                    }
                    _ => None,
                });
                self.escribir(propuestas)
            }
            Accion::SepararParrafo { id } => {
                self.cambiar(id, |c| c.empieza_parrafo = Some(true)).into()
            }
            Accion::UnirParrafo { id } => {
                self.cambiar(id, |c| c.empieza_parrafo = Some(false)).into()
            }
            Accion::CambiarTipo { id, tipo } => vista
                .iter()
                .find(|p| p.palabras.iter().any(|p| p.id == id))
                .filter(|p| !p.tipo.es_recorte() && p.tipo != tipo)
                .filter(|_| Tipo::de_nombre(tipo.nombre()).is_some())
                .map(|p| self.cambiar(p.id, |c| c.tipo = Some(tipo)).into())
                .unwrap_or_default(),
            Accion::Reemplazar { consulta, elegidas } => {
                self.escribir(reemplazar(vista, &consulta, &elegidas))
            }
        };
        if paso.palabras.is_empty() && paso.vocabulario.is_empty() {
            return Guardable::default();
        }
        let inverso = self.intercambiar(paso);
        let cambios = self.guardable(&inverso);
        self.hechos.push(inverso);
        self.deshechos.clear();
        cambios
    }

    /// Cómo está ahora lo que tocó un paso.
    fn guardable(&self, paso: &Paso) -> Guardable {
        let palabras = paso.palabras.iter();
        let vocabulario = paso.vocabulario.iter();
        Guardable {
            palabras: palabras
                .map(|(id, _)| (*id, self.correcciones.get(id).cloned()))
                .collect(),
            vocabulario: vocabulario
                .map(|(palabra, _)| (palabra.clone(), self.vocabulario.contains(palabra)))
                .collect(),
        }
    }

    fn escribir(&self, textos: impl IntoIterator<Item = (IdPalabra, String)>) -> Paso {
        Paso {
            palabras: textos
                .into_iter()
                .map(|(id, texto)| {
                    let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
                    self.cambiar(id, |c| {
                        c.texto = Some(texto);
                        c.revisada = true;
                    })
                })
                .collect(),
            vocabulario: Vec::new(),
        }
    }

    fn cambiar(
        &self,
        id: IdPalabra,
        cambio: impl FnOnce(&mut Correccion),
    ) -> (IdPalabra, Option<Correccion>) {
        let mut correccion = self.correcciones.get(&id).cloned().unwrap_or_default();
        cambio(&mut correccion);
        (id, Some(correccion))
    }

    /// Pone el estado de `paso` y devuelve el que había, que es justo el paso contrario.
    fn intercambiar(&mut self, paso: Paso) -> Paso {
        let palabras = paso
            .palabras
            .into_iter()
            .map(|(id, correccion)| {
                let anterior = match correccion {
                    Some(correccion) => self.correcciones.insert(id, correccion),
                    None => self.correcciones.remove(&id),
                };
                (id, anterior)
            })
            .collect();
        let vocabulario = paso
            .vocabulario
            .into_iter()
            .map(|(palabra, agregar)| {
                let estaba = match agregar {
                    true => !self.vocabulario.insert(palabra.clone()),
                    false => self.vocabulario.remove(&palabra),
                };
                (palabra, estaba)
            })
            .collect();
        Paso {
            palabras,
            vocabulario,
        }
    }

    pub fn detalle(
        &self,
        id: IdPalabra,
        parrafos: &[Parrafo],
        vista: &[ParrafoRevisado],
        diccionario: &Diccionario,
    ) -> Option<Detalle> {
        let parrafo = vista
            .iter()
            .find(|p| p.palabras.iter().any(|p| p.id == id))?;
        let actual = parrafo.palabras.iter().find(|p| p.id == id)?;
        if parrafo.tipo.es_recorte() {
            // Una imagen no se leyó: no hay nada que sugerir.
            return Some(Detalle::default());
        }
        let original = parrafos
            .iter()
            .flat_map(|p| &p.palabras)
            .find(|p| p.id == id)?;
        let propuesta = match &actual.duda {
            Some(Duda::Signo(propuesta)) => Some(propuesta.clone()),
            // Una desconocida también puede traer un signo por corregir.
            Some(Duda::Desconocida) => proponer_en_su_parrafo(vista, id),
            _ => None,
        };
        let signos_iguales = propuesta.as_ref().map_or(0, |propuesta| {
            palabras(vista)
                .filter(|p| matches!(&p.duda, Some(Duda::Signo(s)) if s.signo == propuesta.signo))
                .count()
        });
        let mut sugerencias = sugerir(original, &actual.texto, diccionario);
        if let Some(propuesta) = propuesta {
            sugerencias.retain(|s| *s != propuesta.texto);
            sugerencias.insert(0, propuesta.texto);
        }
        let clave_actual = clave(&actual.texto);
        Some(Detalle {
            original: (original.texto != actual.texto).then(|| original.texto.clone()),
            sugerencias,
            iguales: palabras(vista)
                .filter(|p| !clave_actual.is_empty() && clave(&p.texto) == clave_actual)
                .count(),
            signos_iguales,
            empieza_parrafo: parrafo.palabras.first().is_some_and(|p| p.id == id),
        })
    }
}

impl From<(IdPalabra, Option<Correccion>)> for Paso {
    fn from(palabra: (IdPalabra, Option<Correccion>)) -> Self {
        Self {
            palabras: vec![palabra],
            vocabulario: Vec::new(),
        }
    }
}

struct Armado<'a> {
    id: IdPalabra,
    tipo: Tipo,
    lugar: Lugar,
    palabras: Vec<(&'a PalabraDelLibro, String)>,
}

fn clave(texto: &str) -> String {
    sin_puntuacion(texto).to_lowercase()
}

fn palabras(vista: &[ParrafoRevisado]) -> impl Iterator<Item = &PalabraRevisada> {
    vista.iter().flat_map(|p| &p.palabras)
}

fn buscar_palabra(vista: &[ParrafoRevisado], id: IdPalabra) -> Option<&PalabraRevisada> {
    palabras(vista).find(|p| p.id == id)
}

fn proponer_en_su_parrafo(vista: &[ParrafoRevisado], id: IdPalabra) -> Option<Propuesta> {
    let (parrafo, i) = vista.iter().find_map(|p| {
        let i = p.palabras.iter().position(|p| p.id == id)?;
        Some((p, i))
    })?;
    let textos: Vec<&str> = parrafo.palabras.iter().map(|p| p.texto.as_str()).collect();
    proponer(&textos).swap_remove(i)
}

/// El texto nuevo de esta palabra y de todas las iguales, cada una con sus signos y mayúsculas.
fn iguales_a(id: IdPalabra, texto: &str, vista: &[ParrafoRevisado]) -> Vec<(IdPalabra, String)> {
    let Some(actual) = buscar_palabra(vista, id) else {
        return Vec::new();
    };
    let vieja = sin_puntuacion(&actual.texto);
    let nueva = sin_puntuacion(texto);
    if vieja.is_empty() || nueva.is_empty() {
        return vec![(id, texto.to_string())];
    }
    // Se corrigió una con mayúscula por ir al principio de la frase: las demás van en minúscula.
    let mayuscula = |t: &str| t.starts_with(char::is_uppercase);
    let nueva = match mayuscula(vieja) && mayuscula(nueva) {
        true => nueva.to_lowercase(),
        false => nueva.to_string(),
    };
    let clave_vieja = clave(vieja);
    palabras(vista)
        .filter(|p| p.id != id && clave(&p.texto) == clave_vieja)
        .map(|p| {
            let centro = sin_puntuacion(&p.texto);
            let cambiada = con_las_mayusculas_de(centro, &nueva);
            (p.id, p.texto.replacen(centro, &cambiada, 1))
        })
        .chain([(id, texto.to_string())])
        .collect()
}

fn letras_dudosas(palabra: &PalabraDelLibro) -> Option<Duda> {
    let omitida = |o: Option<(char, f32)>| o.is_some_and(|(_, p)| p > LETRA_OMITIDA);
    // Si dudó de una raya fue por confundirla con un guion, y si leyó raya es que lo era. Y «6» o
    // «⁶» dan igual, porque las llamadas de nota se escriben con cifras normales.
    let da_igual = |l: &Letra| {
        let otra = l.alternativa.and_then(|(otra, _)| cifra(otra));
        l.c == '—' || otra.is_some() && cifra(l.c) == otra
    };
    let dudosa = |l: &Letra| l.confianza < LETRA_DUDOSA && !da_igual(l);
    let letras: Vec<usize> = palabra
        .letras
        .iter()
        .enumerate()
        .filter(|(_, l)| dudosa(l) || omitida(l.omitida_antes))
        .map(|(i, _)| i)
        .collect();
    (!letras.is_empty()).then_some(Duda::Letras { letras })
}

/// Un tramo de párrafos que cambió: se quitan `quitar` desde `desde` y se ponen estos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cambio<'a> {
    pub desde: usize,
    pub quitar: usize,
    pub parrafos: &'a [ParrafoRevisado],
}

/// Lo mínimo para pasar de una vista a la otra. Se aplican en orden.
pub fn cambios<'a>(antes: &[ParrafoRevisado], ahora: &'a [ParrafoRevisado]) -> Vec<Cambio<'a>> {
    if antes.len() == ahora.len() {
        let distinto = |i: &usize| antes[*i] != ahora[*i];
        let indices: Vec<usize> = (0..ahora.len()).filter(distinto).collect();
        return indices
            .chunk_by(|a, b| a + 1 == *b)
            .map(|tramo| Cambio {
                desde: tramo[0],
                quitar: tramo.len(),
                parrafos: &ahora[tramo[0]..tramo[0] + tramo.len()],
            })
            .collect();
    }
    let iguales = |a: &ParrafoRevisado, b: &ParrafoRevisado| a == b;
    let al_principio = antes
        .iter()
        .zip(ahora)
        .take_while(|(a, b)| iguales(a, b))
        .count();
    let al_final = antes[al_principio..]
        .iter()
        .rev()
        .zip(ahora[al_principio..].iter().rev())
        .take_while(|(a, b)| iguales(a, b))
        .count();
    vec![Cambio {
        desde: al_principio,
        quitar: antes.len() - al_principio - al_final,
        parrafos: &ahora[al_principio..ahora.len() - al_final],
    }]
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::disposicion::Bloque;
    use crate::dudas::pruebas::diccionario;
    use crate::libro::Libro;
    use crate::ocr::pruebas::renglon;

    fn libro(textos: &[&str]) -> Libro {
        let mut libro = Libro::default();
        let bloques = textos
            .iter()
            .enumerate()
            .map(|(i, texto)| {
                let renglon = renglon(texto, 0.0, i as f32 * 50.0);
                Bloque {
                    tipo: Tipo::Texto,
                    caja: renglon.caja(),
                    renglones: vec![renglon],
                }
            })
            .collect();
        libro.agregar(bloques, &diccionario());
        libro
    }

    /// Un libro ya revisado, con un párrafo por texto.
    pub(crate) fn revisado(textos: &[&str]) -> Vec<ParrafoRevisado> {
        Revision::default().ver(libro(textos).parrafos(), &diccionario())
    }

    struct Mesa {
        libro: Libro,
        revision: Revision,
        vista: Vec<ParrafoRevisado>,
    }

    impl Mesa {
        fn nueva(textos: &[&str]) -> Self {
            Self {
                libro: libro(textos),
                revision: Revision::default(),
                vista: revisado(textos),
            }
        }

        fn hacer(&mut self, accion: Accion) {
            self.revision.aplicar(accion, &self.vista);
            self.vista = self.revision.ver(self.libro.parrafos(), &diccionario());
        }

        fn textos(&self) -> Vec<String> {
            self.vista.iter().map(ParrafoRevisado::texto).collect()
        }

        fn id(&self, texto: &str) -> IdPalabra {
            palabras(&self.vista).find(|p| p.texto == texto).unwrap().id
        }

        fn desconocidas(&self) -> Vec<&str> {
            palabras(&self.vista)
                .filter(|p| p.duda == Some(Duda::Desconocida))
                .map(|p| p.texto.as_str())
                .collect()
        }
    }

    #[test]
    fn corrige_deshace_y_rehace() {
        let mut m = Mesa::nueva(&["dijo montana."]);
        assert_eq!(m.desconocidas(), ["montana."]);
        let id = m.id("montana.");
        m.hacer(Accion::Escribir {
            id,
            texto: " montaña. ".into(),
        });
        assert_eq!(m.textos(), ["dijo montaña."]);
        assert!(m.desconocidas().is_empty());
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos(), ["dijo montana."]);
        assert_eq!(m.desconocidas(), ["montana."]);
        m.hacer(Accion::Rehacer);
        assert_eq!(m.textos(), ["dijo montaña."]);
        assert!(!m.revision.se_puede_rehacer());
    }

    #[test]
    fn un_cambio_nuevo_olvida_lo_deshecho() {
        let mut m = Mesa::nueva(&["dijo montana."]);
        let id = m.id("montana.");
        m.hacer(Accion::Aceptar { id });
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Aceptar { id: m.id("dijo") });
        assert!(!m.revision.se_puede_rehacer());
    }

    #[test]
    fn quitar_la_unica_palabra_quita_el_parrafo() {
        let mut m = Mesa::nueva(&["Pasa.", "xx", "Dijo."]);
        m.hacer(Accion::Escribir {
            id: m.id("xx"),
            texto: String::new(),
        });
        assert_eq!(m.textos(), ["Pasa.", "Dijo."]);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos().len(), 3);
    }

    #[test]
    fn cambia_todas_las_iguales_con_sus_signos_y_mayusculas() {
        let mut m = Mesa::nueva(&["Montana, dijo.", "La montana dijo «montana»."]);
        m.hacer(Accion::EscribirEnTodas {
            id: m.id("Montana,"),
            texto: "Montaña,".into(),
        });
        assert_eq!(m.textos(), ["Montaña, dijo.", "La montaña dijo «montaña»."]);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos()[0], "Montana, dijo.");
    }

    #[test]
    fn el_vocabulario_desmarca_en_todo_el_libro_y_se_deshace() {
        let mut m = Mesa::nueva(&["Ibáñez dijo.", "Pasa, Ibáñez."]);
        assert_eq!(m.desconocidas().len(), 2);
        m.hacer(Accion::AgregarAlVocabulario {
            id: m.id("Ibáñez")
        });
        assert!(m.desconocidas().is_empty());
        m.hacer(Accion::Deshacer);
        assert_eq!(m.desconocidas().len(), 2);
    }

    #[test]
    fn un_nombre_que_se_repite_no_se_marca() {
        let m = Mesa::nueva(&["Ibáñez dijo.", "Pasa, Ibáñez.", "Dijo Ibáñez."]);
        assert!(m.desconocidas().is_empty());
    }

    #[test]
    fn no_marca_una_duda_que_da_igual() {
        let marcadas = |texto: &str, i: usize, otra: char| {
            let mut renglon = renglon(texto, 0.0, 0.0);
            renglon.palabras[0].letras[i].confianza = 0.6;
            renglon.palabras[0].letras[i].alternativa = Some((otra, 0.4));
            let bloque = Bloque {
                tipo: Tipo::Texto,
                caja: renglon.caja(),
                renglones: vec![renglon],
            };
            let mut libro = Libro::default();
            libro.agregar(vec![bloque], &diccionario());
            let vista = Revision::default().ver(libro.parrafos(), &diccionario());
            vista[0].palabras[0].duda.is_some()
        };
        assert!(!marcadas("—Pasa.", 0, '-'));
        assert!(!marcadas("(16)", 2, '⁶'));
        assert!(marcadas("(16)", 2, '⁸'));
        assert!(marcadas("Pasa.", 1, 'e'));
    }

    #[test]
    fn separa_y_une_parrafos() {
        let mut m = Mesa::nueva(&["Dijo. Pasa. Respondió."]);
        m.hacer(Accion::SepararParrafo { id: m.id("Pasa.") });
        assert_eq!(m.textos(), ["Dijo.", "Pasa. Respondió."]);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos().len(), 1);

        let mut m = Mesa::nueva(&["Dijo.", "Pasa.", "Respondió."]);
        m.hacer(Accion::UnirParrafo { id: m.id("Pasa.") });
        assert_eq!(m.textos(), ["Dijo. Pasa.", "Respondió."]);
        m.hacer(Accion::SepararParrafo { id: m.id("Pasa.") });
        assert_eq!(m.textos(), ["Dijo.", "Pasa.", "Respondió."]);
    }

    #[test]
    fn propone_signos_y_los_acepta_juntos() {
        let mut m = Mesa::nueva(&["-Pasa -dijo-.", "Pasa! Dijo."]);
        let detalle =
            m.revision
                .detalle(m.id("-Pasa"), m.libro.parrafos(), &m.vista, &diccionario());
        let detalle = detalle.unwrap();
        assert_eq!(detalle.sugerencias, ["—Pasa"]);
        assert_eq!(detalle.signos_iguales, 2);
        m.hacer(Accion::AceptarSignos { signo: Signo::Raya });
        assert_eq!(m.textos(), ["—Pasa —dijo—.", "Pasa! Dijo."]);
        m.hacer(Accion::AceptarSignos {
            signo: Signo::Exclamacion,
        });
        assert_eq!(m.textos()[1], "¡Pasa! Dijo.");
    }

    #[test]
    fn las_correcciones_sobreviven_a_las_paginas_nuevas() {
        let mut m = Mesa::nueva(&["dijo montana."]);
        m.hacer(Accion::Escribir {
            id: m.id("montana."),
            texto: "montaña.".into(),
        });
        let pagina = |texto: &str| {
            let renglon = renglon(texto, 0.0, 0.0);
            vec![Bloque {
                tipo: Tipo::Texto,
                caja: renglon.caja(),
                renglones: vec![renglon],
            }]
        };
        m.libro.agregar(pagina("Pasa."), &diccionario());
        m.vista = m.revision.ver(m.libro.parrafos(), &diccionario());
        assert_eq!(m.textos(), ["dijo montaña.", "Pasa."]);
    }

    #[test]
    fn envia_solo_lo_que_cambio() {
        let antes = revisado(&["Uno.", "Dos.", "Tres.", "Cuatro."]);
        let ahora = revisado(&["Uno.", "Doce.", "Tres.", "Catorce."]);
        let tramos: Vec<(usize, usize)> = cambios(&antes, &ahora)
            .iter()
            .map(|c| (c.desde, c.quitar))
            .collect();
        assert_eq!(tramos, [(1, 1), (3, 1)]);
        assert!(cambios(&antes, &antes).is_empty());

        let mas_corto = [antes[0].clone(), antes[3].clone()];
        let cambio = &cambios(&antes, &mas_corto)[0];
        assert_eq!((cambio.desde, cambio.quitar), (1, 2));
        assert!(cambio.parrafos.is_empty());
    }
}
