//! Distance circles and the altitude needed on each of them.

use crate::messages::{Error, Message};
use crate::sites::{LandingSite, METRES_PER_FOOT};

/// Altitude unit, with the step that printed altitudes are rounded up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Metres,
    Feet,
}

impl Unit {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Metres => "m",
            Self::Feet => "ft",
        }
    }

    pub fn step(self) -> i64 {
        match self {
            Self::Metres => 10,
            Self::Feet => 100,
        }
    }

    pub fn convert(self, metres: f64) -> f64 {
        match self {
            Self::Metres => metres,
            Self::Feet => metres / METRES_PER_FOOT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlideSettings {
    radii_km: Vec<f64>,
    glide_ratios: Vec<f64>,
    line_ratio: f64,
    margin_m: f64,
    unit: Unit,
}

impl GlideSettings {
    pub fn new(radii_km: &[f64], glide_ratios: &[f64], margin_m: f64, unit: Unit) -> Result<Self, Error> {
        for (label, values) in [("circle radius", radii_km), ("glide ratio", glide_ratios)] {
            let refuse = |template| Err(Error::new(template, vec![("label", Message::plain(label).into())]));
            if values.is_empty() {
                return refuse("at least one {label} is needed");
            }
            if !values.iter().all(|value| value.is_finite() && *value > 0.0) {
                return refuse("every {label} must be above zero");
            }
        }
        if !(margin_m.is_finite() && margin_m >= 0.0) {
            return Err(Error::plain("the margin cannot be negative"));
        }
        let mut radii_km = radii_km.to_vec();
        radii_km.sort_by(f64::total_cmp);
        let mut ratios: Vec<f64> = Vec::new();
        for ratio in glide_ratios {
            if !ratios.contains(ratio) {
                ratios.push(*ratio);
            }
        }
        Ok(Self { radii_km, line_ratio: ratios[0], glide_ratios: ratios, margin_m, unit })
    }

    /// Share the ground between sites at this glide ratio, instead of the first one.
    ///
    /// It must be one of the others: the altitudes on the map, and what the terrain allows, are only known for those.
    pub fn with_line_ratio(self, line_ratio: f64) -> Result<Self, Error> {
        if !self.glide_ratios.contains(&line_ratio) {
            let values = vec![("ratio", line_ratio.into())];
            return Err(Error::new(
                "the lines cannot be for glide ratio {ratio:g}: the circles do not have it",
                values,
            ));
        }
        Ok(Self { line_ratio, ..self })
    }

    /// From the smallest circle to the largest.
    pub fn radii_km(&self) -> &[f64] {
        &self.radii_km
    }

    pub fn smallest_km(&self) -> f64 {
        self.radii_km[0]
    }

    pub fn largest_km(&self) -> f64 {
        self.radii_km[self.radii_km.len() - 1]
    }

    /// In the order of the user, which decides their colours.
    pub fn glide_ratios(&self) -> &[f64] {
        &self.glide_ratios
    }

    /// The one at which two sites need the same altitude on the line between them.
    pub fn line_ratio(&self) -> f64 {
        self.line_ratio
    }

    /// The glide ratios in the order that decides who a place belongs to: that of the lines, then from the lowest.
    pub fn sharing_ratios(&self) -> Vec<f64> {
        let mut others: Vec<f64> =
            self.glide_ratios.iter().copied().filter(|ratio| *ratio != self.line_ratio).collect();
        others.sort_by(f64::total_cmp);
        others.insert(0, self.line_ratio);
        others
    }

    pub fn lowest_ratio(&self) -> f64 {
        self.glide_ratios.iter().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn margin_m(&self) -> f64 {
        self.margin_m
    }

    pub fn unit(&self) -> Unit {
        self.unit
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Circle {
    pub radius_km: f64,
    /// Glide ratios, with the printed altitude above mean sea level for each.
    pub altitudes: Vec<(f64, i64)>,
}

/// Radii at a regular spacing, up to and including the largest.
pub fn spaced_radii(spacing_km: f64, largest_km: f64) -> Result<Vec<f64>, Error> {
    if !(spacing_km > 0.0 && spacing_km <= largest_km && largest_km < f64::INFINITY) {
        return Err(Error::plain("the spacing must be above zero and within the largest circle"));
    }
    let count = (largest_km / spacing_km + 1e-9).floor() as usize;
    Ok((1..=count).map(|n| spacing_km * n as f64).collect())
}

/// Altitude to arrive with: the elevation and the margin. None when the elevation is unknown.
pub fn arrival_altitude_m(site: &LandingSite, settings: &GlideSettings) -> Option<f64> {
    site.elevation_m.map(|elevation_m| elevation_m + settings.margin_m)
}

/// Altitude needed to arrive over the field with the margin left.
pub fn required_altitude_m(arrival_m: f64, distance_km: f64, glide_ratio: f64) -> f64 {
    arrival_m + 1000.0 * distance_km / glide_ratio
}

/// Convert to the printed unit, always rounding up.
pub fn printed_altitude(altitude_m: f64, unit: Unit) -> i64 {
    let steps = unit.convert(altitude_m) / unit.step() as f64;
    // Drop floating point noise first, so that an exact 1340 stays 1340.
    let without_noise: f64 = format!("{steps:.9}").parse().unwrap_or(steps);
    without_noise.ceil() as i64 * unit.step()
}

/// Circles of a site, or none when its elevation is unknown.
pub fn circles_for(site: &LandingSite, settings: &GlideSettings) -> Vec<Circle> {
    let Some(arrival_m) = arrival_altitude_m(site, settings) else {
        return Vec::new();
    };
    let altitude = |radius, ratio| printed_altitude(required_altitude_m(arrival_m, radius, ratio), settings.unit);
    settings
        .radii_km
        .iter()
        .map(|&radius_km| Circle {
            radius_km,
            altitudes: settings.glide_ratios.iter().map(|&ratio| (ratio, altitude(radius_km, ratio))).collect(),
        })
        .collect()
}
