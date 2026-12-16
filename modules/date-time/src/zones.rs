use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub offset: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub offset: f64,
    pub rings: Vec<Vec<(f64, f64)>>,
}

impl Zone {
    pub fn region(&self) -> &str {
        self.name.split_once('/').map_or(self.name.as_str(), |(region, _)| region)
    }

    pub fn city(&self) -> String {
        self.name.split_once('/').map_or(self.name.as_str(), |(_, city)| city).replace('_', " ")
    }
}

pub fn load() -> Vec<Zone> {
    let dir = std::env::var_os("TZDIR").unwrap_or_else(|| "/usr/share/zoneinfo".into());
    let mut zones = std::fs::read_to_string(Path::new(&dir).join("zone.tab")).map(|text| parse(&text)).unwrap_or_default();
    zones.sort_by(|a, b| a.name.cmp(&b.name));
    for zone in &mut zones {
        zone.offset = standard_offset(&zone.name);
    }
    zones
}

pub fn parse(text: &str) -> Vec<Zone> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (_, place, name) = (fields.next()?, fields.next()?, fields.next()?);
            let (latitude, longitude) = coordinates(place)?;
            Some(Zone { name: name.to_string(), latitude, longitude, offset: None })
        })
        .collect()
}

fn coordinates(text: &str) -> Option<(f64, f64)> {
    let split = text.char_indices().skip(1).find(|(_, c)| matches!(c, '+' | '-'))?.0;
    let (latitude, longitude) = text.split_at(split);
    Some((degrees(latitude, 2)?, degrees(longitude, 3)?))
}

fn degrees(text: &str, degree_digits: usize) -> Option<f64> {
    let sign = match text.get(..1)? {
        "+" => 1.0,
        "-" => -1.0,
        _ => return None,
    };
    let digits = text.get(1..)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) || ![degree_digits + 2, degree_digits + 4].contains(&digits.len()) {
        return None;
    }
    let part = |range: std::ops::Range<usize>| digits.get(range).map_or(Some(0.0), |text| text.parse::<f64>().ok());
    let value = part(0..degree_digits)?
        + part(degree_digits..degree_digits + 2)? / 60.0
        + part(degree_digits + 2..degree_digits + 4)? / 3600.0;
    Some(sign * value)
}

pub fn standard_offset(name: &str) -> Option<f64> {
    use gtk4::glib;
    let zone = glib::TimeZone::new(Some(name));
    if zone.identifier() != name {
        return None;
    }
    let year = glib::DateTime::now_utc().ok()?.year();
    let offset = |month| glib::DateTime::new(&zone, year, month, 1, 12, 0, 0.0).map(|time| time.utc_offset().as_seconds());
    Some(offset(1).ok()?.min(offset(7).ok()?) as f64 / 3600.0)
}

pub fn parse_areas(json: &str) -> Vec<Area> {
    let Ok(document) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let ring = |points: &serde_json::Value| -> Vec<(f64, f64)> {
        points
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|point| Some((point.get(0)?.as_f64()?, point.get(1)?.as_f64()?)))
            .collect()
    };
    let polygon = |rings: &serde_json::Value| -> Vec<Vec<(f64, f64)>> { rings.as_array().into_iter().flatten().map(ring).collect() };
    document["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|feature| {
            let offset = feature["properties"]["zone"].as_f64()?;
            let geometry = &feature["geometry"];
            let rings = match geometry["type"].as_str()? {
                "Polygon" => polygon(&geometry["coordinates"]),
                "MultiPolygon" => geometry["coordinates"].as_array()?.iter().flat_map(polygon).collect(),
                _ => return None,
            };
            Some(Area { offset, rings })
        })
        .collect()
}

pub fn parse_land(svg: &str) -> Vec<Vec<(f64, f64)>> {
    let mut rings = Vec::new();
    for path in svg.split(" d=\"").skip(1) {
        let Some((data, _)) = path.split_once('"') else {
            continue;
        };
        let mut ring: Vec<(f64, f64)> = Vec::new();
        let mut numbers: Vec<f64> = Vec::new();
        let mut number = String::new();
        let flush = |number: &mut String, numbers: &mut Vec<f64>| {
            if let Ok(value) = number.parse() {
                numbers.push(value);
            }
            number.clear();
        };
        for character in data.chars().chain(std::iter::once(' ')) {
            match character {
                'M' | 'L' | 'Z' | 'z' | ' ' | ',' | '\n' | '\t' => {
                    flush(&mut number, &mut numbers);
                    if let [longitude, latitude] = numbers[..] {
                        ring.push((longitude, latitude));
                        numbers.clear();
                    }
                    if matches!(character, 'M' | 'Z' | 'z') && ring.len() > 2 {
                        rings.push(std::mem::take(&mut ring));
                    } else if matches!(character, 'M' | 'Z' | 'z') {
                        ring.clear();
                    }
                }
                '-' if !number.is_empty() => {
                    flush(&mut number, &mut numbers);
                    if let [longitude, latitude] = numbers[..] {
                        ring.push((longitude, latitude));
                        numbers.clear();
                    }
                    number.push(character);
                }
                _ => number.push(character),
            }
        }
        if ring.len() > 2 {
            rings.push(ring);
        }
    }
    rings
}

pub fn area_at(areas: &[Area], longitude: f64, latitude: f64) -> Option<&Area> {
    areas.iter().find(|area| {
        area.rings
            .iter()
            .filter(|ring| crosses(ring, longitude, latitude))
            .count()
            % 2
            == 1
    })
}

fn crosses(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut inside = false;
    for (index, &(x1, y1)) in ring.iter().enumerate() {
        let (x2, y2) = ring[(index + 1) % ring.len()];
        if (y1 > y) != (y2 > y) && x < x1 + (y - y1) * (x2 - x1) / (y2 - y1) {
            inside = !inside;
        }
    }
    inside
}

pub fn nearest<'a>(zones: impl IntoIterator<Item = &'a Zone>, latitude: f64, longitude: f64) -> Option<&'a Zone> {
    let distance = |zone: &Zone| {
        let east = (zone.longitude - longitude).abs();
        let east = east.min(360.0 - east) * latitude.to_radians().cos();
        let north = zone.latitude - latitude;
        east * east + north * north
    };
    zones.into_iter().min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

#[cfg(test)]
#[path = "../tests/zones.rs"]
mod tests;
