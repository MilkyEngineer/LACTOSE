//! A registered provider reached again by its type (`README.md`, "Features"):
//! `Renderer::feature` and `Renderer::feature_mut` give the first provider of the type
//! asked for, in registration order, and `None` for a type no provider is of.

use lactose_renderer::graph::FrameDecl;
use lactose_renderer::{FeatureView, RenderFeature, Renderer, RendererDesc};

use crate::common::{null, ok};

/// A provider that declares nothing and holds a count its owner changes.
struct Counted(u32);

/// A provider of another type.
struct Other;

impl RenderFeature for Counted {
    fn label(&self) -> &str {
        "counted"
    }

    fn declare<'f>(&'f self, _frame: &mut FrameDecl<'f>, _view: &FeatureView) {}
}

impl RenderFeature for Other {
    fn label(&self) -> &str {
        "other"
    }

    fn declare<'f>(&'f self, _frame: &mut FrameDecl<'f>, _view: &FeatureView) {}
}

#[test]
fn a_registered_provider_is_reached_by_its_type_the_first_of_two() {
    let desc = RendererDesc { instances: 1, rows: 16, regions: 2, shaders: None };
    let mut renderer = ok(Renderer::new(null(), &desc));
    assert!(renderer.feature::<Counted>().is_none());
    assert!(renderer.feature_mut::<Counted>().is_none());

    renderer.add_feature(Box::new(Other));
    assert!(renderer.feature::<Counted>().is_none());
    assert!(renderer.feature_mut::<Counted>().is_none());
    renderer.add_feature(Box::new(Counted(1)));
    renderer.add_feature(Box::new(Counted(2)));

    // The first of the type, whatever was registered before it, and the same one again:
    // what the caller changed through the borrow is what the next call reads.
    let first = renderer.feature_mut::<Counted>().expect("a provider of the type");
    assert_eq!(first.0, 1);
    first.0 = 7;
    assert_eq!(renderer.feature_mut::<Counted>().map(|counted| counted.0), Some(7));
    assert_eq!(renderer.feature::<Counted>().map(|counted| counted.0), Some(7));
    assert_eq!(renderer.feature::<Other>().map(RenderFeature::label), Some("other"));
}
