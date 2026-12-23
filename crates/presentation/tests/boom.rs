//! The boom held to the static collision (`README.md`, "The boom"), over meshes that answer
//! what a test told them and record what they were asked: this crate may not name the backend,
//! so the rule is held on every answer the casts' contract allows. The same function over
//! cooked meshes and the shipped backend is `lactose-app-client`'s `tests/boom.rs`.

#![forbid(unsafe_code)]

use core::f32::consts::{FRAC_PI_2, PI};
use std::sync::{Arc, Mutex};

use crate::common;

use common::{Ignored, REGION, Scene, at, claim, key, scalar, view};
use lactose_asset_api::{Asset, AssetId, AssetKind, AssetVersion, Loader, UntypedHandle};
use lactose_core::{ErrorKind, Result, Tick};
use lactose_ecs::{RegionId, WorldKind};
use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BuiltMesh, CollisionMesh, CollisionMeshLoader, MeshBuilder, MeshHit, MeshSource, MeshSurface,
    Ray, collision_asset,
};
use lactose_present_api::CameraRig;
use lactose_presentation::{BoomCollision, BoomView, CameraPose, Orbit, PresentView};

/// The sphere's radius in every test but those of the radius.
const RADIUS: f64 = 0.25;
const REST: f32 = 6.0;

/// Yaw and pitch zero, whose line back is `+Z`.
const LEVEL: Orbit = Orbit { yaw: 0.0, pitch: 0.0 };

/// What a mesh was asked: the mesh's own number, then the cast.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Sphere { mesh: u32, center: Vec3, radius: Scalar, direction: Vec3, most: Scalar },
    Ray { mesh: u32, ray: Ray },
}

type Asked = Arc<Mutex<Vec<Ask>>>;

/// What a mesh answers: the distance of the whole sphere, of the half sphere, and of the ray
/// with the normal it meets.
#[derive(Clone, Copy, Default)]
struct Told {
    sphere: Option<f64>,
    half: Option<f64>,
    ray: Option<(f64, Vec3)>,
}

impl Told {
    /// A mesh the whole sphere meets `distance` away.
    fn free(distance: f64) -> Self {
        Self { sphere: Some(distance), ..Self::default() }
    }

    /// A mesh the sphere starts touching, the half sphere too, whose ray meets nothing.
    fn touching() -> Self {
        Self { sphere: Some(0.0), half: Some(0.0), ray: None }
    }
}

/// A mesh, or the builder of it, that answers what it was told.
#[derive(Clone)]
struct Teller {
    mesh: u32,
    told: Told,
    asked: Asked,
}

fn hit(distance: f64, normal: Vec3) -> MeshHit {
    MeshHit { distance: scalar(distance), point: Vec3::ZERO, normal }
}

impl BuiltMesh for Teller {
    fn cast_ray(&self, ray: &Ray) -> Option<MeshHit> {
        self.asked.lock().unwrap().push(Ask::Ray { mesh: self.mesh, ray: *ray });
        self.told.ray.map(|(distance, normal)| hit(distance, normal))
    }

    fn cast_sphere(
        &self,
        center: Vec3,
        radius: Scalar,
        direction: Vec3,
        max_distance: Scalar,
    ) -> Option<MeshHit> {
        let ask = Ask::Sphere { mesh: self.mesh, center, radius, direction, most: max_distance };
        self.asked.lock().unwrap().push(ask);
        let answer = if radius < scalar(RADIUS) { self.told.half } else { self.told.sphere };
        // The normal of a sphere that starts touching is the backend's choice: NaN here, so a
        // rule that read it would answer nothing sensible.
        answer.map(|distance| hit(distance, Vec3::splat(scalar(f64::NAN))))
    }

    fn structure_hash(&self) -> u64 {
        u64::from(self.mesh)
    }
}

impl MeshBuilder for Teller {
    fn build(&self, _source: MeshSource) -> Result<Arc<dyn BuiltMesh>> {
        Ok(Arc::new(self.clone()))
    }
}

