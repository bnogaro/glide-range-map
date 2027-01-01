//! Colours, lettering and small drawings. The window is light, as the sheet that it shows.

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Painter, Rect, Shadow,
    Shape, Stroke, TextStyle, Theme, pos2, vec2,
};

pub const INK: Color32 = Color32::from_rgb(0x18, 0x22, 0x2E);
/// For what explains something. Still easy to read on white.
pub const SOFT: Color32 = Color32::from_rgb(0x55, 0x61, 0x6F);
pub const LINE: Color32 = Color32::from_rgb(0xD5, 0xDB, 0xE2);
const EDGE: Color32 = Color32::from_rgb(0xA9, 0xB3, 0xBE);
/// Behind the sheet.
pub const DESK: Color32 = Color32::from_rgb(0xDF, 0xE4, 0xE9);
/// Behind choices that stand side by side.
pub const GROOVE: Color32 = Color32::from_rgb(0xE9, 0xED, 0xF1);
pub const ACCENT: Color32 = Color32::from_rgb(0x0B, 0x5C, 0xAD);
const DEEP: Color32 = Color32::from_rgb(0x08, 0x46, 0x80);
pub const PALE: Color32 = Color32::from_rgb(0xE6, 0xF0, 0xFA);
pub const RED: Color32 = Color32::from_rgb(0xB4, 0x14, 0x0A);
pub const ORANGE: Color32 = Color32::from_rgb(0x8A, 0x4B, 0x00);
pub const GREEN: Color32 = Color32::from_rgb(0x1D, 0x5E, 0x34);
pub const WARNING_FILL: Color32 = Color32::from_rgb(0xFF, 0xF4, 0xDF);
pub const WARNING_EDGE: Color32 = Color32::from_rgb(0xC9, 0x8A, 0x2B);
pub const SHADOW: Shadow = Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(70) };

