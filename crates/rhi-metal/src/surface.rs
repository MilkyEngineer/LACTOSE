//! The surface a device presents to: a `CAMetalLayer` made for a window's AppKit view, kept
//! the view's size and scale on the main thread, or one no view shows, for
//! [`MetalDevice::headless`](crate::MetalDevice::headless). The README's "The layer's
//! threads" states which thread sets and reads each of its properties.

use core::ffi::c_void;
use core::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{Extent, SurfaceSource};
use objc2::encode::{Encoding, RefEncode};
use objc2::runtime::AnyObject;
use objc2_foundation::CGSize;
use objc2_metal::MTLPixelFormat;
use objc2_quartz_core::{CAMetalLayer, CATransaction};
use raw_window_handle::RawWindowHandle;
use raw_window_metal::Layer;

use crate::raw::{self, unsupported};

/// The layer's pixel format: `Format::Bgra8Unorm`, one of the two Core Animation offers, whose
/// bytes the layer matches to the display from sRGB (`set_srgb`).
pub(crate) const PIXEL_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

/// The layer's drawable cap, `maximumDrawableCount`, and so `Swapchain::image_count`: three, the
/// layer's own default and the most it takes, so that the present thread draws into one
/// drawable while one is shown and one waits for the next refresh. Two would make each
/// `nextDrawable` wait for the shown drawable to be replaced, a refresh, whenever a present
/// is queued behind it (the README, "The swapchain").
pub(crate) const DRAWABLES: usize = 3;

/// CoreGraphics' colour space, `CGColorSpaceRef`'s target, which `objc2-quartz-core` 0.2
/// does not bind: the layer's `colorspace` is set and read through `msg_send!` with it.
#[repr(C)]
struct ColorSpace {
    _opaque: [u8; 0],
}

// SAFETY: the encoding of a pointer to `CGColorSpace`, as Core Animation declares
// `colorspace`'s type, `CGColorSpaceRef`.
unsafe impl RefEncode for ColorSpace {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColorSpace", &[]));
}

// CoreGraphics, which `raw` links: the sRGB colour space by its name.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    #[link_name = "kCGColorSpaceSRGB"]
    static SRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut ColorSpace;
    fn CGColorSpaceRelease(space: *mut ColorSpace);
}

// The reads of a colour space's name, for a test.
#[cfg(test)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCopyName(space: *mut ColorSpace) -> *const c_void;
}

#[cfg(test)]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFEqual(left: *const c_void, right: *const c_void) -> u8;
    fn CFRelease(object: *const c_void);
}

/// The layer as the object `msg_send!` is sent to.
fn object(layer: &CAMetalLayer) -> &AnyObject {
    // SAFETY: a `CAMetalLayer` is an Objective-C object, live as long as the borrow.
    unsafe { &*(layer as *const CAMetalLayer).cast::<AnyObject>() }
}

/// Sets the layer's colour space to sRGB, so that Core Animation matches the bytes a present
/// writes, sRGB-encoded (`lactose-rhi-api`'s swapchain image), to the display's colour space,
/// as MoltenVK does for a swapchain of `SRGB_NONLINEAR`. A new layer's colour space is nil,
/// under which the bytes would reach a wide-gamut panel unmatched; on macOS 27.2.1 the set of
/// `BGRA8Unorm` already makes it sRGB, and this set holds it so on any release whose default
/// differs. In the caller's transaction.
fn set_srgb(layer: &CAMetalLayer) {
    // SAFETY: `SRGB` is CoreGraphics' constant name of the sRGB space, which the call takes
    // and returns a colour space of, retained for the caller, or null for a name it lacks.
    let space = unsafe { CGColorSpaceCreateWithName(SRGB) };
    assert!(!space.is_null(), "CoreGraphics has no sRGB colour space");
    // SAFETY: `setColorspace:` is a property set of a live layer, in a transaction, which
    // retains the live colour space it is given; the call's own retain is released after it.
    unsafe {
        let () = objc2::msg_send![object(layer), setColorspace: space];
        CGColorSpaceRelease(space);
    }
}

/// An AppKit window's view, read once on the constructor's thread.
pub(crate) struct View {
    view: NonNull<c_void>,
    source: Arc<dyn SurfaceSource>,
}

