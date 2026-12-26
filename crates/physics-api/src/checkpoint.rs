//! The physics world as the bytes a journal checkpoint carries (`README.md`, "The
//! checkpoint's bytes"): what [`snapshot`](crate::snapshot) takes, in a form another
//! process restores into the solver it has just built.
//!
//! The backend's bytes stand in it as the backend writes them. The bookkeeping around them
//! is written field by field, every map and set in ascending key order, so that one state
//! has one encoding, and is read by a parser no bytes make panic or ask for more memory
//! than a small multiple of their length.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick,
};
use lactose_ecs::{LogEntry, RegionId, RegionMode, StructuralChange, World};
use lactose_math::{Canonical, Quat, Scalar, Vec3};

use crate::collision::{
    BoundCollision, BuiltMesh, CollisionRefusal, MeshSurface, MeshVersion, collision_asset,
    collision_key,
};
use crate::components::{BodyHandle, Joint, Transform, Velocity};
use crate::service::{Physics, RegionCollision, SyncState, pending, physics};
use crate::sync::{Changes, Due, due, insert};

/// The declared name of the physics snapshot among a journal checkpoint's services:
/// `lactose_sim::journal::service_key` of it is the key [`checkpoint`]'s bytes stand under.
pub const SNAPSHOT_NAME: &str = "physics::snapshot";

/// The first bytes: the format and its version.
const TAG: &[u8; 4] = b"LPC1";

/// The physics world of `world`'s [`Physics`] resource as bytes, between ticks: what
/// [`snapshot`](crate::snapshot) of it holds, with the backend's
/// [`identity`](crate::PhysicsBackend::identity), the gravity and the region collision
/// budget it steps under and the world's tick, for [`restore_checkpoint`] in a process that
/// has built the same world anew. One state has one encoding.
///
/// Fails with `NotFound` if the world holds no [`Physics`]; with `Unsupported` if it holds a
/// [`Joint`] row or the solver a joint, since a world with one does not restore to step
/// alike (`docs/verification.md`, "A world restored on the tick after a jointed body is
/// frozen"); with `Unsupported` if a region's table was changed after the physics sync that
/// bound its collision, since the version bound could not be found again; and as the
/// backend's [`snapshot`](crate::PhysicsBackend::snapshot) does.
pub fn checkpoint(world: &World) -> Result<Vec<u8>> {
    let physics = physics(world)?;
    let joints = !(physics.sync.joints.is_empty() && physics.sync.waiting_joints.is_empty());
    if joints || world.columns::<Joint>().any(|column| !column.keys().is_empty()) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "a world that holds a joint has no physics checkpoint: it would not step alike",
        ));
    }
    let sync = pending(world, physics);
    for bound in bound(&sync) {
        let budget = physics.config.region_collision_bytes;
        if due(world, bound.region, budget) != Due::Mesh(bound.mesh, bound.cooked_len) {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!(
                    "the table of region {} no longer reads the collision the solver holds",
                    bound.region.0
                ),
            ));
        }
    }
    let mut backend = Vec::new();
    physics.backend.snapshot(&mut backend)?;

    let mut out = Writer(Vec::with_capacity(backend.len() + 1024));
    out.0.extend_from_slice(TAG);
    out.bytes(physics.backend.identity().as_bytes())?;
    out.scalars(gravity(physics));
    out.u64(physics.config.region_collision_bytes);
    out.u32(world.tick().0);
    out.bytes(&backend)?;
    out.sync(&sync)?;
    Ok(out.0)
}

