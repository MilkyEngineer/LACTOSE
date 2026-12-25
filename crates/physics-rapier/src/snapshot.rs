//! The snapshot bytes (`README.md`, "The snapshot bytes"): a four-byte tag, then the
//! postcard encoding of the bookkeeping and every serialised part of Rapier's world, with
//! the collider set's shapes carried as `Shape` values and a bound collision's as its
//! `MeshVersion`.
//!
//! Rapier's `ColliderSet` keeps its fields private, so the shapes are swapped through an
//! image of its serde layout: the set is encoded with Rapier's own derive, decoded as
//! [`SetImage`] (whose fields mirror the set's, in order, with the shape type a parameter),
//! and each `SharedShape` exchanged for the [`Slot`] that stands for it. Reading runs the
//! same exchange backwards and decodes the result with Rapier's derive. Postcard is not
//! self-describing, so the image is correct exactly when its field order and types match
//! the pinned Rapier's; the round-trip test of the collider set's bytes checks it.
//!
//! The copy a prediction slot holds ([`WorldCopy`]) is the same parts cloned, written
//! through the same encoder when its bytes are asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result};
use lactose_physics_api::{BackendCopy, MeshVersion, Shape};
use rapier3d_f64::dynamics::{
    CCDSolver, ImpulseJointSet, IntegrationParameters, IslandManager, MultibodyJointSet,
    RigidBodySet, SoftBodySet, SoftMeshRef,
};
use rapier3d_f64::geometry::{
    BroadPhaseBvh, Collider, ColliderChanges, ColliderFlags, ColliderHandle, ColliderMassProps,
    ColliderMaterial, ColliderParent, ColliderPosition, ColliderSet, ColliderType,
    ModifiedColliders, NarrowPhase, SharedShape,
};
use rapier3d_f64::math::Vector;
use rapier3d_f64::pipeline::{CollisionPipeline, PhysicsPipeline, PhysicsWorld};
use rayon::ThreadPool;
use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

use crate::backend::Rapier;
use crate::book::{Book, Key, Plain};
use crate::collision::{Bound, Collisions, Unbound};
use crate::convert::{collider_code, collider_key, key_code, shape_of, shared_shape};

/// The first bytes of every snapshot: the format and its version. The second version's
/// colliders say in their `user_data` whether they stand, and its unbound collisions name the
/// bodies that parted from them.
const TAG: &[u8; 4] = b"LPR2";

fn invalid(message: &'static str) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// What stands in a collider's shape slot: a primitive's value, as `Plain` writes it, or a
/// bound collision's version, as `MeshVersion::encode` writes it. Each is a byte string,
/// told apart on reading by its length.
enum Slot {
    Shape(Plain<Shape>),
    Mesh(MeshVersion),
}

const _: () = assert!(size_of::<Shape>() != MeshVersion::ENCODED_LEN);

impl Serialize for Slot {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Shape(shape) => shape.serialize(serializer),
            Self::Mesh(version) => serializer.serialize_bytes(&version.encode()),
        }
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bytes;
        impl Visitor<'_> for Bytes {
            type Value = Slot;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a shape's {} bytes or a mesh version's", size_of::<Shape>())
            }
            fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Slot, E> {
                if let Ok(version) = <[u8; MeshVersion::ENCODED_LEN]>::try_from(bytes) {
                    return MeshVersion::decode(version)
                        .map(Slot::Mesh)
                        .ok_or_else(|| E::custom("not the bytes of a mesh version"));
                }
                bytemuck::checked::try_pod_read_unaligned(bytes)
                    .map(|shape| Slot::Shape(Plain(shape)))
                    .map_err(|_| E::custom("not the bytes of a row value"))
            }
        }
        deserializer.deserialize_bytes(Bytes)
    }
}

/// Rapier's `Collider`, field for field, with the shape type a parameter.
#[derive(Serialize, Deserialize)]
struct ColliderImage<S> {
    coll_type: ColliderType,
    shape: S,
    mprops: ColliderMassProps,
    changes: ColliderChanges,
    parent: Option<ColliderParent>,
    pos: ColliderPosition,
    material: ColliderMaterial,
    flags: ColliderFlags,
    contact_skin: f64,
    contact_force_event_threshold: f64,
    deformable_mesh_ref: Option<SoftMeshRef>,
    user_data: u128,
}

/// Rapier's arena entry.
#[derive(Serialize, Deserialize)]
enum EntryImage<T> {
    Free { next_free: Option<u32> },
    Occupied { generation: u32, value: T },
}

/// Rapier's arena.
#[derive(Serialize, Deserialize)]
struct ArenaImage<T> {
    items: Vec<EntryImage<T>>,
    generation: u32,
    free_list_head: Option<u32>,
    len: usize,
}

/// Rapier's `ColliderSet`.
#[derive(Serialize, Deserialize)]
struct SetImage<S> {
    colliders: ArenaImage<ColliderImage<S>>,
    modified_colliders: ModifiedColliders,
    removed_colliders: Vec<ColliderHandle>,
}

