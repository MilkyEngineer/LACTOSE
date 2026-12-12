//! The renderer's two pipelines and the check of the cooked shaders they are made from
//! (`README.md`, "Pipelines and shaders"): each shader's reflection is held to "The shader
//! interface" before it reaches the device.

use lactose_core::{Error, ErrorKind, Result};
use lactose_math::render::RenderPosition;
use lactose_rhi_api::{
    ColourTargetDesc, Compare, ComputePipelineDesc, ComputePipelineHandle, Constant, ConstantSlot,
    ConstantType, ConstantValue, CookedShader, Cull, DepthDesc, Device, Format,
    GraphicsPipelineDesc, GraphicsPipelineHandle, ShaderStage, StageDesc, WriteMask,
};

use crate::gbuffer::{ColourTargets, PassType, StagePair, Target};
use crate::records::Pipeline;
use crate::shader::{
    AXES_CONSTANT, CELL_SIZE_CONSTANT, CLUSTER_TRIANGLES, COMPACT_PUSH_BYTES, CULL_GROUP,
    CULL_PUSH_BYTES, CullShaders, FINISH_PUSH_BYTES, GEOMETRY_PUSH_BYTES, RESET_PUSH_BYTES,
    SCATTER_GROUP, SCATTER_PUSH_BYTES, SKIN_GROUP, SKIN_PUSH_BYTES, SceneShaders, Shaders,
    TAG_PUSH_BYTES, TRIANGLE_PUSH_BYTES, VACATE_PUSH_BYTES,
};

/// The depth image's format.
pub(crate) const DEPTH: Format = Format::Depth32Float;

/// The pipelines a renderer made with shaders holds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pipelines {
    pub(crate) scatter: ComputePipelineHandle,
    pub(crate) triangles: GraphicsPipelineHandle,
}

/// A refusal naming the shader and the field.
fn refuse(shader: &str, field: &str, what: impl core::fmt::Display) -> Error {
    Error::new(ErrorKind::InvalidData, format!("the {shader} shader's {field}: {what}"))
}

/// Holds one shader's reflection to the interface: its stage, its push block's bytes, one
/// of `push`, no heap, the constants `constants`, no input attachment, the outputs
/// `outputs`, and the workgroup `workgroup`.
fn hold(
    name: &str,
    shader: &CookedShader,
    stage: ShaderStage,
    push: &[u32],
    constants: &[ConstantSlot],
    outputs: u32,
    workgroup: Option<[u32; 3]>,
) -> Result<()> {
    let row = Row { stage, push, constants, outputs, workgroup, heap: false };
    hold_row(name, shader, &row)
}

/// A stage's row of an interface table.
struct Row<'a> {
    stage: ShaderStage,
    /// The push block's bytes it may have.
    push: &'a [u32],
    constants: &'a [ConstantSlot],
    outputs: u32,
    workgroup: Option<[u32; 3]>,
    /// Whether it may use the heap: a fragment stage of the three pass types alone, whose
    /// heap's form and length the pipeline's creation holds to the device.
    heap: bool,
}

/// Holds one shader's reflection to `row`, and to no input attachment.
fn hold_row(name: &str, shader: &CookedShader, row: &Row<'_>) -> Result<()> {
    let Row { stage, push, constants, outputs, workgroup, heap } = *row;
    if shader.stage != stage {
        return Err(refuse(name, "stage", format_args!("{:?}, not {stage:?}", shader.stage)));
    }
    if !push.contains(&shader.push_bytes) {
        let bytes = shader.push_bytes;
        return Err(refuse(name, "push block", format_args!("{bytes} bytes, not {push:?}")));
    }
    if shader.heap.is_some() && !heap {
        return Err(refuse(name, "heap", "the interface uses none"));
    }
    for slot in &shader.constants {
        match constants.iter().find(|named| named.id == slot.id) {
            None => {
                return Err(refuse(name, "constants", format_args!("id {} is not named", slot.id)));
            }
            Some(named) if named.ty != slot.ty => {
                let (id, ty, want) = (slot.id, slot.ty, named.ty);
                return Err(refuse(
                    name,
                    "constants",
                    format_args!("id {id} is {ty:?}, not {want:?}"),
                ));
            }
            Some(_) => {}
        }
    }
    if let Some(missing) =
        constants.iter().find(|named| !shader.constants.iter().any(|s| s.id == named.id))
    {
        return Err(refuse(name, "constants", format_args!("id {} is missing", missing.id)));
    }
    if shader.inputs != 0 {
        return Err(refuse(name, "inputs", format_args!("{:#b}, not none", shader.inputs)));
    }
    if shader.outputs != outputs {
        let (have, want) = (shader.outputs, outputs);
        return Err(refuse(name, "outputs", format_args!("{have:#b}, not {want:#b}")));
    }
    if shader.workgroup != workgroup {
        let (have, want) = (shader.workgroup, workgroup);
        return Err(refuse(name, "workgroup", format_args!("{have:?}, not {want:?}")));
    }
    Ok(())
}

