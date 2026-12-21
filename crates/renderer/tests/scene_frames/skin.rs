//! The skinning pre-pass on null (`README.md`, "Skinning"): `palette`'s refusals; each cause
//! of a palette dropped, counted; the output's ranges taken at an instance's first palette,
//! given back with the slot or the mesh, and tagged by the frame's one entry for the slot;
//! `unskinned`; one dispatch a palette skinned, split at `Capabilities::compute_groups`, and
//! none where nothing is skinned or the renderer has no stage; the palettes flushed on memory
//! that is not coherent; one plan; and the pre-pass after a recovery and a torn frame.
//!
//! Null runs no shader: the dispatches and their push blocks are read from the log, the
//! tags from the bytes the host wrote to the tag batch, and the palettes from the bytes it
//! wrote to the region's palette buffer. What the stage writes is the device tests'
//! (`tests/device/skin.rs`).

use lactose_renderer::{BoneTransform, TagEntry};
use lactose_rhi_api::Capabilities;

use super::*;

/// The pre-pass's stage, as null takes it.
fn skin_stage() -> &'static CookedShader {
    static STAGE: OnceLock<CookedShader> = OnceLock::new();
    STAGE.get_or_init(|| CookedShader {
        workgroup: Some([shader::SKIN_GROUP, 1, 1]),
        ..compute(shader::SKIN_PUSH_BYTES)
    })
}

/// `roomy`, with the pre-pass's stage and room for [`boned`]'s skins and its output.
fn skinning(scene: &mut SceneDesc<'_>) {
    roomy(scene);
    scene.skin_vertices = 256;
    scene.skinned_vertices = 256;
    if let Some(shaders) = &mut scene.shaders {
        shaders.skin = Some(skin_stage());
    }
}

/// `skinning`'s capacities, with no stage.
fn unstaged(scene: &mut SceneDesc<'_>) {
    skinning(scene);
    if let Some(shaders) = &mut scene.shaders {
        shaders.skin = None;
    }
}

/// Region 1's set: meshes of five vertices and a bone, `boned0` and `boned1`; one of five
/// vertices and two bones, `two0`; one with none, `flat0`; and one of 100 vertices and a
/// bone, `big0`.
fn boned() -> Vec<UntypedHandle> {
    let mut two = many("r1-mat", 1);
    two.clusters[0].vertices = 5;
    two.vertices = vec![two.vertices[0]; 5];
    two.bones = 2;
    two.skin = skin(5);
    two.parts[0].pipeline = Pipeline::new(Pipeline::SKINNED).expect("an axis");
    let sets = [wide("boned", 2, 5, true), wide("flat", 1, 5, false), wide("big", 1, 100, true)];
    r1(sets.into_iter().flatten().chain([handle("two0", 1, two)]))
}

/// A rig of `edit`'s capacities on `device`, region 1's [`boned`] set carried whole.
fn held(device: Arc<Logged>, ctx: &mut JobContext<'_>, edit: Edit) -> Rig {
    let mut rig = Rig::on(device, edit);
    ok(rig.renderer.admit(&arrival(1, &boned())));
    rig.carry(ctx, 16);
    rig
}

/// A palette of `bones` bones, each translating by `x` along x.
fn palette(bones: usize, x: f32) -> Vec<BoneTransform> {
    let mut bone = BoneTransform::IDENTITY;
    bone.rows[0][3] = x;
    vec![bone; bones]
}

/// Has the next frame give, after its rows and before its `prepare`, each of `palettes`:
/// instance `n`'s palette of `bones` bones.
fn give(rig: &mut Rig, palettes: &[(u64, usize)]) {
    let palettes = palettes.to_vec();
    rig.before_prepare = Some(Box::new(move |renderer: &mut Renderer| {
        for (at, (n, bones)) in palettes.into_iter().enumerate() {
            ok(renderer.palette(WorldKind::Server, key(n), &palette(bones, at as f32)));
        }
    }));
}

/// The `Debug` of the pre-pass's pipeline, as a logged line names it.
fn stage_of(device: &Logged) -> String {
    let mut made = device.computes().into_iter().filter_map(|line| {
        line.split_once(" cheddar::skin ").map(|(pipeline, _)| pipeline.to_owned())
    });
    let stage = made.next().expect("the pre-pass's pipeline");
    assert!(made.next().is_none(), "one pre-pass pipeline");
    stage
}