impl<S> SetImage<S> {
    /// The image with each shape exchanged by `swap`, which is given the collider's handle
    /// and `user_data` with it, or the first error `swap` returns.
    fn map<T>(self, mut swap: impl FnMut((u32, u32), u128, S) -> Result<T>) -> Result<SetImage<T>> {
        let mut items = Vec::with_capacity(self.colliders.items.len());
        for (index, entry) in (0..).zip(self.colliders.items) {
            items.push(match entry {
                EntryImage::Free { next_free } => EntryImage::Free { next_free },
                EntryImage::Occupied { generation, value: c } => EntryImage::Occupied {
                    generation,
                    value: ColliderImage {
                        coll_type: c.coll_type,
                        shape: swap((index, generation), c.user_data, c.shape)?,
                        mprops: c.mprops,
                        changes: c.changes,
                        parent: c.parent,
                        pos: c.pos,
                        material: c.material,
                        flags: c.flags,
                        contact_skin: c.contact_skin,
                        contact_force_event_threshold: c.contact_force_event_threshold,
                        deformable_mesh_ref: c.deformable_mesh_ref,
                        user_data: c.user_data,
                    },
                },
            });
        }
        Ok(SetImage {
            colliders: ArenaImage {
                items,
                generation: self.colliders.generation,
                free_list_head: self.colliders.free_list_head,
                len: self.colliders.len,
            },
            modified_colliders: self.modified_colliders,
            removed_colliders: self.removed_colliders,
        })
    }

    /// The image of the collider at `handle`, if the arena holds it.
    fn collider_mut(&mut self, (index, generation): (u32, u32)) -> Option<&mut ColliderImage<S>> {
        match self.colliders.items.get_mut(usize::try_from(index).ok()?)? {
            EntryImage::Occupied { generation: held, value } if *held == generation => Some(value),
            _ => None,
        }
    }
}

/// What is written, by reference, in the order it is read.
#[derive(Serialize)]
struct WorldRef<'a> {
    book: &'a Book,
    gravity: Vector,
    integration_parameters: &'a IntegrationParameters,
    islands: &'a IslandManager,
    broad_phase: &'a BroadPhaseBvh,
    narrow_phase: &'a NarrowPhase,
    bodies: &'a RigidBodySet,
    colliders: SetImage<Slot>,
    impulse_joints: &'a ImpulseJointSet,
    multibody_joints: &'a MultibodyJointSet,
    soft_bodies: &'a SoftBodySet,
}

/// What is read.
#[derive(Deserialize)]
struct WorldOwned {
    book: Book,
    gravity: Vector,
    integration_parameters: IntegrationParameters,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: SetImage<Slot>,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
}

/// The collisions unbound since the last step, written after the world only when there
/// are any, as (collider index, generation, key, the bodies parted from it) in handle order.
type UnboundList = Vec<(u32, u32, Key, BTreeSet<Key>)>;

/// Rapier's encoding of `colliders`, decoded as the image, with each shape as built.
fn image_of(colliders: &ColliderSet) -> Result<SetImage<SharedShape>> {
    let bytes =
        postcard::to_allocvec(colliders).map_err(|_| invalid("the collider set did not encode"))?;
    postcard::from_bytes(&bytes)
        .map_err(|_| invalid("the collider set's image does not match the solver's layout"))
}

/// The collider set with each shape as its slot: a value, or the version of the collision
/// whose collider `meshes` names by handle. Fails on a shape this crate did not build,
/// which no call can put in the world.
fn shapes_out(
    colliders: &ColliderSet,
    meshes: &BTreeMap<(u32, u32), MeshVersion>,
) -> Result<SetImage<Slot>> {
    let image = if meshes.is_empty() { image_of(colliders)? } else { stand_in(colliders, meshes)? };
    image.map(|handle, _, shape| match meshes.get(&handle) {
        Some(&version) => Ok(Slot::Mesh(version)),
        None => shape_of(&shape)
            .map(|shape| Slot::Shape(Plain(shape)))
            .ok_or_else(|| invalid("a collider's shape is not one this backend builds")),
    })
}

/// The image of `colliders` with no triangle mesh encoded: Rapier's derive writes a shape
/// whole, so on a clone each bound collision's shape is swapped for a ball first, and what
/// the swap marked is unmarked in the image.
///
/// The backend changes a bound collision's collider at its insert alone, so the collider
/// is either as inserted, every change flag set and in the modified list, or as a step
/// left it, no flag set and not listed. The swap sets `SHAPE` and, on the second, the
/// listing flag and lists it last; the image is given back the state it had.
fn stand_in(
    colliders: &ColliderSet,
    meshes: &BTreeMap<(u32, u32), MeshVersion>,
) -> Result<SetImage<SharedShape>> {
    let mut swapped = colliders.clone();
    for &(index, generation) in meshes.keys() {
        let handle = ColliderHandle::from_raw_parts(index, generation);
        let collider = swapped
            .get_mut(handle)
            .ok_or_else(|| invalid("a bound collision's collider is not in the solver"))?;
        collider.set_shape(SharedShape::ball(0.0));
    }
    let mut image = image_of(&swapped)?;
    let swap_marks = ColliderChanges::SHAPE | ColliderChanges::IN_MODIFIED_SET;
    let mut listed = Vec::new();
    for &handle in meshes.keys() {
        let collider = image
            .collider_mut(handle)
            .ok_or_else(|| invalid("a bound collision's collider is not in the solver"))?;
        if collider.changes == swap_marks {
            collider.changes = ColliderChanges::empty();
            listed.push(ColliderHandle::from_raw_parts(handle.0, handle.1));
        } else if collider.changes != ColliderChanges::all() {
            return Err(invalid("a bound collision's collider was changed after its insert"));
        }
    }
    let modified = &image.modified_colliders;
    let kept = modified.len().checked_sub(listed.len());
    let Some(kept) = kept.filter(|&kept| modified[kept..] == listed[..]) else {
        return Err(invalid("a bound collision's collider was changed after its insert"));
    };
    // The list has no constructor but its decoder, whose encoding is the handles'.
    image.modified_colliders = postcard::from_bytes(
        &postcard::to_allocvec(&modified[..kept]).map_err(|_| invalid("a list did not encode"))?,
    )
    .map_err(|_| invalid("a list did not decode"))?;
    Ok(image)
}

