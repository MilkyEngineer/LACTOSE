//! Each parameter moves the sources it names and no other (`README.md`, "The field"): on
//! `field-5k`, each parameter changed alone changes exactly the digests its row names.

use std::collections::BTreeSet;

use lactose_core::ErrorKind;
use lactose_math::Scalar;
use lactose_rhi_api::Extent;
use lactose_scene_gen::Field;

/// Which sources a parameter moves.
#[derive(Clone, Copy, Debug)]
enum Moves {
    /// Every mesh source, its text and its buffer, the placements and the scene source.
    MeshesPlacementsAndScene,
    /// The placements and the scene source.
    PlacementsAndScene,
    /// The scene source.
    Scene,
    /// Every mesh source, its text and its buffer.
    Meshes,
    /// Every mesh source's text alone.
    MeshTexts,
    /// Every station.
    Stations,
    /// The station of this name.
    Station(&'static str),
}

impl Moves {
    fn names(self, name: &str) -> bool {
        let mesh = name.starts_with("field/mesh-");
        let scene = name == "field.scene";
        let placements = name == "values/placements";
        match self {
            Self::MeshesPlacementsAndScene => mesh || placements || scene,
            Self::PlacementsAndScene => placements || scene,
            Self::Scene => scene,
            Self::Meshes => mesh,
            Self::MeshTexts => mesh && name.ends_with(".gltf"),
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
    assert_eq!(names.len(), 1 + 2 * 64 + 1 + 3, "{names:?}");
    type Change = fn(&mut Field);
    let changes: [(&str, Change, Moves); 22] = [
        ("seed", |f| f.seed += 1, Moves::MeshesPlacementsAndScene),
        ("instances", |f| f.instances += 1, Moves::PlacementsAndScene),
        ("moving", |f| f.moving += 1, Moves::PlacementsAndScene),
        ("spacing", |f| f.spacing = Scalar::from_f64(4.5), Moves::PlacementsAndScene),
        ("region", |f| f.region = Scalar::from_f64(200.0), Moves::Scene),
        ("migrant", |f| f.migrant = Some(9), Moves::PlacementsAndScene),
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

/// Each parameter outside its rule is refused (`README.md`, "The field"), and so is every
/// source made from it.
#[test]
fn each_parameter_outside_its_rule_is_refused() {
    type Change = fn(&mut Field);
    let changes: [(&str, Change); 29] = [
        ("no instance", |f| (f.instances, f.moving) = (0, 0)),
        ("more moving than instances", |f| f.moving = f.instances + 1),
        ("a spacing of zero", |f| f.spacing = Scalar::ZERO),
        ("a region of zero", |f| f.region = Scalar::ZERO),
        ("a region that is not finite", |f| f.region = Scalar::INFINITY),
        ("a migrant that does not move", |f| f.migrant = Some(0)),
        ("a migrant past the instances", |f| f.migrant = Some(f.instances + 9)),
        ("no level", |f| f.levels.clear()),
        ("nine levels", |f| f.levels = vec![f.levels[2]; 9]),
        ("an odd count", |f| f.levels[0].triangles = 1023),
        ("a count below six", |f| f.levels[2].triangles = 4),
        ("a count above 2^20", |f| f.levels[0].triangles = (1 << 20) + 2),
        ("a switch not below the one before", |f| f.levels[1].switch = 0.1),
        ("a negative switch", |f| f.levels[2].switch = -0.0001),
        ("a switch above the most", |f| f.levels[0].switch = 17.0),
        ("a range of zero", |f| f.range = 0.0),
        ("a range that is not finite", |f| f.range = f32::INFINITY),
        ("a station named with a capital", |f| f.stations[0].name = "Near".to_owned()),
        ("a station named twice", |f| f.stations[1].name = "near".to_owned()),
        ("a field of view of zero", |f| f.projection.fov_y = 0.0),
        ("a field of view of pi", |f| f.projection.fov_y = core::f32::consts::PI),
        ("a near plane at zero", |f| f.projection.near = 0.0),
        ("a far plane at the near", |f| f.projection.far = f.projection.near),
        ("a far plane that is not finite", |f| f.projection.far = f32::INFINITY),
        ("an extent of no height", |f| f.extent.height = 0),
        ("a pivot that is not finite", |f| f.stations[0].pivot.y = Scalar::INFINITY),
        ("a yaw that is not finite", |f| f.stations[1].yaw = f32::NAN),
        ("a pitch past a quarter turn", |f| f.stations[1].pitch = -1.6),
        ("a negative boom", |f| f.stations[2].boom = -0.5),
    ];
    for (parameter, change) in changes {
        let mut field = Field::field_5k();
        change(&mut field);
        let error = field.validate().expect_err(parameter);
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{parameter}: {error}");
        // A message wrapped in the source reads with single spaces.
        assert!(!error.message().contains("  "), "{parameter}: {error}");
        assert!(field.sources().is_err(), "{parameter}");
        assert!(field.placements().is_err(), "{parameter}");
    }
    Field::field_5k().validate().unwrap();
    Field::field_500k().validate().unwrap();
    Field::streaming().validate().unwrap();
}

/// A migrant whose destination, the cell after its own along x, holds no placement: the
/// parameters are valid, and the scene source is refused.
#[test]
fn a_migrant_with_no_destination_is_refused() {
    // Placement 69 moves, at column 69 of 71: in the field's last cell along x.
    let field = Field { migrant: Some(69), ..Field::field_5k() };
    field.validate().unwrap();
    assert!(field.placements().unwrap()[69].moving);
    let error = field.sources().unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    assert!(error.message().contains("destination"), "{error}");
    Field { migrant: Some(9), ..Field::field_5k() }.sources().unwrap();
}
