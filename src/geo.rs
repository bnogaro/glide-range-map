//! Distances on the ground and map projections.

use std::sync::LazyLock;

use geographiclib_rs::{DirectGeodesic, Geodesic, GeodesicLine, InverseGeodesic, capability};

use crate::messages::Error;

static WGS84: LazyLock<Geodesic> = LazyLock::new(Geodesic::wgs84);

/// Longitude and latitude at a distance in metres from a point, along a bearing.
pub fn towards(lon: f64, lat: f64, bearing: f64, distance_m: f64) -> (f64, f64) {
    let (lat, lon) = WGS84.direct(lat, lon, bearing, distance_m);
    (lon, lat)
}

/// Bearing from the first point to the second, and their distance in metres.
pub fn between(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (distance_m, bearing, _, _) = WGS84.inverse(from.1, from.0, to.1, to.0);
    (bearing, distance_m)
}

/// A bearing from a point, for several distances along it.
pub struct Ray(GeodesicLine);

impl Ray {
    pub fn new(lon: f64, lat: f64, bearing: f64) -> Self {
        let wanted = capability::LATITUDE | capability::LONGITUDE | capability::DISTANCE_IN;
        Self(GeodesicLine::new(&WGS84, lat, lon, bearing, Some(wanted), None, None))
    }

    pub fn at(&self, distance_m: f64) -> (f64, f64) {
        let wanted = capability::LATITUDE | capability::LONGITUDE;
        let (_, lat, lon, ..) = self.0._gen_position(false, distance_m, wanted);
        (lon, lat)
    }
}

/// Semi-major axis of both WGS84 and GRS80. Their flattenings differ by less than a millimetre on the ground.
const AXIS_M: f64 = 6_378_137.0;
const GRS80_FLATTENING: f64 = 1.0 / 298.257_222_101;
pub const LAMBERT_93: &str = "EPSG:2154";
pub const WEB_MERCATOR: &str = "EPSG:3857";

/// The projections that a chart can use. WGS84 and RGF93 are the same within a metre, so none moves the datum.
#[derive(Clone, Debug, PartialEq)]
pub enum Projection {
    Conic(Conic),
    WebMercator,
}

/// Lambert conformal conic with two standard parallels, on GRS80.
#[derive(Clone, Debug, PartialEq)]
pub struct Conic {
    lon_0: f64,
    east: f64,
    north: f64,
    eccentricity: f64,
    n: f64,
    // Radius of the parallel at a point, over ts to the power n, in metres.
    f: f64,
    rho_0: f64,
}

impl Projection {
    pub fn lambert_93() -> Self {
        Self::Conic(Conic::new(3.0, 46.5, 44.0, 49.0, 700_000.0, 6_600_000.0))
    }

    /// Only the names that charts are saved with are known: another one is refused.
    pub fn parse(name: &str) -> Result<Self, Error> {
        match name {
            LAMBERT_93 => Ok(Self::lambert_93()),
            WEB_MERCATOR => Ok(Self::WebMercator),
            _ => Self::parse_local(name)
                .ok_or_else(|| Error::new("{name}: unknown map projection", vec![("name", name.into())])),
        }
    }

    /// The projection made for one chart, as its position file has it.
    pub fn local_name(lon: f64, lat: f64) -> String {
        let (south, north) = (lat - 0.5, lat + 0.5);
        format!("+proj=lcc +lat_1={south:.2} +lat_2={north:.2} +lat_0={lat:.2} +lon_0={lon:.2} +ellps=GRS80")
    }

    fn parse_local(name: &str) -> Option<Self> {
        let parts: Vec<(&str, &str)> =
            name.split_whitespace().map(|part| part.strip_prefix('+')?.split_once('=')).collect::<Option<_>>()?;
        let value = |key: &str| parts.iter().find(|(known, _)| *known == key).map(|(_, value)| *value);
        let degrees = |key: &str| value(key)?.parse::<f64>().ok().filter(|v| v.is_finite());
        if parts.len() != 6 || value("proj") != Some("lcc") || value("ellps") != Some("GRS80") {
            return None;
        }
        let (south, north) = (degrees("lat_1")?, degrees("lat_2")?);
        (south < north && south > -90.0 && north < 90.0 && south * north > 0.0).then_some(Self::Conic(Conic::new(
            degrees("lon_0")?,
            degrees("lat_0")?,
            south,
            north,
            0.0,
            0.0,
        )))
    }

    /// Projected metres, east then north.
    pub fn forward(&self, lon: f64, lat: f64) -> (f64, f64) {
        match self {
            Self::Conic(conic) => conic.forward(lon, lat),
            Self::WebMercator => (AXIS_M * lon.to_radians(), AXIS_M * lat.to_radians().tan().asinh()),
        }
    }

    pub fn inverse(&self, east: f64, north: f64) -> (f64, f64) {
        match self {
            Self::Conic(conic) => conic.inverse(east, north),
            Self::WebMercator => ((east / AXIS_M).to_degrees(), (north / AXIS_M).sinh().atan().to_degrees()),
        }
    }

    /// How much the projection stretches a distance to the north.
    pub fn stretch(&self, lat: f64) -> f64 {
        let phi = lat.to_radians();
        match self {
            Self::Conic(conic) => conic.stretch(phi),
            Self::WebMercator => 1.0 / phi.cos(),
        }
    }
}

fn eccentricity(flattening: f64) -> f64 {
    (flattening * (2.0 - flattening)).sqrt()
}

/// Radius of a parallel on an ellipsoid with an axis of 1.
fn parallel(phi: f64, e: f64) -> f64 {
    phi.cos() / (1.0 - (e * phi.sin()).powi(2)).sqrt()
}

