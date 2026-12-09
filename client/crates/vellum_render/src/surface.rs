//! A window's surface: the drawables a host presents frames in (docs/vellum-3d.md, "Hosts").
//! The host passes its window; no wgpu type crosses into the host's code.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use kit_base::data::lighting::Lighting;
use kit_frame::frame::Frame;

use crate::renderer::{Drawn, Renderer};

/// How many frames may wait for the display at once. With one, every frame waited for the
/// compositor to hand back the previous drawable before it could start.
const FRAMES_IN_FLIGHT: u32 = 2;

/// Environment variable that makes the first two presents report `DrawFailure::Lost` in a debug
/// build, so tests can trigger a reload without resetting the real GPU driver.
pub const TEST_LOSE_DEVICE: &str = "VELLUM_TEST_LOSE_DEVICE";

/// How many consecutive lost presents `TEST_LOSE_DEVICE` injects when enabled.
#[cfg(debug_assertions)]
const TEST_LOST_PRESENTS: u8 = 2;

/// Reads `TEST_LOSE_DEVICE` once per process in a debug build. Consuming it once prevents an
/// in-process library reload from losing its device again in a loop.
#[cfg(debug_assertions)]
pub(crate) fn initial_test_lost_presents() -> u8 {
    use std::sync::atomic::{AtomicBool, Ordering};
    static CONSUMED: AtomicBool = AtomicBool::new(false);
    if test_lose_device_enabled(std::env::var_os(TEST_LOSE_DEVICE).as_deref())
        && !CONSUMED.swap(true, Ordering::AcqRel)
    {
        return TEST_LOST_PRESENTS;
    }
    0
}

#[cfg(debug_assertions)]
fn test_lose_device_enabled(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// A window's drawing surface, `width` by `height` physical pixels.
pub struct Surface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

/// What became of one call to `Renderer::present`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    /// The frame was drawn and handed to the display, after waiting `waited` for a drawable.
    Shown {
        drawn: Drawn,
        waited: Duration,
        render_cpu: Duration,
        present_cpu: Duration,
        gpu_in_flight: Option<u32>,
    },
    Skipped {
        reason: DrawFailure,
        waited: Duration,
    },
}

/// Why a frame was not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawFailure {
    Timeout,
    Occluded,
    Outdated,
    /// The surface was lost. The renderer configures it again, and a later frame is shown.
    Lost,
    Validation,
    /// The GPU device was lost or reported an error (`Renderer::fault`). Nothing recovers the
    /// device: this renderer draws no frame again, and the host closes or makes a new one.
    DeviceLost,
}

/// A native drawing surface, as a host that loads the library passes it: raw pointers the host
/// owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Native {
    /// A `CAMetalLayer`, on iOS, or on macOS the layer a desktop host made for its
    /// layer-backed view. A macOS host never passes the view itself: wgpu would make its own
    /// layer of an Objective-C class registered under a fixed name, and the second library
    /// loaded into the process would panic registering that name again.
    MetalLayer(NonNull<c_void>),
    /// An `ANativeWindow`, on Android.
    AndroidWindow(NonNull<c_void>),
    /// A desktop window on Windows: its `HWND` and the `HINSTANCE` of the module that made it.
    Win32 {
        hwnd: NonNull<c_void>,
        hinstance: NonNull<c_void>,
    },
    /// A desktop window on Linux under X11: the window's XID, and its `Display *`, or `None`
    /// for the default display.
    Xlib {
        window: std::ffi::c_ulong,
        display: Option<NonNull<c_void>>,
    },
    /// A desktop window on Linux under Wayland: its `wl_surface *` and `wl_display *`.
    Wayland {
        surface: NonNull<c_void>,
        display: NonNull<c_void>,
    },
}

impl Surface {
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }
}

/// The limits a surface's device asks for on an adapter with `adapter`'s limits: wgpu's
/// default limits when the adapter has them, which the Enhanced tier requires, and wgpu's limits
/// for OpenGL ES 3.0 otherwise, as on the floor's 2013 integrated GPUs.
#[must_use]
pub fn window_limits(adapter: &wgpu::Limits) -> wgpu::Limits {
    let default = wgpu::Limits::default();
    if default.check_limits(adapter) {
        default
    } else {
        wgpu::Limits::downlevel_webgl2_defaults()
    }
}

impl Renderer {
    pub fn gpu_timer(&self, epoch: Instant, worker_setup: fn()) -> crate::GpuTimer {
        crate::GpuTimer::new(
            self.device.clone(),
            self.queue.get_timestamp_period(),
            epoch,
            worker_setup,
        )
    }

