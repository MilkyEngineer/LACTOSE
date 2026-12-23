//! The boom held to the static collision (architecture sections 5.3 and 13): the meshes a
//! render side holds, and how far a sphere travels back from the pivot before it meets one.

use std::collections::BTreeMap;

use lactose_asset_api::{AssetFailure, AssetHandle, UntypedHandle};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{CollisionMesh, Ray, collision_asset};

use crate::camera::{CameraPose, Orbit};

/// The static collision a boom is held to: the mesh of each region the render side holds.
///
/// It holds asset handles, each to one immutable version, and no function of it takes a world,
/// a resource or a `Physics`: a boom is asked while any world steps.
#[derive(Debug, Default)]
pub struct BoomCollision {
    meshes: BTreeMap<RegionId, AssetHandle<CollisionMesh>>,
}

impl BoomCollision {
    /// A table with no mesh, against which every boom is its rest length.
    #[must_use]
    pub const fn new() -> Self {
        Self { meshes: BTreeMap::new() }
    }

    /// Keeps `region`'s collision mesh from its pinned set `assets`: the handle whose ID is
    /// `collision_asset(region)`'s. `Ok` with no entry where the set names none. An entry the
    /// region had is replaced, or dropped where this call keeps none.
    ///
    /// # Errors
    ///
    /// That handle's downcast, with no entry kept: `ErrorKind::Unsupported` where it is
    /// index-only, `ErrorKind::InvalidData` where it is of another kind.
    pub fn admit(
        &mut self,
        region: RegionId,
        assets: &[UntypedHandle],
    ) -> Result<(), AssetFailure> {
        self.release(region);
        let id = collision_asset(region).id();
        if let Some(handle) = assets.iter().find(|handle| handle.id() == id) {
            self.meshes.insert(region, handle.clone().downcast()?);
        }
        Ok(())
    }

    /// Drops `region`'s entry. Nothing where it has none.
    pub fn release(&mut self, region: RegionId) {
        self.meshes.remove(&region);
    }

    /// The boom of `pose` at `orbit`: how far a sphere of `radius` travels from
    /// [`CameraPose::at`] back along the orbit before it meets a mesh of the table, from zero
    /// to [`CameraPose::rest`], and the rest length bit for bit where it meets none. Every
    /// mesh is asked and the least answer is the boom. `README.md`, "The boom", has the rule
    /// for a mesh the sphere touches where it starts, and where that rule steps.
    ///
    /// A function of its arguments and the table alone: the boom lengthens as it shortens, at
    /// once. A rest length that is not above zero asks no mesh and is a boom of zero. An orbit or
    /// a rest length that is not finite, and a radius that is not finite or not above zero, meet
    /// nothing.
    #[must_use]
    pub fn boom(&self, pose: &CameraPose, orbit: Orbit, radius: Scalar) -> f32 {
        // NaN is neither.
        let rest = if pose.rest > 0.0 { pose.rest } else { return 0.0 };
        let rest = Scalar::from_f32(rest);
        let back = -orbit.forward();
        let mut least = rest;
        for mesh in self.meshes.values() {
            let travelled = travel(mesh, pose.at, back, radius, rest);
            if travelled < least {
                least = travelled;
            }
        }
        // The rest length widened exactly and narrowing keeps order: never above it.
        least.to_f32()
    }
}

/// How far a sphere of `radius` at `at` travels along the unit vector `back` before it meets
/// `mesh`, zero or more; `rest` where it meets nothing within it.
fn travel(mesh: &CollisionMesh, at: Vec3, back: Vec3, radius: Scalar, rest: Scalar) -> Scalar {
    let Some(hit) = mesh.cast_sphere(at, radius, back, rest) else { return rest };
    if hit.distance > Scalar::ZERO {
        return hit.distance;
    }
    // The sphere starts touching, and the cast answers zero whichever way it moves: the line
    // says whether the mesh is in the way. The radius is measured across the triangle the ray
    // meets, along the line. A grazing normal takes that to infinity or NaN, and the answer
    // to zero.
    let line = match mesh.cast_ray(&Ray::new(at, back, rest)) {
        None => rest,
        Some(hit) => {
            let clear = hit.distance - radius / hit.normal.dot(back).abs();
            if clear > Scalar::ZERO { clear } else { Scalar::ZERO }
        }
    };
    // The line can slide along a surface it never meets: half the sphere keeps the eye off it,
    // where that half starts free.
    match mesh.cast_sphere(at, radius * Scalar::HALF, back, rest) {
        Some(half) if half.distance > Scalar::ZERO && half.distance < line => half.distance,
        _ => line,
    }
}

/// What the schedule holds the boom to.
#[derive(Clone, Copy, Debug)]
pub struct BoomView<'a> {
    /// The meshes the render side holds.
    pub collision: &'a BoomCollision,
    /// The orbit to cast back along, the newest input's.
    pub orbit: Orbit,
    /// The sphere's radius in metres.
    pub radius: Scalar,
}
