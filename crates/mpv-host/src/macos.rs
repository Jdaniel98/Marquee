//! macOS video surface: an `NSView` beneath the webview, drawn by libmpv.
//!
//! Layout inside the window:
//!
//! ```text
//! webview's superview
//! ├── VideoSurface view   (OpenGL, libmpv draws here)
//! └── WKWebView           (transparent background, React UI on top)
//! ```
//!
//! In [`RenderMode::Embedded`](crate::RenderMode::Embedded), a render thread
//! owns the OpenGL context: it waits for mpv's "new frame" callback, renders
//! into the view's default framebuffer and swaps on vsync. AppKit calls
//! (creating the view, attaching the context, resizing) happen on the main
//! thread, which is why those methods take a [`MainThreadMarker`].
//!
//! OpenGL is deprecated on macOS but still works on every Mac that runs
//! Marquee. It tone-maps HDR to SDR; whether a `wid` + `gpu-next` path keeps
//! HDR is one of the questions the spike answers.

#![allow(deprecated)]

use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use libmpv2::Mpv;
use libmpv2::render::{OpenGLInitParams, RenderParam, RenderParamApiType};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSOpenGLContext, NSOpenGLContextParameter, NSOpenGLPFAAccelerated,
    NSOpenGLPFAAlphaSize, NSOpenGLPFAColorSize, NSOpenGLPFADoubleBuffer, NSOpenGLPFAOpenGLProfile,
    NSOpenGLPixelFormat, NSOpenGLPixelFormatAttribute, NSOpenGLProfileVersion4_1Core, NSView,
    NSWindowOrderingMode,
};

use crate::error::{Error, Result};

/// `MPV_RENDER_UPDATE_FRAME` from render.h.
const UPDATE_FRAME: u64 = 1;

/// The native view the video draws into. Create it first, then either pass
/// [`VideoSurface::wid`] to the player (wid mode) or call
/// [`VideoSurface::start_renderer`] (embedded mode).
pub struct VideoSurface {
    view: Retained<NSView>,
    gl: Option<GlRenderer>,
}

impl VideoSurface {
    /// Insert a full-size view directly beneath `webview`. With `hidpi`
    /// off, frames render at 1x and the system scales them up: a quarter of
    /// the pixels on a Retina screen, for slower GPUs.
    ///
    /// # Safety
    /// `webview` must point to a live `WKWebView` (an `NSView` subclass)
    /// that is in a window, such as `PlatformWebview::inner()` from Tauri.
    pub unsafe fn create_below(webview: *mut c_void, hidpi: bool, mtm: MainThreadMarker) -> Result<Self> {
        let webview: &NSView =
            unsafe { webview.cast::<NSView>().as_ref() }.ok_or(Error::Surface("null webview".into()))?;
        let parent =
            unsafe { webview.superview() }.ok_or(Error::Surface("webview has no superview".into()))?;

        let view = NSView::initWithFrame(NSView::alloc(mtm), parent.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // Render at the display's native resolution on Retina screens.
        view.setWantsBestResolutionOpenGLSurface(hidpi);
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(webview));
        Ok(Self { view, gl: None })
    }

    /// The view pointer, for mpv's `wid` option.
    pub fn wid(&self) -> i64 {
        Retained::as_ptr(&self.view) as i64
    }

    /// Start drawing frames from `mpv` (created with `RenderMode::Embedded`).
    /// `frames` is bumped once per presented frame and read as `render_fps`.
    pub fn start_renderer(
        &mut self,
        mpv: &'static Mpv,
        frames: Arc<AtomicU32>,
        mtm: MainThreadMarker,
    ) -> Result<()> {
        if self.gl.is_none() {
            self.gl = Some(GlRenderer::start(&self.view, mpv, frames, mtm)?);
        }
        Ok(())
    }

    /// Call from the window's resize and scale-change events.
    pub fn resized(&self, mtm: MainThreadMarker) {
        if let Some(gl) = &self.gl {
            gl.resized(&self.view, mtm);
        }
    }

    /// Stop rendering and remove the view.
    pub fn destroy(mut self, _mtm: MainThreadMarker) {
        if let Some(gl) = self.gl.take() {
            gl.stop();
        }
        self.view.removeFromSuperview();
    }
}

/// `NSOpenGLContext` used from the render thread. AppKit allows a context
/// to be current on a background thread; the CGL lock serialises it with
/// `update` calls made on the main thread.
struct SendCtx(Retained<NSOpenGLContext>);
// SAFETY: see the type docs. All cross-thread use goes through the CGL lock.
unsafe impl Send for SendCtx {}
unsafe impl Sync for SendCtx {}

impl SendCtx {
    fn lock(&self) -> CglGuard<'_> {
        let _ = unsafe { objc2_open_gl::CGLLockContext(self.0.CGLContextObj()) };
        CglGuard(self)
    }
}

struct CglGuard<'a>(&'a SendCtx);
impl Drop for CglGuard<'_> {
    fn drop(&mut self) {
        let _ = unsafe { objc2_open_gl::CGLUnlockContext(self.0.0.CGLContextObj()) };
    }
}

#[derive(Default)]
struct Wake {
    redraw: bool,
    quit: bool,
}

struct Shared {
    wake: Mutex<Wake>,
    cv: Condvar,
    width: AtomicI32,
    height: AtomicI32,
    resized: AtomicBool,
}

impl Shared {
    fn poke(&self, f: impl FnOnce(&mut Wake)) {
        f(&mut self.wake.lock().unwrap());
        self.cv.notify_one();
    }
}