/// Reads `source`'s two handles, once each, and the view of its window: `Unsupported` for a
/// handle that is unavailable, for a window handle of another kind than AppKit's, and for a
/// call off the main thread, where no view may be read. The display handle names nothing a
/// layer needs; it is read so that a source is refused here as Vulkan's backend refuses it.
pub(crate) fn read(source: &Arc<dyn SurfaceSource>) -> Result<View> {
    let unavailable = |what: &str, error: raw_window_handle::HandleError| {
        Error::new(ErrorKind::Unsupported, format!("the window's {what} handle: {error}"))
    };
    let window = source.window_handle().map_err(|e| unavailable("window", e))?.as_raw();
    source.display_handle().map_err(|e| unavailable("display", e))?;
    let RawWindowHandle::AppKit(handle) = window else {
        return Err(unsupported(format!("a layer for a window of {window:?}")));
    };
    // `Layer::from_ns_view` panics off the main thread, and AppKit's views are the main
    // thread's: refused before any layer is made.
    if !main_thread() {
        return Err(unsupported(
            "an AppKit window's layer off the main thread: AppKit's views are the main thread's",
        ));
    }
    Ok(View { view: handle.ns_view, source: Arc::clone(source) })
}

/// Whether the calling thread is the process's main thread, AppKit's.
pub(crate) fn main_thread() -> bool {
    // SAFETY: a query of the calling thread. It answers 1 on the main thread, 0 on another,
    // and -1 where the main thread is not yet known, which is not the main thread to AppKit.
    unsafe { libc::pthread_main_np() == 1 }
}

/// The layer a device presents to, and the window it was made for, kept until the device's
/// last holder lets it go.
pub(crate) struct Surface {
    /// Taken out of the view by the drop (`detach`).
    layer: Option<Layer>,
    /// A window shows it: its drawables are displayed, and their `presentedTime` read.
    pub(crate) shown: bool,
    /// The window, let go after the layer has left its view, on the main thread (`detach`).
    source: Option<Arc<dyn SurfaceSource>>,
    /// Whether the drop keeps its count of the layer, leaked ([`Self::keep_layer`]).
    layer_kept: AtomicBool,
}

impl Surface {
    /// Makes the layer for `view` as its view's sublayer, which `raw-window-metal`'s observer
    /// keeps the view's bounds and `contentsScale` on the main thread, and sets its
    /// properties for `device`. Called on the main thread, where [`read`] checked it is.
    pub(crate) fn on_view(view: View, device: &raw::Device) -> Self {
        // SAFETY: the view is the window's `NSView`, live while its source is, which the
        // surface keeps; the call is made on the main thread, as `read` checked.
        let layer = unsafe { Layer::from_ns_view(view.view) };
        Self::new(layer, true, Some(view.source), device)
    }

    /// Makes a layer no view shows, on any thread, and sets its properties for `device`: it
    /// vends drawables of the size its swapchain sets, and none is displayed.
    pub(crate) fn headless(device: &raw::Device) -> Self {
        // SAFETY: a new layer, with no argument.
        let made = unsafe { CAMetalLayer::new() };
        // SAFETY: the pointer is of the live `CAMetalLayer` just made, which the call retains.
        let layer = unsafe { Layer::from_ca_layer(NonNull::from(&*made).cast()) };
        Self::new(layer, false, None, device)
    }

    fn new(
        layer: Layer,
        shown: bool,
        source: Option<Arc<dyn SurfaceSource>>,
        device: &raw::Device,
    ) -> Self {
        let layer_kept = AtomicBool::new(false);
        let surface = Self { layer: Some(layer), shown, source, layer_kept };
        surface.configure(device);
        surface
    }

    /// Has the drop, whichever count of the surface is the last, keep its count of the layer,
    /// leaked: for the last holder of a device that leaks, a present of which may be unended. A
    /// present's drawable does not keep its layer, and Apple documents neither what a present
    /// does whose layer is gone nor that it is safe (D195). The layer leaves its view and the
    /// window is let go all the same.
    pub(crate) fn keep_layer(&self) {
        // The release of this count orders the write before the last count's drop reads it.
        self.layer_kept.store(true, Ordering::Relaxed);
    }

