//! Las correcciones de quien revisa, aparte de lo que leyó el OCR.
//!
//! Cada corrección va ligada al número de su palabra. Así se puede corregir mientras siguen
//! llegando páginas, deshacer siempre y volver a ver lo que decía el OCR.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem;

use serde::{Deserialize, Serialize};

use crate::busqueda::{Consulta, con_las_mayusculas_de, reemplazar};
use crate::disposicion::Tipo;
use crate::dudas::{Diccionario, LETRA_DUDOSA, LETRA_OMITIDA, SEGURA, sin_puntuacion};
use crate::escritura::repartir;
use crate::formato::{CambioDeEstilo, Enfasis, Estilo};
use crate::llamadas::{elevar_lo_escrito, es_elevada, por_elevar, sin_nota, termina_en_llamada};
use crate::ocr::Letra;
use crate::parrafos::{IdPalabra, Lugar, Parrafo, cifra};
use crate::signos::{Propuesta, Signo, proponer};
use crate::sugerencias::sugerir;

/// Una palabra desconocida que se repite tantas veces suele ser un nombre propio.
const REPETICIONES_DE_UN_NOMBRE: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParrafoRevisado {
    /// La palabra con la que empezaba, aunque ya se haya quitado.
    pub id: IdPalabra,
    pub tipo: Tipo,
    pub estilo: Estilo,
    pub lugar: Lugar,
    pub palabras: Vec<PalabraRevisada>,
    /// El archivo que reemplaza a la imagen de la foto, o el de una que se agregó.
    pub imagen: Option<String>,
    /// Con qué palabras empezaban los párrafos que se le unieron.
    pub unidos: Vec<IdPalabra>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PalabraRevisada {
    pub id: IdPalabra,
    pub texto: String,
    pub enfasis: Enfasis,
    /// Una palabra agregada está donde la que tiene antes.
    pub lugares: Vec<Lugar>,
    pub duda: Option<Duda>,
    /// Si ya no es solo lo que leyó el OCR.
    pub escrita: bool,
    pub llamada: DeQuien,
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
    /// Parece la llamada de una nota, y no se sabe de cuál.
    Llamada,
}

impl ParrafoRevisado {
    pub fn texto(&self) -> String {
        let textos: Vec<&str> = self.palabras.iter().map(|p| p.texto.as_str()).collect();
        textos.join(" ")
    }

    /// Si es una imagen que no estaba en la foto. Su lugar es el de la palabra que tiene antes.
    pub fn es_imagen_agregada(&self) -> bool {
        self.tipo.es_recorte() && self.id.orden_de_agregada().is_some()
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
    /// Deja estos textos, uno por párrafo, en lugar de los párrafos que van de uno al otro. Los
    /// nombra con su [`ParrafoRevisado::id`], que no cambia aunque se quite su primera palabra.
    ///
    /// Así llega todo lo que se escribe: letras, palabras y párrafos nuevos, cortes y uniones.
    EscribirParrafos {
        desde: IdPalabra,
        hasta: IdPalabra,
        textos: Vec<String>,
    },
    /// Dice qué son los párrafos de estas palabras: título, texto, nota…
    CambiarTipo {
        ids: Vec<IdPalabra>,
        tipo: Tipo,
    },
    /// Cambia cómo van los párrafos de estas palabras.
    DarEstilo {
        ids: Vec<IdPalabra>,
        estilo: CambioDeEstilo,
    },
    /// Pone o quita cursivas y negritas.
    DarEnfasis {
        ids: Vec<IdPalabra>,
        cursiva: Option<bool>,
        negrita: Option<bool>,
    },
    /// Cambia el tamaño de las letras de estas palabras, en porcentaje. Sin él, vuelve el normal.
    DarTamano {
        ids: Vec<IdPalabra>,
        tamano: Option<u16>,
    },
    /// Cambia de lugar los párrafos de estas palabras con el que tienen antes o después.
    MoverParrafos {
        ids: Vec<IdPalabra>,
        sentido: Sentido,
    },
    /// Reemplaza una imagen. Sin archivo, vuelve la de la foto.
    PonerImagen {
        id: IdPalabra,
        archivo: Option<String>,
    },
    /// Agrega imágenes detrás del párrafo de esta palabra, o al principio del libro.
    AgregarImagenes {
        despues_de: Option<IdPalabra>,
        archivos: Vec<String>,
    },
    Reemplazar {
        consulta: Consulta,
        elegidas: Vec<usize>,
    },
    /// No cambia nada, pero después se numeran las notas. Mientras alguien escribe no se puede:
    /// se le movería el texto.
    NumerarNotas,
    Deshacer,
    Rehacer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sentido {
    Arriba,
    Abajo,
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
    /// Cómo va el párrafo que empieza en esta palabra.
    pub estilo: Estilo,
    pub enfasis: Enfasis,
    /// El archivo que reemplaza a la imagen de la foto, o el de una que se agregó.
    pub imagen: Option<String>,
    pub llamada: DeQuien,
    /// Si la palabra no estaba en la foto, detrás de cuál va.
    pub despues_de: Option<IdPalabra>,
}

/// Quién decidió si una palabra lleva la llamada de una nota.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeQuien {
    /// Está o no está, como en la foto.
    #[default]
    DelLibro,
    /// La puso Tyto, porque la nota explica esta palabra.
    Puesta,
    /// Alguien la quitó, y no se vuelve a poner.
    Quitada,
}

/// Cómo quedó lo que tocó una acción. `None` es que la palabra volvió a como la leyó el OCR.
#[derive(Debug, Default, PartialEq)]
pub struct Guardable {
    pub palabras: Vec<(IdPalabra, Option<Correccion>)>,
    /// Cada palabra, y si está en el vocabulario.
    pub vocabulario: Vec<(String, bool)>,
    /// El orden de los párrafos, si cambió.
    pub orden: Option<Vec<IdPalabra>>,
}

/// Un cambio que se puede deshacer: guarda cómo estaba lo que tocó.
#[derive(Debug, Default)]
struct Paso {
    palabras: Vec<(IdPalabra, Option<Correccion>)>,
    vocabulario: Vec<(String, bool)>,
    orden: Option<Vec<IdPalabra>>,
}

impl Paso {
    fn vacio(&self) -> bool {
        self.palabras.is_empty() && self.vocabulario.is_empty() && self.orden.is_none()
    }
}

#[derive(Debug, Default)]
pub struct Revision {
    correcciones: HashMap<IdPalabra, Correccion>,
    /// En minúsculas y sin puntuación.
    vocabulario: HashSet<String>,
    /// Con qué palabras empiezan los párrafos, en el orden que eligió quien revisa. Vacío mientras
    /// no mueva ninguno.
    orden: Vec<IdPalabra>,
    /// Si las llamadas de las notas se ponen como números elevados.
    eleva: bool,
    hechos: Vec<Paso>,
    deshechos: Vec<Paso>,
}

impl Revision {
    /// La revisión de otra sesión. Lo que se deshace empieza de cero.
    pub fn restaurar(
        correcciones: impl IntoIterator<Item = (IdPalabra, Correccion)>,
        vocabulario: impl IntoIterator<Item = String>,
        orden: Vec<IdPalabra>,
    ) -> Self {
        Self {
            correcciones: correcciones.into_iter().collect(),
            vocabulario: vocabulario.into_iter().collect(),
            orden,
            ..Self::default()
        }
    }

    /// Dice si las llamadas de las notas van como números elevados: «musas¹⁴» y no «musas (14)».
    pub fn poner_llamadas_elevadas(&mut self, si: bool) {
        self.eleva = si;
    }

    /// Numera las notas de corrido y pone sus llamadas elevadas. Devuelve lo que hay que guardar.
    /// `vista` es el libro como lo devolvió [`Revision::ver`].
    pub fn numerar_notas(&mut self, vista: &[ParrafoRevisado]) -> Guardable {
        if !self.eleva {
            return Guardable::default();
        }
        let mut cambios = Cambios::nuevos(self);
        for cambio in por_elevar(vista) {
            // Nadie la revisó: si tenía una duda, la sigue teniendo.
            let correccion = cambios.de(cambio.id);
            correccion.texto = Some(cambio.texto);
            correccion.revisada &= !cambio.dudar;
            correccion.llamada = cambio.llamada;
        }
        let paso = cambios.paso();
        if paso.vacio() {
            return Guardable::default();
        }
        let inverso = self.intercambiar(paso);
        let cambios = self.guardable(&inverso);
        // No es algo que alguien haya hecho: se deshace junto con lo último que sí hizo.
        match self.hechos.last_mut() {
            Some(ultimo) => {
                let suyas: HashSet<IdPalabra> = ultimo.palabras.iter().map(|(id, _)| *id).collect();
                let nuevas = inverso.palabras.into_iter();
                ultimo
                    .palabras
                    .extend(nuevas.filter(|(id, _)| !suyas.contains(id)));
            }
            None => self.deshechos.clear(),
        }
        cambios
    }

    /// Los archivos de las imágenes que no son de la foto.
    pub fn imagenes(&self) -> impl Iterator<Item = &str> {
        self.correcciones
            .values()
            .filter_map(|c| c.imagen.as_deref())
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
        for palabra in armados.iter().filter(de_texto).flat_map(|p| &p.palabras) {
            if !conocida(&palabra.texto) {
                *veces.entry(clave(&palabra.texto)).or_default() += 1;
            }
        }
        let es_nombre = |palabra: &PalabraArmada| {
            veces.get(&clave(&palabra.texto)) >= Some(&REPETICIONES_DE_UN_NOMBRE)
                && palabra.letras.iter().all(|l| l.confianza >= SEGURA)
        };
        let mut vista: Vec<ParrafoRevisado> = armados
            .iter()
            .map(|armado| {
                let textos: Vec<&str> = armado.palabras.iter().map(|p| p.texto.as_str()).collect();
                let palabras = armado
                    .palabras
                    .iter()
                    .zip(proponer(&textos))
                    .map(|(palabra, propuesta)| {
                        let correccion = self.correcciones.get(&palabra.id);
                        // El texto de una imagen es su descripción, no algo que se haya leído.
                        let duda = if armado.tipo.es_recorte()
                            || correccion.is_some_and(|c| c.revisada)
                        {
                            None
                        } else {
                            // Con el signo puesto, «iMamá!» ya es una palabra conocida.
                            let corregida = propuesta.as_ref().map_or(&palabra.texto, |p| &p.texto);
                            if !conocida(corregida) && !es_nombre(palabra) {
                                Some(Duda::Desconocida)
                            } else if let Some(propuesta) = propuesta {
                                Some(Duda::Signo(propuesta))
                            } else {
                                let suyas = sin_llamada(&palabra.texto).chars().count();
                                letras_dudosas(&palabra.letras[..suyas.min(palabra.letras.len())])
                            }
                        };
                        PalabraRevisada {
                            id: palabra.id,
                            texto: palabra.texto.clone(),
                            enfasis: correccion.map(|c| c.enfasis).unwrap_or_default(),
                            lugares: palabra.lugares.to_vec(),
                            duda,
                            escrita: correccion.is_some_and(|c| c.texto.is_some()),
                            llamada: correccion.map(|c| c.llamada).unwrap_or_default(),
                        }
                    })
                    .collect();
                ParrafoRevisado {
                    id: armado.id,
                    tipo: armado.tipo,
                    estilo: armado.estilo,
                    lugar: armado.lugar,
                    palabras,
                    imagen: self
                        .correcciones
                        .get(&armado.id)
                        .and_then(|c| c.imagen.clone()),
                    unidos: armado.unidos.clone(),
                }
            })
            .collect();
        if self.eleva {
            for (i, k) in sin_nota(&vista) {
                let palabra: &mut PalabraRevisada = &mut vista[i].palabras[k];
                let correccion = self.correcciones.get(&palabra.id);
                if !correccion.is_some_and(|c| c.revisada) {
                    palabra.duda = Some(Duda::Llamada);
                }
            }
        }
        vista
    }

    /// Pone los textos corregidos, ordena los párrafos y une los que haya que unir.
    fn armar<'a>(&self, parrafos: &'a [Parrafo]) -> Vec<Armado<'a>> {
        let mut armados: Vec<Armado> = Vec::new();
        for pieza in self.ordenar(self.cortar(parrafos)) {
            let junto_a = match pieza.une {
                true => con_quien_se_une(&armados, pieza.armado.tipo),
                false => None,
            };
            if let Some(k) = junto_a {
                armados[k].unidos.push(pieza.armado.id);
                armados[k].palabras.extend(pieza.armado.palabras);
            } else if !pieza.armado.palabras.is_empty() {
                // Un párrafo al que se le quitaron todas las palabras desaparece.
                armados.push(pieza.armado);
            }
        }
        armados
    }

    /// Los párrafos cortados donde se pidió, con las palabras corregidas y las agregadas, en el
    /// orden de la foto.
    fn cortar<'a>(&self, parrafos: &'a [Parrafo]) -> Vec<Pieza<'a>> {
        let mut agregadas: HashMap<IdPalabra, Vec<IdPalabra>> = HashMap::new();
        for (id, correccion) in &self.correcciones {
            if let Some(anterior) = correccion.despues_de {
                agregadas.entry(anterior).or_default().push(*id);
            }
        }
        agregadas.values_mut().for_each(|ids| ids.sort_unstable());
        let movidas: HashSet<IdPalabra> = self.orden.iter().copied().collect();

        let mut piezas = Vec::new();
        for parrafo in parrafos {
            let Some(primera) = parrafo.palabras.first() else {
                continue;
            };
            let correccion = self.correcciones.get(&primera.id);
            let mut actual = Pieza {
                es_de_la_foto: true,
                une: correccion.and_then(|c| c.empieza_parrafo) == Some(false),
                armado: Armado {
                    id: primera.id,
                    tipo: correccion.and_then(|c| c.tipo).unwrap_or(parrafo.tipo),
                    estilo: correccion.map(|c| c.estilo).unwrap_or_default(),
                    lugar: parrafo.lugar,
                    palabras: Vec::new(),
                    unidos: Vec::new(),
                },
            };
            // De qué es el texto que siga después de una imagen agregada.
            let mut de_texto = actual.armado.tipo;
            for palabra in &parrafo.palabras {
                // Detrás de cada palabra van las que se le agregaron, y detrás de esas, las suyas.
                let mut siguen = vec![palabra.id];
                while let Some(id) = siguen.pop() {
                    // La que se agregó al último quedó más cerca, así que es la primera en salir.
                    siguen.extend(agregadas.get(&id).into_iter().flatten());
                    let correccion = self.correcciones.get(&id);
                    let es_de_la_foto = id == palabra.id;
                    let texto = match correccion.and_then(|c| c.texto.as_ref()) {
                        Some(corregido) => corregido.as_str(),
                        None if es_de_la_foto => palabra.texto.as_str(),
                        None => "",
                    };
                    // Una palabra vacía se quitó, salvo la de una imagen, que es su descripción.
                    let sin_tocar = correccion.is_none_or(|c| c.texto.is_none());
                    let es_imagen = correccion.is_some_and(|c| c.imagen.is_some());
                    let quitada = texto.is_empty() && !(sin_tocar && (es_de_la_foto || es_imagen));

                    let corte = correccion.and_then(|c| c.empieza_parrafo);
                    // Una imagen no lleva texto dentro: el que siga es del párrafo de antes.
                    let tras_imagen = !quitada && actual.armado.tipo.es_recorte();
                    // Un corte que se unió después de moverlo se une a quien tenga antes ahora.
                    let corta = corte == Some(true)
                        || corte == Some(false) && movidas.contains(&id)
                        || tras_imagen;
                    if corta && id != primera.id {
                        // Lo que se separa sigue siendo lo que era, salvo que se diga otra cosa.
                        let tipo = correccion.and_then(|c| c.tipo).unwrap_or(de_texto);
                        if !tipo.es_recorte() {
                            de_texto = tipo;
                        }
                        let siguiente = Pieza {
                            es_de_la_foto: false,
                            une: corte != Some(true),
                            armado: Armado {
                                id,
                                tipo,
                                estilo: correccion.map(|c| c.estilo).unwrap_or_default(),
                                lugar: palabra.lugares.first().copied().unwrap_or(parrafo.lugar),
                                palabras: Vec::new(),
                                unidos: Vec::new(),
                            },
                        };
                        piezas.push(mem::replace(&mut actual, siguiente));
                    }
                    if quitada {
                        continue;
                    }
                    actual.armado.palabras.push(PalabraArmada {
                        id,
                        texto: texto.to_string(),
                        letras: if es_de_la_foto { &palabra.letras } else { &[] },
                        lugares: &palabra.lugares,
                    });
                }
            }
            piezas.push(actual);
        }
        piezas
    }

    /// Pone las piezas en el orden que eligió quien revisa.
    ///
    /// Las que aparecieron después no están en ese orden: un corte va detrás de lo que se cortó, y
    /// una página nueva, donde le toca según la foto.
    fn ordenar<'a>(&self, piezas: Vec<Pieza<'a>>) -> Vec<Pieza<'a>> {
        if self.orden.is_empty() {
            return piezas;
        }
        let turnos: HashMap<IdPalabra, usize> = self
            .orden
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        // El turno de la siguiente pieza de la foto que sí está en el orden.
        let mut siguiente = vec![usize::MAX; piezas.len() + 1];
        for (i, pieza) in piezas.iter().enumerate().rev() {
            siguiente[i] = match turnos.get(&pieza.armado.id) {
                Some(turno) if pieza.es_de_la_foto => *turno,
                _ => siguiente[i + 1],
            };
        }
        // Con el mismo turno van: las que esperan a la siguiente, la del turno y las que la siguen.
        let mut anterior = (0, 0);
        let mut con_turno: Vec<((usize, u8), Pieza)> = Vec::with_capacity(piezas.len());
        for (i, pieza) in piezas.into_iter().enumerate() {
            let turno = match turnos.get(&pieza.armado.id) {
                Some(turno) => (*turno, 1),
                None if pieza.es_de_la_foto => (siguiente[i], 0),
                None if anterior.1 == 1 => (anterior.0, 2),
                None => anterior,
            };
            anterior = turno;
            con_turno.push((turno, pieza));
        }
        // Las que empatan se quedan como estaban en la foto.
        con_turno.sort_by_key(|(turno, _)| *turno);
        con_turno.into_iter().map(|(_, pieza)| pieza).collect()
    }

    /// Hace el cambio y devuelve lo que hay que guardar. `vista` es el libro como lo devolvió
    /// [`Revision::ver`].
    pub fn aplicar(&mut self, accion: Accion, vista: &[ParrafoRevisado]) -> Guardable {
        let paso = match accion {
            Accion::NumerarNotas => Paso::default(),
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
            Accion::Escribir { id, texto } => self.escribir_una(id, &texto, vista),
            Accion::EscribirEnTodas { id, texto } => self.escribir(iguales_a(id, &texto, vista)),
            Accion::Aceptar { id } => self.cambiar([id], |c| c.revisada = true),
            Accion::AgregarAlVocabulario { id } => Paso {
                vocabulario: buscar_palabra(vista, id)
                    .map(|p| (clave(&p.texto), true))
                    .into_iter()
                    .collect(),
                ..self.cambiar([id], |c| c.revisada = true)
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
            Accion::SepararParrafo { id } => match parrafo_de(vista, id) {
                Some(parrafo) => self.cambiar([id], |c| separar(c, parrafo.tipo, parrafo.estilo)),
                None => Paso::default(),
            },
            Accion::UnirParrafo { id } => {
                // La primera palabra del párrafo pudo quitarse, pero su número sigue siendo suyo.
                let id = parrafo_de(vista, id)
                    .filter(|p| p.palabras.first().is_some_and(|p| p.id == id))
                    .map_or(id, |p| p.id);
                self.cambiar([id], |c| c.empieza_parrafo = Some(false))
            }
            Accion::EscribirParrafos {
                desde,
                hasta,
                textos,
            } => self.escribir_parrafos(desde, hasta, &textos, vista),
            Accion::CambiarTipo { ids, tipo } => {
                // Solo los que se pueden elegir. Una imagen no deja de serlo.
                let parrafos = parrafos_de(vista, &ids)
                    .filter(|p| tipo.se_puede_elegir() && !p.tipo.es_recorte() && p.tipo != tipo);
                self.cambiar(parrafos.map(|p| p.id), |c| c.tipo = Some(tipo))
            }
            Accion::DarEstilo { ids, estilo } => {
                let mut cambios = Cambios::nuevos(self);
                for parrafo in parrafos_de(vista, &ids) {
                    cambios.de(parrafo.id).estilo.cambiar(estilo);
                    // El tamaño es del diseño. Una cursiva o una negrita dicen algo: se quedan.
                    let con_tamano = parrafo.palabras.iter().filter(|p| {
                        matches!(estilo, CambioDeEstilo::Quitar) && p.enfasis.tamano.is_some()
                    });
                    for palabra in con_tamano {
                        cambios.de(palabra.id).enfasis.tamano = None;
                    }
                }
                cambios.paso()
            }
            Accion::DarEnfasis {
                ids,
                cursiva,
                negrita,
            } => self.cambiar(ids, |c| {
                c.enfasis.cursiva = cursiva.unwrap_or(c.enfasis.cursiva);
                c.enfasis.negrita = negrita.unwrap_or(c.enfasis.negrita);
            }),
            Accion::DarTamano { ids, tamano } => {
                self.cambiar(ids, |c| c.enfasis.cambiar_tamano(tamano))
            }
            Accion::MoverParrafos { ids, sentido } => Paso {
                orden: mover(vista, &ids, sentido),
                ..Paso::default()
            },
            Accion::PonerImagen { id, archivo } => {
                // Una que se agregó no tiene otra a la cual volver.
                let imagen = parrafo_de(vista, id).filter(|p| {
                    p.tipo.es_recorte() && (archivo.is_some() || !p.es_imagen_agregada())
                });
                self.cambiar(imagen.map(|p| p.id), |c| c.imagen = archivo.clone())
            }
            Accion::AgregarImagenes {
                despues_de,
                archivos,
            } => self.agregar_imagenes(despues_de, archivos, vista),
            Accion::Reemplazar { consulta, elegidas } => {
                self.escribir(reemplazar(vista, &consulta, &elegidas))
            }
        };
        if paso.vacio() {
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
            orden: paso.orden.is_some().then(|| self.orden.clone()),
        }
    }

    fn escribir_una(&self, id: IdPalabra, texto: &str, vista: &[ParrafoRevisado]) -> Paso {
        let parrafo = parrafo_de(vista, id).filter(|p| self.eleva && !p.tipo.es_recorte());
        let Some(parrafo) = parrafo else {
            return self.escribir([(id, texto.to_string())]);
        };
        let lugar = parrafo.palabras.iter().position(|p| p.id == id);
        let anterior = lugar
            .and_then(|k| k.checked_sub(1))
            .map(|k| &parrafo.palabras[k]);
        let (con_llamada, texto) = elevar_lo_escrito(texto, anterior.map(|p| p.texto.as_str()));
        let mut cambios = Cambios::nuevos(self);
        cambios.escribir(id, &texto);
        if let (Some(anterior), Some(con_llamada)) = (anterior, con_llamada) {
            cambios.de(anterior.id).texto = Some(con_llamada);
        }
        cambios.paso()
    }

    fn escribir(&self, textos: impl IntoIterator<Item = (IdPalabra, String)>) -> Paso {
        let mut cambios = Cambios::nuevos(self);
        for (id, texto) in textos {
            let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
            cambios.escribir(id, &texto);
        }
        cambios.paso()
    }

    /// Hace el mismo cambio en varias palabras.
    fn cambiar(
        &self,
        ids: impl IntoIterator<Item = IdPalabra>,
        cambio: impl Fn(&mut Correccion),
    ) -> Paso {
        let mut cambios = Cambios::nuevos(self);
        for id in ids {
            cambio(cambios.de(id));
        }
        cambios.paso()
    }

    fn agregar_imagenes(
        &self,
        despues_de: Option<IdPalabra>,
        archivos: Vec<String>,
        vista: &[ParrafoRevisado],
    ) -> Paso {
        let anterior = match despues_de {
            Some(id) => parrafo_de(vista, id),
            None => vista.iter().find(|p| p.tipo != Tipo::Nota),
        };
        // Las notas van aparte del texto, y no llevan imágenes.
        let Some(anterior) = anterior.filter(|p| p.tipo != Tipo::Nota) else {
            return Paso::default();
        };
        // Si se le unió otro párrafo, lo que hubiera entre los dos queda detrás de ambos. La imagen va
        // con lo primero, para que no quede después de eso.
        let suyas = anterior
            .palabras
            .iter()
            .take_while(|p| !anterior.unidos.contains(&p.id));
        let mut detras = match suyas.last().or(anterior.palabras.last()) {
            Some(palabra) => palabra.id,
            None => return Paso::default(),
        };
        let mut cambios = Cambios::nuevos(self);
        let mut nuevas = Vec::new();
        for archivo in archivos {
            let Some(id) = cambios.numero_nuevo(detras) else {
                break;
            };
            let imagen = Correccion {
                empieza_parrafo: Some(true),
                tipo: Some(Tipo::Imagen),
                imagen: Some(archivo),
                despues_de: Some(detras),
                ..Correccion::default()
            };
            cambios.palabras.insert(id, imagen);
            nuevas.push(id);
            detras = id;
        }
        let mut paso = cambios.paso();
        if despues_de.is_none() && !nuevas.is_empty() {
            // Nada va antes del principio: hay que decir el orden de todo.
            let demas = vista.iter().flat_map(con_los_unidos);
            paso.orden = Some(nuevas.into_iter().chain(demas).collect());
        }
        paso
    }

    fn escribir_parrafos(
        &self,
        desde: IdPalabra,
        hasta: IdPalabra,
        textos: &[String],
        vista: &[ParrafoRevisado],
    ) -> Paso {
        let lugar = |id| vista.iter().position(|p| p.id == id);
        let (Some(desde), Some(hasta)) = (lugar(desde), lugar(hasta)) else {
            return Paso::default();
        };
        let tramo = &vista[desde.min(hasta)..=desde.max(hasta)];
        // Las notas van aparte: lo que se escribe en el texto no toca las que haya en medio.
        let de_notas = tramo[0].tipo == Tipo::Nota;
        let (imagenes, parrafos): (Vec<_>, Vec<_>) = tramo
            .iter()
            .filter(|p| (p.tipo == Tipo::Nota) == de_notas)
            .partition(|p| p.tipo.es_recorte());
        let viejas: Vec<(&ParrafoRevisado, usize)> = parrafos
            .iter()
            .flat_map(|p| (0..p.palabras.len()).map(move |i| (*p, i)))
            .collect();
        let nuevas: Vec<(usize, &str)> = textos
            .iter()
            .flat_map(|texto| texto.split_whitespace().enumerate())
            .collect();
        let destinos = {
            let viejas: Vec<&str> = viejas
                .iter()
                .map(|(p, i)| p.palabras[*i].texto.as_str())
                .collect();
            let nuevas: Vec<&str> = nuevas.iter().map(|(_, texto)| *texto).collect();
            repartir(&viejas, &nuevas)
        };

        let mut cambios = Cambios::nuevos(self);
        // Los que ya empezaban párrafo y lo siguen empezando.
        let mut siguen: HashSet<IdPalabra> = parrafos.first().map(|p| p.id).into_iter().collect();
        let mut anterior: Option<(&ParrafoRevisado, IdPalabra, Enfasis)> = None;
        for (k, (&(orden, texto), destino)) in nuevas.iter().zip(&destinos).enumerate() {
            let empieza = orden == 0 && k > 0;
            if let Some(vieja) = destino {
                let (parrafo, i) = viejas[*vieja];
                let palabra = &parrafo.palabras[i];
                if palabra.texto != texto {
                    cambios.escribir(palabra.id, texto);
                }
                if empieza && i == 0 {
                    siguen.insert(parrafo.id);
                } else if empieza {
                    separar(cambios.de(palabra.id), parrafo.tipo, parrafo.estilo);
                }
                anterior = Some((parrafo, palabra.id, palabra.enfasis));
            } else if let Some((parrafo, id, mut enfasis)) = anterior {
                // Después de un título o de un pie de foto se escribe texto, y de su tamaño.
                let sigue_igual = matches!(parrafo.tipo, Tipo::Nota | Tipo::Texto);
                if empieza && !sigue_igual {
                    enfasis = Enfasis::default();
                }
                let nueva = cambios.agregar(id, texto, enfasis);
                if empieza {
                    let (tipo, estilo) = match sigue_igual {
                        true => (parrafo.tipo, parrafo.estilo),
                        false => (Tipo::Texto, Estilo::default()),
                    };
                    separar(cambios.de(nueva), tipo, estilo);
                }
                anterior = Some((parrafo, nueva, enfasis));
            }
        }
        let usadas: HashSet<usize> = destinos.into_iter().flatten().collect();
        for (_, (parrafo, i)) in (viejas.iter().enumerate()).filter(|(k, _)| !usadas.contains(k)) {
            cambios.escribir(parrafo.palabras[*i].id, "");
        }
        for palabra in imagenes.iter().flat_map(|p| &p.palabras) {
            cambios.escribir(palabra.id, "");
        }
        for parrafo in parrafos.iter().filter(|p| !siguen.contains(&p.id)) {
            cambios.de(parrafo.id).empieza_parrafo = Some(false);
        }
        cambios.paso()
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
            orden: paso.orden.map(|orden| mem::replace(&mut self.orden, orden)),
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
        // Una palabra agregada no está en la foto.
        let original = parrafos
            .iter()
            .flat_map(|p| &p.palabras)
            .find(|p| p.id == id);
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
        let mut sugerencias = original.map_or_else(Vec::new, |original| {
            sugerir(original, &actual.texto, diccionario)
        });
        if let Some(propuesta) = propuesta {
            sugerencias.retain(|s| *s != propuesta.texto);
            sugerencias.insert(0, propuesta.texto);
        }
        let clave_actual = clave(&actual.texto);
        Some(Detalle {
            original: original
                .filter(|original| original.texto != actual.texto)
                // Ponerle la llamada de una nota no es corregirla.
                .filter(|original| {
                    !actual.texto.contains(es_elevada)
                        || sin_puntuacion(&original.texto) != sin_puntuacion(&actual.texto)
                })
                .map(|original| original.texto.clone()),
            sugerencias,
            iguales: palabras(vista)
                .filter(|p| !clave_actual.is_empty() && clave(&p.texto) == clave_actual)
                .count(),
            signos_iguales,
            empieza_parrafo: parrafo.palabras.first().is_some_and(|p| p.id == id),
        })
    }
}