/// One dispatch of the pre-pass, as the log shows it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Dispatch {
    /// The buffers pushed at 0, 8, 16 and 24.
    buffers: [String; 4],
    /// The words pushed at 32: the vertex, skin and output firsts, the palette's first bone,
    /// the count and zero.
    words: [u32; 6],
    /// The groups in x.
    groups: u32,
}

impl Frame {
    /// The dispatches recorded with `stage` bound.
    fn skin_dispatches(&self, stage: &str) -> Vec<Dispatch> {
        let bind = format!("bind_compute_pipeline {stage}");
        let mut bound = false;
        let mut buffers: [String; 4] = Default::default();
        let mut words = [0; 6];
        let mut out = Vec::new();
        for line in &self.lines {
            if line.starts_with("bind_compute_pipeline ") {
                bound = *line == bind;
            } else if line.starts_with("begin_") || line == "end_pass" {
                bound = false;
            } else if !bound {
            } else if let Some(pushed) = line.strip_prefix("push_address ") {
                let (offset, rest) = pushed.split_once(' ').expect("an offset");
                let (buffer, at) = rest.rsplit_once(' ').expect("a buffer and an offset");
                assert_eq!(at, "0", "the pre-pass pushes each buffer's start");
                let offset: usize = offset.parse().expect("an offset");
                buffers[offset / 8] = buffer.to_owned();
            } else if let Some(pushed) = line.strip_prefix("push_bytes 32 ") {
                let pushed = bytes(pushed);
                assert_eq!(pushed.len(), 24, "the push block's words");
                words = std::array::from_fn(|at| word(&pushed, at));
            } else if let Some(groups) = line.strip_prefix("dispatch ") {
                let groups: Vec<u32> = groups
                    .trim_matches(['[', ']'])
                    .split(", ")
                    .map(|group| group.parse().expect("a group count"))
                    .collect();
                assert_eq!(groups[1..], [1, 1]);
                out.push(Dispatch { buffers: buffers.clone(), words, groups: groups[0] });
            }
        }
        out
    }

    /// The tags of the frame, `(slot, mesh, skin)` in dispatch order, as `read_tags` reads
    /// them.
    fn skin_tags(&self, device: &Logged) -> Vec<(u32, u32, u32)> {
        let mut out = Vec::new();
        for (buffer, offset, count) in self.tag_dispatches() {
            let written = device.written_to(&buffer);
            for entry in 0..u64::from(count) {
                let at = (offset + u64::from(TagEntry::BYTES) * entry) as usize;
                let bytes = &written[at..at + 16];
                out.push((word(bytes, 0), word(bytes, 1), word(bytes, 2)));
            }
        }
        out
    }
}

/// The skin words of `tags`, by slot.
fn skins_of(tags: &[(u32, u32, u32)]) -> Vec<(u32, u32)> {
    tags.iter().map(|&(slot, _, skin)| (slot, skin)).collect()
}

/// `Pool::SkinnedVertices`' used, peak and refused.
fn output(rig: &Rig) -> (u64, u64, u64) {
    let at = rig.renderer.memory().pool(Pool::SkinnedVertices);
    (at.used, at.peak, at.refused)
}

/// The scene's `palettes`, `palettes_dropped` and `unskinned`.
fn counts(rig: &Rig) -> (u64, u64, u32) {
    let stats = rig.renderer.scene_stats();
    (stats.palettes, stats.palettes_dropped, stats.unskinned)
}

const NO_SKIN: u32 = InstancePlace::NO_SKIN;