/// The collider set from its image, each primitive built from its value by the
/// constructor `set_collider` uses and each collision's collider the one `live` has bound
/// under the collider's key at the slot's version, with the change flags the image
/// records, and the collisions so taken. Fails with `NotFound` for a collision `live` does
/// not hold so.
///
/// Rapier's decoder builds every shape it reads anew, so a collision's slot is decoded as
/// a ball, and the collider `live` holds, which shares the structure's `Arc`, is put in
/// its place afterwards. The stand-in is decoded marked as listed among the modified
/// colliders, so putting the collider in lists nothing: the list is the image's.
fn shapes_in(image: SetImage<Slot>, live: &Rapier) -> Result<(ColliderSet, Collisions)> {
    let mut taken = Collisions::default();
    let mut image = image.map(|(index, generation), code, slot| match slot {
        Slot::Shape(Plain(shape)) => {
            shape.validate().map_err(|_| invalid("a carried shape is not a valid Shape"))?;
            Ok(shared_shape(&shape))
        }
        Slot::Mesh(version) => {
            let key = collider_key(code).ok_or_else(|| invalid("a collision with no key"))?;
            let Some(bound) =
                live.collisions.bound.get(&Key(key)).filter(|bound| bound.version == version)
            else {
                return Err(Error::new(
                    ErrorKind::NotFound,
                    "the bytes name a collision this backend has not bound at that version",
                ));
            };
            let collider = ColliderHandle::from_raw_parts(index, generation);
            let mesh = Arc::clone(&bound.mesh);
            // Settled as the image records it, below.
            let bound = Bound { version, mesh, collider, settled: false };
            if taken.bound.insert(Key(key), bound).is_some() {
                return Err(invalid("the bytes name one collision twice"));
            }
            Ok(SharedShape::ball(0.0))
        }
    })?;
    let mut placed = Vec::with_capacity(taken.bound.len());
    for (key, bound) in &mut taken.bound {
        let stand_in = image
            .collider_mut(bound.collider.into_raw_parts())
            .ok_or_else(|| invalid("a collision's collider is not in the set"))?;
        bound.settled = match stand_in.changes {
            changes if changes == ColliderChanges::empty() => true,
            changes if changes == ColliderChanges::all() => false,
            _ => return Err(invalid("a bound collision's collider was changed after its insert")),
        };
        stand_in.changes |= ColliderChanges::IN_MODIFIED_SET;
        // `shapes_in`'s caller found the key bound in `live` at this version.
        let held = &live.collisions.bound[key];
        let collider = live
            .world
            .colliders
            .get(held.collider)
            .ok_or_else(|| invalid("a bound collision's collider is not in the solver"))?;
        placed.push((bound.collider, settled_as(collider, held.settled, bound.settled, live)));
    }
    let bytes =
        postcard::to_allocvec(&image).map_err(|_| invalid("the collider set did not encode"))?;
    let mut colliders: ColliderSet =
        postcard::from_bytes(&bytes).map_err(|_| invalid("not the bytes of a collider set"))?;
    for (handle, collider) in placed {
        let slot = colliders.get_mut(handle).ok_or_else(|| invalid("a collider was lost"))?;
        *slot = collider;
    }
    Ok((colliders, taken))
}

/// `collider`, a bound collision's in `live`, whose change flags are clear when `settled`
/// and all set otherwise, with its flags clear when `wanted` and all set otherwise. Every
/// field but the flags is the same for every world that binds the key at a version, and
/// the shape is the structure's own `Arc` in each. The flags are set by
/// `Collider::copy_from`, and only a step clears them, so a settled collider for a world
/// that has not stepped since the bind is one stepped alone in a world of its own, on the
/// solver pool.
fn settled_as(collider: &Collider, settled: bool, wanted: bool, live: &Rapier) -> Collider {
    let mut taken = collider.clone();
    match (settled, wanted) {
        (true, true) | (false, false) => {}
        (true, false) => taken.copy_from(collider),
        // This restore steps on the solver pool and waits for it, as a step does, so it
        // belongs where blocking is allowed; only a restore from bytes into a world that has
        // not stepped since a bind reaches it, as the provided `restore_copy` of a wrapper
        // that does not forward it makes. The `install` keeps rayon's global pool unstarted.
        (false, true) => {
            let mut alone = PhysicsWorld::new();
            alone.set_thread_pool(Some(Arc::clone(&live.pool)));
            let handle = alone.insert_collider(taken, None);
            live.pool.install(|| alone.step());
            taken = alone.colliders[handle].clone();
        }
    }
    taken
}

