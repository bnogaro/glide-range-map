use super::layout::{LEGEND_ROW, Layout, PageSettings};
use super::lines::{LINE_WIDTH, LineColours};
use super::ruler::{LineStyle, Ruler};
use super::{BLACK, ratio_colour};
use crate::airspace::{Airspace, GROUPS};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::charts::ChartSheet;
use crate::fonts::Font;
use crate::glide::GlideSettings;
use crate::messages::{Value, fill, short};
use crate::sites::LandingSite;

const SIZE: f64 = 8.0;

pub fn title(page: &PageSettings) -> String {
    let title = page.language.texts().title;
    if page.centre.name.is_empty() { title.to_owned() } else { format!("{title} - {}", page.centre.name) }
}

/// The legend explains everything on the map.
#[expect(clippy::too_many_arguments, reason = "it explains all that they draw")]
pub fn draw_legend(
    canvas: &mut Canvas,
    layout: &Layout,
    sheet: &ChartSheet,
    sites: &[LandingSite],
    settings: &GlideSettings,
    page: &PageSettings,
    colours: &LineColours,
    ruler: Option<Ruler>,
) {
    let texts = page.language.texts();
    let (left, top) = (layout.left, layout.bottom - 5.0 * MM);
    let unit = ("unit", Value::from(settings.unit().symbol()));

    canvas.fill_colour(BLACK);
    canvas.text(left, top, Font::Bold, 11.0, &title(page));
    draw_scale_bar(canvas, layout, page.scale, top);

    let mut x = left;
    let altitude = fill(texts.altitude, std::slice::from_ref(&unit));
    canvas.text(x, top - LEGEND_ROW, Font::Bold, SIZE, &altitude);
    x += Font::Bold.width(&altitude, SIZE) + 6.0;
    for &ratio in settings.glide_ratios() {
        let text = format!("{} = {} {}", short(ratio), texts.ratio, short(ratio));
        canvas.fill_colour(ratio_colour(settings, ratio));
        canvas.text(x, top - LEGEND_ROW, Font::Bold, SIZE, &text);
        x += Font::Bold.width(&text, SIZE) + 10.0;
    }

    canvas.fill_colour(BLACK);
    let mut row = 2.0;
    if !page.overlap {
        let ratio = ("ratio", settings.line_ratio().into());
        let y = top - row * LEGEND_ROW;
        if let Some(ruler) = ruler {
            let (step, long) = (ruler.step.to_string().into(), ruler.long_step().to_string().into());
            let title = fill(texts.ruler, &[unit, ratio, ("step", step), ("long", long)]);
            canvas.text(left, y, Font::Bold, SIZE, &title);
            ruler.draw_sample(canvas, left + Font::Bold.width(&title, SIZE) + 6.0, y + 0.35 * SIZE);
            canvas.fill_colour(BLACK);
        } else {
            draw_line_colours(canvas, left, y, &fill(texts.line, &[unit, ratio]), colours);
        }
        row += 1.0;
    }
    for (font, text) in explanations(sheet, sites, settings, page) {
        let size = SIZE * (layout.legend_width() / font.width(&text, SIZE)).min(1.0);
        canvas.text(left, top - row * LEGEND_ROW, font, size, &text);
        row += 1.0;
    }
}