/// `palette`'s refusals: no scene, no bone, more than `Mesh::BONES_MAX`, and the region's
/// palettes full, which writes nothing and counts a refusal; each is its kind.
#[test]
fn palette_s_refusals_are_their_kinds_and_a_full_region_writes_nothing() {
    run(|ctx| {
        let desc = RendererDesc { instances: D, rows: 64, regions: 2, shaders: None };
        let mut bare = ok(Renderer::new(crate::common::null(), &desc));
        let error = bare.palette(WorldKind::Server, key(1), &palette(1, 0.0)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Unsupported);

        let mut rig = held(Logged::new(), ctx, skinning);
        rig.dynamic(1, &[(1, "boned0")]);
        rig.before_prepare = Some(Box::new(|renderer: &mut Renderer| {
            let mut give = |bones: usize, x: f32| {
                renderer.palette(WorldKind::Server, key(1), &palette(bones, x))
            };
            let refused = |result: Result<()>| result.unwrap_err().kind();
            assert_eq!(refused(give(0, 0.0)), ErrorKind::InvalidData, "no bone");
            let past = Mesh::BONES_MAX as usize + 1;
            assert_eq!(refused(give(past, 0.0)), ErrorKind::InvalidData);
            ok(give(40, 0.0));
            assert_eq!(refused(give(25, 0.0)), ErrorKind::ResourceExhausted, "64 a region");
            ok(give(1, 7.0));
        }));
        let frame = ok(rig.frame(ctx));
        let bones = rig.renderer.memory().pool(Pool::PaletteBones);
        assert_eq!((bones.capacity, bones.used, bones.peak, bones.refused), (64, 41, 41, 1));
        let stage = stage_of(&rig.device);
        let [dispatch] = frame.skin_dispatches(&stage).try_into().expect("one dispatch");
        // The 41st bone, the last palette's: the one refused wrote nothing.
        assert_eq!(dispatch.words[3], 40);
        let written = rig.device.written_to(&dispatch.buffers[2]);
        let expected: Vec<u8> = palette(40, 0.0)
            .iter()
            .chain(&palette(1, 7.0))
            .flat_map(BoneTransform::to_bytes)
            .collect();
        assert_eq!(written[..expected.len()], expected[..]);
        assert!(written[expected.len()..].iter().all(|&byte| byte == 0));
        assert_eq!(counts(&rig), (1, 1, 0), "the first palette given again");
    });
}

/// Each cause of a palette dropped counts one, and skins nothing: no region open, no slot
/// held, a mesh not resident, a mesh with no bones, another bone count, a palette given
/// again, no room in the output, and a renderer with no stage.
#[test]
fn each_palette_dropped_counts_once_by_its_cause() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, |scene| {
            skinning(scene);
            scene.skinned_vertices = 8;
        });
        let stage = stage_of(&rig.device);
        let none = |rig: &mut Rig, ctx: &mut JobContext<'_>| {
            let frame = ok(rig.frame(ctx));
            assert_eq!(frame.skin_dispatches(&stage), [], "nothing skinned");
        };
        rig.dynamic(1, &[(1, "boned0"), (2, "absent"), (3, "flat0"), (4, "boned1")]);
        none(&mut rig, ctx);
        assert_eq!(counts(&rig), (0, 0, 2), "two held slots of a mesh with bones");

        // No region open: between two frames.
        ok(rig.renderer.palette(WorldKind::Server, key(1), &palette(1, 0.0)));
        assert_eq!(counts(&rig), (0, 1, 2));
        let causes: [(&str, u64, usize); 4] =
            [("no slot", 9, 1), ("not resident", 2, 1), ("no bones", 3, 1), ("two bones", 1, 2)];
        for (at, (cause, n, bones)) in (2..).zip(causes) {
            give(&mut rig, &[(n, bones)]);
            none(&mut rig, ctx);
            assert_eq!(counts(&rig), (0, at, 2), "{cause}");
        }

        give(&mut rig, &[(1, 1), (1, 1)]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_dispatches(&stage).len(), 1, "the second skinned");
        assert_eq!(counts(&rig), (1, 6, 1), "the first given again");

        // Eight vertices of output: instance 1 holds five.
        give(&mut rig, &[(4, 1)]);
        none(&mut rig, ctx);
        assert_eq!(counts(&rig), (1, 7, 1), "no room");
        assert_eq!(output(&rig), (5, 5, 1));

        let mut bare = held(Logged::new(), ctx, unstaged);
        assert!(bare.device.computes().iter().all(|line| !line.contains("cheddar::skin")));
        bare.dynamic(1, &[(1, "boned0")]);
        give(&mut bare, &[(1, 1)]);
        let frame = ok(bare.frame(ctx));
        // The pre-pass's push tail is at 32 in a compute pass; the triangle pass pushes there
        // too.
        let mut compute = false;
        let pushed = frame.lines.iter().any(|line| {
            match line.as_str() {
                "begin_compute_pass" => compute = true,
                "end_pass" => compute = false,
                _ => {}
            }
            compute && line.starts_with("push_bytes 32 ")
        });
        assert!(!pushed, "no pre-pass dispatch");
        assert_eq!(counts(&bare), (0, 1, 1), "no stage");
        assert_eq!(output(&bare), (0, 0, 0));
    });
}