/// What the bytes are written from, by reference: the live world's parts or a copy's.
struct Parts<'a> {
    book: &'a Book,
    collisions: &'a Collisions,
    gravity: Vector,
    integration_parameters: &'a IntegrationParameters,
    islands: &'a IslandManager,
    broad_phase: &'a BroadPhaseBvh,
    narrow_phase: &'a NarrowPhase,
    bodies: &'a RigidBodySet,
    colliders: &'a ColliderSet,
    impulse_joints: &'a ImpulseJointSet,
    multibody_joints: &'a MultibodyJointSet,
    soft_bodies: &'a SoftBodySet,
}

impl<'a> Parts<'a> {
    fn of(book: &'a Book, collisions: &'a Collisions, world: &'a PhysicsWorld) -> Self {
        Self {
            book,
            collisions,
            gravity: world.gravity,
            integration_parameters: &world.integration_parameters,
            islands: &world.islands,
            broad_phase: &world.broad_phase,
            narrow_phase: &world.narrow_phase,
            bodies: &world.bodies,
            colliders: &world.colliders,
            impulse_joints: &world.impulse_joints,
            multibody_joints: &world.multibody_joints,
            soft_bodies: &world.soft_bodies,
        }
    }
}

pub(crate) fn write(backend: &Rapier, out: &mut Vec<u8>) -> Result<()> {
    encode(&Parts::of(&backend.book, &backend.collisions, &backend.world), out)
}

fn encode(parts: &Parts<'_>, out: &mut Vec<u8>) -> Result<()> {
    let image = WorldRef {
        book: parts.book,
        gravity: parts.gravity,
        integration_parameters: parts.integration_parameters,
        islands: parts.islands,
        broad_phase: parts.broad_phase,
        narrow_phase: parts.narrow_phase,
        bodies: parts.bodies,
        colliders: shapes_out(parts.colliders, &parts.collisions.by_collider())?,
        impulse_joints: parts.impulse_joints,
        multibody_joints: parts.multibody_joints,
        soft_bodies: parts.soft_bodies,
    };
    let unbound: UnboundList = parts
        .collisions
        .unbound
        .iter()
        .map(|(&(index, generation), unbound)| {
            (index, generation, Key(unbound.key), unbound.parted.clone())
        })
        .collect();
    let start = out.len();
    out.extend_from_slice(TAG);
    let written = postcard::serialize_with_flavor(&image, Append(out)).and_then(|()| {
        if unbound.is_empty() {
            Ok(())
        } else {
            postcard::serialize_with_flavor(&unbound, Append(out))
        }
    });
    if written.is_err() {
        out.truncate(start);
        return Err(invalid("the physics world did not encode"));
    }
    Ok(())
}

/// A postcard output that appends to the caller's vector, so the bytes are written once.
struct Append<'a>(&'a mut Vec<u8>);

impl postcard::ser_flavors::Flavor for Append<'_> {
    type Output = ();

    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        self.0.extend_from_slice(data);
        Ok(())
    }

    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        self.0.push(data);
        Ok(())
    }

    fn finalize(self) -> postcard::Result<()> {
        Ok(())
    }
}

/// The copy a prediction slot holds (`README.md`, "The copy"; D143): every set of the world
/// cloned whole, the bookkeeping, and the collisions, each collider's shape shared with the
/// world it was taken of, since a shape is never changed once built, and each bound
/// structure held by a clone of its `Arc`. The pipelines and the CCD solver are workspace,
/// as the bytes treat them, and are not copied.
///
/// A whole clone carries what the bytes skip: the narrow phase's pool of up to 2,048
/// retired contact pairs, which a restore from bytes empties and a restore from a copy
/// keeps, and each arena's freed slots at full size. So a copy weighs the world's history
/// as well as the world: in the first review's probe `slot_copy_review_history`, a world
/// that churned 2,026 pairs held 1.88 MB in 2,504 allocations against 138 kB of bytes,
/// taken in 189 µs and dropped in 111 µs where the write took 179 µs (one-minute load 10).
pub(crate) struct WorldCopy {
    book: Book,
    collisions: Collisions,
    gravity: Vector,
    integration_parameters: IntegrationParameters,
    islands: IslandManager,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
}

/// A copy of `backend`'s world, bookkeeping and collisions. Refuses, with the write's
/// error, a collider whose shape this backend did not build, which is what the write
/// refuses of the world's data, so that encoding the copy later cannot fail on it.
pub(crate) fn copy(backend: &Rapier) -> Result<WorldCopy> {
    // Every field named, so that a field a Rapier bump adds fails the build here rather
    // than being left out of the copy.
    let PhysicsWorld {
        gravity,
        integration_parameters,
        physics_pipeline: _,
        collision_pipeline: _,
        islands,
        broad_phase,
        narrow_phase,
        bodies,
        colliders,
        impulse_joints,
        multibody_joints,
        soft_bodies,
        ccd_solver: _,
    } = &backend.world;
    let meshes = backend.collisions.by_collider();
    let unbuilt = colliders.iter().any(|(handle, collider)| {
        !meshes.contains_key(&handle.into_raw_parts())
            && shape_of(collider.shared_shape()).is_none()
    });
    if unbuilt {
        return Err(invalid("a collider's shape is not one this backend builds"));
    }
    Ok(WorldCopy {
        book: backend.book.clone(),
        collisions: backend.collisions.clone(),
        gravity: *gravity,
        integration_parameters: *integration_parameters,
        islands: islands.clone(),
        broad_phase: broad_phase.clone(),
        narrow_phase: narrow_phase.clone(),
        bodies: bodies.clone(),
        colliders: colliders.clone(),
        impulse_joints: impulse_joints.clone(),
        multibody_joints: multibody_joints.clone(),
        soft_bodies: soft_bodies.clone(),
    })
}