/// The collision of `region` at `version`, which answers `told` and records into `asked`
/// under the region's number.
fn collision(region: u32, version: u64, told: Told, asked: &Asked) -> UntypedHandle {
    let corner = |x: f64, z: f64| Vec3::new(scalar(x), Scalar::ZERO, scalar(z));
    let source = MeshSource {
        vertices: vec![corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0)],
        triangles: vec![[0, 2, 1]],
        surface: MeshSurface::default(),
    };
    let mut bytes = Vec::new();
    source.encode(&mut bytes).unwrap();
    let teller = Teller { mesh: region, told, asked: Arc::clone(asked) };
    let mesh = CollisionMeshLoader::new(Box::new(teller)).load(&bytes, &[]).unwrap();
    let id = collision_asset(RegionId(u64::from(region))).id();
    UntypedHandle::new(id, AssetVersion::from_bits(version).unwrap(), mesh)
}

/// A table of the regions one, two and so on, each answering what `told` has for it.
fn table(told: &[Told], asked: &Asked) -> BoomCollision {
    let mut table = BoomCollision::new();
    for (region, told) in (1..).zip(told) {
        let set = [collision(region, 1, *told, asked)];
        table.admit(RegionId(u64::from(region)), &set).unwrap();
    }
    table
}

fn pose(rest: f32) -> CameraPose {
    let at = Vec3::new(scalar(1.0), scalar(2.0), scalar(3.0));
    CameraPose { pivot: RenderPosition::from_sim(at), at, rest, boom: rest }
}

/// The boom against one mesh that answers `told`, and what it was asked.
fn against(told: Told) -> (f32, Vec<Ask>) {
    let asked = Asked::default();
    let boom = table(&[told], &asked).boom(&pose(REST), LEVEL, scalar(RADIUS));
    let asked = asked.lock().unwrap().clone();
    (boom, asked)
}

/// The meshes asked, in order.
fn meshes(asked: &Asked) -> Vec<u32> {
    let of = |ask: &Ask| match ask {
        Ask::Sphere { mesh, .. } | Ask::Ray { mesh, .. } => *mesh,
    };
    asked.lock().unwrap().iter().map(of).collect()
}