fn explanations(
    sheet: &ChartSheet,
    sites: &[LandingSite],
    settings: &GlideSettings,
    page: &PageSettings,
) -> Vec<(Font, String)> {
    let texts = page.language.texts();
    let (ground, airspace) = (page.ground.as_ref(), page.airspace());

    let radii: Vec<String> = settings.radii_km().iter().map(|&radius| short(radius)).collect();
    let margin = fill(texts.margin, &[("margin", settings.margin_m().into()), ("radii", radii.join(", ").into())]);
    let mut reading = vec![margin.as_str(), texts.between];
    // Ground can be left outside the last circle that shows, and its altitude is too low there.
    if !page.overlap && !page.writes_whole_area() {
        reading.push(texts.beyond);
    }
    let mut rows = vec![(Font::Regular, reading.join(" "))];
    if !page.overlap {
        let text = match page.line_style {
            LineStyle::Colours => texts.switch,
            LineStyle::Ruler => texts.switch_ruler,
        };
        rows.push((Font::Regular, text.to_owned()));
    }
    if let Some(ground) = ground {
        let values = [("clearance", ground.clearance_m.into()), ("file", ground.name().into())];
        rows.push((Font::Regular, fill(texts.ground, &values)));
    }
    if let Some(airspace) = airspace {
        rows.push((Font::Regular, airspace_text(airspace, texts.airspace)));
    }
    let warning = match (ground, airspace) {
        (_, Some(_)) => texts.warning_with_airspace,
        (Some(_), None) => texts.warning_with_ground,
        (None, None) => texts.warning,
    };
    rows.push((Font::Bold, warning.to_owned()));
    let mut values = vec![("title", Value::from(sheet.title.as_str())), ("credit", sheet.credit.as_str().into())];
    let chart = sheet.valid_from.map_or(texts.placed, |date| {
        values.push(("date", date.into()));
        texts.chart
    });
    rows.push((Font::Regular, fill(chart, &values)));
    let mut sources: Vec<&str> =
        sites.iter().map(|site| site.source.as_str()).filter(|name| !name.is_empty()).collect();
    sources.sort_unstable();
    sources.dedup();
    let values = [("sources", sources.join(", ").into()), ("date", page.created.into())];
    rows.push((Font::Regular, fill(texts.sites, &values)));
    rows
}

fn airspace_text(airspace: &Airspace, text: &str) -> String {
    let mut zones: Vec<&str> = airspace.allowed_zones.iter().map(String::as_str).collect();
    zones.sort_unstable();
    zones.dedup();
    let groups = GROUPS.into_iter().filter(|group| airspace.allowed.iter().any(|allowed| allowed == group));
    let allowed: Vec<&str> = groups.chain(zones).collect();
    let allowed = if allowed.is_empty() { "-".to_owned() } else { allowed.join(", ") };
    fill(text, &[("allowed", allowed.into()), ("file", airspace.name().into()), ("qnh", airspace.qnh_hpa.into())])
}

fn draw_line_colours(canvas: &mut Canvas, mut x: f64, y: f64, title: &str, colours: &LineColours) {
    canvas.text(x, y, Font::Bold, SIZE, title);
    x += Font::Bold.width(title, SIZE) + 6.0;
    canvas.line_colour(BLACK);
    canvas.line_width(0.6);
    for (top, colour) in colours.shown() {
        canvas.fill_colour(colour);
        canvas.rectangle(x, y - 0.5, 16.0, LINE_WIDTH * 2.4, Paint::Both);
        canvas.fill_colour(BLACK);
        let text = top.to_string();
        canvas.text(x + 19.0, y, Font::Bold, SIZE, &text);
        x += 19.0 + Font::Bold.width(&text, SIZE) + 8.0;
    }
}

fn draw_scale_bar(canvas: &mut Canvas, layout: &Layout, scale: f64, y: f64) {
    let kilometre = 1000.0 / layout.metres_per_point;
    let right = layout.left + layout.legend_width();
    canvas.line_width(0.6);
    canvas.line_colour(BLACK);
    for start in (0..10).step_by(2) {
        canvas.fill_colour(if start % 4 == 0 { BLACK } else { Colour::WHITE });
        canvas.rectangle(right - f64::from(10 - start) * kilometre, y, 2.0 * kilometre, 1.5 * MM, Paint::Both);
    }
    canvas.fill_colour(BLACK);
    let text = format!("10 km   1:{}", in_thousands(scale));
    canvas.text(right - Font::Bold.width(&text, SIZE), y - 3.5 * MM, Font::Bold, SIZE, &text);
}

/// A whole number with a space between thousands.
fn in_thousands(value: f64) -> String {
    let digits = format!("{value:.0}");
    let groups: Vec<&str> =
        digits.as_bytes().rchunks(3).rev().map(|group| std::str::from_utf8(group).unwrap_or("")).collect();
    groups.join(" ")
}

#[cfg(test)]
mod tests {
    use super::in_thousands;

    #[test]
    fn thousands_are_apart() {
        for (value, text) in [(250_000.0, "250 000"), (1_000_000.0, "1 000 000"), (500.0, "500")] {
            assert_eq!(in_thousands(value), text);
        }
    }
}
