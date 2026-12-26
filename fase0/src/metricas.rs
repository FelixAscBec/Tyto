//! Compara lo que leyó el OCR con la transcripción correcta.

use std::collections::BTreeMap;

/// Un paso para convertir el texto correcto en el leído.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paso {
    /// Índices en el correcto y en el leído. Pueden ser iguales o no.
    Pareja(usize, usize),
    /// Está en el correcto y el OCR no lo leyó.
    Falta(usize),
    /// El OCR lo leyó y no está en el correcto.
    Sobra(usize),
}

/// Alineación de costo mínimo. `cambio` cuesta de 0 a 1; faltar o sobrar cuesta 1.
fn alinear<T>(correcto: &[T], leido: &[T], cambio: impl Fn(&T, &T) -> f32) -> Vec<Paso> {
    let (n, m) = (correcto.len(), leido.len());
    let ancho = m + 1;
    let mut costo = vec![0f32; (n + 1) * ancho];
    for (j, celda) in costo[..ancho].iter_mut().enumerate() {
        *celda = j as f32;
    }
    for i in 1..=n {
        costo[i * ancho] = i as f32;
        for j in 1..=m {
            let pareja = costo[(i - 1) * ancho + j - 1] + cambio(&correcto[i - 1], &leido[j - 1]);
            let falta = costo[(i - 1) * ancho + j] + 1.0;
            let sobra = costo[i * ancho + j - 1] + 1.0;
            costo[i * ancho + j] = pareja.min(falta).min(sobra);
        }
    }
    let (mut i, mut j) = (n, m);
    let mut pasos = Vec::with_capacity(n.max(m));
    while i > 0 || j > 0 {
        let aqui = costo[i * ancho + j];
        if i > 0
            && j > 0
            && aqui == costo[(i - 1) * ancho + j - 1] + cambio(&correcto[i - 1], &leido[j - 1])
        {
            i -= 1;
            j -= 1;
            pasos.push(Paso::Pareja(i, j));
        } else if i > 0 && aqui == costo[(i - 1) * ancho + j] + 1.0 {
            i -= 1;
            pasos.push(Paso::Falta(i));
        } else {
            j -= 1;
            pasos.push(Paso::Sobra(j));
        }
    }
    pasos.reverse();
    pasos
}

pub struct Letras {
    pub total: usize,
    pub errores: usize,
    /// Cuántas veces se leyó una letra por otra. `None` es que faltó o sobró.
    pub confusiones: BTreeMap<(Option<char>, Option<char>), usize>,
}

pub fn comparar_letras(correcto: &str, leido: &str) -> Letras {
    let correcto: Vec<char> = normalizar(correcto).chars().collect();
    let leido: Vec<char> = normalizar(leido).chars().collect();
    let mut confusiones = BTreeMap::new();
    for paso in alinear(&correcto, &leido, |a, b| if a == b { 0.0 } else { 1.0 }) {
        let clave = match paso {
            Paso::Pareja(i, j) if correcto[i] == leido[j] => continue,
            Paso::Pareja(i, j) => (Some(correcto[i]), Some(leido[j])),
            Paso::Falta(i) => (Some(correcto[i]), None),
            Paso::Sobra(j) => (None, Some(leido[j])),
        };
        *confusiones.entry(clave).or_insert(0) += 1;
    }
    Letras {
        total: correcto.len(),
        errores: confusiones.values().sum(),
        confusiones,
    }
}

/// Empareja palabras parecidas, para saber qué quiso decir cada una de las leídas.
pub fn alinear_palabras(correctas: &[String], leidas: &[String]) -> Vec<Paso> {
    alinear(correctas, leidas, |a, b| {
        if a == b {
            return 0.0;
        }
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let cambios = alinear(&a, &b, |x, y| if x == y { 0.0 } else { 1.0 })
            .iter()
            .filter(|p| !matches!(p, Paso::Pareja(i, j) if a[*i] == b[*j]))
            .count();
        // Nunca 0 para palabras distintas, ni tan barato como una pareja exacta.
        0.1 + 0.9 * (cambios as f32 / a.len().max(b.len()) as f32).min(1.0)
    })
}

/// Iguala lo que se ve idéntico en papel: los saltos de renglón y los puntos suspensivos.
pub fn normalizar(texto: &str) -> String {
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    palabras.join(" ").replace('…', "...")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn palabras(texto: &str) -> Vec<String> {
        texto.split(' ').map(String::from).collect()
    }

    #[test]
    fn cuenta_cambios_faltas_y_sobras() {
        let r = comparar_letras("¡qué día!", "que diaa!");
        assert_eq!(r.total, 9);
        assert_eq!(r.errores, 4);
        assert_eq!(r.confusiones[&(Some('¡'), None)], 1);
        assert_eq!(r.confusiones[&(Some('é'), Some('e'))], 1);
    }

    #[test]
    fn los_saltos_de_renglon_no_son_errores() {
        assert_eq!(comparar_letras("uno\ndos", "uno  dos").errores, 0);
    }

    #[test]
    fn los_puntos_suspensivos_se_escriben_de_dos_formas() {
        assert_eq!(comparar_letras("soñadora…", "soñadora...").errores, 0);
    }

    #[test]
    fn empareja_la_palabra_mal_leida_con_la_correcta() {
        let pasos = alinear_palabras(
            &palabras("encontré tu cuaderno azul"),
            &palabras("tu cuadermo azul x"),
        );
        assert_eq!(
            pasos,
            [
                Paso::Falta(0),
                Paso::Pareja(1, 0),
                Paso::Pareja(2, 1),
                Paso::Pareja(3, 2),
                Paso::Sobra(3)
            ]
        );
    }
}
