//! What runs against the GPU scene's facade: the sizes and numbers the scene's shaders and
//! the host agree on, and the plain data whose bodies are real. Nothing here reaches a
//! `todo!()`.

use lactose_asset_api::Asset;
use lactose_math::render::RenderPosition;
use lactose_renderer::{
    BoneTransform, ClusterRecord, CullCounts, DrawEntry, HeapLayout, InstancePlace, InstanceTurn,
    LevelRecord, Material, MaterialRecord, MemoryReport, Mesh, MeshLevel, MeshRecord, PartRecord,
    Pipeline, PipelineRange, Pool, PoolUse, Projection, SceneInstance, SceneStats, SkinVertex,
    StaticBlock, StaticInstance, TagEntry, Texture, TextureFormat, TextureUse, Vertex, ViewData,
    shader,
};
use lactose_rhi_api::{Extent, Format, IndexedIndirectArgs, PUSH_BYTES_MAX};

#[test]
fn the_cull_reads_one_line_of_sixty_four_bytes() {
    // Decision 5.7: everything the cull reads of an instance is one place line.
    assert_eq!(InstancePlace::BYTES, 64);
    assert_eq!(InstanceTurn::BYTES, 32);
    assert_eq!(SceneInstance::BASE_BYTES, 40);
    assert_eq!(TagEntry::BYTES, 16);
    assert_eq!(InstancePlace::LIVE.count_ones(), 1);
    assert_eq!(InstancePlace::NO_MESH, u32::MAX);
    assert_eq!(InstancePlace::NO_SKIN, u32::MAX);
}

#[test]
fn the_tables_are_the_sizes_the_readme_gives() {
    assert_eq!((MeshRecord::BYTES, LevelRecord::BYTES, PartRecord::BYTES), (16, 16, 16));
    assert_eq!(ClusterRecord::BYTES, 24);
    assert_eq!(DrawEntry::BYTES, 16);
    assert_eq!(MaterialRecord::BYTES, 72);
    assert_eq!(Vertex::BYTES, 32);
    assert_eq!(SkinVertex::BYTES, 8);
    assert_eq!(BoneTransform::BYTES, 48);
    assert_eq!(PipelineRange::BYTES, 8);
    assert_eq!(ViewData::BYTES, 208);
    assert_eq!(CullCounts::BYTES, 144);
    assert_eq!(CullCounts::ARGUMENT_BYTES, 336);
    assert_eq!(MeshRecord::SKINNED, 1);
}

#[test]
fn a_pipeline_is_its_four_axes() {
    assert_eq!(Pipeline::COUNT, 16);
    let axes =
        [Pipeline::ALPHA_TESTED, Pipeline::TWO_SIDED, Pipeline::SKINNED, Pipeline::VERTEX_DEFORMED];
    for (index, axis) in axes.iter().enumerate() {
        assert_eq!(axis.count_ones(), 1);
        assert!(axes[..index].iter().all(|other| other & axis == 0));
    }
    let skinned = Pipeline::new(Pipeline::SKINNED | Pipeline::TWO_SIDED).expect("two axes");
    assert_eq!(skinned.index(), 6);
    assert!(skinned.has(Pipeline::SKINNED) && skinned.has(Pipeline::TWO_SIDED));
    assert!(!skinned.has(Pipeline::ALPHA_TESTED));
    assert_eq!(Pipeline::new(0).map(Pipeline::index), Some(0));
    assert_eq!(Pipeline::new(15).map(Pipeline::index), Some(15));
    assert_eq!(Pipeline::new(16), None);
}

#[test]
fn a_compacted_index_names_an_entry_and_a_vertex() {
    assert_eq!(shader::CLUSTER_TRIANGLES, 64);
    assert_eq!(shader::CLUSTER_VERTICES, 128);
    assert_eq!(shader::INDEX_VERTEX_BITS, 7);
    assert_eq!(shader::ENTRIES_MAX, (1 << 25) - 1);

    let index = DrawEntry::index(5, 9);
    assert_eq!(index, 5 * 128 + 9);
    assert_eq!((DrawEntry::index_entry(index), DrawEntry::index_vertex(index)), (5, 9));
    // A local index a cook never wrote keeps its low seven bits and names no other entry.
    assert_eq!(DrawEntry::index_entry(DrawEntry::index(5, 200)), 5);
    assert_eq!(DrawEntry::index_vertex(DrawEntry::index(5, 200)), 200 - 128);
    // The last entry's last vertex is not the restart value, and needs the full range of a
    // 32-bit index (`fullDrawIndexUint32`).
    let last = DrawEntry::index(shader::ENTRIES_MAX - 1, shader::CLUSTER_VERTICES - 1);
    assert!(last < u32::MAX);
    assert!(last > (1 << 24) - 1);
}