const BOLD: &str = "bold";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Before anything is drawn.
pub fn apply(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let regular = FontData::from_static(include_bytes!("../../assets/Inter-Regular.ttf"));
    let semi_bold = FontData::from_static(include_bytes!("../../assets/Inter-SemiBold.ttf"));
    fonts.font_data.insert("inter".to_owned(), Arc::new(regular));
    fonts.font_data.insert("inter-bold".to_owned(), Arc::new(semi_bold));
    // The fonts of egui stay behind, for the signs that Inter lacks.
    let others = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut with_bold = others.clone();
    others.insert(0, "inter".to_owned());
    with_bold.insert(0, "inter-bold".to_owned());
    fonts.families.insert(FontFamily::Name(BOLD.into()), with_bold);
    ctx.set_fonts(fonts);

    ctx.set_theme(Theme::Light);
    ctx.style_mut_of(Theme::Light, |style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
            (TextStyle::Heading, bold(17.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 7.0);
        style.spacing.button_padding = vec2(11.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.icon_width = 18.0;
        style.spacing.menu_margin = Margin::same(14);

        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(INK);
        visuals.weak_text_color = Some(SOFT);
        visuals.hyperlink_color = ACCENT;
        visuals.panel_fill = Color32::WHITE;
        visuals.window_fill = Color32::WHITE;
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.text_edit_bg_color = Some(Color32::WHITE);
        visuals.selection.bg_fill = PALE;
        visuals.selection.stroke = Stroke::new(1.5, ACCENT);
        for (widget, fill, edge) in [
            (&mut visuals.widgets.inactive, Color32::WHITE, EDGE),
            (&mut visuals.widgets.hovered, PALE, ACCENT),
            (&mut visuals.widgets.active, PALE, DEEP),
            (&mut visuals.widgets.open, PALE, ACCENT),
        ] {
            (widget.bg_fill, widget.weak_bg_fill) = (fill, fill);
            widget.bg_stroke = Stroke::new(1.0, edge);
            widget.fg_stroke = Stroke::new(1.5, INK);
            widget.corner_radius = CornerRadius::same(7);
            widget.expansion = 0.0;
        }
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Files,
    Map,
    Circles,
    Airspace,
    Sites,
    Menu,
    Warning,
    Done,
    Down,
    Right,
    Save,
    Booklet,
    Up,
    Left,
    Add,
    Home,
    Ruler,
}

impl Icon {
    /// Lines and circles in a square of 24.
    pub fn paint(self, painter: &Painter, square: Rect, colour: Color32) {
        let scale = square.width() / 24.0;
        let stroke = Stroke::new(1.8 * scale.max(0.75), colour);
        let place = |&(x, y): &(f32, f32)| pos2(square.min.x + x * scale, square.min.y + y * scale);
        let line = |points: &[(f32, f32)]| {
            painter.add(Shape::line(points.iter().map(place).collect(), stroke));
        };
        let closed = |points: &[(f32, f32)]| {
            painter.add(Shape::closed_line(points.iter().map(place).collect(), stroke));
        };
        let circle = |centre: (f32, f32), radius: f32| {
            painter.circle_stroke(place(&centre), radius * scale, stroke);
        };
        match self {
            Self::Files => closed(&[(3.5, 5.0), (9.5, 5.0), (11.5, 8.0), (20.5, 8.0), (20.5, 19.5), (3.5, 19.5)]),
            Self::Map => {
                closed(&[
                    (3.0, 6.5),
                    (9.0, 4.0),
                    (15.0, 6.5),
                    (21.0, 4.0),
                    (21.0, 17.5),
                    (15.0, 20.0),
                    (9.0, 17.5),
                    (3.0, 20.0),
                ]);
                line(&[(9.0, 4.0), (9.0, 17.5)]);
                line(&[(15.0, 6.5), (15.0, 20.0)]);
            }
            Self::Circles => [9.0, 5.0, 1.0].into_iter().for_each(|radius| circle((12.0, 12.0), radius)),
            Self::Airspace => {
                closed(&[(4.0, 8.0), (12.0, 4.0), (20.0, 8.0), (12.0, 12.0)]);
                line(&[(4.0, 12.5), (12.0, 16.5), (20.0, 12.5)]);
                line(&[(4.0, 17.0), (12.0, 21.0), (20.0, 17.0)]);
            }
            Self::Sites => {
                let round = (0..=12).map(|step| {
                    let angle = (165.0 + 17.5 * step as f32).to_radians();
                    (12.0 + 7.0 * angle.cos(), 9.5 + 7.0 * angle.sin())
                });
                closed(&round.chain([(12.0, 21.0)]).collect::<Vec<_>>());
                circle((12.0, 9.5), 2.4);
            }
            Self::Menu => {
                line(&[(4.0, 7.0), (14.0, 7.0)]);
                line(&[(18.0, 7.0), (20.0, 7.0)]);
                circle((16.0, 7.0), 2.0);
                line(&[(4.0, 17.0), (6.0, 17.0)]);
                line(&[(10.0, 17.0), (20.0, 17.0)]);
                circle((8.0, 17.0), 2.0);
            }
            Self::Warning => {
                closed(&[(12.0, 4.0), (21.5, 20.0), (2.5, 20.0)]);
                line(&[(12.0, 10.0), (12.0, 14.5)]);
                line(&[(12.0, 16.8), (12.0, 17.8)]);
            }
            Self::Done => line(&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)]),
            Self::Down => line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
            Self::Right => line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
            Self::Up => line(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]),
            Self::Left => line(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)]),
            Self::Add => {
                line(&[(12.0, 5.0), (12.0, 19.0)]);
                line(&[(5.0, 12.0), (19.0, 12.0)]);
            }
            Self::Home => {
                closed(&[(12.0, 4.0), (20.0, 11.0), (20.0, 20.0), (4.0, 20.0), (4.0, 11.0)]);
                line(&[(9.5, 20.0), (9.5, 14.0), (14.5, 14.0), (14.5, 20.0)]);
            }
            Self::Ruler => {
                closed(&[(2.5, 7.5), (21.5, 7.5), (21.5, 16.5), (2.5, 16.5)]);
                for (n, x) in [6.3, 10.1, 13.9, 17.7].into_iter().enumerate() {
                    line(&[(x, 7.5), (x, if n % 2 == 0 { 10.5 } else { 12.5 })]);
                }
            }
            Self::Booklet => {
                closed(&[(12.0, 7.0), (3.0, 5.0), (3.0, 18.0), (12.0, 20.0), (21.0, 18.0), (21.0, 5.0)]);
                line(&[(12.0, 7.0), (12.0, 20.0)]);
            }
            Self::Save => {
                line(&[(12.0, 4.0), (12.0, 15.0)]);
                line(&[(7.5, 11.0), (12.0, 15.5), (16.5, 11.0)]);
                line(&[(5.0, 20.0), (19.0, 20.0)]);
            }
        }
    }
}
