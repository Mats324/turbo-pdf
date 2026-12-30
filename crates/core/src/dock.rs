//! Dove stanno i pannelli: tre lati, ognuno con un gruppo a schede, e gruppi staccati. Solo dati e regole.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Panel {
    Pages,
    Outline,
    Search,
    /// Allegati e livelli.
    Extras,
    Properties,
    Assistant,
}
impl Panel {
    pub const ALL: [Self; 6] = [Self::Pages, Self::Outline, Self::Search, Self::Extras, Self::Properties, Self::Assistant];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Bottom,
}
impl Edge {
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Bottom];
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub panels: Vec<Panel>,
    pub front: usize,
    /// Si riduce a una fila di icone e si apre sopra la pagina.
    pub hide: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Float {
    pub group: Group,
    /// Sinistra, alto, larghezza, altezza, nello spazio di lavoro.
    pub at: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dock {
    pub left: Group,
    pub right: Group,
    pub bottom: Group,
    pub floats: Vec<Float>,
}
impl Default for Dock {
    fn default() -> Self {
        use Panel::*;
        let g = |p: &[Panel]| Group { panels: p.into(), ..Group::default() };
        Self { left: g(&[Pages, Outline, Search, Extras]), right: g(&[Properties, Assistant]), bottom: g(&[]), floats: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Side(Edge),
    Float(usize),
}
/// Dove cade un pannello che si trascina.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    To(Place),
    /// Staccato, con l'angolo qui.
    Free(f32, f32),
}

pub const FLOAT: [f32; 2] = [300.0, 380.0];
const LEAST: [f32; 2] = [220.0, 160.0];

impl Dock {
    pub fn side(&self, e: Edge) -> &Group {
        match e { Edge::Left => &self.left, Edge::Right => &self.right, Edge::Bottom => &self.bottom }
    }
    pub fn side_mut(&mut self, e: Edge) -> &mut Group {
        match e { Edge::Left => &mut self.left, Edge::Right => &mut self.right, Edge::Bottom => &mut self.bottom }
    }
    pub fn group_mut(&mut self, p: Place) -> Option<&mut Group> {
        match p { Place::Side(e) => Some(self.side_mut(e)), Place::Float(i) => self.floats.get_mut(i).map(|f| &mut f.group) }
    }
    pub fn find(&self, p: Panel) -> Option<Place> {
        Edge::ALL.into_iter().find(|e| self.side(*e).panels.contains(&p)).map(Place::Side).or_else(|| self.floats.iter().position(|f| f.group.panels.contains(&p)).map(Place::Float))
    }
    /// Lo mette davanti nel suo gruppo.
    pub fn show(&mut self, p: Panel) -> Option<Place> {
        let at = self.find(p)?;
        let g = self.group_mut(at)?;
        g.front = g.panels.iter().position(|x| *x == p)?;
        Some(at)
    }
    /// Sposta un pannello. I gruppi staccati rimasti vuoti spariscono.
    pub fn move_to(&mut self, p: Panel, to: Target) {
        let into = match to { Target::To(Place::Float(i)) => match self.floats.get(i).and_then(|f| f.group.panels.iter().find(|x| **x != p)) { Some(x) => Some(*x), None => return }, _ => None };
        for g in Edge::ALL.map(|e| Place::Side(e)).into_iter().chain((0..self.floats.len()).map(Place::Float)) {
            if let Some(g) = self.group_mut(g) { let on = g.panels.get(g.front).copied(); g.panels.retain(|x| *x != p); g.front = on.and_then(|o| g.panels.iter().position(|x| *x == o)).unwrap_or(0) }
        }
        self.floats.retain(|f| !f.group.panels.is_empty());
        match to {
            Target::To(Place::Side(e)) => self.side_mut(e).panels.push(p),
            // togliendo un gruppo i numeri cambiano: si riconosce da un pannello che contiene
            Target::To(Place::Float(_)) => if let Some(at) = into.and_then(|x| self.find(x)) && let Some(g) = self.group_mut(at) { g.panels.push(p) },
            Target::Free(x, y) => self.floats.push(Float { group: Group { panels: vec![p], ..Group::default() }, at: [x, y, FLOAT[0], FLOAT[1]] }),
        }
        self.show(p);
    }
    /// Un file scritto a mano o da un'altra versione: ogni pannello c'è una volta sola, e nessuno manca.
    pub fn tidy(&mut self) {
        let mut seen = Vec::new();
        for g in [&mut self.left, &mut self.right, &mut self.bottom].into_iter().chain(self.floats.iter_mut().map(|f| &mut f.group)) {
            g.panels.retain(|p| !seen.contains(p) && { seen.push(*p); true });
            g.front = g.front.min(g.panels.len().saturating_sub(1));
        }
        self.floats.retain(|f| !f.group.panels.is_empty());
        for f in &mut self.floats { if f.at.iter().any(|v| !v.is_finite()) { f.at = [80.0, 80.0, FLOAT[0], FLOAT[1]] } }
        let home = Self::default();
        for p in Panel::ALL { if !seen.contains(&p) { let e = if home.left.panels.contains(&p) { Edge::Left } else { Edge::Right }; self.side_mut(e).panels.push(p) } }
    }
}

/// Un gruppo staccato resta sempre raggiungibile, qualunque sia la finestra.
pub fn inside(at: [f32; 4], area: (f32, f32)) -> [f32; 4] {
    let (w, h) = (at[2].max(LEAST[0]).min(area.0.max(LEAST[0])), at[3].max(LEAST[1]).min(area.1.max(LEAST[1])));
    [at[0].clamp(0.0, (area.0 - w).max(0.0)), at[1].clamp(0.0, (area.1 - h).max(0.0)), w, h]
}
/// Che cosa succede lasciando un pannello in `p`, nello spazio di lavoro largo `area`.
pub fn target(p: (f32, f32), area: (f32, f32), floats: &[Float]) -> Target {
    if let Some(i) = floats.iter().rposition(|f| { let [x, y, w, h] = inside(f.at, area); p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h }) { return Target::To(Place::Float(i)) }
    let band = |len: f32| (len * 0.14).clamp(60.0, 180.0);
    if p.0 < band(area.0) { return Target::To(Place::Side(Edge::Left)) }
    if p.0 > area.0 - band(area.0) { return Target::To(Place::Side(Edge::Right)) }
    if p.1 > area.1 - band(area.1) { return Target::To(Place::Side(Edge::Bottom)) }
    Target::Free((p.0 - 60.0).max(0.0), (p.1 - 16.0).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(d: &Dock) -> Vec<Panel> { Edge::ALL.iter().flat_map(|e| d.side(*e).panels.clone()).chain(d.floats.iter().flat_map(|f| f.group.panels.clone())).collect() }
    #[test]
    fn a_panel_moves_and_never_gets_lost() {
        let mut d = Dock::default();
        d.move_to(Panel::Search, Target::Free(10.0, 10.0));
        d.move_to(Panel::Pages, Target::Free(400.0, 10.0));
        assert_eq!((d.floats.len(), d.left.panels.len()), (2, 2));
        // unire il primo gruppo al secondo lo fa sparire, e i numeri cambiano
        d.move_to(Panel::Search, Target::To(Place::Float(1)));
        assert_eq!((d.floats.len(), d.floats[0].group.panels.clone(), d.floats[0].group.front), (1, vec![Panel::Pages, Panel::Search], 1));
        // su se stesso non succede nulla
        d.move_to(Panel::Search, Target::To(Place::Side(Edge::Bottom)));
        d.move_to(Panel::Pages, Target::To(Place::Float(0)));
        assert_eq!((d.floats.len(), d.bottom.panels.clone()), (1, vec![Panel::Search]));
        let mut n = all(&d); n.sort_by_key(|p| *p as u8);
        assert_eq!(n, Panel::ALL);
        assert_eq!(d.show(Panel::Extras), Some(Place::Side(Edge::Left)));
        assert_eq!(d.left.panels[d.left.front], Panel::Extras);
    }
    #[test]
    fn a_wrong_file_is_put_right() {
        let mut d: Dock = serde_json::from_str(r#"{"left":{"panels":["search","search"],"front":9},"right":{"panels":["search"]},"floats":[{"at":[1,1,1,1]},{"group":{"panels":["pages"]},"at":[5,5,5,5]}]}"#).unwrap();
        d.tidy();
        let mut n = all(&d); n.sort_by_key(|p| *p as u8);
        assert_eq!((n, d.floats.len()), (Panel::ALL.to_vec(), 1));
        let mut e = Dock::default(); e.tidy();
        assert_eq!(e, Dock::default());
    }
    #[test]
    fn dropping_near_a_side_docks_there() {
        let a = (1000.0, 600.0);
        assert_eq!(target((20.0, 300.0), a, &[]), Target::To(Place::Side(Edge::Left)));
        assert_eq!(target((500.0, 590.0), a, &[]), Target::To(Place::Side(Edge::Bottom)));
        assert_eq!(target((500.0, 300.0), a, &[]), Target::Free(440.0, 284.0));
        assert_eq!(target((500.0, 300.0), a, &[Float { at: [450.0, 250.0, 300.0, 300.0], ..Float::default() }]), Target::To(Place::Float(0)));
        assert_eq!(inside([5000.0, -40.0, 9000.0, 10.0], a), [0.0, 0.0, 1000.0, 160.0]);
    }
}