    /// A renderer on the GPU adapter that can present to `window`, and the window's surface,
    /// `width` by `height` physical pixels. The device asks for the limits [`window_limits`]
    /// chooses from the adapter's, with the adapter's own texture size: wgpu's default limits,
    /// which the Enhanced tier needs, wherever the adapter has them. `lighting` is as for
    /// [`Renderer::new`].
    pub fn for_window<W>(
        window: W,
        width: u32,
        height: u32,
        lighting: Lighting,
    ) -> Result<(Self, Surface), String>
    where
        W: wgpu::WindowHandle + wgpu::rwh::HasDisplayHandle + 'static,
    {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(window)
            .map_err(|error| format!("no surface for the window: {error}"))?;
        Self::on_surface(instance, surface, width, height, lighting)
    }

    /// A renderer on the GPU adapter that can present to a host's `native` surface, and that
    /// surface, `width` by `height` physical pixels. The device uses the same adapter-based
    /// limits as a desktop window. `lighting` is as for [`Renderer::new`].
    ///
    /// # Safety
    ///
    /// `native` must point to a live layer or window of its kind, and stay valid until the
    /// returned surface is dropped.
    #[allow(unsafe_code)]
    pub unsafe fn for_native(
        native: Native,
        width: u32,
        height: u32,
        lighting: Lighting,
    ) -> Result<(Self, Surface), String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        // No debug names on GPU objects. The Android emulator's Vulkan driver
        // (vulkan.ranchu.so) crashed with SIGSEGV in vkSetDebugUtilsObjectNameEXT while wgpu
        // named the device's first objects, and a debug build names every object. Validation
        // stays on.
        descriptor.flags.remove(wgpu::InstanceFlags::DEBUG);
        descriptor.backends = native_backend(native);
        let instance = wgpu::Instance::new(descriptor);
        // SAFETY: the caller's promise, passed on.
        let surface = unsafe { create_native(&instance, native) }?;
        Self::on_surface(instance, surface, width, height, lighting)
    }

    /// A new surface on this renderer's GPU, for the native surface a host supplies after it
    /// lost the last one (a phone's app went to the background and came back).
    ///
    /// # Safety
    ///
    /// As for [`Renderer::for_native`].
    #[allow(unsafe_code)]
    pub unsafe fn attach(
        &self,
        native: Native,
        width: u32,
        height: u32,
    ) -> Result<Surface, String> {
        let (instance, adapter) = self
            .gpu
            .as_ref()
            .ok_or("this renderer draws offscreen and has no surface")?;
        // SAFETY: the caller's promise, passed on.
        let surface = unsafe { create_native(instance, native) }?;
        configure(&self.device, adapter, surface, width, height)
    }

    /// A renderer on the GPU adapter that can present to `surface`, lit by `lighting`.
    fn on_surface(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        lighting: Lighting,
    ) -> Result<(Self, Surface), String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|error| format!("no GPU adapter for the window: {error}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("vellum_render"),
            // Card faces are compressed in the first format of these the GPU has.
            // Frames write their buffers directly where that saves the driver's blit pool.
            required_features: (adapter.features() & crate::faces::COMPRESSION)
                | crate::slots::mapped_features(&adapter)
                | if cfg!(target_os = "macos") {
                    adapter.features() & wgpu::Features::TIMESTAMP_QUERY
                } else {
                    wgpu::Features::empty()
                },
            required_limits: window_limits(&adapter.limits()).using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|error| format!("no GPU device: {error}"))?;
        let surface = configure(&device, &adapter, surface, width, height)?;
        let mut renderer = Self::new(device, queue, surface.config.format, lighting);
        let info = adapter.get_info();
        renderer.adapter = format!("{} ({:?})", info.name, info.backend);
        renderer.gpu = Some((instance, adapter));
        Ok((renderer, surface))
    }

    /// Draws `frame` into the surface's next drawable and hands it to the display. `before`
    /// runs just before the drawable is presented (winit's `pre_present_notify`).
    pub fn present(
        &mut self,
        frame: &Frame,
        surface: &mut Surface,
        before: impl FnOnce(),
    ) -> Presented {
        self.present_timed(frame, surface, before, None)
    }

    pub fn present_timed(
        &mut self,
        frame: &Frame,
        surface: &mut Surface,
        before: impl FnOnce(),
        timing: Option<(&crate::GpuTimer, u64)>,
    ) -> Presented {
        use wgpu::CurrentSurfaceTexture as Texture;
        if self.faulted() {
            return Presented::Skipped {
                reason: DrawFailure::DeviceLost,
                waited: Duration::ZERO,
            };
        }
        if self.take_test_lost_present() {
            return Presented::Skipped {
                reason: DrawFailure::Lost,
                waited: Duration::ZERO,
            };
        }
        // The frame's buffers are written before the drawable is taken: on Metal the write can
        // wait for the GPU to finish the frame three back, and a frame holding a drawable through
        // that wait left the next frame none (docs/vellum-3d.md, "Measurements"). The write counts
        // as rendering in `render_cpu`.
        let size = self.scene_size(surface.size());
        let write = Instant::now();
        self.fit_card_mesh(frame.card);
        let kept = self.write_scene(frame, size);
        let written = write.elapsed();
        let asked = Instant::now();
        let acquire = surface.surface.get_current_texture();
        let waited = asked.elapsed();
        let drawable = match acquire {
            Texture::Success(drawable) | Texture::Suboptimal(drawable) => Ok(drawable),
            Texture::Timeout => Err(DrawFailure::Timeout),
            Texture::Occluded => Err(DrawFailure::Occluded),
            Texture::Validation => Err(DrawFailure::Validation),
            Texture::Outdated => Err(DrawFailure::Outdated),
            Texture::Lost => Err(DrawFailure::Lost),
        };
        let drawable = match drawable {
            Ok(drawable) => drawable,
            Err(reason) => {
                // Nothing reads the slot, so the next frame writes the same one.
                self.slots.skip();
                if matches!(reason, DrawFailure::Outdated | DrawFailure::Lost) {
                    surface.surface.configure(&self.device, &surface.config);
                }
                return Presented::Skipped { reason, waited };
            }
        };
        let render = Instant::now();
        let view = drawable
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut gpu_in_flight = None;
        let drawn = self.render_view(
            frame,
            kept,
            &view,
            size,
            timing.map(|(timer, tick)| (timer, tick, &mut gpu_in_flight)),
        );
        let render_cpu = written + render.elapsed();
        let present = Instant::now();
        before();
        self.queue.present(drawable);
        Presented::Shown {
            drawn,
            waited,
            render_cpu,
            present_cpu: present.elapsed(),
            gpu_in_flight,
        }
    }

    /// Draws `frame` again, as `present` just did, into a texture the size of `surface` and
    /// starts reading it back. The window's own drawable is gone by then, so this repeats the
    /// same render scale and composition into a full-size target.
    ///
    /// # Errors
    ///
    /// When the GPU device has failed (`Renderer::fault`).
    pub fn read_back_frame(
        &mut self,
        frame: &Frame,
        surface: &Surface,
    ) -> Result<crate::Readback, String> {
        self.refuse_read()?;
        let mut target =
            crate::Target::offscreen(self, surface.config.width, surface.config.height);
        self.render(frame, &mut target);
        self.read_back(&target)
    }

    /// Consumes one simulated `DrawFailure::Lost` present armed by `TEST_LOSE_DEVICE` or
    /// `lose_next_presents`. Always `false` in release builds.
    pub fn take_test_lost_present(&mut self) -> bool {
        #[cfg(debug_assertions)]
        if self.test_lost_presents > 0 {
            self.test_lost_presents -= 1;
            return true;
        }
        false
    }

    /// Makes the next `count` presents report `DrawFailure::Lost`, as `TEST_LOSE_DEVICE` does for
    /// two presents. Available only in debug builds.
    #[cfg(debug_assertions)]
    pub fn lose_next_presents(&mut self, count: u8) {
        self.test_lost_presents = count;
    }

    /// Changes the surface's size to `width` by `height` physical pixels.
    pub fn resize(&self, surface: &mut Surface, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if (surface.config.width, surface.config.height) != (width, height) {
            surface.config.width = width;
            surface.config.height = height;
            surface.surface.configure(&self.device, &surface.config);
        }
    }
}

