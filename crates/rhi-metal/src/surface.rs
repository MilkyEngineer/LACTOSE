//! The surface a device presents to: a `CAMetalLayer` made for a window's AppKit view, kept
//! the view's size and scale on the main thread, or one no view shows, for
//! [`MetalDevice::headless`](crate::MetalDevice::headless). The README's "The layer's
//! threads" states which thread sets and reads each of its properties.

use core::ffi::c_void;
use core::ptr::NonNull;
use std::sync::Arc;

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{Extent, SurfaceSource};
use objc2_foundation::CGSize;
use objc2_metal::MTLPixelFormat;
use objc2_quartz_core::{CAMetalLayer, CATransaction};
use raw_window_handle::RawWindowHandle;
use raw_window_metal::Layer;

use crate::raw::{self, unsupported};

/// The layer's pixel format: `Format::Bgra8Unorm`, one of the two Core Animation offers, with
/// no colour space set, so that no colour matching moves what a present writes.
pub(crate) const PIXEL_FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

/// The layer's drawable cap, `maximumDrawableCount`, and so `Swapchain::image_count`: three, the
/// layer's own default and the most it takes, so that the present thread draws into one
/// drawable while one is shown and one waits for the next refresh. Two would make each
/// `nextDrawable` wait for the shown drawable to be replaced, a refresh, whenever a present
/// is queued behind it (the README, "The swapchain").
pub(crate) const DRAWABLES: usize = 3;

/// An AppKit window's view, read once on the constructor's thread.
pub(crate) struct View {
    view: NonNull<c_void>,
    source: Arc<dyn SurfaceSource>,
}

/// Reads the view of `source`'s window: `Unsupported` for a handle that is unavailable or of
/// another kind than AppKit's, and for a call off the main thread, where no view may be read.
pub(crate) fn read(source: &Arc<dyn SurfaceSource>) -> Result<View> {
    let unavailable = |what: &str, error: raw_window_handle::HandleError| {
        Error::new(ErrorKind::Unsupported, format!("the window's {what} handle: {error}"))
    };
    let window = source.window_handle().map_err(|e| unavailable("window", e))?.as_raw();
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
    /// Taken out of the view by the drop. Declared before the source, so that it is let go
    /// before the view is.
    layer: Option<Layer>,
    /// A window shows it: its drawables are displayed, and their `presentedTime` read.
    pub(crate) shown: bool,
    /// The window, let go after the layer leaves its view.
    _source: Option<Arc<dyn SurfaceSource>>,
}

impl Surface {
    /// Makes the layer for `view` as its view's sublayer, which `raw-window-metal`'s observer
    /// keeps the view's bounds and `contentsScale` on the main thread, and sets its
    /// properties for `device`. Called on the main thread, where [`read`] checked it is.
    pub(crate) fn on_view(view: View, device: &raw::Device) -> Self {
        // SAFETY: the view is the window's `NSView`, live while its source is, which the
        // surface keeps; the call is made on the main thread, as `read` checked.
        let layer = unsafe { Layer::from_ns_view(view.view) };
        let surface = Self { layer: Some(layer), shown: true, _source: Some(view.source) };
        surface.configure(device);
        surface
    }

    /// Makes a layer no view shows, on any thread, and sets its properties for `device`: it
    /// vends drawables of the size its swapchain sets, and none is displayed.
    pub(crate) fn headless(device: &raw::Device) -> Self {
        // SAFETY: a new layer, with no argument.
        let made = unsafe { CAMetalLayer::new() };
        // SAFETY: the pointer is of the live `CAMetalLayer` just made, which the call retains.
        let layer = unsafe { Layer::from_ca_layer(NonNull::from(&*made).cast()) };
        let surface = Self { layer: Some(layer), shown: false, _source: None };
        surface.configure(device);
        surface
    }

    /// The layer.
    pub(crate) fn layer(&self) -> &CAMetalLayer {
        let layer = self.layer.as_ref().expect("the layer is taken at the drop alone");
        // SAFETY: the pointer is of the `CAMetalLayer` `layer` retains, live while it is.
        unsafe { layer.as_ptr().cast::<CAMetalLayer>().as_ref() }
    }

    /// Sets the properties no later call changes: the device the drawables are made on, their
    /// pixel format, the drawable cap and `allowsNextDrawableTimeout`, which stays true, so that
    /// `nextDrawable` returns within its second. In a transaction of its own (`commit`).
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
        });
    }

    /// The drawable cap the layer holds, read back.
    #[cfg(test)]
    pub(crate) fn drawables(&self) -> usize {
        // SAFETY: a property read of a live layer.
        unsafe { self.layer().maximumDrawableCount() }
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
            detach(layer);
        }
    }
}

/// Takes a layer made for a view out of the view, on the main thread, where AppKit's view
/// tree is changed: at once on it, or later from its queue, which runs once the thread
/// returns to its run loop. The surface's retain of the layer is released there too, but it
/// need not be the last: a drawable retains its layer, and Metal releases a presented one on
/// a thread of its own once the display is done with it. So the layer's drop, which removes
/// its observers of the view's layer, may run on that thread, as `raw-window-metal`'s drop
/// allows. A view's own layer, and a layer no view shows (`pre_existing` both), stay as
/// they are.
fn detach(layer: Layer) {
    if layer.pre_existing() {
        return;
    }
    let remove = move || {
        // SAFETY: the layer is a live `CAMetalLayer`, a `CALayer`, which `layer` holds, on
        // the main thread; `removeFromSuperlayer` takes no argument and returns nothing.
        unsafe {
            let object: &objc2::runtime::AnyObject = layer.as_ptr().cast().as_ref();
            let () = objc2::msg_send![object, removeFromSuperlayer];
        }
        drop(layer);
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

    /// A window no test shows, whose window handle is the one given, or unavailable. Its
    /// view is never read: each case is refused first.
    struct Named(Option<RawWindowHandle>);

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
            Ok(DisplayHandle::appkit())
        }
    }

    fn refused(window: Option<RawWindowHandle>) -> ErrorKind {
        let source: Arc<dyn SurfaceSource> = Arc::new(Named(window));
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
}