/// Las correcciones de un paso, mientras se decide cómo quedan.
struct Cambios<'a> {
    revision: &'a Revision,
    palabras: BTreeMap<IdPalabra, Correccion>,
}

impl<'a> Cambios<'a> {
    fn nuevos(revision: &'a Revision) -> Self {
        Self {
            revision,
            palabras: BTreeMap::new(),
        }
    }

    fn de(&mut self, id: IdPalabra) -> &mut Correccion {
        self.palabras.entry(id).or_insert_with(|| {
            let anterior = self.revision.correcciones.get(&id);
            anterior.cloned().unwrap_or_default()
        })
    }

    fn escribir(&mut self, id: IdPalabra, texto: &str) {
        let correccion = self.de(id);
        let tenia = correccion.texto.as_deref().is_some_and(termina_en_llamada);
        let tiene = termina_en_llamada(texto);
        correccion.llamada = match correccion.llamada {
            llamada if tiene => llamada,
            DeQuien::Quitada => DeQuien::Quitada,
            _ if tenia => DeQuien::Quitada,
            _ => DeQuien::DelLibro,
        };
        correccion.texto = Some(texto.to_string());
        correccion.revisada = true;
    }

    /// Un número libre en la página de `anterior`. `None` si ya no quedan.
    fn numero_nuevo(&self, anterior: IdPalabra) -> Option<IdPalabra> {
        let pagina = anterior.pagina();
        let usados = self
            .revision
            .correcciones
            .keys()
            .chain(self.palabras.keys());
        let orden = usados
            .filter(|id| id.pagina() == pagina)
            .filter_map(|id| id.orden_de_agregada())
            .max()
            .map_or(0, |ultima| ultima + 1);
        IdPalabra::agregada(pagina, orden)
    }