/// The schedule casts one sphere from the pivot in simulation space, of the view's radius,
/// back along the view's orbit, for the rig's rest length; its answer is the camera's boom.
/// Without a [`BoomView`] nothing is asked and the boom is the rest length.
#[test]
fn the_schedule_casts_from_the_pivot_back_along_the_orbit() {
    let asked = Asked::default();
    let collision = table(&[Told::free(2.5)], &asked);
    let mut scene = Scene::new(WorldKind::Prediction, Tick(10), 1);
    let rig = CameraRig::new(Vec3::new(Scalar::ZERO, scalar(1.5), Scalar::ZERO), scalar(6.0));
    // Past what an `f32` holds to the millimetre.
    let far = 100_000.000_1;
    scene.world_mut().spawn(key(1), REGION, (at(far), rig, claim())).unwrap();
    scene.publish();
    let center = Vec3::new(scalar(far), scalar(1.5), Scalar::ZERO);

    for yaw in [0.0, FRAC_PI_2, -FRAC_PI_2, 2.5] {
        for pitch in [-0.5, 0.75] {
            let orbit = Orbit { yaw, pitch };
            let boom = BoomView { collision: &collision, orbit, radius: scalar(RADIUS) };
            let view = PresentView { focus: Some(key(1)), boom: Some(boom), ..view(1.0) };
            let camera = scene.frame(&view, &mut Ignored).unwrap().camera.unwrap();
            assert_eq!((camera.at, camera.rest, camera.boom), (center, REST, 2.5));
            assert_eq!(camera.pivot, RenderPosition::from_sim(center));

            let asked = std::mem::take(&mut *asked.lock().unwrap());
            let [Ask::Sphere { mesh: 1, center: from, radius, direction, most }] = asked[..] else {
                panic!("one sphere: {asked:?}");
            };
            assert_eq!((from, radius, most), (center, scalar(RADIUS), scalar(6.0)));
            // The eye is behind the pivot: against the forward of architecture section 5.3.
            let (yaw, pitch) = (f64::from(yaw), f64::from(pitch));
            let back = [yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
            for (got, stated) in [direction.x, direction.y, direction.z].into_iter().zip(back) {
                assert!((got.to_f64() - stated).abs() < 1e-9, "{direction:?} for {back:?}");
            }
        }
    }

    let view = PresentView { focus: Some(key(1)), ..view(1.0) };
    let camera = scene.frame(&view, &mut Ignored).unwrap().camera.unwrap();
    assert_eq!((camera.boom, camera.rest), (REST, REST));
    assert_eq!(meshes(&asked), [0_u32; 0]);
}

/// A rig whose rest length is negative or NaN has no boom, and no mesh is asked for it, as for
/// one of zero.
#[test]
fn a_rig_with_no_rest_length_asks_no_mesh() {
    let asked = Asked::default();
    let collision = table(&[Told::free(2.5)], &asked);
    for rest in [-2.0, 0.0, f64::NAN] {
        let mut scene = Scene::new(WorldKind::Prediction, Tick(10), 1);
        let rig = CameraRig::new(Vec3::ZERO, scalar(rest));
        scene.world_mut().spawn(key(1), REGION, (at(1.0), rig, claim())).unwrap();
        scene.publish();
        let boom = BoomView { collision: &collision, orbit: LEVEL, radius: scalar(RADIUS) };
        let view = PresentView { focus: Some(key(1)), boom: Some(boom), ..view(1.0) };
        let camera = scene.frame(&view, &mut Ignored).unwrap().camera.unwrap();
        assert_eq!((camera.rest, camera.boom), (0.0, 0.0), "{rest}");
        // And of a pose a caller made.
        assert_eq!(collision.boom(&pose(rest as f32), LEVEL, scalar(RADIUS)), 0.0, "{rest}");
    }
    assert_eq!(meshes(&asked), [0_u32; 0]);
}

/// Every mesh is asked, whatever order the regions came in, and the least answer is the boom;
/// a released region's is not asked.
#[test]
fn the_nearest_of_the_meshes_is_the_boom() {
    let told = [Told::free(4.0), Told::free(1.5), Told::free(3.0)];
    for order in [[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]] {
        let asked = Asked::default();
        let mut table = BoomCollision::new();
        for region in order {
            let set = [collision(region, 1, told[region as usize - 1], &asked)];
            table.admit(RegionId(u64::from(region)), &set).unwrap();
        }
        assert_eq!(table.boom(&pose(REST), LEVEL, scalar(RADIUS)), 1.5, "{order:?}");
        let mut each = meshes(&asked);
        each.sort_unstable();
        assert_eq!(each, [1, 2, 3], "{order:?}");

        asked.lock().unwrap().clear();
        table.release(RegionId(2));
        assert_eq!(table.boom(&pose(REST), LEVEL, scalar(RADIUS)), 3.0, "{order:?}");
        assert!(!meshes(&asked).contains(&2), "{order:?}");
    }
}

/// With no mesh, or none in the way, the boom is the rest length bit for bit; and an answer
/// past it, which no backend gives, is no longer boom.
#[test]
fn with_nothing_in_the_way_the_boom_is_the_rest_length() {
    // No value of 32 bits a round trip through a shorter decimal would give.
    for rest in [6.0, 0.1, 13.700_001, f32::MIN_POSITIVE, 1.0e-42] {
        let nothing = BoomCollision::new().boom(&pose(rest), LEVEL, scalar(RADIUS));
        assert_eq!(nothing.to_bits(), rest.to_bits());
        let asked = Asked::default();
        let missed = table(&[Told::default()], &asked);
        let missed = missed.boom(&pose(rest), LEVEL, scalar(RADIUS));
        assert_eq!(missed.to_bits(), rest.to_bits());
        assert_eq!(asked.lock().unwrap().len(), 1, "a mesh out of reach is asked once");
    }
    let (past, _) = against(Told::free(9.0));
    assert_eq!(past, REST);
    let ray = Some((90.0, -Vec3::Z));
    let (past, _) = against(Told { ray, half: Some(80.0), ..Told::touching() });
    assert_eq!(past, REST);
}

/// An orbit or a rest length that is not finite and a radius that is not finite or not above
/// zero are casts the asset answers nothing to: no structure is asked, and the boom is the rest
/// length.
#[test]
fn an_orbit_a_rest_length_or_a_radius_with_no_cast_meets_nothing() {
    let asked = Asked::default();
    let table = table(&[Told::free(1.0)], &asked);
    for angle in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for orbit in [Orbit { yaw: angle, pitch: 0.0 }, Orbit { yaw: 0.0, pitch: angle }] {
            assert_eq!(table.boom(&pose(REST), orbit, scalar(RADIUS)), REST, "{orbit:?}");
        }
    }
    for radius in [0.0, -0.0, -0.25, f64::NAN, f64::INFINITY] {
        assert_eq!(table.boom(&pose(REST), LEVEL, scalar(radius)), REST, "{radius}");
    }
    let endless = table.boom(&pose(f32::INFINITY), LEVEL, scalar(RADIUS));
    assert_eq!(endless, f32::INFINITY);
    assert_eq!(meshes(&asked), [0_u32; 0]);
}

