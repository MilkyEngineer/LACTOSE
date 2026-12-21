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

// ---- Skinning's rule (`README.md`, "Skinning"), each case worked by hand ----

/// A vertex at `position` with the normal +z and a texture coordinate of its own.
fn vertex_at(position: [f32; 3]) -> Vertex {
    Vertex { position, normal: [0.0, 0.0, 1.0], uv: [0.25, 0.75] }
}

/// A bone that moves a point by `t` alone.
fn moved(t: [f32; 3]) -> BoneTransform {
    let mut bone = BoneTransform::IDENTITY;
    for (row, t) in bone.rows.iter_mut().zip(t) {
        row[3] = t;
    }
    bone
}

/// One influence, of bone `joint`, at full weight.
fn whole(joint: u8) -> SkinVertex {
    SkinVertex { joints: [joint, 0, 0, 0], weights: [255, 0, 0, 0] }
}

#[test]
fn a_bone_is_its_rows_each_coefficients_then_translation() {
    let bone = BoneTransform {
        rows: [[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0], [9.0, 10.0, 11.0, 12.0]],
    };
    #[rustfmt::skip]
    let golden: [u8; 48] = [
        0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x40, 0x40, 0x00, 0x00, 0x80, 0x40,
        0x00, 0x00, 0xa0, 0x40, 0x00, 0x00, 0xc0, 0x40, 0x00, 0x00, 0xe0, 0x40, 0x00, 0x00, 0x00, 0x41,
        0x00, 0x00, 0x10, 0x41, 0x00, 0x00, 0x20, 0x41, 0x00, 0x00, 0x30, 0x41, 0x00, 0x00, 0x40, 0x41,
    ];
    assert_eq!(bone.to_bytes(), golden);
    assert_eq!(golden.len(), BoneTransform::BYTES as usize);
}

#[test]
fn the_identity_palette_gives_the_vertex_back() {
    let vertex = Vertex { position: [1.5, -2.25, 3.0], normal: [0.0, -1.0, 0.0], uv: [0.5, 0.0] };
    let palette = [BoneTransform::IDENTITY; 3];
    for joint in 0..3 {
        assert_eq!(whole(joint).apply(&vertex, &palette), vertex);
    }
}

#[test]
fn a_bone_of_translation_alone_moves_the_position_and_not_the_normal() {
    let skinned = whole(0).apply(&vertex_at([1.0, 2.0, 3.0]), &[moved([0.5, -1.0, 2.0])]);
    assert_eq!(skinned.position, [1.5, 1.0, 5.0]);
    assert_eq!(skinned.normal, [0.0, 0.0, 1.0]);
}

#[test]
fn the_weights_are_over_255() {
    // 191/255 of the point at 1 and 64/255 of it moved to 2: 319/255, as the sum of two
    // 32-bit products rounds it. Over 256 it would be 1.24609375.
    let skin = SkinVertex { joints: [0, 1, 0, 0], weights: [191, 64, 0, 0] };
    let palette = [BoneTransform::IDENTITY, moved([1.0; 3])];
    let skinned = skin.apply(&vertex_at([1.0, 0.0, 0.0]), &palette);
    assert_eq!(skinned.position[0].to_bits(), 0x3fa0_2020);
}

#[test]
fn each_sum_runs_left_to_right() {
    // A row's products: 2^24 + 1 rounds to 2^24, so adding -2^24 then leaves zero, where
    // any other order leaves one.
    let row =
        BoneTransform { rows: [[1.0, 1.0, 1.0, 0.0], [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]] };
    let big = 2.0_f32.powi(24);
    assert_eq!(whole(0).apply(&vertex_at([big, 1.0, -big]), &[row]).position[0], 0.0);
    // The influences: 1/255 of one first, then 127/255 of 2^24 and of -2^24. The first
    // large term absorbs the small one, so the sum in order is zero; reversed it is 1/255.
    let palette = [moved([1.0, 0.0, 0.0]), moved([big, 0.0, 0.0]), moved([-big, 0.0, 0.0])];
    let skin = SkinVertex { joints: [0, 1, 2, 0], weights: [1, 127, 127, 0] };
    assert_eq!(skin.apply(&vertex_at([0.0; 3]), &palette).position[0], 0.0);
}