    /// Agrega una palabra detrás de otra. Devuelve su número.
    fn agregar(&mut self, anterior: IdPalabra, texto: &str, enfasis: Enfasis) -> IdPalabra {
        let Some(id) = self.numero_nuevo(anterior) else {
            // Nadie agrega miles de palabras en una página, pero si pasa no se pierde ninguna.
            let correccion = self.de(anterior);
            let junto = correccion.texto.get_or_insert_default();
            junto.push(' ');
            junto.push_str(texto);
            return anterior;
        };
        self.palabras.insert(
            id,
            Correccion {
                texto: Some(texto.to_string()),
                revisada: true,
                enfasis,
                despues_de: Some(anterior),
                ..Correccion::default()
            },
        );
        id
    }

    fn paso(self) -> Paso {
        Paso {
            palabras: (self.palabras.into_iter())
                .map(|(id, correccion)| (id, Some(correccion)))
                .collect(),
            ..Paso::default()
        }
    }
}

/// Se anota qué es, para que no cambie si después cambia el párrafo del que se separó.
fn separar(correccion: &mut Correccion, tipo: Tipo, estilo: Estilo) {
    correccion.empieza_parrafo = Some(true);
    correccion.tipo = Some(tipo);
    correccion.estilo = estilo.del_corte();
}

