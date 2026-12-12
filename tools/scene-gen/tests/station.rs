//! A station's count on the host, by the cull's rule (`README.md`, "The builder"): the counts
//! the defaults are fitted to. The stations are `field-500k`'s: `near` stands in the field
//! about 670 m short of its -z edge, which its range reaches past, and `far` looks down the
//! field from just beyond its +z edge.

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
    assert_eq!(near, StationCount { survivors: 27_242, triangles: 499_936 });
    assert_eq!(far, StationCount { survivors: 31_266, triangles: 500_256 });
    // Decision 5.1 and D170's second addendum: each drawing station within a tenth of
    // 500,000 triangles; `far` at the coarsest level alone, 16 triangles a survivor, and
    // `near` at finer ones too.
    for StationCount { triangles, .. } in [near, far] {
        assert!((450_000..=550_000).contains(&triangles), "{triangles}");
    }
    assert_eq!(far.triangles, u64::from(far.survivors) * 16);
    assert!(near.triangles > u64::from(near.survivors) * 16);
}
