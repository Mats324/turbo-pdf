//! Come la finestra si adatta allo spazio. Un solo calcolo per tutti: titolo, colonna, barra, pannelli.
//! Misure in rem: con testi più grandi la stessa finestra è più stretta.
//! L'ordine è fisso. Prima si stringono i pannelli, poi diventano cassetti sopra la pagina, poi i loro richiami passano nella barra, infine la colonna diventa un menu.
use crate::board::Form;

/// Con un pannello accanto, la pagina ha almeno questo.
pub const PAGE: f32 = 36.0;
/// Con le sole file di icone.
pub const PAGE_STRIPS: f32 = 30.0;
/// Sotto questa larghezza, o altezza, la colonna delle aree diventa un menu.
pub const RAIL: (f32, f32) = (34.0, 24.0);
/// Larghezza di una fila di icone.
pub const STRIP: f32 = 2.75;
/// Un'area più stretta di così non si legge: le colonne diventano righe.
pub const PANE: f32 = 18.0;

/// Un lato: quanto vuole e quanto gli basta. `open` è la scelta dell'utente.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Want { pub any: bool, pub open: bool, pub width: f32, pub least: f32 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Need {
    pub width: f32,
    pub height: f32,
    /// Spazio fra due elementi.
    pub gap: f32,
    pub rail: f32,
    pub left: Want,
    pub right: Want,
    /// Se ne sta uno solo, vince l'ultimo aperto.
    pub last_right: bool,
    /// Finestra essenziale: niente colonna, barra e richiami.
    pub bare: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    /// Accanto alla pagina, largo così.
    Beside(f32),
    /// Chiuso o senza posto: una fila di icone, e si apre sopra la pagina.
    Strip,
    /// Come sopra, ma il richiamo sta nella barra.
    Corner,
    /// Nessun pannello da questa parte, o nessun richiamo.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Title { Wide, Icons, Few, Least }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub title: Title,
    pub rail: bool,
    pub left: Side,
    pub right: Side,
    /// Spazio che resta alla pagina.
    pub page: f32,
}
impl Default for Plan {
    fn default() -> Self { plan(&Need { width: 85.0, height: 55.0, gap: 0.5, rail: 3.4, ..Need::default() }) }
}

pub fn plan(n: &Need) -> Plan {
    let title = if n.width >= 66.0 { Title::Wide } else if n.width >= 44.0 { Title::Icons } else if n.width >= 26.0 { Title::Few } else { Title::Least };
    let rail = !n.bare && n.width >= RAIL.0 && n.height >= RAIL.1;
    let base = n.width - 2.0 * n.gap - if rail { n.rail + n.gap } else { 0.0 };
    if n.bare { return Plan { title, rail, left: Side::Gone, right: Side::Gone, page: base } }
    // quanto prende un lato se è accanto, oppure no
    let cost = |w: &Want, beside: bool| if !w.any { 0.0 } else { n.gap + if beside { w.least } else { STRIP } };
    let (l, r) = (n.left.any && n.left.open, n.right.any && n.right.open);
    let one = if l && r { (!n.last_right, n.last_right) } else { (l, r) };
    let fits = |(l, r): (bool, bool)| (l || r) && base - cost(&n.left, l) - cost(&n.right, r) >= PAGE;
    let (l, r) = if fits((l, r)) { (l, r) } else if fits(one) { one } else { (false, false) };
    let mut page = base - cost(&n.left, l) - cost(&n.right, r);
    let corner = !l && !r && page < PAGE_STRIPS;
    if corner { page = base }
    // ciò che avanza torna ai pannelli, fino alla larghezza scelta
    let mut grow = |w: &Want, beside: bool| {
        if !w.any { return Side::Gone }
        if corner { return Side::Corner }
        if !beside { return Side::Strip }
        let more = (w.width - w.least).max(0.0).min((page - PAGE).max(0.0));
        page -= more;
        Side::Beside(w.least + more)
    };
    // il pannello aperto per ultimo si allarga per primo
    let (left, right) = if n.last_right { let r = grow(&n.right, r); (grow(&n.left, l), r) } else { let l = grow(&n.left, l); (l, grow(&n.right, r)) };
    Plan { title, rail, left, right, page }
}

/// Quali comandi stanno su una riga sola. Se non bastano i posti cedono gli ultimi, mai quelli in `keep`; `more` è il posto del menu che li raccoglie.
pub fn bar(room: f32, groups: &[Vec<f32>], sep: f32, more: f32, keep: &[usize]) -> Vec<bool> {
    let flat: Vec<(usize, f32)> = groups.iter().enumerate().flat_map(|(g, v)| v.iter().map(move |w| (g, *w))).collect();
    let width = |on: &[bool]| {
        let (mut sum, mut last) = (0.0, None);
        for ((g, w), _) in flat.iter().zip(on).filter(|x| *x.1) {
            if last.is_some_and(|l| l != *g) { sum += sep }
            (sum, last) = (sum + w, Some(*g));
        }
        sum
    };
    let mut on = vec![true; flat.len()];
    if width(&on) <= room { return on }
    for i in (0..flat.len()).rev().filter(|i| !keep.contains(i)) {
        on[i] = false;
        if width(&on) + more <= room { break }
    }
    on
}

