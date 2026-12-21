//! The pass-provider trait (architecture section 12.5): how `lactose-terrain`,
//! `lactose-debug-ui` and `lactose-ui` add passes to the frame the renderer declares.
//! Milestone 2 has no provider; the trait is here so that the frame's shape does not
//! change when the first arrives (`README.md`, "Features").

use std::any::Any;

use lactose_render_graph::{BufferId, FrameDecl, ImageId};
use lactose_rhi_api::Extent;

use crate::gbuffer::GeometryDraws;

/// What a provider's passes may use of the frame the renderer declared, by the ids of the
/// declaration it is handed.
///
/// A later milestone adds what its passes introduce (the heap's slots, the G-buffer), so
/// the type is not exhaustive: a provider reads its fields, and builds one only through
/// [`new`](Self::new), as its own tests do to call its `declare` on a declaration of
/// theirs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub struct FeatureView {
    /// The frame's colour target, as the triangle pass left it. A provider's pass draws
    /// over it with `Load::Keep`.
    pub target: ImageId,
    /// The depth the triangle pass wrote, a `Depth32Float` image of the target's extent:
    /// zero at the near plane, one at the far plane, compared with `Compare::Less`.
    pub depth: ImageId,
    /// The frame's camera buffer, which holds a [`CameraData`](crate::CameraData) by the
    /// time the frame is submitted and nothing a recorder may read before then. A pass
    /// of the provider's own declares it with `BufferAccess::Read` and pushes its
    /// address. The geometry pass names it already: a draw a provider adds in
    /// [`RenderFeature::geometry`] pushes its address, and the provider does not name it
    /// there.
    pub camera: BufferId,
    /// The target's extent.
    pub extent: Extent,
    /// The G-buffer's five transients, in [`Target::G_BUFFER`](crate::Target::G_BUFFER)'s
    /// order, in a frame of a renderer made with one, and `None` in any other. In
    /// [`RenderFeature::geometry`] they are the targets the provider's draws write. In
    /// [`RenderFeature::declare`] they are the images the geometry pass wrote and lit: a
    /// provider's own pass that names one makes the frame keep it, which costs its memory
    /// and its store on a device that would have held it in tile memory (`README.md`,
    /// "Features"), so a provider names one for a debug view and for nothing a frame
    /// needs.
    pub g_buffer: Option<[ImageId; 5]>,
}

impl FeatureView {
    /// A view of a frame's `target`, `depth` and `camera`, ids of the declaration a
    /// provider's `declare` is handed, at `extent`. What the renderer hands a provider,
    /// and what a provider's test makes over a declaration of its own, with no renderer
    /// and no cooked shader. A later milestone that adds a field keeps this constructor's
    /// signature and adds another beside it.
    #[must_use]
    pub const fn new(target: ImageId, depth: ImageId, camera: BufferId, extent: Extent) -> Self {
        Self { target, depth, camera, extent, g_buffer: None }
    }

    /// The view with a G-buffer of `targets`, ids of the same declaration, in
    /// [`Target::G_BUFFER`](crate::Target::G_BUFFER)'s order: what a renderer made with a
    /// G-buffer hands a provider, and what a provider's test of its
    /// [`geometry`](RenderFeature::geometry) makes.
    #[must_use]
    pub const fn with_g_buffer(self, targets: [ImageId; 5]) -> Self {
        Self { g_buffer: Some(targets), ..self }
    }
}

/// A provider of passes: a crate's part of the frame, registered once with
/// [`Renderer::add_feature`](crate::Renderer::add_feature) by the client binary.
///
/// `Send + Sync`, because the recorders of the passes it declares borrow it and run on
/// the recording jobs, several at once. `Any`, so that the binary that registered a
/// provider reaches it again by its type through
/// [`Renderer::feature`](crate::Renderer::feature) and
/// [`Renderer::feature_mut`](crate::Renderer::feature_mut), the second on the render
/// side's job and through the renderer's own `&mut`: a provider that holds what arrives
/// and leaves with a region is then owned by the renderer alone and shares nothing with
/// its caller (`README.md`, "Features").
pub trait RenderFeature: Any + Send + Sync {
    /// The provider's name, for an error or a log line that names it.
    fn label(&self) -> &str;

    /// Declares the provider's passes for one frame into `frame`, after the renderer's
    /// own and after those of every provider registered before it.
    ///
    /// The provider imports what is its own, declares its passes with their recorders,
    /// and returns. It makes its pipelines when it is made and not here, reaches no
    /// device, takes no lock and waits for nothing: the call is on the frame's path. A
    /// recorder may borrow the provider for `'f`, which ends when the frame is recorded.
    /// What `frame` refuses, it refuses at `RenderGraph::compile`, naming the pass by its
    /// label.
    fn declare<'f>(&'f self, frame: &mut FrameDecl<'f>, view: &FeatureView);

    /// Adds the provider's draws to the frame's geometry pass: surfaces written to the
    /// G-buffer beside the scene's and lit with them. Called once a frame, before
    /// [`declare`](Self::declare) and before the renderer declares the geometry pass, on
    /// a renderer made with a G-buffer, and never on another. The default adds nothing.
    ///
    /// The provider imports the buffers its draws read into `frame`, names them and its
    /// heap slots to `draws`, and gives `draws` a recorder. It may declare a compute or a
    /// copy pass here that fills those buffers, which is then before the geometry pass in
    /// graph order; a pass of its own that draws is [`declare`](Self::declare)'s. It
    /// names only its own buffers to `draws`: the camera is the pass's already
    /// ([`GeometryDraws::buffer`]).
    /// `view.g_buffer` is `Some`, and `view.target` and `view.depth` are the pass's lit
    /// target and its depth, neither written yet. As in `declare`, it reaches no device,
    /// takes no lock and waits for nothing (`README.md`, "Providers in the geometry
    /// pass").
    fn geometry<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        view: &FeatureView,
        draws: &mut GeometryDraws<'f>,
    ) {
        let _ = (frame, view, draws);
    }
}