/// Tangent of half of the conformal colatitude.
fn ts(phi: f64, e: f64) -> f64 {
    let sin = phi.sin();
    let ratio = ((1.0 - e * sin) / (1.0 + e * sin)).powf(e / 2.0);
    (std::f64::consts::FRAC_PI_4 - phi / 2.0).tan() / ratio
}

impl Conic {
    fn new(lon_0: f64, lat_0: f64, south: f64, north: f64, east_0: f64, north_0: f64) -> Self {
        let e = eccentricity(GRS80_FLATTENING);
        let (one, two) = (south.to_radians(), north.to_radians());
        let n = (parallel(one, e) / parallel(two, e)).ln() / (ts(one, e) / ts(two, e)).ln();
        let f = AXIS_M * parallel(one, e) / (n * ts(one, e).powf(n));
        let rho_0 = f * ts(lat_0.to_radians(), e).powf(n);
        Self { lon_0, east: east_0, north: north_0, eccentricity: e, n, f, rho_0 }
    }

    fn forward(&self, lon: f64, lat: f64) -> (f64, f64) {
        let rho = self.f * ts(lat.to_radians(), self.eccentricity).powf(self.n);
        let theta = self.n * (lon - self.lon_0).to_radians();
        (self.east + rho * theta.sin(), self.north + self.rho_0 - rho * theta.cos())
    }

    fn inverse(&self, east: f64, north: f64) -> (f64, f64) {
        let side = self.n.signum();
        let (x, y) = (side * (east - self.east), side * (self.rho_0 - (north - self.north)));
        let theta = x.atan2(y);
        let t = (x.hypot(y) / (side * self.f)).powf(1.0 / self.n);
        let e = self.eccentricity;
        let mut phi = std::f64::consts::FRAC_PI_2 - 2.0 * t.atan();
        // Each turn gains two digits or more.
        for _ in 0..10 {
            let sin = phi.sin();
            let ratio = ((1.0 - e * sin) / (1.0 + e * sin)).powf(e / 2.0);
            phi = std::f64::consts::FRAC_PI_2 - 2.0 * (t * ratio).atan();
        }
        (self.lon_0 + (theta / self.n).to_degrees(), phi.to_degrees())
    }

    fn stretch(&self, phi: f64) -> f64 {
        self.n * self.f * ts(phi, self.eccentricity).powf(self.n) / (AXIS_M * parallel(phi, self.eccentricity))
    }
}

/// Bounds a degree of latitude, for a check that can be off by a little.
pub const METRES_PER_DEGREE: f64 = 111_000.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn close(one: (f64, f64), other: (f64, f64), tolerance: f64) {
        assert!((one.0 - other.0).abs() < tolerance && (one.1 - other.1).abs() < tolerance, "{one:?} {other:?}");
    }

    // Calculated with PROJ 9, through pyproj.
    const PLACES: [(f64, f64); 3] = [(1.98917, 43.40638), (-4.5, 48.4), (7.7, 48.6)];

    #[test]
    #[expect(clippy::inconsistent_digit_grouping, reason = "four decimals, as PROJ prints them")]
    fn projections_agree_with_proj() {
        let local = Projection::local_name(1.9, 43.6);
        assert_eq!(local, "+proj=lcc +lat_1=43.10 +lat_2=44.10 +lat_0=43.60 +lon_0=1.90 +ellps=GRS80");
        let expected = [
            (
                LAMBERT_93,
                [(618_082.8929, 6_256_886.6877), (145_709.7889, 6_837_422.0826), (1_046_350.1220, 6_843_621.6070)],
            ),
            (
                WEB_MERCATOR,
                [(221_433.3915, 5_374_033.0118), (-500_937.7086, 6_173_660.4520), (857_160.0791, 6_207_260.3082)],
            ),
            (&local, [(7_222.6726, -21_507.0240), (-475_119.7013, 552_450.9030), (429_096.2635, 571_448.7071)]),
        ];
        for (name, points) in expected {
            let projection = Projection::parse(name).unwrap();
            for ((lon, lat), point) in PLACES.into_iter().zip(points) {
                close(projection.forward(lon, lat), point, 0.001);
                close(projection.inverse(point.0, point.1), (lon, lat), 1e-8);
            }
        }
    }

    #[test]
    fn stretches_agree_with_proj() {
        let local = Projection::local_name(1.9, 43.6);
        for (name, lat, stretch) in [
            (LAMBERT_93, 43.40638, 1.000_495_427),
            (LAMBERT_93, 48.6, 0.999_716_727),
            (WEB_MERCATOR, 43.40638, 1.376_465_982),
            (&local, 43.40638, 0.999_967_782),
        ] {
            assert!((Projection::parse(name).unwrap().stretch(lat) - stretch).abs() < 1e-7);
        }
    }

    #[test]
    fn other_projections_are_refused() {
        for name in ["EPSG:27572", "", "+proj=lcc", "+proj=lcc +lat_1=x +lat_2=44 +lat_0=43 +lon_0=1 +ellps=GRS80"] {
            assert!(Projection::parse(name).is_err());
        }
    }

    #[test]
    fn distances_agree_with_geographiclib() {
        close(towards(1.98917, 43.40638, 30.0, 20_000.0), (2.112_942_084_6, 43.562_210_237_7), 1e-9);
        close(Ray::new(1.98917, 43.40638, 30.0).at(20_000.0), (2.112_942_084_6, 43.562_210_237_7), 1e-9);
        close(between((1.98917, 43.40638), (2.3, 43.2)), (132.168_128_837_9, 34_084.943_642_1), 1e-6);
    }
}
