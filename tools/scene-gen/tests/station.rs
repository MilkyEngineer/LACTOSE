//! A station's count on the host, by the cull's rule (`README.md`, "The builder"). The rule,
//! `ViewData::cull`, is `cull`'s and a `todo!()` until it merges, so the test is ignored until
//! then; `cull` fits the defaults to its count. The stations are `field-500k`'s: `far` looks
//! down the field from beyond its +z edge, 1,400 m out, where `field-5k`, about 280 m across,
//! has no placement within its range.

use lactose_scene_gen::{Field, StationCount};

#[test]
#[ignore = "`ViewData::cull` is `cull`'s, a `todo!()` until it merges"]
fn each_station_counts_by_the_cull() {
    let field = Field::field_500k();
    let placements = field.placements().unwrap();
    let cooked = field.cook().unwrap();
    let count = |name: &str| {
        let station = field.stations.iter().find(|station| station.name == name).unwrap();
        cooked.count(&placements, &field.view(station)).unwrap()
    };
    // `away` looks out of the field: nothing survives.
    assert_eq!(count("away"), StationCount { survivors: 0, triangles: 0 });
    for name in ["near", "far"] {
        let StationCount { survivors, triangles } = count(name);
        assert!(survivors > 0 && survivors <= field.instances, "{name}: {survivors}");
        assert!(triangles >= u64::from(survivors) * 16, "{name}: {triangles}");
    }
}
