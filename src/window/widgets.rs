//! Parts of the window that egui does not have.

use std::collections::HashMap;

use eframe::egui::containers::scroll_area::{DragScroll, ScrollSource};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, CursorIcon, FontId, Image, Layout, Margin, PopupCloseBehavior,
    Pos2, Rect, Response, RichText, ScrollArea, Sense, Shadow, Stroke, StrokeKind, TextEdit, TextWrapMode,
    TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::look::{self, Icon};

use crate::messages::short;

/// What the user typed in each field of numbers, which may not be a number yet.
pub type Typed = HashMap<String, String>;

fn read(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok().filter(|number: &f64| number.is_finite())
}

/// A field for a number. Emptied, or with anything else in it, it has no number. The name is for screen readers.
pub fn number_field(ui: &mut Ui, typed: &mut Typed, name: &str, unit: &str, value: &mut Option<f64>, width: f32) {
    let text = typed.entry(name.to_owned()).or_default();
    if read(text) != *value {
        // Changed elsewhere, as by opening other settings.
        *text = value.map_or(String::new(), short);
    }
    let unit = RichText::new(unit).small().color(look::SOFT);
    let field = TextEdit::singleline(text).desired_width(width).margin(FIELD_MARGIN).suffix(unit);
    let field = ui.add(field);
    field.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, name));
    if field.changed() {
        *value = read(text);
    }
}

pub const FIELD_MARGIN: Margin = Margin::symmetric(8, 7);

/// What a number is on the left, and its field on the right.
pub fn number_row(ui: &mut Ui, typed: &mut Typed, shown: &str, (name, unit): (&str, &str), value: &mut Option<f64>) {
    ui.horizontal(|ui| {
        ui.label(shown);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| number_field(ui, typed, name, unit, value, 88.0));
    });
}

/// A heading inside a section.
pub fn title(ui: &mut Ui, text: &str) -> Response {
    ui.add_space(4.0);
    ui.label(RichText::new(text).font(look::bold(13.0)))
}

/// One of a few values, side by side in this width.
pub fn toggle<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, choices: &[(T, String)], width: f32) {
    const EDGE: f32 = 3.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, look::GROOVE);
    let inner = rect.shrink(EDGE);
    let each = inner.width() / choices.len() as f32;
    for (number, (choice, text)) in choices.iter().enumerate() {
        let part = Rect::from_min_size(inner.min + vec2(each * number as f32, 0.0), vec2(each, inner.height()));
        let is_on = value == choice;
        let response = ui.interact(part, ui.make_persistent_id((rect.min.y as i32, text)), Sense::click());
        response.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, is_on, text));
        if is_on {
            ui.painter().add(Shadow { offset: [0, 1], blur: 3, ..look::SHADOW }.as_shape(part, 6.0));
            ui.painter().rect_filled(part, 6.0, Color32::WHITE);
        } else if response.hovered() {
            ui.painter().rect_filled(part, 6.0, look::LINE);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(part, 6.0, Stroke::new(2.0, look::ACCENT), StrokeKind::Inside);
        }
        let (font, colour) =
            if is_on { (look::bold(13.0), look::ACCENT) } else { (FontId::proportional(13.0), look::INK) };
        ui.painter().text(part.center(), Align2::CENTER_CENTER, text, font, colour);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *value = *choice;
        }
    }
}

/// One of several things that can each be on or off. True when it was clicked.
pub fn chip(ui: &mut Ui, is_on: bool, shown: &str, name: &str) -> bool {
    let text = RichText::new(shown).font(if is_on { look::bold(13.0) } else { FontId::proportional(13.0) });
    let mut button = Button::new(text.color(if is_on { look::ACCENT } else { look::INK })).corner_radius(16.0);
    if is_on {
        button = button.fill(look::PALE).stroke(Stroke::new(1.0, look::ACCENT));
    }
    let button = ui.add(button.wrap_mode(TextWrapMode::Extend));
    button.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, is_on, name));
    button.clicked()
}

