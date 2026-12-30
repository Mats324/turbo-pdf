//! Riquadro in cui disegnare la firma.
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

#[derive(Default)]
pub struct SignPad {
    pub lines: Vec<Vec<(f32, f32)>>,
    drawing: bool,
    bounds: Bounds<Pixels>,
}

impl SignPad {
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.lines.clear();
        cx.notify();
    }
    fn at(&self, p: Point<Pixels>) -> (f32, f32) {
        (f32::from(p.x - self.bounds.left()), f32::from(p.y - self.bounds.top()))
    }
}

impl Render for SignPad {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let lines = self.lines.clone();
        // la firma si disegna sempre su bianco, com'è sulla pagina
        div()
            .id("firma")
            .h(px(180.))
            .w_full()
            .bg(white())
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, cx.listener(|s, e: &MouseDownEvent, _, cx| {
                let p = s.at(e.position);
                s.lines.push(vec![p]);
                s.drawing = true;
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.drawing && e.pressed_button == Some(MouseButton::Left) {
                    let p = s.at(e.position);
                    s.lines.last_mut().unwrap().push(p);
                    cx.notify();
                } else {
                    s.drawing = false;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.drawing = false))
            .child(
                canvas(
                    move |b, _, cx| this.update(cx, |s, _| s.bounds = b),
                    move |b, _, window, _| {
                        for l in lines.iter().filter(|l| l.len() > 1) {
                            let mut p = PathBuilder::stroke(px(2.2));
                            for (i, q) in l.iter().enumerate() {
                                let q = b.origin + point(px(q.0), px(q.1));
                                if i == 0 { p.move_to(q) } else { p.line_to(q) }
                            }
                            if let Ok(p) = p.build() {
                                window.paint_path(p, rgb(0x14213d));
                            }
                        }
                    },
                )
                .size_full(),
            )
    }
}