struct Armado<'a> {
    id: IdPalabra,
    tipo: Tipo,
    estilo: Estilo,
    lugar: Lugar,
    palabras: Vec<PalabraArmada<'a>>,
    unidos: Vec<IdPalabra>,
}

struct PalabraArmada<'a> {
    id: IdPalabra,
    texto: String,
    letras: &'a [Letra],
    lugares: &'a [Lugar],
}

/// Un párrafo antes de ordenarlo y de unirlo.
struct Pieza<'a> {
    armado: Armado<'a>,
    /// Si es el principio de un párrafo de la foto, y no un corte de quien revisa.
    es_de_la_foto: bool,
    /// Si se pidió unirlo con el anterior.
    une: bool,
}

/// El texto sigue después de una nota o de una imagen, y una nota, después del texto.
fn con_quien_se_une(armados: &[Armado], tipo: Tipo) -> Option<usize> {
    match tipo {
        Tipo::Nota => armados.iter().rposition(|a| a.tipo == Tipo::Nota),
        Tipo::PieDeFoto => {
            let anterior = armados.iter().rposition(|a| a.tipo != Tipo::Nota)?;
            (!armados[anterior].tipo.es_recorte()).then_some(anterior)
        }
        tipo if tipo.es_recorte() => None,
        _ => armados
            .iter()
            .rposition(|a| !a.tipo.es_recorte() && !matches!(a.tipo, Tipo::Nota | Tipo::PieDeFoto)),
    }
}