    /// The layer.
    pub(crate) fn layer(&self) -> &CAMetalLayer {
        let layer = self.layer.as_ref().expect("the layer is taken at the drop alone");
        // SAFETY: the pointer is of the `CAMetalLayer` `layer` retains, live while it is.
        unsafe { layer.as_ptr().cast::<CAMetalLayer>().as_ref() }
    }

    /// Sets the properties no later call changes: the device the drawables are made on, their
    /// pixel format and colour space, the drawable cap and `allowsNextDrawableTimeout`, which
    /// stays true, so that `nextDrawable` returns within its second. In a transaction of its
    /// own (`commit`).
    fn configure(&self, device: &raw::Device) {
        let layer = self.layer();
        commit(|| {
            // SAFETY: plain property sets of a live layer, in a transaction; the device is a
            // live `MTLDevice`, which the layer retains; the format is one of the two the
            // layer takes, and the cap within the two to three it takes.
            unsafe {
                layer.setDevice(Some(device));
                layer.setPixelFormat(PIXEL_FORMAT);
                layer.setFramebufferOnly(true);
                layer.setMaximumDrawableCount(DRAWABLES);
                layer.setAllowsNextDrawableTimeout(true);
            }
            set_srgb(layer);
        });
    }

    /// The drawable cap the layer holds, read back.
    #[cfg(test)]
    pub(crate) fn drawables(&self) -> usize {
        // SAFETY: a property read of a live layer.
        unsafe { self.layer().maximumDrawableCount() }
    }

    /// Whether the layer's colour space, read back, is sRGB.
    #[cfg(test)]
    pub(crate) fn srgb(&self) -> bool {
        // SAFETY: `colorspace` is a property of a live `CAMetalLayer`, which returns the
        // colour space it holds, not retained for the caller, or null.
        let space: *mut ColorSpace = unsafe { objc2::msg_send![object(self.layer()), colorspace] };
        if space.is_null() {
            return false;
        }
        // SAFETY: `space` is a live colour space the layer holds; the name the copy returns
        // is the caller's, released below, and `SRGB` is a constant string.
        unsafe {
            let name = CGColorSpaceCopyName(space);
            if name.is_null() {
                return false;
            }
            let same = CFEqual(name, SRGB) != 0;
            CFRelease(name);
            same
        }
    }

    /// Sets the drawables' size and whether they copy, from the present thread, in a
    /// transaction of its own, unless the surface is empty: a layer a window shows whose
    /// bounds, times its scale, are under a pixel either way. Returns whether it set them.
    pub(crate) fn resize(&self, extent: Extent, copies: bool) -> bool {
        let layer = self.layer();
        commit(|| {
            if self.shown {
                let bounds = layer.bounds();
                let scale = layer.contentsScale();
                if bounds.size.width * scale < 1.0 || bounds.size.height * scale < 1.0 {
                    return false;
                }
            }
            let size = CGSize::new(f64::from(extent.width), f64::from(extent.height));
            // SAFETY: plain property sets of a live layer, in a transaction; the size is
            // within the layer's largest drawable, which the swapchain clamps to.
            unsafe {
                layer.setDrawableSize(size);
                layer.setFramebufferOnly(!copies);
            }
            true
        })
    }
}

/// Runs `sets` in an explicit transaction, committed before it returns. A property set on a
/// thread with no run loop, the present thread's, otherwise opens an implicit transaction
/// that nothing commits, which Core Animation warns of as the thread ends; on the main
/// thread the explicit transaction nests in the run loop's.
fn commit<T>(sets: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let made = sets();
    CATransaction::commit();
    made
}

impl Drop for Surface {
    fn drop(&mut self) {
        if let Some(layer) = self.layer.take() {
            detach(layer, *self.layer_kept.get_mut(), self.source.take());
        }
    }
}

