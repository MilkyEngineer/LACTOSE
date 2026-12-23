//! The assets of a cook, gathered through one check.

use lactose_asset_api::{CookedAsset, IoBudget};
use lactose_core::Result;

use crate::gltf::invalid;

/// The assets of a cook, each with its name. [`add`](Self::add) is the one way in, so that no
/// kind of asset reaches a pack unchecked.
pub(crate) struct Assets(Vec<(String, CookedAsset)>);

impl Assets {
    pub(crate) fn new() -> Self {
        Self(Vec::new())
    }

    /// Adds `cooked`, the asset `name`, cooked from the file `source`. Refuses one of more
    /// cooked bytes than a store under `IoBudget::STREAMED` has in flight: that store refuses
    /// each load of it. The bytes are the ones the store counts, a version's size, whatever
    /// length the pack compresses them to.
    pub(crate) fn add(&mut self, source: &str, name: String, cooked: CookedAsset) -> Result<()> {
        let window = IoBudget::STREAMED.in_flight_bytes;
        let size = cooked.bytes.len() as u64;
        if size > window {
            return Err(invalid(format!(
                "{source}: `{name}` is {size} cooked bytes, where a store has at most {window} \
                 in flight and so loads no larger asset"
            )));
        }
        self.0.push((name, cooked));
        Ok(())
    }

    /// The assets added, in the order they were.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &(String, CookedAsset)> {
        self.0.iter()
    }

    /// The assets in byte order of their names.
    pub(crate) fn sorted(mut self) -> Vec<(String, CookedAsset)> {
        self.0.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        self.0
    }
}

#[cfg(test)]
mod tests {
    use lactose_core::ErrorKind;

    use super::*;

    /// An asset of the window's cooked bytes is taken, and one of a byte more is refused
    /// naming its source, the asset and both figures.
    #[test]
    fn an_asset_of_the_window_is_taken_and_one_a_byte_over_is_not() {
        let window = usize::try_from(IoBudget::STREAMED.in_flight_bytes).unwrap();
        let asset = |size| CookedAsset::new::<lactose_renderer::Texture>(vec![0; size], []);
        let mut assets = Assets::new();
        let name = || "sky.srgb.texture".to_owned();
        assets.add("sky.png", name(), asset(window)).unwrap();
        let error = assets.add("sky.png", name(), asset(window + 1)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        let says = format!(
            "sky.png: `sky.srgb.texture` is {} cooked bytes, where a store has at most {window} \
             in flight",
            window + 1
        );
        assert!(error.message().starts_with(&says), "{error}");
        assert_eq!(assets.sorted().len(), 1);
    }
}
