use serde::{Deserialize, Serialize};

/// Rettangolo nello spazio della pagina PDF: origine in basso a sinistra, punti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub l: f32,
    pub b: f32,
    pub r: f32,
    pub t: f32,
}

impl Rect {
    pub fn new(l: f32, b: f32, r: f32, t: f32) -> Self {
        Self { l: l.min(r), b: b.min(t), r: l.max(r), t: b.max(t) }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.t - self.b
    }
    pub fn center(&self) -> (f32, f32) {
        ((self.l + self.r) / 2.0, (self.b + self.t) / 2.0)
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0.0 || self.h() <= 0.0
    }
    pub fn union(&self, o: &Self) -> Self {
        Self { l: self.l.min(o.l), b: self.b.min(o.b), r: self.r.max(o.r), t: self.t.max(o.t) }
    }
    pub fn intersect(&self, o: &Self) -> Option<Self> {
        let r = Self { l: self.l.max(o.l), b: self.b.max(o.b), r: self.r.min(o.r), t: self.t.min(o.t) };
        (r.l < r.r && r.b < r.t).then_some(r)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.l && x <= self.r && y >= self.b && y <= self.t
    }
    pub fn inflate(&self, d: f32) -> Self {
        Self::new(self.l - d, self.b - d, self.r + d, self.t + d)
    }
    pub fn shift(&self, dx: f32, dy: f32) -> Self {
        Self { l: self.l + dx, b: self.b + dy, r: self.r + dx, t: self.t + dy }
    }
}

/// Parte visibile della pagina e sua rotazione. È l'unico posto in cui si passa
/// dallo spazio del PDF a quello dello schermo (origine in alto a sinistra) e viceversa.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageGeom {
    pub crop: Rect,
    /// Quarti di giro in senso orario.
    pub rot: u8,
}

impl PageGeom {
    /// Dimensioni come le vede chi legge.
    pub fn size(&self) -> (f32, f32) {
        if self.rot % 2 == 0 { (self.crop.w(), self.crop.h()) } else { (self.crop.h(), self.crop.w()) }
    }
    pub fn to_view(&self, x: f32, y: f32) -> (f32, f32) {
        let c = &self.crop;
        match self.rot % 4 {
            0 => (x - c.l, c.t - y),
            1 => (y - c.b, x - c.l),
            2 => (c.r - x, y - c.b),
            _ => (c.t - y, c.r - x),
        }
    }
    pub fn to_page(&self, vx: f32, vy: f32) -> (f32, f32) {
        let c = &self.crop;
        match self.rot % 4 {
            0 => (c.l + vx, c.t - vy),
            1 => (c.l + vy, c.b + vx),
            2 => (c.r - vx, c.b + vy),
            _ => (c.r - vy, c.t - vx),
        }
    }
    /// Rettangolo a schermo: sinistra, alto, larghezza, altezza.
    pub fn rect_to_view(&self, r: &Rect) -> (f32, f32, f32, f32) {
        let (a, b) = (self.to_view(r.l, r.b), self.to_view(r.r, r.t));
        (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }
    pub fn rect_to_page(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (a, b) = (self.to_page(x, y), self.to_page(x + w, y + h));
        Rect::new(a.0, a.1, b.0, b.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_and_page_are_inverse_for_every_rotation() {
        for rot in 0..4 {
            let g = PageGeom { crop: Rect::new(10.0, 20.0, 210.0, 320.0), rot };
            let (vx, vy) = g.to_view(33.0, 77.0);
            let (w, h) = g.size();
            assert!(vx >= 0.0 && vy >= 0.0 && vx <= w && vy <= h);
            assert_eq!(g.to_page(vx, vy), (33.0, 77.0));
        }
    }
    #[test]
    fn a_quarter_turn_puts_the_left_edge_on_top() {
        let g = PageGeom { crop: Rect::new(0.0, 0.0, 100.0, 200.0), rot: 1 };
        // l'angolo in basso a sinistra finisce in alto a sinistra
        assert_eq!(g.to_view(0.0, 0.0), (0.0, 0.0));
    }
}
