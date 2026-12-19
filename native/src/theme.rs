//! Midnight palette and connection display.
use eframe::egui::{self, Color32, Stroke};

pub const MINT: Color32 = Color32::from_rgb(95, 248, 193);
pub fn section_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(19, 28, 33))
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(10, 6))
}
const BASE: Color32 = Color32::from_rgb(10, 15, 18);
const SURFACE: Color32 = Color32::from_rgb(18, 26, 31);
const INK: Color32 = Color32::from_rgb(242, 246, 248);
const MUTED: Color32 = Color32::from_rgb(161, 176, 186);

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BASE;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(9, 14, 17);
    visuals.faint_bg_color = SURFACE;
    visuals.override_text_color = Some(INK);
    visuals.weak_text_color = Some(MUTED);
    visuals.hyperlink_color = MINT;
    visuals.selection.bg_fill = Color32::from_rgb(29, 78, 68);
    visuals.selection.stroke = Stroke::new(1.0_f32, MINT);
    visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    visuals.window_corner_radius = egui::CornerRadius::same(6);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(7);
        widget.fg_stroke = Stroke::new(1.0_f32, INK);
    }
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(30, 51, 51);
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, MINT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(32, 74, 64);
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, MINT);
    visuals.error_fg_color = Color32::from_rgb(255, 164, 134);
    ctx.set_visuals(visuals);
}

pub const LINE: Color32 = Color32::from_rgb(67, 81, 89);
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("bold".into()))
}

pub fn speaker(ui: &mut egui::Ui, on: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(21., 22.), egui::Sense::hover());
    let at = |x, y| rect.center() + egui::vec2(x, y);
    let stroke = Stroke::new(1.6, INK);
    ui.painter().add(egui::Shape::closed_line(
        vec![
            at(-9., -3.),
            at(-6., -3.),
            at(-1., -7.),
            at(-1., 7.),
            at(-6., 3.),
            at(-9., 3.),
        ],
        stroke,
    ));
    if on {
        for radius in [5., 9.] {
            let points = (-5..=5)
                .map(|i| {
                    let a = i as f32 * 0.15;
                    at(radius * a.cos(), radius * a.sin())
                })
                .collect();
            ui.painter().add(egui::Shape::line(points, stroke));
        }
    } else {
        for sign in [-1., 1.] {
            ui.painter()
                .line_segment([at(3., 3. * sign), at(9., -3. * sign)], stroke);
        }
    }
}
pub fn connection(ui: &mut egui::Ui, authenticated: bool, streaming: bool) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 140.), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let at = |x, y| rect.center() + egui::vec2(x, y);
    for i in -12i32..=12 {
        let x = i as f32 * 20.;
        let grid = Stroke::new(0.7, Color32::from_rgba_unmultiplied(78, 179, 155, 22));
        p.line_segment([at(x, -70.), at(x, 70.)], grid);
        if i.abs() <= 3 {
            p.line_segment([at(-240., x), at(240., x)], grid);
        }
    }
    let tv = if authenticated || streaming {
        MINT
    } else {
        MUTED
    };
    for (x, w, h, c) in [(-90., 88., 54., MINT), (86., 116., 68., tv)] {
        let r = egui::Rect::from_center_size(at(x, -4.), egui::vec2(w, h));
        for (width, alpha) in [(15., 5), (8., 12), (4., 28)] {
            p.rect_stroke(
                r,
                5,
                Stroke::new(width, c.gamma_multiply(alpha as f32 / 255.)),
                egui::StrokeKind::Middle,
            );
        }
        p.rect_filled(r, 5, Color32::from_rgb(14, 39, 36));
        p.rect_stroke(r, 5, Stroke::new(2., c), egui::StrokeKind::Middle);
    }
    let line = |a, b, c| {
        p.line_segment([a, b], Stroke::new(2.5, c));
    };
    line(at(-90., 23.), at(-90., 34.), MINT);
    line(at(-108., 34.), at(-72., 34.), MINT);
    for x in [40., 132.] {
        line(at(x, 30.), at(x + (x - 86.) / 6., 39.), tv);
    }
    for i in 0..3 {
        let y = -11. + i as f32 * 7.;
        line(
            at(-102., y),
            at(-80. + if i == 1 { 5. } else { 0. }, y),
            MINT,
        );
    }
    p.rect_stroke(
        egui::Rect::from_center_size(at(86., -6.), egui::vec2(28., 18.)),
        3,
        Stroke::new(2., tv),
        egui::StrokeKind::Middle,
    );
    p.add(egui::Shape::convex_polygon(
        vec![at(76., 9.), at(96., 9.), at(86., -2.)],
        tv,
        Stroke::NONE,
    ));
    let step = if streaming {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(140));
        (ui.input(|i| i.time) * 7.) as i32 % 5
    } else {
        -1
    };
    for i in 0..5 {
        p.circle_filled(
            at(-33. + 11. * i as f32, -4.),
            if i == step { 4. } else { 2. },
            tv,
        );
    }
    p.add(egui::Shape::convex_polygon(
        vec![at(17., -8.), at(23., -4.), at(17., 0.)],
        tv,
        Stroke::NONE,
    ));
}