/// Configures `surface` for drawing on `device`.
fn configure(
    device: &wgpu::Device,
    adapter: &wgpu::Adapter,
    surface: wgpu::Surface<'static>,
    width: u32,
    height: u32,
) -> Result<Surface, String> {
    let mut config = surface
        .get_default_config(adapter, width.max(1), height.max(1))
        .ok_or("the window's surface does not work with the GPU adapter")?;
    // Colors are sRGB values blended as they are stored, as the offscreen target does, so the
    // surface takes a format that does no conversion.
    let capabilities = surface.get_capabilities(adapter);
    if let Some(format) = capabilities.formats.iter().find(|format| !format.is_srgb()) {
        config.format = *format;
    }
    // Paced by the display: the host draws on the display's ticks and never faster.
    config.present_mode = wgpu::PresentMode::Fifo;
    config.desired_maximum_frame_latency = FRAMES_IN_FLIGHT;
    surface.configure(device, &config);
    Ok(Surface { surface, config })
}

/// The backends a native surface's renderer may use. A phone's renderer uses one: Metal on
/// Apple platforms; on Android Vulkan where the device
/// has a Vulkan adapter, and OpenGL ES 3.0 where it has none. Chosen before any surface exists,
/// because an instance with both makes a surface for each, and Android's Vulkan loader connects
/// the window to the EGL API when it makes its surface, after which EGL's
/// `eglCreateWindowSurface` fails with `EGL_BAD_ALLOC`. A Windows window takes the backends
/// wgpu chooses for a desktop window, as `Renderer::for_window` does.
fn native_backend(native: Native) -> wgpu::Backends {
    match native {
        Native::MetalLayer(_) => wgpu::Backends::METAL,
        Native::Win32 { .. } | Native::Xlib { .. } | Native::Wayland { .. } => {
            wgpu::InstanceDescriptor::new_without_display_handle().backends
        }
        Native::AndroidWindow(_) => {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = wgpu::Backends::VULKAN;
            let vulkan = wgpu::Instance::new(descriptor);
            if pollster::block_on(vulkan.enumerate_adapters(wgpu::Backends::VULKAN)).is_empty() {
                wgpu::Backends::GL
            } else {
                wgpu::Backends::VULKAN
            }
        }
    }
}