/// Takes a layer made for a view out of the view, on the main thread, where AppKit's view
/// tree is changed: at once on it, or later from its queue, which runs once the thread
/// returns to its run loop. The window's source is let go there after the layer has left
/// the view, so that the view outlives the layer in it. The surface's retain of the layer is
/// released there too, but it need not be the last: Core Animation keeps a layer it was given
/// a change of until the transaction is committed. So the layer's drop, which removes its
/// observers of the view's layer, may run later and on another thread, as `raw-window-metal`'s
/// drop allows. A view's own layer, and a layer no view shows (`pre_existing` both), stay as
/// they are. With `kept` that retain is leaked instead, for every layer
/// ([`Surface::keep_layer`]), and a layer made for a view observes the view's layer for as long
/// as that lives, which `raw-window-metal` allows to go first.
fn detach(layer: Layer, kept: bool, source: Option<Arc<dyn SurfaceSource>>) {
    let let_go = move |layer: Layer| {
        if kept { core::mem::forget(layer) } else { drop(layer) }
    };
    if layer.pre_existing() {
        // Let go in this order, not the parameters' reverse one: the window outlives the layer.
        let_go(layer);
        drop(source);
        return;
    }
    let remove = move || {
        // SAFETY: the layer is a live `CAMetalLayer`, a `CALayer`, which `layer` holds, on
        // the main thread; `removeFromSuperlayer` takes no argument and returns nothing.
        unsafe {
            let object: &AnyObject = layer.as_ptr().cast().as_ref();
            let () = objc2::msg_send![object, removeFromSuperlayer];
        }
        let_go(layer);
        drop(source);
    };
    if main_thread() { remove() } else { dispatch::Queue::main().exec_async(remove) }
}

#[cfg(test)]
mod tests {
    use core::ffi::c_void;
    use core::ptr::NonNull;
    use std::sync::Arc;

    use lactose_core::ErrorKind;
    use lactose_rhi_api::SurfaceSource;
    use raw_window_handle::{
        AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
        RawWindowHandle, WebWindowHandle, WindowHandle,
    };

    use super::read;

    /// A window no test shows, whose window handle is the one given, or unavailable, and whose
    /// display handle is AppKit's, or unavailable. Its view is never read: each case is
    /// refused first.
    struct Named(Option<RawWindowHandle>, bool);

    // SAFETY: the handle is a value no call dereferences.
    unsafe impl Send for Named {}
    // SAFETY: as `Send`'s.
    unsafe impl Sync for Named {}

    impl HasWindowHandle for Named {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let raw = self.0.ok_or(HandleError::Unavailable)?;
            // SAFETY: the handle lives as long as `self`; `read` refuses it before any use.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    impl HasDisplayHandle for Named {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            if self.1 { Ok(DisplayHandle::appkit()) } else { Err(HandleError::Unavailable) }
        }
    }

    fn refused(window: Option<RawWindowHandle>) -> ErrorKind {
        let source: Arc<dyn SurfaceSource> = Arc::new(Named(window, true));
        match read(&source) {
            Ok(_) => panic!("the window's view was read"),
            Err(error) => error.kind(),
        }
    }

    /// A window handle that is unavailable, or of another kind than AppKit's, is refused
    /// `Unsupported`; so is an AppKit window's on a thread that is not the main thread, before
    /// its view is read and before any layer is made.
    #[test]
    fn a_window_not_appkit_or_off_the_main_thread_is_refused() {
        assert_eq!(refused(None), ErrorKind::Unsupported);
        let web = RawWindowHandle::Web(WebWindowHandle::new(1));
        assert_eq!(refused(Some(web)), ErrorKind::Unsupported);
        // A thread spawned here is never the main thread.
        let off = std::thread::spawn(|| {
            let view = NonNull::<c_void>::dangling();
            refused(Some(RawWindowHandle::AppKit(AppKitWindowHandle::new(view))))
        });
        let off = off.join().expect("no panic");
        assert_eq!(off, ErrorKind::Unsupported);
    }

    /// An AppKit window whose display handle is unavailable is refused `Unsupported` for that
    /// handle, as Vulkan's backend refuses it, before the thread is looked at.
    #[test]
    fn a_window_whose_display_handle_is_unavailable_is_refused() {
        let view = NonNull::<c_void>::dangling();
        let window = RawWindowHandle::AppKit(AppKitWindowHandle::new(view));
        let source: Arc<dyn SurfaceSource> = Arc::new(Named(Some(window), false));
        let Err(error) = read(&source) else { panic!("the window's view was read") };
        assert_eq!(error.kind(), ErrorKind::Unsupported);
        assert!(error.to_string().contains("display handle"), "refused otherwise: {error}");
    }
}
