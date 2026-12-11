//! Each parameter moves the sources it names and no other (`README.md`, "The field"): on
//! `field-5k`, each parameter changed alone changes exactly the digests its row names.

use std::collections::BTreeSet;

use lactose_math::Scalar;
use lactose_rhi_api::Extent;
use lactose_scene_gen::Field;

/// Which sources a parameter moves.
#[derive(Clone, Copy, Debug)]
enum Moves {
    /// Every mesh source, its text and its buffer, and the placements.
    MeshesAndPlacements,
    /// Every mesh source, its text and its buffer.
    Meshes,
    /// Every mesh source's text alone.
    MeshTexts,
    /// The placements.
    Placements,
    /// Every station.
    Stations,
    /// The station of this name.
    Station(&'static str),
}

impl Moves {
    fn names(self, name: &str) -> bool {
        let mesh = name.starts_with("field/mesh-");
        match self {
            Self::MeshesAndPlacements => mesh || name == "values/placements",
            Self::Meshes => mesh,
            Self::MeshTexts => mesh && name.ends_with(".gltf"),
            Self::Placements => name == "values/placements",
            Self::Stations => name.starts_with("values/stations/"),
            Self::Station(station) => name == format!("values/stations/{station}"),
        }
    }
}

#[test]
fn each_parameter_moves_the_sources_it_names_and_no_other() {
    let base = Field::field_5k();
    let before = base.digests().unwrap();
    let names: BTreeSet<&str> = before.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names.len(), 2 * 64 + 1 + 3, "{names:?}");
    type Change = fn(&mut Field);
    let changes: [(&str, Change, Moves); 20] = [
        ("seed", |f| f.seed += 1, Moves::MeshesAndPlacements),
        ("instances", |f| f.instances += 1, Moves::Placements),
        ("moving", |f| f.moving += 1, Moves::Placements),
        ("spacing", |f| f.spacing = Scalar::from_f64(4.5), Moves::Placements),
        ("level 0 triangles", |f| f.levels[0].triangles = 1000, Moves::Meshes),
        ("level 1 triangles", |f| f.levels[1].triangles = 120, Moves::Meshes),
        ("level 2 triangles", |f| f.levels[2].triangles = 18, Moves::Meshes),
        ("level 0 switch", |f| f.levels[0].switch = 0.2, Moves::MeshTexts),
        ("level 1 switch", |f| f.levels[1].switch = 0.03, Moves::MeshTexts),
        ("level 2 switch", |f| f.levels[2].switch = 0.001, Moves::MeshTexts),
        ("range", |f| f.range = 1400.0, Moves::Stations),
        ("fov_y", |f| f.projection.fov_y = 1.0, Moves::Stations),
        ("far plane", |f| f.projection.far = 3000.0, Moves::Stations),
        ("extent", |f| f.extent = Extent { width: 1920, height: 1080 }, Moves::Stations),
        ("near pivot", |f| f.stations[0].pivot.y += Scalar::ONE, Moves::Station("near")),
        ("near yaw", |f| f.stations[0].yaw = 0.5, Moves::Station("near")),
        ("far pitch", |f| f.stations[1].pitch = -0.4, Moves::Station("far")),
        ("far boom", |f| f.stations[1].boom = 250.0, Moves::Station("far")),
        ("away pivot", |f| f.stations[2].pivot.z -= Scalar::ONE, Moves::Station("away")),
        ("away pitch", |f| f.stations[2].pitch = 0.1, Moves::Station("away")),
    ];
    for (parameter, change, moves) in changes {
        let mut field = base.clone();
        change(&mut field);
        let after = field.digests().unwrap();
        let after_names: Vec<&str> = after.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.iter().copied().eq(after_names), "{parameter}: the sources' names moved");
        let moved: BTreeSet<&str> = before
            .iter()
            .zip(&after)
            .filter(|(was, now)| was.1 != now.1)
            .map(|(was, _)| was.0.as_str())
            .collect();
        let named: BTreeSet<&str> =
            names.iter().copied().filter(|name| moves.names(name)).collect();
        assert!(!named.is_empty(), "{parameter}");
        assert_eq!(moved, named, "{parameter}: moved what it does not name, or not what it names");
    }
}
