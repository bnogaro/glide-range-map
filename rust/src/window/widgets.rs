//! Parts of the window that egui does not have.

use std::collections::HashMap;

use eframe::egui::containers::scroll_area::{DragScroll, ScrollSource};
use eframe::egui::{
    self, Color32, ComboBox, CursorIcon, Image, PopupCloseBehavior, Pos2, Rect, Response, ScrollArea, Sense, TextEdit,
    TextureHandle, Ui, Vec2, WidgetInfo,
};

use crate::messages::short;

/// What the user typed in each field of numbers, which may not be a number yet.
pub type Typed = HashMap<String, String>;

fn read(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok().filter(|number: &f64| number.is_finite())
}

/// A field for a number, with its name above it. Emptied, or with anything else in it, it has no number.
pub fn number(ui: &mut Ui, typed: &mut Typed, name: &str, value: &mut Option<f64>) -> Response {
    ui.vertical(|ui| {
        let label = ui.label(name);
        number_field(ui, typed, name, value).labelled_by(label.id)
    })
    .inner
}

/// The same without its name, which must still be given for screen readers.
pub fn number_field(ui: &mut Ui, typed: &mut Typed, name: &str, value: &mut Option<f64>) -> Response {
    let text = typed.entry(name.to_owned()).or_default();
    if read(text) != *value {
        // Changed elsewhere, as by opening other settings.
        *text = value.map_or(String::new(), short);
    }
    let field = ui.add(TextEdit::singleline(text).desired_width(70.0));
    if field.changed() {
        *value = read(text);
    }
    field
}

/// One of a few values, side by side.
pub fn toggle<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, choices: &[(T, String)]) {
    ui.horizontal(|ui| {
        for (choice, text) in choices {
            ui.selectable_value(value, *choice, text);
        }
    });
}

/// A small cross that takes something away.
pub fn cross(ui: &mut Ui, name: &str) -> bool {
    let button = ui.small_button("×").on_hover_text(name);
    button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    button.clicked()
}

/// Letters without their accents, so that "cereste" finds "Céreste".
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|letter| match letter {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            '-' | '\'' | '’' => ' ',
            other => other,
        })
        .collect()
}

pub struct Chooser<'a> {
    /// Above the list.
    pub name: &'a str,
    /// The one that is chosen now.
    pub chosen: &'a str,
    pub search: &'a str,
    pub nothing: &'a str,
}

impl Chooser<'_> {
    /// A long list to choose from by typing a part of a name. What was chosen just now, by its number.
    pub fn show(&self, ui: &mut Ui, names: &[&str]) -> Option<usize> {
        // More would not be read, and would only make the window slow.
        const MOST: usize = 50;
        let label = ui.label(self.name);
        let memory = ui.make_persistent_id((self.name, "search"));
        let list = ComboBox::from_id_salt(self.name)
            .selected_text(self.chosen)
            .width(ui.available_width())
            .height(320.0)
            .truncate()
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let shown = list.show_ui(ui, |ui| {
            let mut text: String = ui.data(|data| data.get_temp(memory)).unwrap_or_default();
            let field = ui.add(TextEdit::singleline(&mut text).hint_text(self.search).desired_width(f32::INFINITY));
            field.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, self.search));
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if !enter {
                field.request_focus();
            }
            let wanted = plain(&text);
            let mut found = names.iter().enumerate().filter(|(_, name)| plain(name).contains(&wanted)).peekable();
            let mut chosen = None;
            if found.peek().is_none() {
                ui.weak(self.nothing);
            }
            for (number, name) in found.take(MOST) {
                if ui.selectable_label(*name == self.chosen, *name).clicked() || (enter && chosen.is_none()) {
                    chosen = Some(number);
                }
            }
            if chosen.is_some() {
                text.clear();
                ui.close();
            }
            ui.data_mut(|data| data.insert_temp(memory, text));
            chosen
        });
        shown.response.labelled_by(label.id);
        shown.inner.flatten()
    }
}

/// A picture that the user can enlarge, move and click on.
pub struct Zoomed<'a> {
    pub name: &'a str,
    pub picture: &'a TextureHandle,
    /// 1 when all of it fits in the window.
    pub zoom: &'a mut f32,
}

pub const LARGEST_ZOOM: f32 = 8.0;

impl Zoomed<'_> {
    /// Where it was clicked, in pixels of the picture. `over` draws on it, given what turns pixels into places.
    pub fn show(self, ui: &mut Ui, over: impl FnOnce(&Ui, &dyn Fn(f64, f64) -> Pos2)) -> Option<(f64, f64)> {
        let space = ui.available_size();
        let pixels = self.picture.resolution_vec2();
        let fit = (space.x / pixels.x).min(space.y / pixels.y);
        let memory = ui.make_persistent_id((self.name, "offset"));
        let mut area = ScrollArea::both()
            .id_salt(self.name)
            .auto_shrink(false)
            .scroll_source(ScrollSource { drag: DragScroll::Always, ..ScrollSource::default() });
        // Where the last zoom moved it to.
        if let Some(offset) = ui.data_mut(|data| data.remove_temp::<Vec2>(memory)) {
            area = area.scroll_offset(offset);
        }
        let shown = area.show(ui, |ui| {
            let image = Image::from_texture(self.picture)
                .fit_to_exact_size(pixels * fit * *self.zoom)
                .alt_text(self.name)
                .sense(Sense::click());
            let image = ui.add(image).on_hover_cursor(CursorIcon::Crosshair);
            let scale = image.rect.width() / pixels.x;
            let corner = image.rect.min;
            over(ui, &|x, y| corner + Vec2::new(x as f32, y as f32) * scale);
            let clicked = image.interact_pointer_pos().filter(|_| image.clicked());
            clicked.map(|place| (f64::from((place.x - corner.x) / scale), f64::from((place.y - corner.y) / scale)))
        });

        // Zoom with the wheel and Ctrl, or two fingers, around the pointer.
        let view: Rect = shown.inner_rect;
        let pointer = ui.input(|input| input.pointer.hover_pos()).filter(|pointer| view.contains(*pointer));
        let factor = ui.input(egui::InputState::zoom_delta);
        if let Some(pointer) = pointer.filter(|_| (factor - 1.0).abs() > 1e-4) {
            let zoom = (*self.zoom * factor).clamp(1.0, LARGEST_ZOOM);
            let from_corner = pointer - view.min;
            let offset = (shown.state.clamped_offset() + from_corner) * (zoom / *self.zoom) - from_corner;
            ui.data_mut(|data| data.insert_temp(memory, offset.max(Vec2::ZERO)));
            *self.zoom = zoom;
            ui.ctx().request_repaint();
        }
        shown.inner
    }
}

/// Red and orange that can be read on a light window and on a dark one.
pub fn red(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(255, 120, 110) } else { Color32::from_rgb(180, 20, 10) }
}

pub fn orange(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(255, 185, 90) } else { Color32::from_rgb(140, 70, 0) }
}

pub fn green(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(120, 210, 120) } else { Color32::from_rgb(20, 110, 40) }
}