/// El número de un párrafo y los de los que se le unieron, para ponerlos en orden.
fn con_los_unidos(parrafo: &ParrafoRevisado) -> impl Iterator<Item = IdPalabra> {
    std::iter::once(parrafo.id).chain(parrafo.unidos.iter().copied())
}

/// El orden nuevo de todos los párrafos. `None` si no hay a dónde moverlos.
fn mover(vista: &[ParrafoRevisado], ids: &[IdPalabra], sentido: Sentido) -> Option<Vec<IdPalabra>> {
    let elegidos: HashSet<IdPalabra> = parrafos_de(vista, ids).map(|p| p.id).collect();
    let es_nota = |i: usize| vista[i].tipo == Tipo::Nota;
    let primero = vista.iter().position(|p| elegidos.contains(&p.id))?;
    // Las notas se ven aparte, así que el vecino es el de su misma lista.
    let mut lista = (0..vista.len()).filter(|&i| es_nota(i) == es_nota(primero));
    let vecino = match sentido {
        Sentido::Arriba => lista.rfind(|&i| i < primero)?,
        Sentido::Abajo => {
            let ultimo = vista.iter().rposition(|p| elegidos.contains(&p.id))?;
            lista.find(|&i| i > ultimo)?
        }
    };
    let mut orden = Vec::with_capacity(vista.len());
    for (i, parrafo) in vista.iter().enumerate() {
        let movidos = || {
            let movidos = vista.iter().filter(|p| elegidos.contains(&p.id));
            movidos.flat_map(con_los_unidos).collect::<Vec<_>>()
        };
        if i == vecino && sentido == Sentido::Arriba {
            orden.extend(movidos());
        }
        if !elegidos.contains(&parrafo.id) {
            orden.extend(con_los_unidos(parrafo));
        }
        if i == vecino && sentido == Sentido::Abajo {
            orden.extend(movidos());
        }
    }
    Some(orden)
}

fn clave(texto: &str) -> String {
    sin_puntuacion(texto).to_lowercase()
}

fn palabras(vista: &[ParrafoRevisado]) -> impl Iterator<Item = &PalabraRevisada> {
    vista.iter().flat_map(|p| &p.palabras)
}