/// A sphere that starts touching is held by the line: into the surface there is no boom, and
/// along it or away from it the whole one. The ray starts where the sphere did and goes as far.
#[test]
fn a_mesh_the_sphere_touches_is_asked_by_a_ray() {
    // Into a face 0.2 m away, less than the radius.
    let into = Told { ray: Some((0.2, -Vec3::Z)), ..Told::touching() };
    let (boom, asked) = against(into);
    assert_eq!(boom.to_bits(), 0.0_f32.to_bits());
    let at = pose(REST).at;
    let Ask::Ray { ray, .. } = asked[1] else { panic!("the ray second: {asked:?}") };
    assert_eq!(ray, Ray::new(at, -LEVEL.forward(), scalar(6.0)));

    // Along or away from it the ray meets nothing.
    assert_eq!(against(Told::touching()).0, REST);

    // A face farther along the line: the radius short of it, measured along the line, which is
    // twice the radius where the face is met at a sine of a half. From either side.
    let slanted = Vec3::new(scalar(0.75_f64.sqrt()), Scalar::ZERO, scalar(0.5));
    for (normal, boom) in [(-Vec3::Z, 2.75), (Vec3::Z, 2.75), (slanted, 2.5), (-slanted, 2.5)] {
        let told = Told { ray: Some((3.0, normal)), ..Told::touching() };
        assert_eq!(against(told).0, boom, "{normal:?}");
    }
}

/// A ray that grazes the triangle it meets has no distance to give: the quotient is infinite or
/// NaN, and the boom zero.
#[test]
fn a_grazing_ray_leaves_no_boom() {
    let nan = Vec3::splat(scalar(f64::NAN));
    let tiny = Vec3::new(Scalar::ONE, Scalar::ZERO, scalar(1e-300));
    for normal in [Vec3::X, Vec3::Y, tiny, Vec3::ZERO, nan] {
        let told = Told { ray: Some((3.0, normal)), ..Told::touching() };
        assert_eq!(against(told).0.to_bits(), 0.0_f32.to_bits(), "{normal:?}");
    }
}

/// The ray's answer is capped by a sphere of half the radius where that one starts free: where
/// it touches too, or meets nothing, the ray's answer stands.
#[test]
fn half_the_sphere_caps_the_line() {
    let touching = Told::touching();
    for (ray, line) in [(None, 6.0), (Some((3.0, -Vec3::Z)), 2.75)] {
        for (half, boom) in [(Some(0.5), 0.5), (Some(5.9), 5.9), (Some(0.0), line), (None, line)] {
            let boom = f32::min(boom, line);
            let (got, asked) = against(Told { ray, half, ..touching });
            assert_eq!(got, boom, "ray {ray:?}, half {half:?}");
            let [Ask::Sphere { .. }, Ask::Ray { .. }, last] = asked[..] else {
                panic!("a sphere, a ray and half a sphere: {asked:?}");
            };
            let (center, direction) = (pose(REST).at, -LEVEL.forward());
            let (radius, most) = (scalar(RADIUS / 2.0), scalar(6.0));
            assert_eq!(last, Ask::Sphere { mesh: 1, center, radius, direction, most });
        }
    }
}