#[test]
fn the_normal_is_divided_by_its_length() {
    // +z goes to (3, 4, 0), of length 5: (0.6, 0.8, 0) as 32-bit quotients round them.
    let bone =
        BoneTransform { rows: [[0.0, 0.0, 3.0, 0.0], [0.0, 0.0, 4.0, 0.0], [0.0, 0.0, 0.0, 0.0]] };
    let skinned = whole(0).apply(&vertex_at([1.0, 2.0, 3.0]), &[bone]);
    assert_eq!(skinned.position, [9.0, 12.0, 0.0]);
    assert_eq!(skinned.normal.map(f32::to_bits), [0x3f19_999a, 0x3f4c_cccd, 0]);
}

#[test]
fn each_step_is_the_one_the_rule_names_to_the_bit() {
    // Weights of 3 and 252 over 255, where 3/255 and 3 · (1/255) round apart; a row whose
    // translation, added first, would round otherwise; and +z taken to (1, 6, 0), whose
    // components divided by the length round apart from their products with its reciprocal.
    let bone =
        BoneTransform { rows: [[0.1, 0.1, 1.0, 0.1], [0.1, 0.1, 6.0, 0.1], [0.0, 0.0, 0.0, 0.0]] };
    let skin = SkinVertex { joints: [0, 1, 0, 0], weights: [3, 252, 0, 0] };
    let vertex = Vertex { position: [0.1, 0.7, 0.3], normal: [0.0, 0.0, 1.0], uv: [0.0; 2] };
    let skinned = skin.apply(&vertex, &[bone; 2]);
    assert_eq!(skinned.position.map(f32::to_bits), [0x3ef5_c28f, 0x3ffd_70a5, 0]);
    assert_eq!(skinned.normal.map(f32::to_bits), [0x3e28_5835, 0x3f7c_844f, 0]);
}

#[test]
fn a_zero_bone_keeps_the_vertexs_own_normal() {
    let zero = BoneTransform { rows: [[0.0; 4]; 3] };
    let vertex = Vertex { position: [1.0, 2.0, 3.0], normal: [0.0, 1.0, 0.0], uv: [0.0; 2] };
    let skinned = whole(0).apply(&vertex, &[zero]);
    assert_eq!(skinned.position, [0.0; 3]);
    assert_eq!(skinned.normal, [0.0, 1.0, 0.0]);
}

#[test]
fn the_texture_coordinate_is_kept_bit_for_bit() {
    let uv = [f32::from_bits(0x7fc0_1234), -0.0];
    let vertex = Vertex { uv, ..vertex_at([1.0; 3]) };
    let bone = BoneTransform { rows: [[2.0, 1.0, 0.0, 3.0]; 3] };
    let skinned = whole(0).apply(&vertex, &[bone]);
    assert_eq!(skinned.uv.map(f32::to_bits), [0x7fc0_1234, 0x8000_0000]);
}

#[test]
fn a_joint_of_weight_zero_outside_the_palette_adds_nothing() {
    let skin = SkinVertex { joints: [0, 9, 200, 255], weights: [255, 0, 0, 0] };
    let vertex = vertex_at([1.0, 2.0, 3.0]);
    assert_eq!(skin.apply(&vertex, &[BoneTransform::IDENTITY]), vertex);
}

#[test]
#[should_panic(expected = "a weighted joint is in the palette")]
fn a_weighted_joint_outside_the_palette_panics() {
    let skin = SkinVertex { joints: [0, 2, 0, 0], weights: [254, 1, 0, 0] };
    let _ = skin.apply(&vertex_at([0.0; 3]), &[BoneTransform::IDENTITY; 2]);
}
