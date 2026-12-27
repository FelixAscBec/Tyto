//! Qué pasó con cada palabra cuando alguien escribe en un párrafo.
//!
//! La ventana solo manda cómo quedó el texto. Aquí se averigua qué palabras siguen siendo las
//! mismas, para no perder su lugar en la foto ni sus dudas.

/// Con párrafos enormes y muy cambiados, comparar todo con todo tardaría demasiado.
const COMPARACIONES: usize = 4_000_000;

/// Para cada palabra nueva, la vieja de la que viene. `None` es que se agregó.
///
/// Las que no aparecen se quitaron. La primera siempre viene de alguna, para que las agregadas
/// tengan detrás de quién ir.
pub fn repartir(viejas: &[&str], nuevas: &[&str]) -> Vec<Option<usize>> {
    let mut destinos: Vec<Option<usize>> = vec![None; nuevas.len()];
    let iguales = |(a, b): &(&&str, &&str)| a == b;
    let principio = viejas.iter().zip(nuevas).take_while(iguales).count();
    let final_ = viejas[principio..]
        .iter()
        .rev()
        .zip(nuevas[principio..].iter().rev())
        .take_while(iguales)
        .count();
    let (fin_viejas, fin_nuevas) = (viejas.len() - final_, nuevas.len() - final_);
    let mut fijas: Vec<(usize, usize)> = (0..principio).map(|i| (i, i)).collect();
    fijas.extend(
        comunes(
            &viejas[principio..fin_viejas],
            &nuevas[principio..fin_nuevas],
        )
        .into_iter()
        .map(|(i, j)| (principio + i, principio + j)),
    );
    fijas.extend((0..final_).map(|k| (fin_viejas + k, fin_nuevas + k)));

    // Entre dos que no cambiaron, las demás se corresponden en orden.
    let (mut i, mut j) = (0, 0);
    for (vieja, nueva) in fijas.into_iter().chain([(viejas.len(), nuevas.len())]) {
        for (vieja, nueva) in (i..vieja).zip(j..nueva) {
            destinos[nueva] = Some(vieja);
        }
        if nueva < nuevas.len() {
            destinos[nueva] = Some(vieja);
        }
        (i, j) = (vieja + 1, nueva + 1);
    }
    if destinos.first() == Some(&None)
        && let Some(primera) = destinos.iter().position(Option::is_some)
    {
        destinos.swap(0, primera);
    }
    destinos
}

/// La serie más larga de palabras que están en las dos, en el mismo orden.
fn comunes(viejas: &[&str], nuevas: &[&str]) -> Vec<(usize, usize)> {
    let (n, m) = (viejas.len(), nuevas.len());
    if n * m == 0 || n * m > COMPARACIONES {
        return Vec::new();
    }
    // `largo[i][j]`: cuántas hay en común desde `i` y desde `j`.
    let mut largo = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            largo[i][j] = match viejas[i] == nuevas[j] {
                true => largo[i + 1][j + 1] + 1,
                false => largo[i + 1][j].max(largo[i][j + 1]),
            };
        }
    }
    let mut pares = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if viejas[i] == nuevas[j] {
            pares.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if largo[i + 1][j] >= largo[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pares
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn probar(viejas: &str, nuevas: &str) -> Vec<Option<usize>> {
        let partir = |t: &'static str| t.split_whitespace().collect::<Vec<_>>();
        repartir(
            &partir(viejas.to_string().leak()),
            &partir(nuevas.to_string().leak()),
        )
    }

    #[test]
    fn lo_que_no_cambia_conserva_su_palabra() {
        assert_eq!(probar("a b c", "a b c"), [Some(0), Some(1), Some(2)]);
        assert_eq!(probar("a b c", "a x c"), [Some(0), Some(1), Some(2)]);
        assert_eq!(probar("a b c", "a c"), [Some(0), Some(2)]);
        assert_eq!(probar("a b", "a x y b"), [Some(0), None, None, Some(1)]);
        assert_eq!(probar("a b", "a b c"), [Some(0), Some(1), None]);
    }

    #[test]
    fn junta_y_separa_palabras() {
        assert_eq!(
            probar("la mon taña azul", "la montaña azul"),
            [Some(0), Some(1), Some(3)]
        );
        assert_eq!(
            probar("dijo queno viene", "dijo que no viene"),
            [Some(0), Some(1), None, Some(2)]
        );
    }

    #[test]
    fn la_primera_siempre_viene_de_alguna() {
        assert_eq!(
            probar("mundo feliz", "Hola mundo feliz"),
            [Some(0), None, Some(1)]
        );
        assert_eq!(probar("a", "x y a"), [Some(0), None, None]);
    }

    #[test]
    fn quitar_todo_no_falla() {
        assert!(probar("a b", "").is_empty());
        assert_eq!(probar("", "a"), [None]);
    }
}
