use super::{Zone, area_at, nearest, parse, parse_areas, parse_land, standard_offset};

const TAB: &str = "# comment\nGR\t+3758+02343\tEurope/Athens\nAR\t-3436-05827\tAmerica/Argentina/Buenos_Aires\tBuenos Aires (BA, CF)\nUS\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\nFJ\t-1808+17825\tPacific/Fiji\nWS\t-1350-17144\tPacific/Apia\nXX\tbroken\tNowhere/Else\n";

#[test]
fn zone_tab_lines_give_names_and_coordinates() {
    let zones = parse(TAB);
    assert_eq!(zones.len(), 5);
    let athens = &zones[0];
    assert_eq!(athens.name, "Europe/Athens");
    assert!((athens.latitude - (37.0 + 58.0 / 60.0)).abs() < 1e-9);
    assert!((athens.longitude - (23.0 + 43.0 / 60.0)).abs() < 1e-9);
    let new_york = &zones[2];
    assert!((new_york.latitude - (40.0 + 42.0 / 60.0 + 51.0 / 3600.0)).abs() < 1e-9);
    assert!((new_york.longitude + (74.0 + 0.0 / 60.0 + 23.0 / 3600.0)).abs() < 1e-9);
    assert!(zones[1].latitude < 0.0 && zones[1].longitude < 0.0);
}

#[test]
fn regions_and_cities_come_from_the_zone_name() {
    let zones = parse(TAB);
    assert_eq!(zones[1].region(), "America");
    assert_eq!(zones[1].city(), "Argentina/Buenos Aires");
    assert_eq!(zones[2].city(), "New York");
    let utc = Zone { name: "UTC".into(), latitude: 0.0, longitude: 0.0, offset: None };
    assert_eq!((utc.region(), utc.city().as_str()), ("UTC", "UTC"));
}

#[test]
fn the_nearest_zone_wins_even_across_the_date_line() {
    let zones = parse(TAB);
    assert_eq!(nearest(&zones, 38.0, 23.0).unwrap().name, "Europe/Athens");
    assert_eq!(nearest(&zones, -18.0, -179.5).unwrap().name, "Pacific/Fiji");
    assert_eq!(nearest(&zones, 41.0, -73.0).unwrap().name, "America/New_York");
    assert!(nearest(&Vec::<Zone>::new(), 0.0, 0.0).is_none());
}

#[test]
fn areas_are_read_from_geojson_and_holes_are_outside() {
    let json = r#"{"type":"FeatureCollection","features":[
        {"properties":{"zone":2},"geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]],[[4,4],[6,4],[6,6],[4,6],[4,4]]]}},
        {"properties":{"zone":5.75},"geometry":{"type":"MultiPolygon","coordinates":[[[[20,0],[30,0],[30,10],[20,0]]],[[[40,0],[50,0],[50,10],[40,0]]]]}},
        {"properties":{"zone":null},"geometry":{"type":"Polygon","coordinates":[]}}
    ]}"#;
    let areas = parse_areas(json);
    assert_eq!(areas.len(), 2);
    assert_eq!(areas[1].rings.len(), 2);
    assert_eq!(area_at(&areas, 2.0, 2.0).map(|area| area.offset), Some(2.0));
    assert_eq!(area_at(&areas, 5.0, 5.0), None);
    assert_eq!(area_at(&areas, 45.0, 1.0).map(|area| area.offset), Some(5.75));
    assert_eq!(area_at(&areas, 60.0, 1.0), None);
    assert!(parse_areas("not json").is_empty());
}

#[test]
fn the_bundled_map_has_every_offset_and_cities_get_standard_offsets() {
    let areas = parse_areas(include_str!("../src/time_zones.geojson"));
    assert!(areas.len() > 100);
    assert_eq!(area_at(&areas, 23.7, 38.0).map(|area| area.offset), Some(2.0));
    assert_eq!(standard_offset("Europe/Athens"), Some(2.0));
    assert_eq!(standard_offset("Australia/Sydney"), Some(10.0));
    assert_eq!(standard_offset("Asia/Kathmandu"), Some(5.75));
}

#[test]
fn land_shapes_are_read_from_svg_path_data_in_degrees() {
    let svg = r#"<svg><path d="M1 2L3 4L5 -6Z"/><path d="M-10.5-20L-11 -21L-12,-22ZM7 8L9 10L11 12Z"/><path d="M0 0L1 1Z"/></svg>"#;
    assert_eq!(
        parse_land(svg),
        [
            vec![(1.0, 2.0), (3.0, 4.0), (5.0, -6.0)],
            vec![(-10.5, -20.0), (-11.0, -21.0), (-12.0, -22.0)],
            vec![(7.0, 8.0), (9.0, 10.0), (11.0, 12.0)],
        ]
    );
    let land = parse_land(include_str!("../src/map.svg"));
    assert!(land.len() > 1000);
    assert!(land.iter().flatten().all(|&(longitude, latitude)| longitude.abs() <= 180.0 && latitude.abs() <= 90.0));
}