/// Restores [`checkpoint`]'s bytes into the [`Physics`] of `world`, which holds the rows and
/// the tables of the checkpoint's regions at the checkpoint's tick and has run no step: the
/// next step's sync makes the backend calls the recorded world's next sync made, and the
/// solver steps as the recorded one did. Binds each region's collision the bytes name from
/// the region's table, restores the backend's bytes, takes the bookkeeping, and writes the
/// [`BodyHandle`] rows again, which loaded rows do not carry.
///
/// A backend may step on its solver pool here and wait for it, as it does in a step, so the
/// caller stands where blocking is allowed.
///
/// That the build which wrote the bytes is this one is the caller's to hold, as a journal's
/// replay does by the build ID: the identity names the solver, its version and its patch, and
/// not the rest of the build ([`identity`](crate::PhysicsBackend::identity)).
///
/// Fails with `NotFound` if the world holds no [`Physics`] or a region's table does not read
/// the version of its collision the bytes name; with `InvalidData` for bytes [`checkpoint`]
/// did not write, for a backend of another identity, another gravity or budget, another tick,
/// and for a [`Physics`] that has stepped; and as the backend's
/// [`restore`](crate::PhysicsBackend::restore) does. On a failure the solver is empty, as it
/// was, and the world is unchanged.
pub fn restore_checkpoint(world: &mut World, bytes: &[u8]) -> Result<()> {
    let mut read = Reader { rest: bytes };
    if read.take(TAG.len())? != TAG {
        return Err(invalid("these are not the bytes of a physics checkpoint"));
    }
    let identity = read.bytes()?;
    let carried_gravity: [Scalar; 3] = read.scalars()?;
    let budget = read.u64()?;
    let tick = Tick(read.u32()?);
    let backend = read.bytes()?;
    let sync = read.sync()?;
    if !read.rest.is_empty() {
        return Err(invalid("bytes follow a physics checkpoint's last field"));
    }

    let physics = physics(world)?;
    let held = physics.backend.identity();
    if identity != held.as_bytes() {
        return Err(invalid(format!(
            "the physics checkpoint is of the backend `{}` and this world's is `{held}`",
            String::from_utf8_lossy(identity)
        )));
    }
    if carried_gravity != gravity(physics) || budget != physics.config.region_collision_bytes {
        return Err(invalid(
            "the physics checkpoint was taken under another gravity or region collision budget",
        ));
    }
    if tick != world.tick() {
        return Err(invalid(format!(
            "the world is at tick {} and the physics checkpoint at tick {}",
            world.tick().0,
            tick.0
        )));
    }
    if physics.cursor.is_some() {
        return Err(invalid("a physics checkpoint restores into a solver that has not stepped"));
    }
    let meshes =
        bound(&sync).map(|bound| mesh(world, bound, budget)).collect::<Result<Vec<_>>>()?;

    let physics = world.service_mut::<Physics>().expect("the resource was read above");
    if let Err(error) = fill(physics, &meshes, backend) {
        // The setup bytes hold no collision, so what was bound above goes with them. A
        // backend that refuses its own is out of its contract, and says so itself.
        if let Err(error) = physics.backend.restore(&physics.fresh) {
            tracing::warn!(target: "physics", %error, "the backend refused its empty world");
        }
        return Err(error);
    }
    // A body whose row a despawn took after the last sync has none to write.
    for (&key, &handle) in &sync.bodies {
        if world.region_of(key).is_some() {
            insert(world, key, handle);
        }
    }
    // After the handle rows, which the next sync has no need to see.
    let (cursor, mark) = (world.structural_log().cursor(), world.mark());
    let physics = world.service_mut::<Physics>().expect("the resource was read above");
    physics.sync = sync;
    physics.cursor = Some(cursor);
    physics.mark = Some(mark);
    Ok(())
}

/// What binding a collision again takes: everything of
/// [`bind_collision`](crate::PhysicsBackend::bind_collision)'s call.
type Mesh = (StableKey, MeshVersion, MeshSurface, Arc<dyn BuiltMesh>);

/// The structure `bound` names, from its region's table.
fn mesh(world: &World, bound: BoundCollision, budget: u64) -> Result<Mesh> {
    let table = world.region_assets(bound.region);
    match table.and_then(|table| table.get(collision_asset(bound.region)).ok()) {
        Some(mesh)
            if due(world, bound.region, budget) == Due::Mesh(bound.mesh, bound.cooked_len) =>
        {
            Ok((bound.key, bound.mesh, mesh.surface(), Arc::clone(mesh.built())))
        }
        _ => Err(Error::new(
            ErrorKind::NotFound,
            format!(
                "the table of region {} does not read the collision the physics checkpoint names",
                bound.region.0
            ),
        )),
    }
}