struct GlRenderer {
    ctx: Arc<SendCtx>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl GlRenderer {
    fn start(
        view: &NSView,
        mpv: &'static Mpv,
        frames: Arc<AtomicU32>,
        mtm: MainThreadMarker,
    ) -> Result<Self> {
        let attrs: [NSOpenGLPixelFormatAttribute; 9] = [
            NSOpenGLPFAAccelerated,
            NSOpenGLPFADoubleBuffer,
            NSOpenGLPFAOpenGLProfile,
            NSOpenGLProfileVersion4_1Core,
            NSOpenGLPFAColorSize,
            24,
            NSOpenGLPFAAlphaSize,
            8,
            0,
        ];
        let format = unsafe {
            NSOpenGLPixelFormat::initWithAttributes(
                NSOpenGLPixelFormat::alloc(),
                NonNull::new(attrs.as_ptr().cast_mut()).unwrap(),
            )
        }
        .ok_or(Error::Surface("no OpenGL 4.1 pixel format".into()))?;
        let ctx = NSOpenGLContext::initWithFormat_shareContext(NSOpenGLContext::alloc(), &format, None)
            .ok_or(Error::Surface("could not create OpenGL context".into()))?;
        // Swap on vsync, so flushBuffer paces the render loop to the display.
        let one: i32 = 1;
        unsafe { ctx.setValues_forParameter(NonNull::from(&one), NSOpenGLContextParameter::SwapInterval) };
        ctx.setView(Some(view), mtm);

        let shared = Arc::new(Shared {
            wake: Mutex::new(Wake::default()),
            cv: Condvar::new(),
            width: AtomicI32::new(0),
            height: AtomicI32::new(0),
            resized: AtomicBool::new(true),
        });
        store_backing_size(view, &shared);

        let ctx = Arc::new(SendCtx(ctx));
        let thread = {
            let (ctx, shared) = (ctx.clone(), shared.clone());
            thread::Builder::new()
                .name("mpv-render".into())
                .spawn(move || render_loop(&ctx, mpv, &shared, &frames))
                .map_err(|e| Error::Surface(e.to_string()))?
        };
        Ok(Self {
            ctx,
            shared,
            thread: Some(thread),
        })
    }

    fn resized(&self, view: &NSView, mtm: MainThreadMarker) {
        {
            let _lock = self.ctx.lock();
            self.ctx.0.update(mtm);
        }
        store_backing_size(view, &self.shared);
        self.shared.resized.store(true, Ordering::Release);
        self.shared.poke(|w| w.redraw = true);
    }

    fn stop(mut self) {
        self.shared.poke(|w| w.quit = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.ctx.0.clearDrawable();
    }
}

fn store_backing_size(view: &NSView, shared: &Shared) {
    let px = view.convertRectToBacking(view.bounds()).size;
    shared.width.store(px.width.round() as i32, Ordering::Release);
    shared.height.store(px.height.round() as i32, Ordering::Release);
}

fn render_loop(ctx: &SendCtx, mpv: &'static Mpv, shared: &Arc<Shared>, frames: &AtomicU32) {
    ctx.0.makeCurrentContext();
    let mut render = match mpv.create_render_context(vec![
        RenderParam::ApiType(RenderParamApiType::OpenGl),
        RenderParam::InitParams(OpenGLInitParams {
            get_proc_address,
            ctx: (),
        }),
    ]) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "mpv render context failed");
            NSOpenGLContext::clearCurrentContext();
            return;
        }
    };
    {
        let shared = shared.clone();
        render.set_update_callback(move || shared.poke(|w| w.redraw = true));
    }

    let mut counted = 0u32;
    let mut window_start = Instant::now();
    loop {
        {
            let mut wake = shared.wake.lock().unwrap();
            while !wake.redraw && !wake.quit {
                // Time out so render_fps drops to 0 when nothing is playing.
                let (w, _) = shared.cv.wait_timeout(wake, Duration::from_millis(500)).unwrap();
                wake = w;
                if window_start.elapsed() >= Duration::from_secs(1) {
                    break;
                }
            }
            if wake.quit {
                break;
            }
            wake.redraw = false;
        }

        let resized = shared.resized.swap(false, Ordering::AcqRel);
        let flags = render.update().map(u64::from).unwrap_or(0);
        if flags & UPDATE_FRAME != 0 || resized {
            let (w, h) = (
                shared.width.load(Ordering::Acquire),
                shared.height.load(Ordering::Acquire),
            );
            if w > 0 && h > 0 {
                let _lock = ctx.lock();
                if let Err(e) = render.render::<()>(0, w, h, true) {
                    tracing::warn!(error = %e, "mpv render failed");
                }
                ctx.0.flushBuffer();
                render.report_swap();
                counted += 1;
            }
        }

        if window_start.elapsed() >= Duration::from_secs(1) {
            frames.store(counted, Ordering::Relaxed);
            counted = 0;
            window_start = Instant::now();
        }
    }
    // The render context must be freed with its GL context current.
    drop(render);
    NSOpenGLContext::clearCurrentContext();
    frames.store(0, Ordering::Relaxed);
}

/// Looks up OpenGL functions in the system framework.
fn get_proc_address(_: &(), name: &str) -> *mut c_void {
    static LIB: OnceLock<usize> = OnceLock::new();
    let lib = *LIB.get_or_init(|| {
        let path = c"/System/Library/Frameworks/OpenGL.framework/Versions/Current/OpenGL";
        unsafe { dlopen(path.as_ptr(), RTLD_LAZY | RTLD_LOCAL) as usize }
    });
    if lib == 0 {
        return std::ptr::null_mut();
    }
    let Ok(name) = CString::new(name) else {
        return std::ptr::null_mut();
    };
    unsafe { dlsym(lib as *mut c_void, name.as_ptr()) }
}

const RTLD_LAZY: i32 = 0x1;
const RTLD_LOCAL: i32 = 0x4;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