impl WorldCopy {
    /// The world the copy holds, cloned, with a fresh physics pipeline, collision pipeline
    /// and CCD solver on `pool`, as [`read`] builds: the solver keeps caches keyed by the
    /// island manager's active-set epoch, which a restored world can repeat, so a restore
    /// that kept the live pipeline would step apart from one from the bytes.
    pub(crate) fn world(&self, pool: &Arc<ThreadPool>) -> PhysicsWorld {
        let mut world = PhysicsWorld {
            gravity: self.gravity,
            integration_parameters: self.integration_parameters,
            physics_pipeline: PhysicsPipeline::new(),
            collision_pipeline: CollisionPipeline::new(),
            islands: self.islands.clone(),
            broad_phase: self.broad_phase.clone(),
            narrow_phase: self.narrow_phase.clone(),
            bodies: self.bodies.clone(),
            colliders: self.colliders.clone(),
            impulse_joints: self.impulse_joints.clone(),
            multibody_joints: self.multibody_joints.clone(),
            soft_bodies: self.soft_bodies.clone(),
            ccd_solver: CCDSolver::new(),
        };
        world.set_thread_pool(Some(Arc::clone(pool)));
        world
    }

    /// The bookkeeping the copy holds.
    pub(crate) fn book(&self) -> &Book {
        &self.book
    }

    /// The collisions the copy holds.
    pub(crate) fn collisions(&self) -> &Collisions {
        &self.collisions
    }
}

impl BackendCopy for WorldCopy {
    fn encode(&self, out: &mut Vec<u8>) {
        let parts = Parts {
            book: &self.book,
            collisions: &self.collisions,
            gravity: self.gravity,
            integration_parameters: &self.integration_parameters,
            islands: &self.islands,
            broad_phase: &self.broad_phase,
            narrow_phase: &self.narrow_phase,
            bodies: &self.bodies,
            colliders: &self.colliders,
            impulse_joints: &self.impulse_joints,
            multibody_joints: &self.multibody_joints,
            soft_bodies: &self.soft_bodies,
        };
        // The shapes were checked when the copy was taken; what else the write refuses
        // (the encoder, the collider image's layout, a collision's collider changed after
        // its insert) is the build's, which the round-trip tests hold.
        if let Err(error) = encode(&parts, out) {
            panic!("a copy of the physics world did not encode: {error}");
        }
    }
}

/// The world, bookkeeping and collisions `bytes` hold, checked against each other, with a
/// fresh pipeline on `live`'s pool, each collision's collider taken from `live`. Fails with
/// `NotFound` when the bytes name a collision `live` does not hold under the same key and
/// version.
pub(crate) fn read(bytes: &[u8], live: &Rapier) -> Result<(PhysicsWorld, Book, Collisions)> {
    let body = bytes.strip_prefix(TAG).ok_or_else(|| invalid("not a physics snapshot"))?;
    let (image, rest): (WorldOwned, _) =
        postcard::take_from_bytes(body).map_err(|_| invalid("not the bytes of a physics world"))?;
    let unbound: UnboundList = if rest.is_empty() {
        Vec::new()
    } else {
        let after = || invalid("bytes after the physics world");
        let (unbound, rest): (UnboundList, _) =
            postcard::take_from_bytes(rest).map_err(|_| after())?;
        // Written only when there are any.
        if unbound.is_empty() || !rest.is_empty() {
            return Err(after());
        }
        unbound
    };
    let (colliders, mut collisions) = shapes_in(image.colliders, live)?;
    for (index, generation, Key(key), parted) in unbound {
        let unbound = Unbound { key, parted };
        let fresh = collisions.unbound.insert((index, generation), unbound).is_none();
        if !fresh || colliders.get(ColliderHandle::from_raw_parts(index, generation)).is_some() {
            return Err(invalid("an unbound collision's collider is still in the solver"));
        }
    }
    let mut world = PhysicsWorld {
        gravity: image.gravity,
        integration_parameters: image.integration_parameters,
        physics_pipeline: PhysicsPipeline::new(),
        collision_pipeline: CollisionPipeline::new(),
        islands: image.islands,
        broad_phase: image.broad_phase,
        narrow_phase: image.narrow_phase,
        bodies: image.bodies,
        colliders,
        impulse_joints: image.impulse_joints,
        multibody_joints: image.multibody_joints,
        soft_bodies: image.soft_bodies,
        ccd_solver: CCDSolver::new(),
    };
    world.set_thread_pool(Some(Arc::clone(&live.pool)));
    check(&world, &image.book, &collisions)?;
    Ok((world, image.book, collisions))
}