/// A button that looks like a link. The name says more than the text, for screen readers and on hover.
pub fn link(ui: &mut Ui, shown: &str, name: &str) -> bool {
    link_button(ui, shown, name).clicked()
}

/// The same, for something to be attached to it.
pub fn link_button(ui: &mut Ui, shown: &str, name: &str) -> Response {
    let text = RichText::new(shown).font(look::bold(13.0)).color(look::ACCENT);
    let button = ui.add(Button::new(text).frame(false)).on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand);
    button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    button
}

/// The line that opens and closes a section, with what is set in it.
pub fn section(ui: &mut Ui, icon: Icon, name: &str, summary: (&str, Color32), is_open: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, is_open, name));
    // Read aloud as it is seen, although it is only drawn.
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(summary.0));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 0.0, look::PALE);
    }
    let square = |x: f32, side: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(side));
    icon.paint(ui.painter(), square(rect.min.x + 26.0, 20.0), look::ACCENT);
    let arrow = if is_open { Icon::Down } else { Icon::Right };
    arrow.paint(ui.painter(), square(rect.max.x - 24.0, 17.0), look::SOFT);
    let left = rect.min.x + 48.0;
    ui.painter().text(pos2(left, rect.min.y + 18.0), Align2::LEFT_CENTER, name, look::bold(15.0), look::INK);
    let mut text = LayoutJob::simple_singleline(summary.0.to_owned(), FontId::proportional(13.0), summary.1);
    text.wrap = TextWrapping::truncate_at_width(rect.max.x - 44.0 - left);
    let text = ui.painter().layout_job(text);
    ui.painter().galley(pos2(left, rect.min.y + 28.0), text, summary.1);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// What is written on a step of the assistant.
pub struct Label<'a> {
    pub number: usize,
    pub name: &'a str,
    pub summary: &'a str,
}

pub const STEP_HEIGHT: f32 = 46.0;

/// A step of the assistant, which can be clicked on at any time. A summary wider than `widest` is cut off.
pub fn step(ui: &mut Ui, label: &Label<'_>, widest: f32, is_current: bool, is_wrong: bool) -> Response {
    let name = ui.painter().layout_no_wrap(label.name.to_owned(), look::bold(14.0), look::INK);
    let colour = if is_wrong { look::ORANGE } else { look::SOFT };
    let mut summary = LayoutJob::simple_singleline(label.summary.to_owned(), FontId::proportional(12.0), colour);
    summary.wrap = TextWrapping::truncate_at_width(widest.max(name.size().x));
    let summary = ui.painter().layout_job(summary);
    let wide = name.size().x.max(summary.size().x);
    let (rect, response) = ui.allocate_exact_size(vec2(wide + 54.0, STEP_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, is_current, label.name));
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(label.summary));
    if is_current || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 8.0, look::PALE);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(2.0, look::ACCENT), StrokeKind::Inside);
    }
    let round = pos2(rect.min.x + 21.0, rect.center().y);
    let (fill, ink) = if is_current { (look::ACCENT, Color32::WHITE) } else { (look::GROOVE, look::INK) };
    let (fill, ink) = if is_wrong { (look::WARNING_FILL, look::ORANGE) } else { (fill, ink) };
    ui.painter().circle(round, 13.0, fill, if is_wrong { Stroke::new(1.0, look::WARNING_EDGE) } else { Stroke::NONE });
    let mark = if is_wrong { "!".to_owned() } else { label.number.to_string() };
    ui.painter().text(round, Align2::CENTER_CENTER, mark, look::bold(13.0), ink);
    ui.painter().galley(pos2(rect.min.x + 42.0, rect.min.y + 5.0), name, look::INK);
    ui.painter().galley(pos2(rect.min.x + 42.0, rect.min.y + 25.0), summary, colour);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line of a list that takes all the width left, with something short at its end. True when it was clicked.