/// Binds `meshes` in the empty solver, since the bytes name each and hold none, and restores
/// `backend`, the backend's bytes.
fn fill(physics: &mut Physics, meshes: &[Mesh], backend: &[u8]) -> Result<()> {
    for (key, version, surface, built) in meshes {
        physics.backend.bind_collision(*key, *version, *surface, built)?;
    }
    physics.backend.restore(backend)
}

fn bound(sync: &SyncState) -> impl Iterator<Item = BoundCollision> {
    sync.collisions.values().filter_map(|collision| match collision {
        RegionCollision::Bound(bound) => Some(*bound),
        RegionCollision::Refused(..) => None,
    })
}

fn gravity(physics: &Physics) -> [Scalar; 3] {
    let Vec3 { x, y, z } = physics.config.gravity;
    [x, y, z]
}

fn invalid(message: impl Into<std::borrow::Cow<'static, str>>) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// The bits of a body's flags.
const FROZEN: u8 = 1;
const UNBOUND: u8 = 1 << 1;

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn count(&mut self, count: usize) -> Result<()> {
        let count = u32::try_from(count)
            .map_err(|_| invalid("a physics checkpoint's part is over four gigabytes"))?;
        self.u32(count);
        Ok(())
    }

    fn bytes(&mut self, bytes: &[u8]) -> Result<()> {
        self.count(bytes.len())?;
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn scalars<const N: usize>(&mut self, values: [Scalar; N]) {
        for value in values {
            self.0.extend_from_slice(&value.to_canonical_bytes());
        }
    }

    fn key(&mut self, key: StableKey) -> Result<()> {
        match key {
            StableKey::Net(id) => {
                self.u8(0);
                self.u64(id.to_bits());
            }
            StableKey::Predicted(PredictionKey { player, input_tick, ordinal }) => {
                self.u8(1);
                self.u32(player.0);
                self.u32(input_tick.0);
                self.u32(ordinal);
            }
            // No row and no log entry has one: a spawn resolves it at its sync point.
            StableKey::Placeholder(_) => {
                return Err(invalid("a placeholder key in the physics bookkeeping"));
            }
        }
        Ok(())
    }

    fn sync(&mut self, sync: &SyncState) -> Result<()> {
        // Every field named, so that a new one fails the build here. The joints are refused
        // before this is reached.
        let SyncState {
            bodies,
            frozen,
            aliases,
            unbound,
            joints: _,
            waiting_joints: _,
            modes,
            written,
            pending_log,
            pending_keys,
            diff_all,
            collisions,
            refusals,
        } = sync;
        self.count(bodies.len())?;
        for (&key, handle) in bodies {
            self.key(key)?;
            self.u32(handle.index());
            self.u32(handle.generation());
            let flag = |set: &BTreeSet<StableKey>, bit| if set.contains(&key) { bit } else { 0 };
            self.u8(flag(frozen, FROZEN) | flag(unbound, UNBOUND));
        }
        self.count(aliases.len())?;
        for (net, &key) in aliases {
            self.u64(net.to_bits());
            self.key(key)?;
        }
        self.count(modes.len())?;
        for (region, &mode) in modes {
            self.u64(region.0);
            self.u8(match mode {
                RegionMode::Simulated => 0,
                RegionMode::Frozen => 1,
                RegionMode::Replicated => 2,
            });
        }
        self.count(written.len())?;
        for &(key, Transform { translation: at, rotation: r }, velocity) in written {
            self.key(key)?;
            self.scalars([at.x, at.y, at.z, r.x, r.y, r.z, r.w]);
            let Velocity { linear, angular } = velocity;
            self.scalars([linear.x, linear.y, linear.z, angular.x, angular.y, angular.z]);
        }
        self.u8(u8::from(*diff_all));
        self.count(pending_log.len())?;
        for &LogEntry { tick, change } in pending_log {
            self.u32(tick.0);
            self.change(change)?;
        }
        self.count(pending_keys.len())?;
        for (&key, changes) in pending_keys {
            self.key(key)?;
            self.u8(changes.bits());
        }
        self.count(collisions.len())?;
        for (region, &collision) in collisions {
            self.u64(region.0);
            self.collision(collision);
        }
        self.u64(*refusals);
        Ok(())
    }

    fn change(&mut self, change: StructuralChange) -> Result<()> {
        match change {
            StructuralChange::Spawned { key, region } => {
                self.u8(0);
                self.key(key)?;
                self.u64(region.0);
            }
            StructuralChange::Despawned { key, region } => {
                self.u8(1);
                self.key(key)?;
                self.u64(region.0);
            }
            StructuralChange::Added { key, component } => {
                self.u8(2);
                self.key(key)?;
                self.u64(component.0);
            }
            StructuralChange::Removed { key, component } => {
                self.u8(3);
                self.key(key)?;
                self.u64(component.0);
            }
            StructuralChange::Moved { key, from, to } => {
                self.u8(4);
                self.key(key)?;
                self.u64(from.0);
                self.u64(to.0);
            }
        }
        Ok(())
    }

    fn collision(&mut self, collision: RegionCollision) {
        match collision {
            // The key is the region's, by `collision_key`.
            RegionCollision::Bound(BoundCollision { region: _, key: _, mesh, cooked_len }) => {
                self.u8(0);
                self.0.extend_from_slice(&mesh.encode());
                self.u64(cooked_len);
            }
            RegionCollision::Refused(CollisionRefusal::Unreadable(kind), _) => {
                self.u8(1);
                self.u8(kind.to_u8());
            }
            RegionCollision::Refused(CollisionRefusal::OverBudget { cooked_len, budget }, _) => {
                self.u8(2);
                self.u64(cooked_len);
                self.u64(budget);
            }
            RegionCollision::Refused(CollisionRefusal::Backend(kind), version) => {
                self.u8(3);
                self.u8(kind.to_u8());
                self.u8(u8::from(version.is_some()));
                if let Some(version) = version {
                    self.0.extend_from_slice(&version.encode());
                }
            }
        }
    }
}

struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let Some((taken, rest)) = self.rest.split_at_checked(len) else {
            return Err(invalid("a physics checkpoint ends inside a field"));
        };
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("take returned N bytes"))
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(u8::from_le_bytes(self.array()?))
    }

    fn bit(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(invalid(format!("a flag of {other} in a physics checkpoint"))),
        }
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// The number of items that follow, each of at least `least` bytes.
    fn count(&mut self, least: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        match count.checked_mul(least) {
            Some(len) if len <= self.rest.len() => Ok(count),
            _ => Err(invalid(format!("a count of {count} is more than the bytes that follow"))),
        }
    }

    fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.count(1)?;
        self.take(len)
    }

    fn scalars<const N: usize>(&mut self) -> Result<[Scalar; N]> {
        let mut values = [Scalar::ZERO; N];
        for value in &mut values {
            let bytes = self.array()?;
            *value = Scalar::from_canonical_bytes(bytes);
            if value.to_canonical_bytes() != bytes {
                return Err(invalid("a number whose bytes are not its canonical ones"));
            }
        }
        Ok(values)
    }

    fn net_id(&mut self) -> Result<NetId> {
        NetId::from_bits(self.u64()?).ok_or_else(|| invalid("a `NetId` of zero"))
    }

    fn key(&mut self) -> Result<StableKey> {
        match self.u8()? {
            0 => Ok(StableKey::Net(self.net_id()?)),
            1 => Ok(StableKey::Predicted(PredictionKey {
                player: PlayerId(self.u32()?),
                input_tick: Tick(self.u32()?),
                ordinal: self.u32()?,
            })),
            other => Err(invalid(format!("a key of kind {other} in a physics checkpoint"))),
        }
    }

    fn mesh_version(&mut self) -> Result<MeshVersion> {
        MeshVersion::decode(self.array()?).ok_or_else(|| invalid("a mesh version of zero"))
    }

    /// The least a key, and so every item that begins with one, takes.
    const KEY: usize = 9;

    fn sync(&mut self) -> Result<SyncState> {
        let mut sync = SyncState::default();
        for _ in 0..self.count(Self::KEY + 9)? {
            let key = self.key()?;
            let handle = BodyHandle::new(self.u32()?, self.u32()?);
            ascending(&mut sync.bodies, key, handle)?;
            let flags = self.u8()?;
            if flags & !(FROZEN | UNBOUND) != 0
                || flags & UNBOUND != 0 && !matches!(key, StableKey::Predicted(_))
            {
                return Err(invalid("a body's flags in a physics checkpoint"));
            }
            if flags & FROZEN != 0 {
                sync.frozen.insert(key);
            }
            if flags & UNBOUND != 0 {
                sync.unbound.insert(key);
            }
        }
        for _ in 0..self.count(8 + Self::KEY)? {
            let (net, key) = (self.net_id()?, self.key()?);
            ascending(&mut sync.aliases, net, key)?;
        }
        for _ in 0..self.count(9)? {
            let region = RegionId(self.u64()?);
            let mode = match self.u8()? {
                0 => RegionMode::Simulated,
                1 => RegionMode::Frozen,
                2 => RegionMode::Replicated,
                other => return Err(invalid(format!("a region mode of {other}"))),
            };
            ascending(&mut sync.modes, region, mode)?;
        }
        let written = self.count(Self::KEY + 13 * Scalar::BYTES)?;
        sync.written.reserve_exact(written);
        for _ in 0..written {
            let key = self.key()?;
            if sync.written.last().is_some_and(|&(last, ..)| last >= key) {
                return Err(out_of_order());
            }
            let [x, y, z, rx, ry, rz, rw] = self.scalars()?;
            let transform =
                Transform { translation: Vec3::new(x, y, z), rotation: Quat::new(rx, ry, rz, rw) };
            let [lx, ly, lz, ax, ay, az] = self.scalars()?;
            let velocity =
                Velocity { linear: Vec3::new(lx, ly, lz), angular: Vec3::new(ax, ay, az) };
            sync.written.push((key, transform, velocity));
        }
        sync.diff_all = self.bit()?;
        for _ in 0..self.count(4 + 1 + Self::KEY + 8)? {
            let tick = Tick(self.u32()?);
            let change = self.change()?;
            sync.pending_log.push(LogEntry { tick, change });
        }
        for _ in 0..self.count(Self::KEY + 1)? {
            let key = self.key()?;
            let changes = Changes::from_bits(self.u8()?)
                .ok_or_else(|| invalid("a changed row's columns in a physics checkpoint"))?;
            ascending(&mut sync.pending_keys, key, changes)?;
        }
        for _ in 0..self.count(8 + 2)? {
            let region = RegionId(self.u64()?);
            let collision = self.collision(region)?;
            ascending(&mut sync.collisions, region, collision)?;
        }
        sync.refusals = self.u64()?;
        Ok(sync)
    }

    fn change(&mut self) -> Result<StructuralChange> {
        let kind = self.u8()?;
        let key = self.key()?;
        Ok(match kind {
            0 => StructuralChange::Spawned { key, region: RegionId(self.u64()?) },
            1 => StructuralChange::Despawned { key, region: RegionId(self.u64()?) },
            2 => StructuralChange::Added { key, component: ComponentKey(self.u64()?) },
            3 => StructuralChange::Removed { key, component: ComponentKey(self.u64()?) },
            4 => StructuralChange::Moved {
                key,
                from: RegionId(self.u64()?),
                to: RegionId(self.u64()?),
            },
            other => return Err(invalid(format!("a structural change of kind {other}"))),
        })
    }

    fn error_kind(&mut self) -> Result<ErrorKind> {
        ErrorKind::from_u8(self.u8()?).ok_or_else(|| invalid("an error kind of no code"))
    }

    fn collision(&mut self, region: RegionId) -> Result<RegionCollision> {
        Ok(match self.u8()? {
            0 => RegionCollision::Bound(BoundCollision {
                region,
                key: collision_key(region),
                mesh: self.mesh_version()?,
                cooked_len: self.u64()?,
            }),
            1 => RegionCollision::Refused(CollisionRefusal::Unreadable(self.error_kind()?), None),
            2 => {
                let (cooked_len, budget) = (self.u64()?, self.u64()?);
                RegionCollision::Refused(CollisionRefusal::OverBudget { cooked_len, budget }, None)
            }
            3 => {
                let refusal = CollisionRefusal::Backend(self.error_kind()?);
                let version = if self.bit()? { Some(self.mesh_version()?) } else { None };
                RegionCollision::Refused(refusal, version)
            }
            other => return Err(invalid(format!("a region's collision of kind {other}"))),
        })
    }
}

