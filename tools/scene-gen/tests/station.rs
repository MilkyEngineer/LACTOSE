//! A station's count on the host, by the cull's rule (`README.md`, "The builder"): the counts
//! `cull` fitted the defaults to. The stations are `field-500k`'s: `far` looks down the field
//! from just beyond its +z edge, where `field-5k`, about 280 m across, has no placement within
//! its range.

use lactose_scene_gen::{Field, StationCount};

#[test]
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
    let near = count("near");
    let far = count("far");
    assert_eq!(near, StationCount { survivors: 60_540, triangles: 1_031_472 });
    assert_eq!(far, StationCount { survivors: 60_380, triangles: 966_080 });
    // Decision 5.1: each drawing station within a tenth of 1,000,000 triangles; `far` at
    // the coarsest level alone, 16 triangles a survivor, and `near` at finer ones too.
    for StationCount { triangles, .. } in [near, far] {
        assert!((900_000..=1_100_000).contains(&triangles), "{triangles}");
    }
    assert_eq!(far.triangles, u64::from(far.survivors) * 16);
    assert!(near.triangles > u64::from(near.survivors) * 16);
}
