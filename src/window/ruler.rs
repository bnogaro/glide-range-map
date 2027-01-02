//! The settings of the glide ratio rulers, and the sheet that they print on. They need no file.

use std::sync::Arc;

use eframe::egui::{
    Align, ColorImage, Context, Frame, Layout, Margin, Panel, RichText, ScrollArea, Spinner, TextureHandle, Ui, vec2,
};

use super::settings::scale_name;
use super::widgets::{Zoomed, cross, link, number_field, title, toggle};
use super::{App, Event, card, image, look, texture};
use crate::form::{Form, SCALES};
use crate::messages::{Error, Message};
use crate::preview::draw_rulers;
use crate::render::{MOST_RATIOS, Sheet};

/// The sheet as it was last drawn.
#[derive(Default)]
pub(super) struct Ruling {
    /// Only what counts for it: the rest is as in a new form.
    form: Option<Form>,
    /// What is being drawn.
    busy: Option<Form>,
    pub(super) pdf: Option<Arc<Vec<u8>>>,
    picture: Option<TextureHandle>,
    error: Option<Message>,
}

pub(super) struct Ruled {
    form: Form,
    drawn: Result<(Arc<Vec<u8>>, ColorImage), Error>,
}

impl App {
    fn ruler_form(&self) -> Form {
        let form = &self.form;
        Form { language: form.language, feet: form.feet, ruler: form.ruler.clone(), ..Form::default() }
    }

    pub(super) fn is_ruler_settled(&self) -> bool {
        self.ruling.busy.is_none() && self.ruling.form.as_ref() == Some(&self.ruler_form())
    }

    pub(super) fn is_ruler_ready(&self) -> bool {
        self.is_ruler_settled() && self.ruling.error.is_none()
    }

    /// Draw again as soon as a setting changes: it takes no time.
    pub(super) fn watch_ruler(&mut self, ctx: &Context) {
        if self.ruling.busy.is_some() {
            return;
        }
        if self.is_ruler_settled() {
            self.remember();
            return;
        }
        let form = self.ruler_form();
        self.ruling.busy = Some(form.clone());
        self.start(ctx, move || {
            let drawn = draw_rulers(&form).map(|(pdf, picture)| (pdf, image(&picture)));
            Some(Event::Ruled(Box::new(Ruled { form, drawn })))
        });
    }

    pub(super) fn receive_ruler(&mut self, ctx: &Context, Ruled { form, drawn }: Ruled) {
        self.ruling = match drawn {
            Ok((pdf, picture)) => Ruling {
                form: Some(form),
                pdf: Some(pdf),
                picture: Some(texture(ctx, "ruler", picture)),
                ..Ruling::default()
            },
            Err(error) => Ruling { form: Some(form), error: Some(error.message()), ..Ruling::default() },
        };
    }

    /// A mistake in this program stopped the drawing: the same again would only fail again.
    pub(super) fn give_up_ruler(&mut self) {
        if let Some(form) = self.ruling.busy.take() {
            let error = Some(Message::plain("something went wrong in this program: open the details to report it"));
            self.ruling = Ruling { form: Some(form), error, ..Ruling::default() };
        }
    }

    pub(super) fn ruler_settings(&mut self, ui: &mut Ui) {
        Panel::top("name").frame(Frame::new().inner_margin(Margin::symmetric(16, 9))).show(ui, |ui| self.header(ui));
        Panel::bottom("save").frame(Frame::new().inner_margin(Margin::symmetric(16, 12))).show(ui, |ui| {
            self.save_button(ui);
            ui.vertical_centered(|ui| self.hint(ui, "Print it at 100%, without fitting it to the page."));
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.heading(self.say("Glide ratio ruler"));
                self.hint(ui, "Laid on a printed map, it gives the distance and the altitude lost between two points.");
                let width = ui.available_width();
                title(ui, &self.say("Print on"));
                let sheets = [(Sheet::Clear, self.say("Transparent sheet")), (Sheet::Paper, self.say("Paper"))];
                toggle(ui, &mut self.form.ruler.sheet, &sheets, width);
                let about = match self.form.ruler.sheet {
                    Sheet::Clear => "Thick lines, easy to see over the map.",
                    Sheet::Paper => "Thin lines, for a ruler that hides the map under it.",
                };
                self.hint(ui, about);

                title(ui, &self.say("Scales of your maps"));
                for scale in SCALES {
                    let mut is_on = self.form.ruler.scales.contains(&scale);
                    if ui.checkbox(&mut is_on, scale_name(scale)).changed() {
                        self.form.ruler.switch(scale, is_on);
                    }
                }
                self.hint(ui, "One ruler for each scale, to cut out.");
                title(ui, &self.say("Glide ratios"));
                self.ruler_ratios(ui);
            });
        });
    }

    fn ruler_ratios(&mut self, ui: &mut Ui) {
        let mut removed = None;
        let count = self.form.ruler.glide_ratios.len();
        for n in 0..count {
            let name = self.say_with("Glide ratio {number}", "number", n + 1);
            let remove = self.say_with("Remove glide ratio {number}", "number", n + 1);
            ui.horizontal(|ui| {
                number_field(ui, &mut self.typed, &name, "", &mut self.form.ruler.glide_ratios[n], 88.0);
                if count > 1 && cross(ui, &remove) {
                    removed = Some(n);
                }
            });
        }
        if let Some(n) = removed {
            self.form.ruler.glide_ratios.remove(n);
        }
        let name = self.say("Add a glide ratio");
        if count < MOST_RATIOS && link(ui, &name, &name) {
            self.form.ruler.glide_ratios.push(None);
        }
    }

    pub(super) fn show_ruler(&mut self, ui: &mut Ui) {
        self.notices(ui);
        if let Some(error) = &self.ruling.error {
            let text = RichText::new(self.tell(error)).font(look::bold(15.0)).color(look::RED);
            card(ui, |ui| ui.label(text));
            return;
        }
        let Some(picture) = &self.ruling.picture else {
            ui.centered_and_justified(|ui| ui.add(Spinner::new().size(32.0).color(look::ACCENT)));
            return;
        };
        // The buttons of the picture are at its top right.
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(self.say("A4 sheet, landscape")).color(look::SOFT));
        });
        let (name, names) = (self.say("Glide ratio ruler"), self.zoom_names());
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom, is_clickable: false };
        view.show(ui, names.each_ref().map(String::as_str), |_, _| ());
    }
}