/// La forma delle aree affiancate in questo spazio. Quella scelta non cambia: torna con lo spazio.
pub fn form(page: f32, form: Form, n: usize) -> Form {
    if form == Form::Columns && page < PANE * n as f32 { Form::Rows } else { form }
}

#[cfg(test)]
mod tests {
    use super::*;
    const L: Want = Want { any: true, open: true, width: 12.4, least: 12.4 };
    const R: Want = Want { any: true, open: true, width: 17.5, least: 14.5 };
    fn at(width: f32) -> Need { Need { width, height: 50.0, gap: 0.5, rail: 3.4, left: L, right: R, last_right: false, bare: false } }

    #[test]
    fn the_page_never_shrinks_to_make_room_for_a_panel() {
        let mut w = 15.0;
        while w < 160.0 {
            for last_right in [false, true] {
                let n = Need { last_right, ..at(w) };
                let p = plan(&n);
                let took = |s: Side| match s { Side::Beside(w) => w + 0.5, Side::Strip => STRIP + 0.5, _ => 0.0 };
                let sum = 1.0 + if p.rail { 3.9 } else { 0.0 } + took(p.left) + took(p.right) + p.page;
                assert!((sum - w).abs() < 0.01, "{w}: {p:?}");
                if [p.left, p.right].iter().any(|s| matches!(s, Side::Beside(_))) { assert!(p.page >= PAGE - 0.01, "{w}: {p:?}") }
                if [p.left, p.right].contains(&Side::Strip) && !matches!((p.left, p.right), (Side::Beside(_), _) | (_, Side::Beside(_))) { assert!(p.page >= PAGE_STRIPS, "{w}: {p:?}") }
                assert!(p.page > w * 0.5, "{w}: {p:?}");
            }
            w += 0.25;
        }
    }
    #[test]
    fn panels_give_way_in_order() {
        assert_eq!((plan(&at(85.0)).left, plan(&at(85.0)).right), (Side::Beside(12.4), Side::Beside(17.5)));
        assert_eq!(plan(&at(69.0)).right, Side::Beside(14.5 + (69.0 - 1.0 - 3.9 - 12.9 - 15.0 - PAGE)));
        assert_eq!((plan(&at(62.0)).left, plan(&at(62.0)).right), (Side::Beside(12.4), Side::Strip));
        let r = Need { last_right: true, ..at(62.0) };
        assert_eq!((plan(&r).left, plan(&r).right), (Side::Strip, Side::Beside(17.5f32.min(14.5 + 62.0 - 1.0 - 3.9 - 3.25 - 15.0 - PAGE))));
        assert_eq!((plan(&at(47.8)).left, plan(&at(47.8)).right), (Side::Strip, Side::Strip));
        assert_eq!((plan(&at(38.0)).left, plan(&at(38.0)).rail), (Side::Corner, true));
        assert!(!plan(&at(30.0)).rail);
        assert!(!plan(&Need { height: 20.0, ..at(85.0) }).rail);
    }
    #[test]
    fn a_side_with_no_panels_takes_nothing() {
        let p = plan(&Need { left: Want::default(), ..at(62.0) });
        assert_eq!(p.left, Side::Gone);
        assert!(matches!(p.right, Side::Beside(_)));
        assert_eq!(plan(&Need { bare: true, ..at(60.0) }).page, 59.0);
    }
    #[test]
    fn a_bar_stays_on_one_line_and_keeps_the_tool_in_use() {
        let g = [vec![2.0; 4], vec![2.0; 3]];
        assert_eq!(bar(14.5, &g, 0.5, 1.0, &[]), [true; 7]);
        assert_eq!(bar(12.0, &g, 0.5, 1.0, &[]), [true, true, true, true, true, false, false]);
        assert_eq!(bar(12.0, &g, 0.5, 1.0, &[6]), [true, true, true, true, false, false, true]);
        assert_eq!(bar(0.0, &g, 0.5, 1.0, &[]), [false; 7]);
    }
    #[test]
    fn narrow_columns_become_rows() {
        assert_eq!((form(40.0, Form::Columns, 2), form(30.0, Form::Columns, 2), form(20.0, Form::Grid, 4)), (Form::Columns, Form::Rows, Form::Grid));
    }
}