/// An instance takes its range, lowest fit, at its first palette skinned, in the frame
/// whose one entry for its slot tags it; keeps it while it is given no palette and while it
/// is given more; and gives it back when its slot is freed or its mesh changes, the entry of
/// that frame writing `NO_SKIN` or the range the same frame's pre-pass writes.
#[test]
fn a_range_is_taken_at_the_first_palette_and_given_back_with_the_slot_or_the_mesh() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, skinning);
        let stage = stage_of(&rig.device);
        rig.dynamic(1, &[(1, "boned0"), (2, "boned1")]);
        let frame = ok(rig.frame(ctx));
        let tags = frame.skin_tags(&rig.device);
        assert_eq!(skins_of(&tags), [(0, NO_SKIN), (1, NO_SKIN)], "no palette yet");
        let meshes: Vec<u32> = tags.iter().map(|&(_, mesh, _)| mesh).collect();
        assert_eq!((counts(&rig), output(&rig)), ((0, 0, 2), (0, 0, 0)));

        // Both skinned: each a range of five, in the order given, and one entry a slot.
        give(&mut rig, &[(2, 1), (1, 1)]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_tags(&rig.device), [(1, meshes[1], 0), (0, meshes[0], 5)]);
        let dispatches = frame.skin_dispatches(&stage);
        let words: Vec<[u32; 6]> = dispatches.iter().map(|dispatch| dispatch.words).collect();
        let [one, two] = [&words[1], &words[0]].map(|words| [words[0], words[1]]);
        assert_eq!(words, [[two[0], two[1], 0, 0, 5, 0], [one[0], one[1], 5, 1, 5, 0]]);
        assert!(dispatches.iter().all(|dispatch| dispatch.groups == 1));
        assert_eq!((counts(&rig), output(&rig)), ((2, 0, 0), (10, 10, 0)));

        // Given none, then given again: no tag, and the same range.
        ok(rig.frame(ctx));
        give(&mut rig, &[(1, 1)]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_tags(&rig.device), []);
        assert_eq!(frame.skin_dispatches(&stage)[0].words[2], 5);

        // Instance 1 freed and instance 3 given its slot in one batch, which has no free
        // entry: the range is given back, and the new holder is unskinned, never drawn
        // with the vertices instance 1's palette left.
        rig.dynamic(2, &[(3, "boned0"), (2, "boned1")]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(skins_of(&frame.skin_tags(&rig.device)), [(0, NO_SKIN)]);
        assert_eq!((counts(&rig), output(&rig)), ((3, 0, 1), (5, 10, 0)));

        // Its first palette takes the range again, lowest fit, by the slot's one entry.
        give(&mut rig, &[(3, 1)]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(skins_of(&frame.skin_tags(&rig.device)), [(0, 5)]);
        assert_eq!((counts(&rig), output(&rig)), ((4, 0, 0), (10, 10, 0)));

        // Instance 2's mesh changes to another of the same vertex count, with no palette: the
        // one entry names the new mesh and `NO_SKIN`, and the range is given back, so no
        // line names a mesh beside the vertices another mesh's palette left.
        rig.dynamic(3, &[(3, "boned0"), (2, "boned0")]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_tags(&rig.device), [(1, meshes[0], NO_SKIN)]);
        assert_eq!((counts(&rig), output(&rig)), ((4, 0, 1), (5, 10, 0)));

        // Its mesh changes in the frame it is given a palette: the one entry names the new
        // mesh and a new range, of the new mesh's size.
        rig.dynamic(4, &[(3, "boned0"), (2, "boned1")]);
        give(&mut rig, &[(2, 1)]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_tags(&rig.device), [(1, meshes[1], 0)]);
        assert_eq!(output(&rig), (10, 10, 0));

        // To a mesh with no bones, then to one with bones and no palette: `NO_SKIN`, and the
        // range given back.
        rig.dynamic(5, &[(3, "boned0"), (2, "flat0")]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(skins_of(&frame.skin_tags(&rig.device)), [(1, NO_SKIN)]);
        assert_eq!((counts(&rig), output(&rig)), ((5, 0, 0), (5, 10, 0)));
        rig.dynamic(6, &[(3, "boned0"), (2, "boned1")]);
        let frame = ok(rig.frame(ctx));
        assert_eq!(frame.skin_tags(&rig.device), [(1, meshes[1], NO_SKIN)]);
        assert_eq!(counts(&rig), (5, 0, 1), "unskinned until its first palette");

        // Freed: every range given back.
        rig.dynamic(7, &[]);
        ok(rig.frame(ctx));
        assert_eq!((counts(&rig), output(&rig)), ((5, 0, 0), (0, 10, 0)));
    });
}