/// Holds the three shaders to "The shader interface".
pub(crate) fn check(shaders: &Shaders<'_>) -> Result<()> {
    let cell = ConstantSlot { id: CELL_SIZE_CONSTANT, ty: ConstantType::Float };
    let scatter = Some([SCATTER_GROUP, 1, 1]);
    hold("scatter", shaders.scatter, ShaderStage::Compute, &[SCATTER_PUSH_BYTES], &[], 0, scatter)?;
    hold("vertex", shaders.vertex, ShaderStage::Vertex, &[TRIANGLE_PUSH_BYTES], &[cell], 0, None)?;
    let push = [0, TRIANGLE_PUSH_BYTES];
    hold("fragment", shaders.fragment, ShaderStage::Fragment, &push, &[], 1, None)
}

/// Makes the scatter's pipeline and the triangle pass's. On an error nothing is left made.
pub(crate) fn make(device: &dyn Device, shaders: &Shaders<'_>) -> Result<Pipelines> {
    let stage = |shader| StageDesc { shader, constants: &[] };
    let desc = ComputePipelineDesc { label: "cheddar::scatter", stage: stage(shaders.scatter) };
    let scatter = device.create_compute_pipeline(&desc)?;
    let cell = [Constant {
        id: CELL_SIZE_CONSTANT,
        value: ConstantValue::Float(RenderPosition::CELL_SIZE),
    }];
    let desc = GraphicsPipelineDesc {
        label: "cheddar::triangles",
        vertex: StageDesc { shader: shaders.vertex, constants: &cell },
        fragment: Some(stage(shaders.fragment)),
        colour: &[ColourTargetDesc { format: shaders.target, write_mask: WriteMask::ALL }],
        depth: Some(DepthDesc { format: DEPTH, compare: Compare::Less, write: true }),
        cull: Cull::None,
    };
    match device.create_graphics_pipeline(&desc) {
        Ok(triangles) => Ok(Pipelines { scatter, triangles }),
        Err(error) => {
            // A pipeline no submit has used is destroyed without refusal.
            let _ = device.destroy_compute_pipeline(scatter);
            Err(error)
        }
    }
}

/// Holds each of the scene's stages to its push block, its workgroup, no heap and no
/// constant (`README.md`, "The scene's shader interface").
pub(crate) fn check_scene(shaders: &SceneShaders<'_>) -> Result<()> {
    let compute = |name, shader, push, group: [u32; 3]| {
        hold(name, shader, ShaderStage::Compute, &[push], &[], 0, Some(group))
    };
    compute("tag", shaders.tag, TAG_PUSH_BYTES, [SCATTER_GROUP, 1, 1])?;
    compute("vacate", shaders.vacate, VACATE_PUSH_BYTES, [SCATTER_GROUP, 1, 1])?;
    if let Some(skin) = shaders.skin {
        compute("skin", skin, SKIN_PUSH_BYTES, [SKIN_GROUP, 1, 1])?;
    }
    if let Some(cull) = &shaders.cull {
        compute("reset", cull.reset, RESET_PUSH_BYTES, [1, 1, 1])?;
        compute("cull", cull.cull, CULL_PUSH_BYTES, [CULL_GROUP, 1, 1])?;
        compute("finish", cull.finish, FINISH_PUSH_BYTES, [1, 1, 1])?;
        compute("compact", cull.compact, COMPACT_PUSH_BYTES, [CLUSTER_TRIANGLES, 1, 1])?;
    }
    Ok(())
}