/// Whether the bookkeeping, the collisions and the world name each other: every handle the
/// bookkeeping and the collisions hold is in the world under its key, and the world holds
/// nothing else.
fn check(world: &PhysicsWorld, book: &Book, collisions: &Collisions) -> Result<()> {
    let mismatch = || invalid("the bookkeeping and the physics world disagree");
    let (mut bodies, mut colliders, mut joints) = (0, 0, 0);
    for (key, entry) in &book.bodies {
        if collisions.bound.contains_key(key) {
            return Err(mismatch());
        }
        let code = key_code(key.0);
        let Some(live) = entry.live else {
            if entry.transform.is_none() {
                return Err(mismatch());
            }
            continue;
        };
        let body = world.bodies.get(live.body).ok_or_else(mismatch)?;
        if body.user_data != code {
            return Err(mismatch());
        }
        bodies += 1;
        if let Some(handle) = live.collider {
            let collider = world.colliders.get(handle).ok_or_else(mismatch)?;
            let code = collider_code(key.0, live.held.unwrap_or(entry.wanted).stands());
            if collider.user_data != code || collider.parent() != Some(live.body) {
                return Err(mismatch());
            }
            colliders += 1;
        }
    }
    for (key, live) in &book.doomed_bodies {
        let body = world.bodies.get(live.body).ok_or_else(mismatch)?;
        if body.user_data != key_code(key.0) {
            return Err(mismatch());
        }
        bodies += 1;
        colliders += usize::from(live.collider.is_some());
    }
    for (key, bound) in &collisions.bound {
        let collider = world.colliders.get(bound.collider).ok_or_else(mismatch)?;
        if collider.user_data != collider_code(key.0, true) || collider.parent().is_some() {
            return Err(mismatch());
        }
        colliders += 1;
    }
    // A body that parted at an unbind is held, or removed since and waiting for the step.
    let known = |key: &Key| book.bodies.contains_key(key) || book.doomed_bodies.contains_key(key);
    if !collisions.unbound.values().all(|unbound| unbound.parted.iter().all(known)) {
        return Err(mismatch());
    }
    for (key, entry) in &book.joints {
        if !book.bodies.contains_key(&entry.body_a) || !book.bodies.contains_key(&entry.body_b) {
            return Err(mismatch());
        }
        if let Some(handle) = entry.handle {
            let joint = world.impulse_joints.get(handle).ok_or_else(mismatch)?;
            if joint.data.user_data != key_code(key.0) {
                return Err(mismatch());
            }
            joints += 1;
        }
    }
    for (key, &handle) in &book.doomed_joints {
        let joint = world.impulse_joints.get(handle).ok_or_else(mismatch)?;
        if joint.data.user_data != key_code(key.0) {
            return Err(mismatch());
        }
        joints += 1;
    }
    let dirty_known = book.dirty.iter().all(|key| book.bodies.contains_key(key));
    let counts = world.bodies.len() == bodies
        && world.colliders.len() == colliders
        && world.impulse_joints.len() == joints
        && world.multibody_joints.iter().next().is_none()
        && world.soft_bodies.is_empty();
    if dirty_known && counts { Ok(()) } else { Err(mismatch()) }
}

#[cfg(test)]
mod tests {
    use lactose_asset_api::AssetVersion;
    use lactose_core::{NetId, StableKey, Tick};
    use lactose_ecs::RegionId;
    use lactose_math::{Scalar, Vec3};
    use lactose_physics_api::{
        BodyDesc, BuiltMesh, Collider, MeshBuilder, MeshSource, MeshSurface, PhysicsBackend,
        RigidBody, StepInput, StepOutput, Transform, collision_asset, collision_key,
    };
    use rapier3d_f64::dynamics::MassProperties;
    use rapier3d_f64::geometry::TriMeshFlags;

    use crate::mesh::Structure;

    use super::*;

    fn key(n: u64) -> StableKey {
        StableKey::Net(NetId::cooked(n))
    }