fn out_of_order() -> Error {
    invalid("a physics checkpoint's keys are not in ascending order")
}

/// Inserts an entry read in its turn: each key is over the one before it.
fn ascending<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, value: V) -> Result<()> {
    if map.last_key_value().is_some_and(|(last, _)| *last >= key) {
        return Err(out_of_order());
    }
    map.insert(key, value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use lactose_asset_api::AssetVersion;

    use super::*;

    const REGION: RegionId = RegionId(2);

    fn cooked(n: u64) -> StableKey {
        StableKey::Net(NetId::from_bits(n).unwrap())
    }

    fn predicted(ordinal: u32) -> StableKey {
        let player = PlayerId(3);
        StableKey::Predicted(PredictionKey { player, input_tick: Tick(4), ordinal })
    }

    fn version() -> MeshVersion {
        MeshVersion {
            asset: collision_asset(REGION).id(),
            version: AssetVersion::from_bits(6).unwrap(),
        }
    }

    /// A bookkeeping with every record of the form in it, the numbers of a record unlike each
    /// other, so that two of them exchanged are other bytes. The form reads no rotation, so
    /// this one need not be of unit length.
    fn every_record() -> SyncState {
        let n = Scalar::from_i32;
        let transform = Transform {
            translation: Vec3::new(n(1), n(2), n(3)),
            rotation: Quat::new(n(4), n(5), n(6), n(7)),
        };
        let velocity = Velocity {
            linear: Vec3::new(n(8), n(9), n(10)),
            angular: Vec3::new(n(11), n(12), n(13)),
        };
        let refused = |refusal, version| RegionCollision::Refused(refusal, version);
        let bound = BoundCollision {
            region: REGION,
            key: collision_key(REGION),
            mesh: version(),
            cooked_len: 77,
        };
        SyncState {
            bodies: BTreeMap::from([
                (cooked(5), BodyHandle::new(8, 9)),
                (predicted(1), BodyHandle::new(10, 11)),
                (predicted(2), BodyHandle::new(12, 13)),
            ]),
            frozen: BTreeSet::from([cooked(5), predicted(2)]),
            aliases: BTreeMap::from([(NetId::from_bits(14).unwrap(), predicted(1))]),
            unbound: BTreeSet::from([predicted(2)]),
            joints: BTreeMap::new(),
            waiting_joints: BTreeSet::new(),
            modes: BTreeMap::from([
                (RegionId(1), RegionMode::Simulated),
                (RegionId(2), RegionMode::Frozen),
                (RegionId(3), RegionMode::Replicated),
            ]),
            written: vec![(cooked(5), transform, velocity)],
            pending_log: [
                StructuralChange::Spawned { key: cooked(20), region: RegionId(1) },
                StructuralChange::Despawned { key: cooked(5), region: RegionId(2) },
                StructuralChange::Added { key: cooked(20), component: ComponentKey(30) },
                StructuralChange::Removed { key: cooked(20), component: ComponentKey(31) },
                StructuralChange::Moved { key: predicted(1), from: RegionId(1), to: RegionId(2) },
            ]
            .map(|change| LogEntry { tick: Tick(40), change })
            .to_vec(),
            pending_keys: BTreeMap::from([(cooked(5), Changes::ALL)]),
            diff_all: true,
            collisions: BTreeMap::from([
                (RegionId(1), refused(CollisionRefusal::Unreadable(ErrorKind::Unsupported), None)),
                (REGION, RegionCollision::Bound(bound)),
                (
                    RegionId(3),
                    refused(CollisionRefusal::OverBudget { cooked_len: 5, budget: 4 }, None),
                ),
                (RegionId(4), refused(CollisionRefusal::Backend(ErrorKind::InvalidData), None)),
                (
                    RegionId(5),
                    refused(CollisionRefusal::Backend(ErrorKind::InvalidData), Some(version())),
                ),
            ]),
            refusals: 50,
        }
    }

    fn written(sync: &SyncState) -> Vec<u8> {
        let mut out = Writer(Vec::new());
        out.sync(sync).unwrap();
        out.0
    }

    fn parsed(bytes: &[u8]) -> Result<SyncState> {
        let mut read = Reader { rest: bytes };
        let sync = read.sync()?;
        if read.rest.is_empty() { Ok(sync) } else { Err(invalid("trailing")) }
    }

    /// The bytes of [`every_record`], written out by hand from `README.md`, "The
    /// checkpoint's bytes". Hexadecimal, a field a word.
    const BY_HAND: &str = "
        03000000
          00 0500000000000000 08000000 09000000 01
          01 03000000 04000000 01000000 0a000000 0b000000 00
          01 03000000 04000000 02000000 0c000000 0d000000 03
        01000000
          0e00000000000000 01 03000000 04000000 01000000
        03000000
          0100000000000000 00  0200000000000000 01  0300000000000000 02
        01000000
          00 0500000000000000
          000000000000f03f 0000000000000040 0000000000000840
          0000000000001040 0000000000001440 0000000000001840 0000000000001c40
          0000000000002040 0000000000002240 0000000000002440
          0000000000002640 0000000000002840 0000000000002a40
        01
        05000000
          28000000 00 00 1400000000000000 0100000000000000
          28000000 01 00 0500000000000000 0200000000000000
          28000000 02 00 1400000000000000 1e00000000000000
          28000000 03 00 1400000000000000 1f00000000000000
          28000000 04 01 03000000 04000000 01000000 0100000000000000 0200000000000000
        01000000
          00 0500000000000000 1f
        05000000
          0100000000000000 01 09
          0200000000000000 00 MESH 4d00000000000000
          0300000000000000 02 0500000000000000 0400000000000000
          0400000000000000 03 02 00
          0500000000000000 03 02 01 MESH
        3200000000000000";

    #[test]
    fn a_bookkeeping_with_every_record_has_these_bytes() {
        let mut expected = Vec::new();
        for word in BY_HAND.split_whitespace() {
            if word == "MESH" {
                expected.extend_from_slice(&version().asset.to_bits().to_le_bytes());
                expected.extend_from_slice(&6_u64.to_le_bytes());
                continue;
            }
            for at in (0..word.len()).step_by(2) {
                expected.push(u8::from_str_radix(&word[at..at + 2], 16).unwrap());
            }
        }
        let bytes = written(&every_record());
        assert_eq!(bytes, expected);
        assert_eq!(written(&parsed(&bytes).unwrap()), bytes);
    }

    /// Any one byte changed, to any value, and any cut: refused, or read as the state whose
    /// encoding the changed bytes are. So no two byte strings are one state.
    #[test]
    fn changed_bytes_are_refused_or_are_another_state() {
        let good = written(&every_record());
        let mut accepted = 0;
        for at in 0..good.len() {
            assert!(parsed(&good[..at]).is_err(), "cut at {at}");
            let mut bytes = good.clone();
            for value in 0..=u8::MAX {
                bytes[at] = value;
                if let Ok(sync) = parsed(&bytes) {
                    assert_eq!(written(&sync), bytes, "byte {at} as {value}");
                    accepted += 1;
                }
            }
        }
        assert!(accepted > good.len(), "most values of most fields are a state");
    }

    #[test]
    fn a_count_no_bytes_follow_is_refused_before_anything_is_asked_for() {
        let mut bytes = written(&SyncState::default());
        bytes[..4].fill(0xff);
        assert_eq!(parsed(&bytes).err().map(|error| error.kind()), Some(ErrorKind::InvalidData));
    }

    #[test]
    fn a_placeholder_key_does_not_encode() {
        let mut sync = SyncState::default();
        let placeholder = StableKey::Placeholder(1);
        sync.pending_keys.insert(placeholder, Changes::ALL);
        assert!(Writer(Vec::new()).sync(&sync).is_err());
    }
}