/// A wgpu surface on a host's native surface.
///
/// # Safety
///
/// As for [`Renderer::for_native`].
#[allow(unsafe_code)]
unsafe fn create_native(
    instance: &wgpu::Instance,
    native: Native,
) -> Result<wgpu::Surface<'static>, String> {
    use wgpu::rwh::{
        AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
        WaylandDisplayHandle, WaylandWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
        XlibDisplayHandle, XlibWindowHandle,
    };
    let target = match native {
        // wgpu draws into the layer itself: the iOS host's view is backed by it.
        #[cfg(target_vendor = "apple")]
        Native::MetalLayer(layer) => wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer.as_ptr()),
        #[cfg(not(target_vendor = "apple"))]
        Native::MetalLayer(_) => return Err("a Metal layer needs an Apple platform".to_owned()),
        Native::AndroidWindow(window) => wgpu::SurfaceTargetUnsafe::RawHandle {
            // wgpu's OpenGL ES backend refuses a window with no display, even on Android,
            // whose display handle carries nothing.
            raw_display_handle: Some(RawDisplayHandle::Android(AndroidDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(window)),
        },
        Native::Win32 { hwnd, hinstance } => {
            // A non-null pointer's address is never zero.
            let address = |pointer: NonNull<c_void>| {
                std::num::NonZeroIsize::new(pointer.as_ptr().addr().cast_signed())
                    .ok_or("a window handle is zero")
            };
            let mut handle = Win32WindowHandle::new(address(hwnd)?);
            handle.hinstance = Some(address(hinstance)?);
            wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::Win32(handle),
            }
        }
        Native::Xlib { window, display } => wgpu::SurfaceTargetUnsafe::RawHandle {
            // The C interface carries no screen number, so this is screen 0, the default screen
            // of nearly every X server.
            raw_display_handle: Some(RawDisplayHandle::Xlib(XlibDisplayHandle::new(display, 0))),
            raw_window_handle: RawWindowHandle::Xlib(XlibWindowHandle::new(window)),
        },
        Native::Wayland { surface, display } => wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                display,
            ))),
            raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(surface)),
        },
    };
    // SAFETY: wgpu's `create_surface_unsafe` needs the layer or window to stay valid until the
    // surface is dropped, which the caller promises.
    unsafe { instance.create_surface_unsafe(target) }
        .map_err(|error| format!("no surface for the native {native:?}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::window_limits;

    #[test]
    fn a_window_asks_for_the_defaults_where_the_adapter_has_them() {
        let mut larger = wgpu::Limits::default();
        larger.max_texture_dimension_2d *= 2;
        larger.max_storage_buffers_per_shader_stage += 4;
        assert_eq!(window_limits(&larger), wgpu::Limits::default());
        assert_eq!(
            window_limits(&wgpu::Limits::default()),
            wgpu::Limits::default()
        );
        let floor = wgpu::Limits::downlevel_webgl2_defaults();
        assert_eq!(window_limits(&floor), floor);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn test_lose_device_env_accepts_non_empty_non_zero_values() {
        use super::test_lose_device_enabled;
        use std::ffi::OsStr;

        assert!(!test_lose_device_enabled(None));
        assert!(!test_lose_device_enabled(Some(OsStr::new(""))));
        assert!(!test_lose_device_enabled(Some(OsStr::new("0"))));
        assert!(test_lose_device_enabled(Some(OsStr::new("1"))));
        assert!(test_lose_device_enabled(Some(OsStr::new("true"))));
    }
}