    /// A backend holding one body of each shape and a fixed cuboid, stepped once, and a
    /// second body waiting for the next step.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test builds the solver pool that lactose-app builds in a shipped binary"
    )]
    fn stepped() -> Rapier {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let mut backend = Rapier::new(Arc::new(pool));
        let shapes = [
            Shape::sphere(Scalar::HALF),
            Shape::capsule(Scalar::from_f64(0.3), Scalar::from_f64(0.2)),
            Shape::cuboid(Vec3::new(Scalar::ONE, Scalar::HALF, Scalar::from_f64(0.25))),
        ];
        for (n, shape) in (1..).zip(shapes) {
            let at = Transform::at(Vec3::new(Scalar::from_u64(n * 3), Scalar::ONE, Scalar::ZERO));
            let collider = Collider::new(shape);
            let desc = BodyDesc {
                body: Some(RigidBody::dynamic()),
                collider: Some(&collider),
                transform: &at,
                velocity: None,
                frozen: false,
            };
            backend.create_body(key(n), &desc).unwrap();
        }
        let ground = Collider::new(Shape::cuboid(Vec3::new(
            Scalar::from_i32(20),
            Scalar::ONE,
            Scalar::from_i32(20),
        )));
        let at = Transform::at(Vec3::new(Scalar::ZERO, -Scalar::ONE, Scalar::ZERO));
        let desc = BodyDesc {
            body: None,
            collider: Some(&ground),
            transform: &at,
            velocity: None,
            frozen: false,
        };
        backend.create_body(key(10), &desc).unwrap();
        let input = StepInput {
            tick: Tick(1),
            dt: Scalar::from_f64(1.0 / 60.0),
            gravity: Vec3::new(Scalar::ZERO, Scalar::from_i32(-10), Scalar::ZERO),
            commands: &[],
        };
        backend.step(&input, &mut StepOutput::default());
        backend.remove_body(key(2));
        backend
    }

    #[test]
    fn the_collider_set_reads_back_byte_for_byte_with_its_shapes_from_their_values() {
        let backend = stepped();
        let mut bytes = Vec::new();
        backend.snapshot(&mut bytes).unwrap();
        let (world, book, _) = read(&bytes, &backend).unwrap();
        // Rapier's own encoding of the set (change flags, mass properties and shapes
        // included) is what it was: the image's layout is the set's, and each rebuilt shape
        // is the one the value was built into, with no flag, wake or mass update.
        let encode = |colliders: &ColliderSet| postcard::to_allocvec(colliders).unwrap();
        assert_eq!(encode(&world.colliders), encode(&backend.world.colliders));
        assert_eq!(
            postcard::to_allocvec(&book).unwrap(),
            postcard::to_allocvec(&backend.book).unwrap()
        );
    }

    #[test]
    fn a_copy_shares_its_shapes_and_encodes_the_bytes_of_its_world() {
        let backend = stepped();
        let taken = copy(&backend).unwrap();
        for ((_, held), (_, live)) in taken.colliders.iter().zip(backend.world.colliders.iter()) {
            assert!(Arc::ptr_eq(&held.shared_shape().0, &live.shared_shape().0));
        }
        let (mut encoded, mut written) = (Vec::new(), Vec::new());
        taken.encode(&mut encoded);
        backend.snapshot(&mut written).unwrap();
        assert_eq!(encoded, written);
    }

    #[test]
    fn a_shape_this_backend_did_not_build_is_refused_at_a_copy_as_at_a_write() {
        let mut backend = stepped();
        // No public call puts such a shape in the world: the crate-private set does.
        let (handle, _) = backend.world.colliders.iter().next().unwrap();
        let collider = backend.world.colliders.get_mut(handle).unwrap();
        collider.set_shape(SharedShape::cylinder(0.5, 0.25));
        let refused = backend.copy().err().unwrap();
        assert_eq!(refused.kind(), ErrorKind::InvalidData);
        let mut bytes = Vec::new();
        let written = backend.snapshot(&mut bytes).unwrap_err();
        assert_eq!(refused.to_string(), written.to_string(), "the write's refusal");
        assert!(bytes.is_empty());
    }

    #[test]
    fn bookkeeping_that_disagrees_with_the_world_is_refused() {
        let backend = stepped();
        let mut wrong = backend.book.clone();
        let entry = wrong.bodies.values_mut().next().unwrap();
        entry.live = None;
        entry.transform = None;
        let written = |book: &Book| {
            let world = &backend.world;
            let image = WorldRef {
                book,
                gravity: world.gravity,
                integration_parameters: &world.integration_parameters,
                islands: &world.islands,
                broad_phase: &world.broad_phase,
                narrow_phase: &world.narrow_phase,
                bodies: &world.bodies,
                colliders: shapes_out(&world.colliders, &BTreeMap::new()).unwrap(),
                impulse_joints: &world.impulse_joints,
                multibody_joints: &world.multibody_joints,
                soft_bodies: &world.soft_bodies,
            };
            let mut bytes = TAG.to_vec();
            bytes.extend(postcard::to_allocvec(&image).unwrap());
            bytes
        };
        assert!(read(&written(&backend.book), &backend).is_ok());
        let error = read(&written(&wrong), &backend).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        // A body the book does not name is refused too.
        let mut short = backend.book.clone();
        short.doomed_bodies.clear();
        assert!(read(&written(&short), &backend).is_err());
    }

    /// Bytes written before a collider said whether it stands (D203) are refused and change
    /// nothing: by their tag, and by the check alone where one is forged, since each body the
    /// solver moves lacks the bit.
    #[test]
    fn bytes_from_before_a_collider_said_whether_it_stands_are_refused() {
        let mut backend = stepped();
        let mut bytes = Vec::new();
        backend.snapshot(&mut bytes).unwrap();
        let mut earlier = bytes.clone();
        earlier[..4].copy_from_slice(b"LPR1");
        let error = backend.restore(&earlier).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);

        let mut without = Rapier::new(Arc::clone(&backend.pool));
        without.restore(&bytes).unwrap();
        let handle = without.book.bodies[&Key(key(1))].live.unwrap().collider.unwrap();
        without.world.colliders.get_mut(handle).unwrap().user_data = key_code(key(1));
        let mut forged = Vec::new();
        without.snapshot(&mut forged).unwrap();
        let error = backend.restore(&forged).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);

        let mut after = Vec::new();
        backend.snapshot(&mut after).unwrap();
        assert_eq!(after, bytes, "the world is as it was");
    }

    /// `stepped()` with a flat square of two triangles under the bodies bound as region
    /// one's collision, not yet stepped on, and the structure and key it is bound under.
    fn bound() -> (Rapier, Arc<dyn BuiltMesh>, StableKey) {
        let corner =
            |x: i32, z: i32| Vec3::new(Scalar::from_i32(x), Scalar::ZERO, Scalar::from_i32(z));
        let source = MeshSource {
            vertices: vec![corner(-8, -8), corner(8, -8), corner(-8, 8), corner(8, 8)],
            triangles: vec![[0, 3, 1], [0, 2, 3]],
            surface: MeshSurface::default(),
        };
        let mesh = crate::mesh::Builder.build(source).unwrap();
        let (backend, key) = bound_to(&mesh);
        (backend, mesh, key)
    }

    /// `stepped()` with `mesh` bound as region one's collision, and its key.
    fn bound_to(mesh: &Arc<dyn BuiltMesh>) -> (Rapier, StableKey) {
        let mut backend = stepped();
        let key = collision_key(RegionId(1));
        let version = MeshVersion {
            asset: collision_asset(RegionId(1)).id(),
            version: AssetVersion::from_bits(1).unwrap(),
        };
        backend.bind_collision(key, version, MeshSurface::default(), mesh).unwrap();
        (backend, key)
    }

    fn step(backend: &mut Rapier, tick: u32) {
        let input = StepInput {
            tick: Tick(tick),
            dt: Scalar::from_f64(1.0 / 60.0),
            gravity: Vec3::new(Scalar::ZERO, Scalar::from_i32(-10), Scalar::ZERO),
            commands: &[],
        };
        backend.step(&input, &mut StepOutput::default());
    }

    #[test]
    fn a_bound_mesh_has_no_mass_and_no_flag() {
        let (mut backend, _mesh, key) = bound();
        let handle = backend.collisions.bound[&Key(key)].collider;
        for tick in [None, Some(2), Some(3)] {
            if let Some(tick) = tick {
                step(&mut backend, tick);
            }
            // The mass stated, zero, so the solver computes none from the shape: read from
            // the collider's image, since every public reading of it is a computation.
            let mut image =
                shapes_out(&backend.world.colliders, &backend.collisions.by_collider()).unwrap();
            let collider = image.collider_mut(handle.into_raw_parts()).unwrap();
            let zero = ColliderMassProps::MassProperties(Box::<MassProperties>::default());
            assert!(collider.mprops == zero, "after {tick:?}");
            assert!(collider.parent.is_none(), "a collision is attached to no body");
            assert_eq!(collider.user_data, collider_code(key, true));
            // No flag, so nothing but the hierarchy was computed.
            let collider = &backend.world.colliders[handle];
            let mesh = collider.shape().as_trimesh().expect("a collision's shape is its mesh");
            assert_eq!(mesh.flags(), TriMeshFlags::empty());
            assert!(mesh.pseudo_normals().is_none());
            assert!(mesh.topology().is_none());
            assert!(mesh.connected_components().is_none());
        }
        // No body carries the collision's key, and the bookkeeping names none.
        assert!(!backend.book.bodies.contains_key(&Key(key)));
    }

    #[test]
    fn a_bound_mesh_is_the_structures_own_shape() {
        let (mut backend, mesh, key) = bound();
        let structure = Structure::of(&mesh).unwrap();
        let own = |colliders: &ColliderSet, handle: ColliderHandle| {
            Arc::ptr_eq(&colliders[handle].shared_shape().0, &structure.shape().0)
        };
        let handle = backend.collisions.bound[&Key(key)].collider;
        assert!(own(&backend.world.colliders, handle), "in the live world");
        step(&mut backend, 2);
        assert!(own(&backend.world.colliders, handle), "stepped");

        let taken = copy(&backend).unwrap();
        assert!(own(&taken.colliders, handle), "in a copy");
        let held = backend.copy().unwrap();
        step(&mut backend, 3);
        backend.unbind_collision(key);
        step(&mut backend, 4);
        assert!(backend.collisions.bound.is_empty());
        backend.restore_copy(&*held).unwrap();
        let handle = backend.collisions.bound[&Key(key)].collider;
        assert!(own(&backend.world.colliders, handle), "after restore_copy");

        let mut bytes = Vec::new();
        backend.snapshot(&mut bytes).unwrap();
        step(&mut backend, 3);
        backend.restore(&bytes).unwrap();
        let handle = backend.collisions.bound[&Key(key)].collider;
        assert!(own(&backend.world.colliders, handle), "after a byte restore");
        // The world's one clone of the structure is the bookkeeping's.
        assert!(Arc::ptr_eq(&backend.collisions.bound[&Key(key)].mesh, &mesh));
    }

    #[test]
    fn a_byte_restore_puts_the_structures_own_shape_where_the_bytes_name_it() {
        // Written before and after the first step on the mesh, restored into a world that
        // has and has not stepped since its bind: the collider is the replaced world's,
        // with the change flags of the world written, which steps as that world does.
        let snapshot = |backend: &Rapier| {
            let mut bytes = Vec::new();
            backend.snapshot(&mut bytes).unwrap();
            bytes
        };
        for written_settled in [false, true] {
            for live_settled in [false, true] {
                let case = format!("written settled {written_settled}, live {live_settled}");
                let (mut written, mesh, key) = bound();
                if written_settled {
                    step(&mut written, 2);
                }
                let bytes = snapshot(&written);
                let (mut live, _) = bound_to(&mesh);
                if live_settled {
                    step(&mut live, 2);
                    step(&mut live, 3);
                }
                live.restore(&bytes).unwrap();
                let handle = live.collisions.bound[&Key(key)].collider;
                let shape = &live.world.colliders[handle].shared_shape().0;
                assert!(Arc::ptr_eq(shape, &Structure::of(&mesh).unwrap().shape().0), "{case}");
                assert_eq!(live.collisions.bound[&Key(key)].settled, written_settled, "{case}");
                assert_eq!(snapshot(&live), bytes, "{case}: the restored world's bytes");
                for tick in 3..40 {
                    step(&mut written, tick);
                    step(&mut live, tick);
                    assert_eq!(snapshot(&live), snapshot(&written), "{case}, tick {tick}");
                }
            }
        }
    }
}