pub fn wide_link(ui: &mut Ui, name: &str, end: &str, is_on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, is_on, name));
    if is_on || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, look::PALE);
    }
    let end = ui.painter().layout_no_wrap(end.to_owned(), FontId::proportional(13.0), look::SOFT);
    let font = if is_on { look::bold(13.0) } else { FontId::proportional(13.0) };
    let mut text = LayoutJob::simple_singleline(name.to_owned(), font, look::INK);
    text.wrap = TextWrapping::truncate_at_width(rect.width() - end.size().x - 22.0);
    let text = ui.painter().layout_job(text);
    let middle = |height: f32| rect.center().y - height / 2.0;
    ui.painter().galley(pos2(rect.min.x + 6.0, middle(text.size().y)), text, look::INK);
    ui.painter().galley(pos2(rect.max.x - 6.0 - end.size().x, middle(end.size().y)), end, look::SOFT);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A drawing and a text on a button.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    (text, fill, edge): (Color32, Color32, Color32),
    size: Vec2,
) -> Response {
    let font = look::bold(14.0);
    let galley = ui.painter().layout_no_wrap(name.to_owned(), font, text);
    let wide = galley.size().x + 27.0;
    let (rect, response) = ui.allocate_exact_size(vec2(size.x.max(wide + 26.0), size.y), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, is_enabled, name));
    let fill = if response.hovered() { fill.lerp_to_gamma(look::INK, 0.12) } else { fill };
    ui.painter().rect(rect, 8.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 9.0, Stroke::new(2.0, look::ACCENT), StrokeKind::Outside);
    }
    let left = rect.center().x - wide / 2.0;
    // An arrow that goes on is after the text.
    let (icon_left, text_left) = if icon == Icon::Right { (left + wide - 18.0, left) } else { (left, left + 27.0) };
    icon.paint(ui.painter(), Rect::from_center_size(pos2(icon_left + 9.0, rect.center().y), Vec2::splat(18.0)), text);
    ui.painter().galley(pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, text);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A small button with only a drawing. The name is for screen readers and on hover.
pub fn icon_only(ui: &mut Ui, icon: Icon, name: &str, side: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, is_enabled, name));
    if is_enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 7.0, look::PALE);
    }
    let colour = if is_enabled { look::ACCENT } else { look::LINE };
    icon.paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), colour);
    response.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A small cross that takes something away.
pub fn cross(ui: &mut Ui, name: &str) -> bool {
    let button = Button::new(RichText::new("×").size(17.0).color(look::SOFT)).frame(false);
    let button = ui.add(button).on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand);
    button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    button.clicked()
}