/// A palette skinned is one dispatch of `ceil(count / SKIN_GROUP)` groups; on a device that
/// reports one group a dispatch it is split at 64 vertices, every first moved by the
/// vertices before it.
#[test]
fn a_palette_is_one_dispatch_split_at_the_device_s_groups() {
    let one = Logged::reporting_groups([1, 1, 1]);
    for (device, groups) in
        [(Logged::new(), vec![(0, 100, 2)]), (one, vec![(0, 64, 1), (64, 36, 1)])]
    {
        run(move |ctx| {
            let mut rig = held(device, ctx, skinning);
            let stage = stage_of(&rig.device);
            rig.dynamic(1, &[(1, "boned0"), (2, "big0")]);
            give(&mut rig, &[(1, 1), (2, 1)]);
            let frame = ok(rig.frame(ctx));
            let dispatches = frame.skin_dispatches(&stage);
            let [first, rest @ ..] = &dispatches[..] else { panic!("dispatches") };
            assert_eq!((&first.words[2..], first.groups), (&[0, 0, 5, 0][..], 1));
            let base = rest[0].words;
            let split: Vec<(u32, u32, u32)> = rest
                .iter()
                .map(|dispatch| {
                    let moved = dispatch.words[0] - base[0];
                    assert_eq!(dispatch.words[1] - base[1], moved);
                    assert_eq!(dispatch.words[2] - base[2], moved);
                    assert_eq!((dispatch.words[3], dispatch.words[5]), (1, 0));
                    assert_eq!(dispatch.buffers, first.buffers);
                    (moved, dispatch.words[4], dispatch.groups)
                })
                .collect();
            assert_eq!(split, groups);
            assert_eq!(base[2], 5);
        });
    }
}

/// The pre-pass's buffers: the vertex pool, the skin pool, the open region's palettes and
/// the output. A frame held while the next is prepared reads its own region's palettes,
/// and each region's buffer holds the bones its frame was given.
#[test]
fn a_held_frame_reads_its_own_region_s_palettes() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, skinning);
        let stage = stage_of(&rig.device);
        rig.dynamic(1, &[(1, "boned0")]);
        ok(rig.frame(ctx));
        let gate = TimelinePoint { timeline: ok(rig.device.create_timeline(0)), value: 1 };
        let recorded = |rig: &Rig| Frame {
            tables: Vec::new(),
            lines: rig.device.take_submitted().concat(),
            fresh: false,
            heap: Vec::new(),
            tags: Vec::new(),
        };
        give(&mut rig, &[(1, 1)]);
        let (first, _, _) = ok(rig.submit(ctx, |_| {}, Some(gate)));
        let one = recorded(&rig);
        assert!(!ok(rig.device.wait_timeline(first, Duration::ZERO)), "the first frame is held");
        // Instance 9 holds no slot: instance 1's palette is the frame's second bone.
        give(&mut rig, &[(9, 1), (1, 1)]);
        let (second, _, _) = ok(rig.submit(ctx, |_| {}, None));
        let two = recorded(&rig);
        ok(rig.device.signal_timeline(gate));
        assert!(ok(rig.device.wait_timeline(second, PATIENCE)));

        let [one] = one.skin_dispatches(&stage).try_into().expect("one dispatch");
        let [two] = two.skin_dispatches(&stage).try_into().expect("one dispatch");
        let labels = one.buffers.clone().map(|buffer| rig.device.label(&buffer));
        let labels = labels.map(|label| label.expect("a buffer of the scene's"));
        let expected =
            ["cheddar::vertex-pool", "cheddar::skins", "cheddar::palettes", "cheddar::skinned"];
        assert_eq!(labels, expected.map(str::to_owned));
        assert_eq!((one.words[3], two.words[3]), (0, 1));
        assert_ne!(one.buffers[2], two.buffers[2], "two regions, two palette buffers");
        assert_eq!((&one.buffers[..2], &one.buffers[3]), (&two.buffers[..2], &two.buffers[3]));
        let bytes = |bones: &[f32]| -> Vec<u8> {
            bones.iter().flat_map(|&x| palette(1, x)[0].to_bytes()).collect()
        };
        assert_eq!(rig.device.written_to(&one.buffers[2])[..48], bytes(&[0.0])[..]);
        assert_eq!(rig.device.written_to(&two.buffers[2])[..96], bytes(&[0.0, 1.0])[..]);
    });
}