/// One mesh touched and another in the way: the touched one's rule is its own, and the least of
/// the two is the boom.
#[test]
fn a_touched_mesh_does_not_hide_another() {
    let asked = Asked::default();
    let table = table(&[Told::touching(), Told::free(2.0)], &asked);
    assert_eq!(table.boom(&pose(REST), LEVEL, scalar(RADIUS)), 2.0);
}

/// An asset of another kind than a collision mesh.
struct Note;

impl Asset for Note {
    const KIND: AssetKind = AssetKind::from_name("test::note");
    const FORMAT_VERSION: u32 = 1;
}

/// `admit` keeps the handle its set has under the region's own collision ID, and nothing else;
/// each call replaces what the region had, whether it keeps one or not.
#[test]
fn a_region_s_entry_is_its_set_s_collision() {
    let region = RegionId(1);
    let id = collision_asset(region).id();
    let version = AssetVersion::from_bits(1).unwrap();
    let asked = Asked::default();
    let other = UntypedHandle::new(AssetId::from_name("test/note"), version, Note);
    let ours = |distance| collision(1, 1, Told::free(distance), &asked);
    let mut table = BoomCollision::new();
    let boom = |table: &BoomCollision| table.boom(&pose(REST), LEVEL, scalar(RADIUS));

    // Beside others, a neighbour's collision among them.
    let neighbour = collision(2, 1, Told::free(1.0), &asked);
    table.admit(region, &[other.clone(), neighbour.clone(), ours(3.0)]).unwrap();
    assert_eq!(boom(&table), 3.0);
    // A second admission replaces the first.
    table.admit(region, &[ours(4.0)]).unwrap();
    assert_eq!(boom(&table), 4.0);

    // A set that names none keeps none, the older one included.
    table.admit(region, &[other, neighbour]).unwrap();
    assert_eq!(boom(&table), REST);

    // Nor does a handle that cannot be read as one.
    let unread = [
        (UntypedHandle::from_index(id, version, CollisionMesh::KIND), ErrorKind::Unsupported),
        (UntypedHandle::new(id, version, Note), ErrorKind::InvalidData),
    ];
    for (handle, kind) in unread {
        table.admit(region, &[ours(3.0)]).unwrap();
        let failure = table.admit(region, &[handle]).expect_err("no mesh to keep");
        assert_eq!((failure.id, failure.kind), (id, kind));
        assert_eq!(boom(&table), REST, "{kind:?}");
    }

    // A release drops the region's alone, and one of a region with no entry drops nothing.
    table.admit(region, &[ours(3.0)]).unwrap();
    table.release(RegionId(2));
    assert_eq!(boom(&table), 3.0);
    table.release(region);
    table.release(region);
    assert_eq!(boom(&table), REST);
}

/// The boom has no state: whatever was asked before, an orbit has one answer, longer or
/// shorter than the last.
#[test]
fn a_boom_lengthens_as_it_shortens() {
    let asked = Asked::default();
    let mut table = table(&[Told::free(1.0)], &asked);
    let boom = |table: &BoomCollision| {
        table.boom(&pose(REST), Orbit { yaw: PI, pitch: 0.0 }, scalar(RADIUS))
    };
    assert_eq!(boom(&table), 1.0);
    table.release(RegionId(1));
    assert_eq!(boom(&table), REST);
    table.admit(RegionId(1), &[collision(1, 2, Told::free(1.0), &asked)]).unwrap();
    assert_eq!(boom(&table), 1.0);
}