/// The tag's pipeline, then the vacate's. The pre-pass's is `skin`'s to make, and the
/// cull's are [`make_cull`]'s.
pub(crate) fn make_scene(
    device: &dyn Device,
    shaders: &SceneShaders<'_>,
) -> Result<[ComputePipelineHandle; 2]> {
    let stage = StageDesc { shader: shaders.tag, constants: &[] };
    let tag =
        device.create_compute_pipeline(&ComputePipelineDesc { label: "cheddar::tag", stage })?;
    let stage = StageDesc { shader: shaders.vacate, constants: &[] };
    let desc = ComputePipelineDesc { label: "cheddar::vacate", stage };
    match device.create_compute_pipeline(&desc) {
        Ok(vacate) => Ok([tag, vacate]),
        Err(error) => {
            // A pipeline no submit has used is destroyed without refusal.
            let _ = device.destroy_compute_pipeline(tag);
            Err(error)
        }
    }
}

/// The cull's four pipelines: the reset's, the cull's, the finish's and the compaction's.
/// On an error nothing is left made.
pub(crate) fn make_cull(
    device: &dyn Device,
    shaders: &CullShaders<'_>,
) -> Result<[ComputePipelineHandle; 4]> {
    let stages = [
        ("cheddar::reset", shaders.reset),
        ("cheddar::cull", shaders.cull),
        ("cheddar::finish", shaders.finish),
        ("cheddar::compact", shaders.compact),
    ];
    let mut made = Vec::with_capacity(stages.len());
    for (label, shader) in stages {
        let stage = StageDesc { shader, constants: &[] };
        match device.create_compute_pipeline(&ComputePipelineDesc { label, stage }) {
            Ok(pipeline) => made.push(pipeline),
            Err(error) => {
                for pipeline in made {
                    // A pipeline no submit has used is destroyed without refusal.
                    let _ = device.destroy_compute_pipeline(pipeline);
                }
                return Err(error);
            }
        }
    }
    Ok([made[0], made[1], made[2], made[3]])
}

/// Holds the G-buffer pass type's two stages to their rows of "The G-buffer's shader
/// interface": the vertex stage's head, constants 0 and 1 and no heap; the fragment
/// stage's head and constant 1, no input and the five targets' outputs.
pub(crate) fn check_g_buffer(stages: &StagePair<'_>) -> Result<()> {
    let cell = ConstantSlot { id: CELL_SIZE_CONSTANT, ty: ConstantType::Float };
    let axes = ConstantSlot { id: AXES_CONSTANT, ty: ConstantType::Uint };
    let push = [GEOMETRY_PUSH_BYTES];
    let vertex = ShaderStage::Vertex;
    hold("G-buffer vertex", stages.vertex, vertex, &push, &[cell, axes], 0, None)?;
    let row = Row {
        stage: ShaderStage::Fragment,
        push: &push,
        constants: &[axes],
        outputs: Target::G_BUFFER_MASK,
        workgroup: None,
        heap: true,
    };
    hold_row("G-buffer fragment", stages.fragment, &row)
}

/// The G-buffer pass type's sixteen pipelines, by `Pipeline::index`, over a lit target of
/// `lit`: each stage specialised by its axes, the vertex stage also by the cell size. On
/// an error nothing is left made.
pub(crate) fn make_g_buffer(
    device: &dyn Device,
    stages: &StagePair<'_>,
    lit: Format,
) -> Result<[GraphicsPipelineHandle; Pipeline::COUNT]> {
    let colour = ColourTargets::of(PassType::GBuffer, lit);
    let cell =
        Constant { id: CELL_SIZE_CONSTANT, value: ConstantValue::Float(RenderPosition::CELL_SIZE) };
    let mut made = Vec::with_capacity(Pipeline::COUNT);
    for pipeline in (0..).map_while(Pipeline::new) {
        let axes = Constant { id: AXES_CONSTANT, value: ConstantValue::Uint(pipeline.index()) };
        let desc = GraphicsPipelineDesc {
            label: "cheddar::g-buffer",
            vertex: StageDesc { shader: stages.vertex, constants: &[cell, axes] },
            fragment: Some(StageDesc { shader: stages.fragment, constants: &[axes] }),
            colour: colour.as_slice(),
            depth: Some(PassType::GBuffer.depth()),
            cull: pipeline.cull(),
        };
        match device.create_graphics_pipeline(&desc) {
            Ok(one) => made.push(one),
            Err(error) => {
                for pipeline in made {
                    // A pipeline no submit has used is destroyed without refusal.
                    let _ = device.destroy_graphics_pipeline(pipeline);
                }
                return Err(error);
            }
        }
    }
    Ok(made.try_into().expect("sixteen pipelines"))
}