#[test]
fn the_cull_dispatches_fit_the_least_group_count() {
    assert_eq!(shader::CULL_GROUP, 64);
    assert_eq!(shader::SKIN_GROUP, 64);
    assert_eq!(shader::COMPACT_ROW, 1024);
    assert!(shader::ENTRIES_MAX.div_ceil(shader::COMPACT_ROW) <= 65535);
}

#[test]
fn the_scene_push_blocks_are_addresses_and_words() {
    assert_eq!(shader::TAG_PUSH_BYTES, 2 * 8 + 2 * 4);
    assert_eq!(shader::VACATE_PUSH_BYTES, 8 + 2 * 4);
    assert_eq!(shader::RESET_PUSH_BYTES, 8);
    assert_eq!(shader::CULL_PUSH_BYTES, 6 * 8 + 4 * 4);
    assert_eq!(shader::FINISH_PUSH_BYTES, 3 * 8 + 2 * 4);
    assert_eq!(shader::COMPACT_PUSH_BYTES, 6 * 8 + 2 * 4);
    assert_eq!(shader::GEOMETRY_PUSH_BYTES, 7 * 8 + 2 * 4);
    assert_eq!(shader::SKIN_PUSH_BYTES, 4 * 8 + 6 * 4);
    for bytes in [
        shader::TAG_PUSH_BYTES,
        shader::VACATE_PUSH_BYTES,
        shader::RESET_PUSH_BYTES,
        shader::CULL_PUSH_BYTES,
        shader::FINISH_PUSH_BYTES,
        shader::COMPACT_PUSH_BYTES,
        shader::GEOMETRY_PUSH_BYTES,
        shader::SKIN_PUSH_BYTES,
    ] {
        // Every address sits at a multiple of eight, and the block fits every backend's.
        assert_eq!(bytes % 8, 0);
        assert!(bytes <= PUSH_BYTES_MAX);
    }
}

#[test]
fn a_pipelines_draw_follows_the_compactions_counts() {
    assert_eq!(IndexedIndirectArgs::BYTES, 20);
    let first = Pipeline::new(0).expect("no axis");
    let last = Pipeline::new(15).expect("every axis");
    assert_eq!(CullCounts::draw_offset(first), 16);
    assert_eq!(CullCounts::draw_offset(last), 16 + 15 * 20);
    assert_eq!(CullCounts::draw_offset(last) + IndexedIndirectArgs::BYTES, 336);
}

#[test]
fn a_texture_word_is_a_slot_and_a_sampler() {
    assert_eq!(MaterialRecord::SLOT_BITS, 24);
    let word = MaterialRecord::texture_word(0x00ab_cdef, 0x12);
    assert_eq!(word, 0x12ab_cdef);
    assert_eq!(TextureUse::ALL.map(TextureUse::index), [0, 1, 2, 3]);
    assert_eq!(TextureFormat::Rgba8Unorm.device(), Format::Rgba8Unorm);
    assert_eq!(TextureFormat::Rgba8Srgb.device(), Format::Rgba8Srgb);
    assert_eq!(Texture::SIDE_MAX, 4096);
    assert_eq!(Texture::MIPS_MAX, 13);
}

#[test]
fn the_heap_is_the_callers_then_the_graphs_then_the_textures() {
    let heap = HeapLayout { caller: 2, transients: 14 };
    assert_eq!(heap.transient_first(), 2);
    assert_eq!(heap.texture_first(), 16);
}

#[test]
fn the_four_kinds_are_distinct_and_at_their_first_format() {
    let kinds = [Mesh::KIND, Material::KIND, Texture::KIND, StaticBlock::KIND];
    for (index, kind) in kinds.iter().enumerate() {
        assert!(kinds[..index].iter().all(|other| other != kind));
    }
    assert_eq!(Mesh::FORMAT_VERSION, 1);
    assert_eq!(Material::FORMAT_VERSION, 1);
    assert_eq!(Texture::FORMAT_VERSION, 1);
    assert_eq!(StaticBlock::FORMAT_VERSION, 1);
    assert_eq!(Mesh::LEVELS_MAX, 8);
    assert_eq!(Mesh::BONES_MAX, 256);
}