fn parrafo_de(vista: &[ParrafoRevisado], id: IdPalabra) -> Option<&ParrafoRevisado> {
    vista.iter().find(|p| p.palabras.iter().any(|p| p.id == id))
}

fn parrafos_de<'a>(
    vista: &'a [ParrafoRevisado],
    ids: &[IdPalabra],
) -> impl Iterator<Item = &'a ParrafoRevisado> {
    let ids: HashSet<IdPalabra> = ids.iter().copied().collect();
    vista
        .iter()
        .filter(move |p| p.palabras.iter().any(|p| ids.contains(&p.id)))
}

/// Cuántas palabras faltan por revisar.
pub fn contar_dudas(vista: &[ParrafoRevisado]) -> usize {
    palabras(vista).filter(|p| p.duda.is_some()).count()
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

/// La palabra hasta su llamada, si la tiene. Lo que sigue no se leyó con ella, o ya se entendió.
fn sin_llamada(texto: &str) -> &str {
    texto.find(es_elevada).map_or(texto, |i| &texto[..i])
}

fn letras_dudosas(letras: &[Letra]) -> Option<Duda> {
    let omitida = |o: Option<(char, f32)>| o.is_some_and(|(_, p)| p > LETRA_OMITIDA);
    // Si dudó de una raya fue por confundirla con un guion, y si leyó raya es que lo era. Y «6» o
    // «⁶» dan igual, porque las llamadas de nota se escriben con cifras normales.
    let da_igual = |l: &Letra| {
        let otra = l.alternativa.and_then(|(otra, _)| cifra(otra));
        l.c == '—' || otra.is_some() && cifra(l.c) == otra
    };
    let dudosa = |l: &Letra| l.confianza < LETRA_DUDOSA && !da_igual(l);
    let letras: Vec<usize> = letras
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

    pub(crate) fn libro(textos: &[&str]) -> Libro {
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

        fn numerar(&mut self) {
            self.revision.numerar_notas(&self.vista);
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
    fn cambiar_el_primero_no_cambia_lo_que_se_separo() {
        let mut m = Mesa::nueva(&["Dijo. Pasa. Respondió."]);
        m.hacer(Accion::SepararParrafo { id: m.id("Pasa.") });
        m.hacer(Accion::CambiarTipo {
            ids: vec![m.id("Dijo.")],
            tipo: Tipo::Titulo,
        });
        let tipos: Vec<Tipo> = m.vista.iter().map(|p| p.tipo).collect();
        assert_eq!(tipos, [Tipo::Titulo, Tipo::Texto]);
    }

    /// Escribe en los párrafos que van del que tiene una palabra al que tiene la otra.
    fn escribir(m: &mut Mesa, desde: &str, hasta: &str, textos: &[&str]) {
        let parrafo = |texto: &str| parrafo_de(&m.vista, m.id(texto)).unwrap().id;
        m.hacer(Accion::EscribirParrafos {
            desde: parrafo(desde),
            hasta: parrafo(hasta),
            textos: textos.iter().map(|t| t.to_string()).collect(),
        });
    }

    #[test]
    fn escribir_conserva_las_dudas_de_lo_que_no_se_toca() {
        let mut m = Mesa::nueva(&["dijo montana xkcd pasa."]);
        assert_eq!(m.desconocidas(), ["montana", "xkcd"]);
        let duda = m.id("xkcd");
        escribir(&mut m, "dijo", "dijo", &["dijo la montaña xkcd y pasa."]);
        assert_eq!(m.textos(), ["dijo la montaña xkcd y pasa."]);
        assert_eq!(m.desconocidas(), ["xkcd"]);
        assert_eq!(m.id("xkcd"), duda);
        // Lo agregado se señala donde estaba lo que tiene antes.
        let lugares = |t: &str| {
            palabras(&m.vista)
                .find(|p| p.texto == t)
                .unwrap()
                .lugares
                .clone()
        };
        assert_eq!(lugares("y"), lugares("xkcd"));
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos(), ["dijo montana xkcd pasa."]);
        m.hacer(Accion::Rehacer);
        assert_eq!(m.textos(), ["dijo la montaña xkcd y pasa."]);
    }

    #[test]
    fn se_puede_escribir_varias_veces_en_el_mismo_lugar() {
        let mut m = Mesa::nueva(&["dijo pasa."]);
        escribir(&mut m, "dijo", "dijo", &["dijo uno pasa."]);
        escribir(&mut m, "dijo", "dijo", &["dijo cero uno pasa."]);
        escribir(&mut m, "dijo", "dijo", &["dijo cero uno dos pasa."]);
        escribir(&mut m, "dijo", "dijo", &["dijo cero dos pasa. fin"]);
        escribir(&mut m, "dijo", "dijo", &["Ya dijo cero dos pasa. fin"]);
        assert_eq!(m.textos(), ["Ya dijo cero dos pasa. fin"]);
    }

    #[test]
    fn sigue_siendo_el_mismo_parrafo_aunque_pierda_su_principio() {
        let mut m = Mesa::nueva(&["Uno dos tres."]);
        let id = m.vista[0].id;
        escribir(&mut m, "Uno", "Uno", &["tres."]);
        assert_eq!((m.vista[0].id, m.textos()), (id, vec!["tres.".to_string()]));
        escribir(&mut m, "tres.", "tres.", &["y tres.", "Cuatro."]);
        assert_eq!((m.vista[0].id, m.vista.len()), (id, 2));
        escribir(&mut m, "tres.", "tres.", &["", "Cinco."]);
        assert_eq!(m.textos(), ["Cinco.", "Cuatro."]);
        assert_eq!(m.vista[0].id, id);
    }

    #[test]
    fn corta_un_parrafo_en_cualquier_letra() {
        let mut m = Mesa::nueva(&["Dijo. Pasa mucho.", "Otro."]);
        escribir(&mut m, "Dijo.", "Dijo.", &["Dijo.", "Pasa mucho."]);
        assert_eq!(m.textos(), ["Dijo.", "Pasa mucho.", "Otro."]);
        escribir(&mut m, "mucho.", "mucho.", &["Pasa mu", "cho."]);
        assert_eq!(m.textos(), ["Dijo.", "Pasa mu", "cho.", "Otro."]);
        m.hacer(Accion::UnirParrafo { id: m.id("cho.") });
        assert_eq!(m.textos(), ["Dijo.", "Pasa mu cho.", "Otro."]);
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos(), ["Dijo. Pasa mucho.", "Otro."]);
    }

    #[test]
    fn escribe_un_parrafo_que_no_estaba() {
        let mut m = Mesa::nueva(&["Primera noche", "Pasa."]);
        m.hacer(Accion::CambiarTipo {
            ids: vec![m.id("noche")],
            tipo: Tipo::Titulo,
        });
        escribir(
            &mut m,
            "noche",
            "noche",
            &["Primera noche", "Un texto nuevo."],
        );
        assert_eq!(m.textos(), ["Primera noche", "Un texto nuevo.", "Pasa."]);
        assert_eq!(
            m.vista[1].tipo,
            Tipo::Texto,
            "después de un título se escribe texto"
        );
    }

    #[test]
    fn borra_un_tramo_que_abarca_varios_parrafos() {
        let mut m = Mesa::nueva(&["Uno dos.", "Tres.", "Cuatro cinco.", "Seis."]);
        escribir(&mut m, "Uno", "cinco.", &["Uno cinco."]);
        assert_eq!(m.textos(), ["Uno cinco.", "Seis."]);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos().len(), 4);
    }

    #[test]
    fn mueve_parrafos_y_los_nuevos_van_a_su_lugar() {
        let mut m = Mesa::nueva(&["Uno.", "Dos.", "Tres."]);
        let mover = |m: &mut Mesa, texto: &str, sentido| {
            m.hacer(Accion::MoverParrafos {
                ids: vec![m.id(texto)],
                sentido,
            })
        };
        mover(&mut m, "Tres.", Sentido::Arriba);
        assert_eq!(m.textos(), ["Uno.", "Tres.", "Dos."]);
        mover(&mut m, "Tres.", Sentido::Arriba);
        assert_eq!(m.textos(), ["Tres.", "Uno.", "Dos."]);
        // Ya no puede subir más, así que no hay nada que deshacer.
        mover(&mut m, "Tres.", Sentido::Arriba);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.textos(), ["Uno.", "Tres.", "Dos."]);

        // Una página nueva va al final aunque el último párrafo se haya movido.
        let renglon = renglon("Cuatro.", 0.0, 0.0);
        let nueva = Bloque {
            tipo: Tipo::Texto,
            caja: renglon.caja(),
            renglones: vec![renglon],
        };
        m.libro.agregar(vec![nueva], &diccionario());
        m.vista = m.revision.ver(m.libro.parrafos(), &diccionario());
        assert_eq!(m.textos(), ["Uno.", "Tres.", "Dos.", "Cuatro."]);
        // Lo que se corta se queda junto, y se une con el que tenga antes en pantalla.
        escribir(&mut m, "Tres.", "Tres.", &["Tres y", "medio."]);
        assert_eq!(m.textos(), ["Uno.", "Tres y", "medio.", "Dos.", "Cuatro."]);
        m.hacer(Accion::UnirParrafo { id: m.id("Dos.") });
        assert_eq!(m.textos(), ["Uno.", "Tres y", "medio. Dos.", "Cuatro."]);
        mover(&mut m, "Dos.", Sentido::Abajo);
        assert_eq!(m.textos(), ["Uno.", "Tres y", "Cuatro.", "medio. Dos."]);
    }

    #[test]
    fn da_estilo_a_varios_y_se_deshace_junto() {
        let mut m = Mesa::nueva(&["Uno.", "Dos."]);
        let ids = vec![m.id("Uno."), m.id("Dos.")];
        m.hacer(Accion::DarEstilo {
            ids: ids.clone(),
            estilo: CambioDeEstilo::Espacio(true),
        });
        m.hacer(Accion::DarEnfasis {
            ids,
            cursiva: Some(true),
            negrita: None,
        });
        assert!(m.vista.iter().all(|p| p.estilo.espacio));
        assert!(palabras(&m.vista).all(|p| p.enfasis.cursiva && !p.enfasis.negrita));
        m.hacer(Accion::Deshacer);
        assert!(palabras(&m.vista).all(|p| !p.enfasis.cursiva));
        assert!(m.vista.iter().all(|p| p.estilo.espacio));
    }

    /// Un libro con tres notas, ya numeradas.
    fn con_notas(texto: &str) -> Mesa {
        let mut m = Mesa::nueva(&[texto, "(14) Pasa.", "(15) Pasa.", "(16) Pasa."]);
        m.revision.poner_llamadas_elevadas(true);
        for id in ["(14)", "(15)", "(16)"].map(|n| {
            m.vista[1..]
                .iter()
                .find_map(|p| p.palabras.iter().find(|w| w.texto == n))
                .unwrap()
                .id
        }) {
            m.hacer(Accion::CambiarTipo {
                ids: vec![id],
                tipo: Tipo::Nota,
            });
        }
        m.revision.hechos.clear();
        m.numerar();
        m
    }

    #[test]
    fn numera_las_notas_sin_dar_nada_por_revisado() {
        let m = con_notas("dijo xkcd (14), montaña (15) dijo (16) montaña (a5).");
        assert!(!m.revision.se_puede_deshacer());
        assert_eq!(
            m.textos(),
            [
                "dijo xkcd¹, montaña² dijo³ montaña (a5).",
                "¹ Pasa.",
                "² Pasa.",
                "³ Pasa."
            ]
        );
        // La desconocida lo sigue siendo, y la llamada que no se sabe de quién es se marca.
        assert_eq!(m.desconocidas(), ["xkcd¹,"]);
        let sin_nota = palabras(&m.vista).find(|p| p.duda == Some(Duda::Llamada));
        assert_eq!(sin_nota.unwrap().texto, "(a5).");
    }

    #[test]
    fn al_quitar_una_nota_cambian_las_que_siguen_y_se_deshace_junto() {
        let mut m = con_notas("dijo (14), montaña (15) y (16).");
        let antes = m.textos();
        let nota = m.vista[2].palabras.iter().map(|p| p.id).collect::<Vec<_>>();
        m.hacer(Accion::Escribir {
            id: nota[1],
            texto: String::new(),
        });
        m.numerar();
        m.hacer(Accion::Escribir {
            id: nota[0],
            texto: String::new(),
        });
        m.numerar();
        assert_eq!(m.textos(), ["dijo¹, montaña (2) y².", "¹ Pasa.", "² Pasa."]);
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Deshacer);
        m.numerar();
        assert_eq!(m.textos(), antes);
    }

    #[test]
    fn no_vuelve_a_poner_la_llamada_que_alguien_quito() {
        let mut m = con_notas("dijo (14), montaña (15) y (16).");
        m.hacer(Accion::Escribir {
            id: m.id("montaña²"),
            texto: "montaña".to_string(),
        });
        m.numerar();
        assert_eq!(m.textos()[0], "dijo¹, montaña y³.");
        let quitada = &m.revision.correcciones[&m.id("montaña")];
        assert_eq!(quitada.llamada, DeQuien::Quitada);
    }

    #[test]
    fn el_salto_se_queda_donde_se_puso() {
        let mut m = Mesa::nueva(&["Dijo. Pasa mucho.", "Otro."]);
        let dar = |m: &mut Mesa, estilo| {
            let ids = vec![m.id("Dijo.")];
            m.hacer(Accion::DarEstilo { ids, estilo });
        };
        dar(&mut m, CambioDeEstilo::Salto(true));
        dar(&mut m, CambioDeEstilo::Espacio(true));
        escribir(&mut m, "Dijo.", "Dijo.", &["Dijo.", "Pasa mucho."]);
        m.hacer(Accion::SepararParrafo { id: m.id("mucho.") });
        let ver = |m: &Mesa| -> Vec<(bool, bool)> {
            let estilos = m.vista.iter().map(|p| p.estilo);
            estilos.map(|e| (e.salto, e.espacio)).collect()
        };
        assert_eq!(
            ver(&m),
            [(true, true), (false, true), (false, true), (false, false)]
        );
        dar(&mut m, CambioDeEstilo::Quitar);
        assert_eq!(ver(&m)[0], (true, false));
    }

    #[test]
    fn reemplaza_solo_las_imagenes() {
        let mut m = Mesa::nueva(&["Uno."]);
        let caja = m.vista[0].lugar.caja;
        let imagen = Bloque {
            tipo: Tipo::Imagen,
            caja,
            renglones: Vec::new(),
        };
        m.libro.agregar(vec![imagen], &diccionario());
        m.vista = m.revision.ver(m.libro.parrafos(), &diccionario());
        for (parrafo, esperada) in [(0, None), (1, Some("otra.jpg"))] {
            m.hacer(Accion::PonerImagen {
                id: m.vista[parrafo].palabras[0].id,
                archivo: Some("otra.jpg".into()),
            });
            assert_eq!(m.vista[parrafo].imagen.as_deref(), esperada);
        }
        m.hacer(Accion::Deshacer);
        assert_eq!(m.vista[1].imagen, None);
    }

    impl Mesa {
        /// Agrega imágenes detrás del párrafo de una palabra, o al principio.
        fn agregar_imagenes(&mut self, detras_de: Option<&str>, archivos: &[&str]) {
            self.hacer(Accion::AgregarImagenes {
                despues_de: detras_de.map(|texto| self.id(texto)),
                archivos: archivos.iter().map(|a| a.to_string()).collect(),
            });
        }

        /// Lo que dice cada párrafo, o el archivo de cada imagen entre corchetes.
        fn con_imagenes(&self) -> Vec<String> {
            let ver = |p: &ParrafoRevisado| match p.tipo.es_recorte() {
                true => format!("[{}]", p.imagen.as_deref().unwrap_or("foto")),
                false => p.texto(),
            };
            self.vista.iter().map(ver).collect()
        }
    }

    #[test]
    fn agrega_imagenes_detras_de_un_parrafo_y_se_deshace_junto() {
        let mut m = Mesa::nueva(&["Uno dos.", "Tres."]);
        m.agregar_imagenes(Some("Uno"), &["a.jpg", "b.jpg"]);
        assert_eq!(
            m.con_imagenes(),
            ["Uno dos.", "[a.jpg]", "[b.jpg]", "Tres."]
        );
        assert!(m.vista[1].es_imagen_agregada() && !m.vista[0].es_imagen_agregada());
        assert_eq!(m.revision.imagenes().count(), 2);
        // Otra más, detrás de la primera imagen.
        let primera = m.vista[1].id;
        m.hacer(Accion::AgregarImagenes {
            despues_de: Some(primera),
            archivos: vec!["c.jpg".into()],
        });
        assert_eq!(m.con_imagenes()[1..4], ["[a.jpg]", "[c.jpg]", "[b.jpg]"]);
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.con_imagenes(), ["Uno dos.", "Tres."]);
        m.hacer(Accion::Rehacer);
        assert_eq!(m.con_imagenes().len(), 4);
    }

    #[test]
    fn agrega_una_imagen_antes_de_todo() {
        let mut m = Mesa::nueva(&["Uno.", "Dos."]);
        m.agregar_imagenes(None, &["a.jpg", "b.jpg"]);
        assert_eq!(m.con_imagenes(), ["[a.jpg]", "[b.jpg]", "Uno.", "Dos."]);
        m.agregar_imagenes(Some("Uno."), &["c.jpg"]);
        assert_eq!(m.con_imagenes()[2..], ["Uno.", "[c.jpg]", "Dos."]);
        m.hacer(Accion::Deshacer);
        m.hacer(Accion::Deshacer);
        assert_eq!(m.con_imagenes(), ["Uno.", "Dos."]);
    }

    #[test]
    fn una_imagen_en_medio_de_un_parrafo_no_se_queda_con_el_texto() {
        let mut m = Mesa::nueva(&["Uno dos tres.", "Cuatro."]);
        m.hacer(Accion::SepararParrafo { id: m.id("tres.") });
        m.agregar_imagenes(Some("dos"), &["a.jpg"]);
        assert_eq!(m.con_imagenes(), ["Uno dos", "[a.jpg]", "tres.", "Cuatro."]);
        // Lo que se escribe al final del párrafo va antes de la imagen.
        let id = m.vista[0].id;
        m.hacer(Accion::EscribirParrafos {
            desde: id,
            hasta: id,
            textos: vec!["Uno dos y medio".into()],
        });
        assert_eq!(m.con_imagenes()[..2], ["Uno dos y medio", "[a.jpg]"]);
        // Al unir los dos pedazos, la imagen queda después.
        m.hacer(Accion::UnirParrafo { id: m.id("tres.") });
        assert_eq!(
            m.con_imagenes(),
            ["Uno dos y medio tres.", "[a.jpg]", "Cuatro."]
        );
        assert_eq!(m.vista[0].tipo, Tipo::Texto);
        // Otra imagen va justo detrás del párrafo, y no detrás de la que ya había.
        m.agregar_imagenes(Some("tres."), &["b.jpg"]);
        assert_eq!(m.con_imagenes()[1..3], ["[b.jpg]", "[a.jpg]"]);
    }

    #[test]
    fn una_imagen_agregada_se_mueve_se_describe_y_se_quita() {
        let mut m = Mesa::nueva(&["Uno.", "Dos.", "Tres."]);
        m.agregar_imagenes(Some("Uno."), &["a.jpg"]);
        let id = m.vista[1].palabras[0].id;
        m.hacer(Accion::MoverParrafos {
            ids: vec![id],
            sentido: Sentido::Abajo,
        });
        assert_eq!(m.con_imagenes(), ["Uno.", "Dos.", "[a.jpg]", "Tres."]);
        m.hacer(Accion::Escribir {
            id,
            texto: "La plaza de noche".into(),
        });
        assert_eq!(m.vista[2].texto(), "La plaza de noche");
        // No tiene una imagen de la foto a la cual volver.
        m.hacer(Accion::PonerImagen { id, archivo: None });
        assert_eq!(m.vista[2].imagen.as_deref(), Some("a.jpg"));
        m.hacer(Accion::PonerImagen {
            id,
            archivo: Some("b.jpg".into()),
        });
        assert_eq!(m.vista[2].imagen.as_deref(), Some("b.jpg"));
        m.hacer(Accion::Escribir {
            id,
            texto: String::new(),
        });
        assert_eq!(m.con_imagenes(), ["Uno.", "Dos.", "Tres."]);
    }

    #[test]
    fn una_nota_no_lleva_imagenes() {
        let mut m = Mesa::nueva(&["Uno.", "Dos."]);
        m.hacer(Accion::CambiarTipo {
            ids: vec![m.id("Dos.")],
            tipo: Tipo::Nota,
        });
        m.agregar_imagenes(Some("Dos."), &["a.jpg"]);
        assert_eq!(m.con_imagenes(), ["Uno.", "Dos."]);
    }

    #[test]
    fn el_tamano_se_hereda_al_escribir_y_se_quita_con_el_estilo() {
        let mut m = Mesa::nueva(&["Uno dos.", "Tres."]);
        let ids = m.vista[0].palabras.iter().map(|p| p.id).collect();
        m.hacer(Accion::DarTamano {
            ids,
            tamano: Some(150),
        });
        let tamanos = |m: &Mesa| -> Vec<Option<u16>> {
            palabras(&m.vista).map(|p| p.enfasis.tamano).collect()
        };
        assert_eq!(tamanos(&m), [Some(150), Some(150), None]);
        let id = m.vista[0].id;
        let escribir = |m: &mut Mesa, textos: &[&str]| {
            m.hacer(Accion::EscribirParrafos {
                desde: id,
                hasta: id,
                textos: textos.iter().map(|t| t.to_string()).collect(),
            });
        };
        escribir(&mut m, &["Uno dos. Más.", "Otro."]);
        assert_eq!(tamanos(&m)[..4], [Some(150); 4]);
        m.hacer(Accion::Deshacer);
        // Después de un título se escribe texto, con las letras del texto.
        m.hacer(Accion::CambiarTipo {
            ids: vec![m.id("Uno")],
            tipo: Tipo::Titulo,
        });
        escribir(&mut m, &["Uno dos.", "Pasa."]);
        assert_eq!(tamanos(&m), [Some(150), Some(150), None, None]);
        m.hacer(Accion::DarEstilo {
            ids: vec![m.id("Uno")],
            estilo: CambioDeEstilo::Quitar,
        });
        assert_eq!(tamanos(&m), [None; 4]);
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
