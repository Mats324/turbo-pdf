//! Geometria della tavola: come si dividono lo spazio da due a quattro documenti. Misure relative, da 0 a 1.
use serde::{Deserialize, Serialize};

pub const MAX: usize = 4;
/// Nessuna area diventa troppo stretta per leggerci.
const LEAST: f32 = 0.15;
pub type Frame = [f32; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Columns,
    Rows,
    /// In tre: una grande a sinistra e due a destra.
    Grid,
}

/// Bordo che si trascina: sinistra, alto, lunghezza, e se è in piedi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub at: (f32, f32),
    pub long: f32,
    pub upright: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
/// Dove cade una scheda lasciata sulla pagina.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Prende il posto di quella che c'è.
    Over(usize),
    Beside(Side),
}

/// Misure usabili, qualunque cosa ci fosse scritta nel file.
pub fn sizes(form: Form, n: usize, given: &[f32]) -> Vec<f32> {
    let fine = |v: &[f32]| v.iter().all(|x| x.is_finite() && *x >= LEAST * 0.99);
    if form == Form::Grid && n > 2 { return if given.len() == 2 && fine(given) && given.iter().all(|x| *x <= 1.0 - LEAST * 0.99) { given.into() } else { vec![0.5, 0.5] } }
    let sum: f32 = given.iter().sum();
    if given.len() == n && fine(given) && (sum - 1.0).abs() < 0.01 { given.into() } else { vec![1.0 / n.max(1) as f32; n] }
}

pub fn frames(form: Form, n: usize, given: &[f32]) -> (Vec<Frame>, Vec<Cut>) {
    let s = sizes(form, n, given);
    if form == Form::Grid && n > 2 {
        let (c, r) = (s[0], s[1]);
        let cuts = |from: f32| vec![Cut { at: (c, 0.0), long: 1.0, upright: true }, Cut { at: (from, r), long: 1.0 - from, upright: false }];
        return if n == 3 {
            (vec![[0.0, 0.0, c, 1.0], [c, 0.0, 1.0 - c, r], [c, r, 1.0 - c, 1.0 - r]], cuts(c))
        } else {
            (vec![[0.0, 0.0, c, r], [c, 0.0, 1.0 - c, r], [0.0, r, c, 1.0 - r], [c, r, 1.0 - c, 1.0 - r]], cuts(0.0))
        };
    }
    let across = form != Form::Rows;
    let mut at = 0.0;
    let (mut f, mut cuts) = (Vec::new(), Vec::new());
    for (i, w) in s.iter().enumerate() {
        f.push(if across { [at, 0.0, *w, 1.0] } else { [0.0, at, 1.0, *w] });
        at += w;
        if i + 1 < n { cuts.push(Cut { at: if across { (at, 0.0) } else { (0.0, at) }, long: 1.0, upright: across }) }
    }
    (f, cuts)
}

/// Porta un bordo in un punto: cedono solo le due aree che separa.
pub fn drag(form: Form, n: usize, given: &[f32], cut: usize, to: f32) -> Vec<f32> {
    let mut s = sizes(form, n, given);
    if !to.is_finite() { return s }
    if form == Form::Grid && n > 2 {
        if let Some(v) = s.get_mut(cut) { *v = to.clamp(LEAST, 1.0 - LEAST) }
        return s;
    }
    if cut + 1 >= s.len() { return s }
    let before: f32 = s[..cut].iter().sum();
    let both = s[cut] + s[cut + 1];
    let first = (to - before).clamp(LEAST, both - LEAST);
    (s[cut], s[cut + 1]) = (first, both - first);
    s
}

/// Che cosa succede lasciando una scheda in `p`, e quale parte illuminare.
pub fn zone(form: Form, n: usize, given: &[f32], p: (f32, f32)) -> (Zone, Frame) {
    let (x, y) = p;
    let near = [(x, Side::Left), (1.0 - x, Side::Right), (y, Side::Top), (1.0 - y, Side::Bottom)].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    let edge = |k: f32| match near.1 { Side::Left => [0.0, 0.0, k, 1.0], Side::Right => [1.0 - k, 0.0, k, 1.0], Side::Top => [0.0, 0.0, 1.0, k], Side::Bottom => [0.0, 1.0 - k, 1.0, k] };
    if n < 2 { return (Zone::Beside(near.1), edge(0.5)) }
    if n < MAX && near.0 < 0.14 { return (Zone::Beside(near.1), edge(1.0 / (n + 1) as f32)) }
    let (f, _) = frames(form, n, given);
    let i = f.iter().position(|r| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).unwrap_or(n - 1);
    (Zone::Over(i), f[i])
}
/// Forma dopo aver aggiunto un'area su un lato.
pub fn grown(form: Form, n: usize, side: Side) -> Form {
    let wish = if matches!(side, Side::Left | Side::Right) { Form::Columns } else { Form::Rows };
    if n < 2 || form == wish { wish } else { Form::Grid }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FORMS: [Form; 3] = [Form::Columns, Form::Rows, Form::Grid];
    #[test]
    fn areas_fill_the_space_whatever_the_file_says() {
        for form in FORMS { for n in 2..=MAX { for given in [vec![], vec![f32::NAN; n], vec![9.0, 9.0], vec![0.3, 0.7], vec![0.0; n]] {
            let (f, cuts) = frames(form, n, &given);
            let area: f32 = f.iter().map(|r| r[2] * r[3]).sum();
            assert!(f.len() == n && (area - 1.0).abs() < 1e-4 && !cuts.is_empty() && f.iter().all(|r| r[2] > 0.1 && r[3] > 0.1), "{form:?} {n} {given:?}");
        } } }
    }
    #[test]
    fn a_border_moves_only_its_neighbours() {
        let s = drag(Form::Columns, 3, &[], 1, 0.9);
        assert!((s[0] - 1.0 / 3.0).abs() < 1e-5 && (s[2] - LEAST).abs() < 1e-5 && (s.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert_eq!(drag(Form::Grid, 4, &[], 1, 0.3), [0.5, 0.3]);
        assert_eq!(drag(Form::Rows, 2, &[], 0, -5.0)[0], LEAST);
        assert_eq!(drag(Form::Rows, 2, &[], 7, 0.3), [0.5, 0.5]);
    }
    #[test]
    fn dropping_on_the_page_says_where_it_goes() {
        assert_eq!(zone(Form::Columns, 1, &[], (0.2, 0.5)).0, Zone::Beside(Side::Left));
        assert_eq!(zone(Form::Columns, 1, &[], (0.5, 0.9)), (Zone::Beside(Side::Bottom), [0.0, 0.5, 1.0, 0.5]));
        assert_eq!(zone(Form::Columns, 2, &[], (0.7, 0.5)).0, Zone::Over(1));
        assert_eq!(zone(Form::Columns, 2, &[], (0.97, 0.5)).0, Zone::Beside(Side::Right));
        // con quattro aree non ce ne sta una quinta
        assert_eq!(zone(Form::Grid, 4, &[], (0.99, 0.9)).0, Zone::Over(3));
        assert_eq!((grown(Form::Columns, 2, Side::Right), grown(Form::Columns, 2, Side::Top), grown(Form::Grid, 1, Side::Top)), (Form::Columns, Form::Grid, Form::Rows));
    }
}