/// On a null whose host memory is not coherent, which refuses a submit that reads a range
/// written and not flushed, a frame that skins a palette is submitted.
#[test]
fn the_palettes_are_flushed_on_memory_that_is_not_coherent() {
    run(|ctx| {
        let device =
            Logged::of(Capabilities { coherent_host_memory: false, ..Capabilities::LEAST });
        let mut rig = held(device, ctx, skinning);
        rig.dynamic(1, &[(1, "boned0")]);
        give(&mut rig, &[(1, 1)]);
        ok(rig.frame(ctx));
        assert_eq!(counts(&rig).0, 1);
    });
}

/// The pre-pass is declared in every frame of a renderer with its stage, whatever was given:
/// one plan for frames with palettes and without.
#[test]
fn frames_with_palettes_and_without_compile_one_plan() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, skinning);
        rig.dynamic(1, &[(1, "boned0")]);
        ok(rig.frame(ctx));
        for given in [true, false, true, true, false] {
            if given {
                give(&mut rig, &[(1, 1)]);
            }
            assert!(!ok(rig.frame(ctx)).fresh);
        }
        assert_eq!(rig.plans, 1);
        assert_eq!(counts(&rig), (3, 0, 0));
    });
}

/// A renderer made again from its regions on a new device makes the pre-pass's stage again;
/// an instance with bones is unskinned there until its first palette, then skinned.
#[test]
fn a_renderer_made_again_skins_from_the_first_palette_given_again() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, skinning);
        rig.dynamic(1, &[(1, "boned0")]);
        give(&mut rig, &[(1, 1)]);
        ok(rig.frame(ctx));
        assert!(rig.device.control().lose(), "the device is gone");
        let held: Vec<RegionId> = rig.renderer.regions().map(|(region, _)| region).collect();
        assert_eq!(held, [RegionId(1)]);
        drop(rig);

        let mut again = Rig::new(skinning);
        ok(again.renderer.admit(&arrival(1, &boned())));
        again.carry(ctx, 16);
        let stage = stage_of(&again.device);
        again.dynamic(1, &[(1, "boned0")]);
        let frame = ok(again.frame(ctx));
        assert_eq!(skins_of(&frame.skin_tags(&again.device)), [(0, NO_SKIN)]);
        assert_eq!(counts(&again), (0, 0, 1));
        give(&mut again, &[(1, 1)]);
        let frame = ok(again.frame(ctx));
        assert_eq!(skins_of(&frame.skin_tags(&again.device)), [(0, 0)]);
        assert_eq!(frame.skin_dispatches(&stage).len(), 1);
        assert_eq!(counts(&again), (1, 0, 0));
    });
}

/// A torn frame's palettes are skinned nowhere and counted dropped, and every range goes
/// back with its slot; the next frame tags no range, and the instance is unskinned until
/// its next palette.
#[test]
fn a_torn_frame_gives_back_every_range_and_skins_nothing() {
    run(|ctx| {
        let mut rig = held(Logged::new(), ctx, skinning);
        let stage = stage_of(&rig.device);
        rig.dynamic(1, &[(1, "boned0"), (2, "boned1")]);
        give(&mut rig, &[(1, 1)]);
        ok(rig.frame(ctx));
        assert_eq!((counts(&rig), output(&rig)), ((1, 0, 1), (5, 5, 0)));

        rig.open();
        for n in [1, 2] {
            ok(rig.renderer.palette(WorldKind::Server, key(n), &palette(1, 0.0)));
        }
        ok(rig.renderer.prepare());
        rig.renderer.torn();
        assert_eq!((counts(&rig), output(&rig)), ((1, 2, 0), (0, 10, 0)));

        rig.dynamic(2, &[(1, "boned0"), (2, "boned1")]);
        let frame = ok(rig.frame(ctx));
        let tags = skins_of(&frame.skin_tags(&rig.device));
        assert_eq!(tags, [(0, NO_SKIN), (1, NO_SKIN)]);
        assert_eq!(frame.skin_dispatches(&stage), []);
        assert_eq!((counts(&rig), output(&rig)), ((1, 2, 2), (0, 10, 0)));
    });
}