#[test]
fn a_report_names_every_pool_once() {
    assert_eq!(Pool::ALL.len(), Pool::COUNT);
    for (index, pool) in Pool::ALL.iter().enumerate() {
        assert_eq!(*pool as usize, index);
    }
    let mut report = MemoryReport {
        pools: [PoolUse::default(); Pool::COUNT],
        compacted: [PoolUse::default(); Pipeline::COUNT],
        device_bytes: 0,
        upload_bytes: 0,
        readback_bytes: 0,
        image_bytes: 0,
    };
    report.pools[Pool::Vertices as usize].used = 7;
    assert_eq!(report.pool(Pool::Vertices).used, 7);
    assert_eq!(report.pool(Pool::Clusters), PoolUse::default());
    assert_eq!(SceneStats::default().admitted, 0);
}

#[test]
fn the_identity_bone_moves_nothing_and_the_range_has_a_finite_square() {
    let rows = BoneTransform::IDENTITY.rows;
    for (row, coefficients) in rows.iter().enumerate() {
        for (column, coefficient) in coefficients.iter().enumerate() {
            assert_eq!(*coefficient, if row == column { 1.0 } else { 0.0 });
        }
    }
    assert!((ViewData::RANGE_MAX * ViewData::RANGE_MAX).is_finite());
}

#[test]
fn the_cull_bounds_keep_every_product_finite() {
    // `README.md`, "The cull": the bounds `validate` holds, the least `fov_y` and the
    // farthest eye, at their worst, in the rule's 32-bit floats.
    assert_eq!(Mesh::RADIUS_MAX, 2.0_f32.powi(20));
    assert_eq!(StaticInstance::SCALE_MAX, 2.0_f32.powi(10));
    assert_eq!(MeshLevel::SWITCH_MAX, 16.0);
    let lod_scale = (1.0 / (1.0e-9_f64 / 2.0).tan()) as f32;
    assert!(lod_scale < 2.0_f32.powi(31));
    let s = Mesh::RADIUS_MAX * StaticInstance::SCALE_MAX * lod_scale;
    assert!((s * s).is_finite() && s * s <= 2.0_f32.powi(122));
    // Two positions 2^32 cells of 64 metres apart, the eye 2^38 metres from its cell: the
    // largest `d2`, whatever the range, so a device that runs step 5 before step 3 meets
    // no infinity either.
    let t = 2.0_f32.powi(39);
    let d2 = t * t + t * t + t * t;
    assert!(d2.is_finite() && d2 < 2.0_f32.powi(80));
    // At the pinned switch of 16, which is a check of units: finiteness alone would
    // allow a switch of about 2^23.
    let switch = MeshLevel::SWITCH_MAX;
    assert!(switch * switch * d2 < 2.0_f32.powi(88));
}

#[test]
fn the_reference_culls_at_the_frames_fraction_and_passes_over_a_line_without_live() {
    // In front of the eye, along -z: 10 m out at the earlier tick and 1,000 m at the later,
    // with a range of 100 m. `z` metres from the origin, as cells of 64.
    let at = |z: f32| {
        let cell = (z / 64.0).round();
        RenderPosition { cell: [0, 0, cell as i32], offset: [0.0, 1.7, z - cell * 64.0] }
    };
    let pivot = RenderPosition { cell: [0; 3], offset: [0.0, 1.7, 0.0] };
    let projection = Projection { fov_y: core::f32::consts::FRAC_PI_3, near: 0.1, far: 4000.0 };
    let extent = Extent { width: 2560, height: 1440 };
    let view = ViewData::orbit(pivot, 0.0, 0.0, 0.0, projection, extent, 100.0);
    let place = InstancePlace {
        previous: at(-10.0),
        current: at(-1000.0),
        scale: 1.0,
        mesh: 0,
        flags: InstancePlace::LIVE,
        skin: InstancePlace::NO_SKIN,
    };
    let switches = [0.0];
    assert_eq!(view.cull(&place, 0.0, 1.0, &switches), Some(0), "at the earlier position");
    assert_eq!(view.cull(&place, 0.05, 1.0, &switches), Some(0), "59.5 m out, within range");
    assert_eq!(view.cull(&place, 0.5, 1.0, &switches), None, "505 m out, past the range");
    assert_eq!(view.cull(&place, 1.0, 1.0, &switches), None, "at the later position");
    let unlive = InstancePlace { flags: 0, current: at(-10.0), ..place };
    assert_eq!(view.cull(&unlive, 0.0, 1.0, &switches), None, "a line without LIVE");
}