/// Letters without their accents, so that "cereste" finds "Céreste".
pub fn plain(text: &str) -> String {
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
        let label = title(ui, self.name);
        let memory = ui.make_persistent_id((self.name, "search"));
        let list = ComboBox::from_id_salt(self.name)
            .selected_text(self.chosen)
            .width(ui.available_width())
            .height(320.0)
            .truncate()
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let shown = list.show_ui(ui, |ui| {
            let mut text: String = ui.data(|data| data.get_temp(memory)).unwrap_or_default();
            let field = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text(self.search)
                    .margin(FIELD_MARGIN)
                    .desired_width(f32::INFINITY),
            );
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
    /// Whether a click does something.
    pub is_clickable: bool,
}

const LARGEST_ZOOM: f32 = 8.0;
/// Around the picture, for its shadow.
const ROOM: f32 = 10.0;

impl Zoomed<'_> {
    /// Where it was clicked, in pixels of the picture. `over` draws on it, given what turns pixels into places.
    /// The names are those of the buttons that make it smaller, show all of it, and enlarge it.
    pub fn show(
        self,
        ui: &mut Ui,
        names: [&str; 3],
        over: impl FnOnce(&Ui, &dyn Fn(f64, f64) -> Pos2),
    ) -> Option<(f64, f64)> {
        let space = ui.available_size();
        let pixels = self.picture.resolution_vec2();
        let fit = ((space.x - 2.0 * ROOM) / pixels.x).min((space.y - 2.0 * ROOM) / pixels.y).max(0.01);
        // Between the corner of what scrolls and that of the picture, which stays in the middle.
        let before = |zoom: f32| vec2(((space.x - pixels.x * fit * zoom) / 2.0).max(ROOM), ROOM);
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
            let size = pixels * fit * *self.zoom;
            let (all, _) = ui.allocate_exact_size(size + before(*self.zoom) + Vec2::splat(ROOM), Sense::hover());
            let place = Rect::from_min_size(all.min + before(*self.zoom), size);
            ui.painter().add(look::SHADOW.as_shape(place, 0.0));
            let image =
                Image::from_texture(self.picture).fit_to_exact_size(size).alt_text(self.name).sense(Sense::click());
            let image = ui.put(place, image);
            let image = if self.is_clickable { image.on_hover_cursor(CursorIcon::Crosshair) } else { image };
            let scale = image.rect.width() / pixels.x;
            let corner = image.rect.min;
            over(ui, &|x, y| corner + Vec2::new(x as f32, y as f32) * scale);
            let clicked = image.interact_pointer_pos().filter(|_| self.is_clickable && image.clicked());
            clicked.map(|place| (f64::from((place.x - corner.x) / scale), f64::from((place.y - corner.y) / scale)))
        });

        // Zoom with the wheel and Ctrl, or two fingers, around the pointer, or with the buttons around the middle.
        let view: Rect = shown.inner_rect;
        let pointer = ui.input(|input| input.pointer.hover_pos()).filter(|pointer| view.contains(*pointer));
        let wheel = pointer.map(|pointer| (pointer, *self.zoom * ui.input(egui::InputState::zoom_delta)));
        let button = zoom_buttons(ui, view, names, *self.zoom).map(|zoom| (view.center(), zoom));
        if let Some((still, zoom)) = button.or(wheel) {
            let zoom = zoom.clamp(1.0, LARGEST_ZOOM);
            if (zoom - *self.zoom).abs() > 1e-4 {
                let from_corner = still - view.min;
                let on_picture = shown.state.clamped_offset() + from_corner - before(*self.zoom);
                let offset = on_picture * (zoom / *self.zoom) + before(zoom) - from_corner;
                ui.data_mut(|data| data.insert_temp(memory, offset.max(Vec2::ZERO)));
                *self.zoom = zoom;
                ui.ctx().request_repaint();
            }
        }
        shown.inner
    }
}

/// In the corner of the picture. The zoom that was asked for.
fn zoom_buttons(ui: &mut Ui, view: Rect, [smaller, all, larger]: [&str; 3], zoom: f32) -> Option<f32> {
    const HEIGHT: f32 = 36.0;
    const STEP: f32 = 1.5;
    let font = FontId::proportional(14.0);
    let middle = ui.painter().layout_no_wrap(all.to_owned(), font.clone(), look::INK).size().x + 24.0;
    let size = vec2(middle + 2.0 * 40.0, HEIGHT);
    // Above the bars that scroll.
    let bar = Rect::from_min_size(view.max - size - Vec2::splat(20.0), size);
    ui.painter().add(look::SHADOW.as_shape(bar, 9.0));
    ui.painter().rect_filled(bar, 9.0, Color32::WHITE);
    let mut asked = None;
    let mut left = bar.min.x;
    for (text, name, width, wanted) in
        [("−", smaller, 40.0, zoom / STEP), (all, all, middle, 1.0), ("+", larger, 40.0, zoom * STEP)]
    {
        let part = Rect::from_min_size(pos2(left, bar.min.y), vec2(width, HEIGHT));
        left += width;
        let response = ui.interact(part, ui.make_persistent_id(name), Sense::click()).on_hover_text(name);
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(part, 9.0, look::PALE);
        }
        let font = if text == name { font.clone() } else { FontId::proportional(20.0) };
        ui.painter().text(part.center(), Align2::CENTER_CENTER, text, font, look::INK);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            asked = Some(wanted);
        }
    }
    asked
}
