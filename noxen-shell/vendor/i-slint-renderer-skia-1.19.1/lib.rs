// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

// cSpell: ignore upcasting
#![doc = include_str!("README.md")]
#![doc(html_logo_url = "https://slint.dev/logo/slint-logo-square-light.svg")]
#![cfg_attr(slint_nightly_test, feature(non_exhaustive_omitted_patterns_lint))]
#![cfg_attr(slint_nightly_test, warn(non_exhaustive_omitted_patterns))]

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use i_slint_core::Brush;
use i_slint_core::api::{
    GraphicsAPI, PhysicalSize as PhysicalWindowSize, RenderingNotifier, RenderingState,
    SetRenderingNotifierError, Window,
};
use i_slint_core::graphics::RequestedGraphicsAPI;
use i_slint_core::graphics::euclid::{self, Vector2D};
use i_slint_core::graphics::rendering_metrics_collector::RenderingMetricsCollector;
use i_slint_core::graphics::{BorderRadius, SharedPixelBuffer};
use i_slint_core::item_rendering::{ItemCache, ItemRenderer};
use i_slint_core::item_tree::ItemTreeWeak;
use i_slint_core::lengths::{LogicalPoint, LogicalRect, PhysicalPx, ScaleFactor};
use i_slint_core::partial_renderer::{DirtyRegion, PartialRenderingState};
use i_slint_core::platform::PlatformError;
use i_slint_core::renderer::DrawOutcome;
use i_slint_core::textlayout::sharedparley;
use i_slint_core::window::{WindowAdapter, WindowInner};

type PhysicalLength = euclid::Length<f32, PhysicalPx>;
type PhysicalRect = euclid::Rect<f32, PhysicalPx>;
type PhysicalSize = euclid::Size2D<f32, PhysicalPx>;
type PhysicalPoint = euclid::Point2D<f32, PhysicalPx>;
type PhysicalBorderRadius = BorderRadius<f32, PhysicalPx>;

mod cached_image;
mod font_cache;
mod itemrenderer;

#[cfg(skia_backend_software)]
pub mod software_surface;

#[cfg(any(not(target_vendor = "apple"), target_os = "macos"))]
pub mod opengl_surface;

#[cfg(skia_wgpu_vulkan)]
mod vulkan_handle;
#[cfg(feature = "wgpu-29")]
pub mod wgpu_29_surface;
#[cfg(feature = "wgpu-30")]
pub mod wgpu_30_surface;
#[cfg(any(feature = "wgpu-29", feature = "wgpu-30"))]
mod wgpu_renderer;
#[cfg(feature = "wgpu-29")]
pub use wgpu_renderer::SkiaWGPU29Renderer;
#[cfg(any(feature = "wgpu-29", feature = "wgpu-30"))]
#[allow(deprecated)]
pub use wgpu_renderer::SkiaWGPURenderer;
#[cfg(any(feature = "wgpu-29", feature = "wgpu-30"))]
pub use wgpu_renderer::SkiaWGPURendererGeneric;
#[cfg(feature = "wgpu-30")]
pub use wgpu_renderer::{SkiaWGPU30Renderer, SkiaWGPU30RendererExt};

use itemrenderer::to_skia_rect;
pub use skia_safe;

/// Returns the color space for Slint colors, decoded image pixels and raster buffers.
///
/// The components of a `slint::Color` are gamma encoded sRGB, not linear.
/// The same holds for the pixels of decoded images and for the 8-bit buffers Skia renders into,
/// which have no hardware transfer function of their own.
fn srgb_color_space() -> skia_safe::ColorSpace {
    skia_safe::ColorSpace::new_srgb()
}

fn linear_srgb_color_space() -> skia_safe::ColorSpace {
    skia_safe::ColorSpace::new_srgb_linear()
}

/// How a texture's format encodes the values it stores.
// Only WGPU hands us sRGB formats, so `Srgb` is unreachable in a build without it.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) enum TextureEncoding {
    /// A UNORM format: the bytes are gamma encoded sRGB and the GPU converts nothing.
    Unorm,
    /// An sRGB format: the GPU decodes when sampling and encodes when storing.
    Srgb,
}

impl TextureEncoding {
    #[cfg(any(feature = "wgpu-29", feature = "wgpu-30"))]
    pub(crate) fn from_format_is_srgb(is_srgb: bool) -> Self {
        if is_srgb { Self::Srgb } else { Self::Unorm }
    }
}

/// Returns the color space to give Skia for a render target.
///
/// An sRGB attachment applies the transfer function when storing, so Skia has to hand it linear
/// values. A UNORM attachment stores what it is given, so Skia keeps working in gamma encoded
/// sRGB and no conversion happens at all.
pub(crate) fn attachment_color_space(encoding: TextureEncoding) -> skia_safe::ColorSpace {
    match encoding {
        TextureEncoding::Srgb => linear_srgb_color_space(),
        TextureEncoding::Unorm => srgb_color_space(),
    }
}

/// Returns the color space to give Skia for a texture it samples from.
///
/// Sampling an sRGB texture decodes the transfer function in hardware, so the values that reach
/// Skia are linear. A UNORM texture is handed over untouched and its bytes are gamma encoded
/// sRGB by convention.
// Outside of WGPU the only caller is the OpenGL texture import, which iOS doesn't compile.
#[allow(dead_code)]
pub(crate) fn sampled_texture_color_space(encoding: TextureEncoding) -> skia_safe::ColorSpace {
    match encoding {
        TextureEncoding::Srgb => linear_srgb_color_space(),
        TextureEncoding::Unorm => srgb_color_space(),
    }
}

/// Describes a raster buffer to Skia, tagged as sRGB.
pub(crate) fn image_info(
    size: impl Into<skia_safe::ISize>,
    color_type: skia_safe::ColorType,
    alpha_type: skia_safe::AlphaType,
) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(size, color_type, alpha_type, srgb_color_space())
}

/// Builds a paint filled with a Slint color.
///
/// A paint holds its color as sRGB, per the `setColor` docs in Skia's `SkPaint.h`, which is the
/// space a `slint::Color` is already in. Skia converts from there to the target when drawing.
pub(crate) fn solid_paint(color: &i_slint_core::Color) -> skia_safe::Paint {
    let mut paint = skia_safe::Paint::default();
    paint.set_color(itemrenderer::to_skia_color(color));
    paint
}

/// Builds a shader of a single Slint color, see [`solid_paint`] for the color space.
pub(crate) fn color_shader(color: &i_slint_core::Color) -> skia_safe::Shader {
    skia_safe::shaders::color(itemrenderer::to_skia_color(color))
}

/// Builds the stops of a gradient, tagged as sRGB.
pub(crate) fn gradient_colors<'a>(
    colors: &'a [skia_safe::Color4f],
    pos: &'a [f32],
) -> skia_safe::gradient::Colors<'a> {
    skia_safe::gradient::Colors::new(
        colors,
        Some(pos),
        skia_safe::TileMode::Clamp,
        srgb_color_space(),
    )
}

/// Draws with `render` into a render target that `gr_context` allocates and reads it back,
/// for [`Surface::render_snapshot`].
#[cfg(skia_backend_wgpu)]
pub(crate) fn render_snapshot_on_gpu(
    gr_context: &mut skia_safe::gpu::DirectContext,
    size: PhysicalWindowSize,
    render: &mut dyn FnMut(
        &skia_safe::Canvas,
        &mut skia_safe::gpu::DirectContext,
    ) -> Result<(), PlatformError>,
) -> Result<SharedPixelBuffer<i_slint_core::graphics::Rgba8Pixel>, PlatformError> {
    let target_info = image_info(
        (size.width as i32, size.height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
    );
    let mut target = skia_safe::gpu::surfaces::render_target(
        gr_context,
        skia_safe::gpu::Budgeted::No,
        &target_info,
        None,
        skia_safe::gpu::SurfaceOrigin::TopLeft,
        None,
        false,
        None,
    )
    .ok_or_else(|| PlatformError::from("Failed to create a Skia GPU surface for the snapshot"))?;

    render(target.canvas(), gr_context)?;

    read_snapshot_pixels(&mut target, size)
}

/// NOXEN OS: the next take_snapshot at this percentage of the window's
/// size (drawn on the CPU), then back to 100
pub static SNAPSHOT_SCALE_PERCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

fn read_snapshot_pixels(
    target: &mut skia_safe::Surface,
    size: PhysicalWindowSize,
) -> Result<SharedPixelBuffer<i_slint_core::graphics::Rgba8Pixel>, PlatformError> {
    let mut pixels =
        SharedPixelBuffer::<i_slint_core::graphics::Rgba8Pixel>::new(size.width, size.height);
    // `Rgba8Pixel` is straight alpha, so Skia unpremultiplies while reading back.
    if !target.read_pixels(
        &target.image_info().with_alpha_type(skia_safe::AlphaType::Unpremul),
        pixels.make_mut_bytes(),
        size.width as usize * 4,
        (0, 0),
    ) {
        return Err("Failed to read the snapshot back from the Skia surface".into());
    }
    Ok(pixels)
}

#[cfg(skia_backend_wgpu)]
fn default_wgpu_surface_factory(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    core::cfg_select! {
        feature = "wgpu-30" => {
            surface_factory::<wgpu_30_surface::WGPUSurface>(
                context,
                window_handle,
                display_handle,
                size,
                requested_graphics_api,
                transparent,
            )
        }
        _ => {
            surface_factory::<wgpu_29_surface::WGPUSurface>(
                context,
                window_handle,
                display_handle,
                size,
                requested_graphics_api,
                transparent,
            )
        }
    }
}

#[cfg(all(target_vendor = "apple", skia_backend_wgpu))]
fn metal_wgpu_surface_factory(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    default_wgpu_surface_factory(
        context,
        window_handle,
        display_handle,
        size,
        Some(requested_graphics_api.unwrap_or(RequestedGraphicsAPI::Metal)),
        transparent,
    )
}

#[cfg(skia_wgpu_vulkan)]
fn vulkan_wgpu_surface_factory(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    default_wgpu_surface_factory(
        context,
        window_handle,
        display_handle,
        size,
        Some(requested_graphics_api.unwrap_or(RequestedGraphicsAPI::Vulkan)),
        transparent,
    )
}

#[cfg(all(target_family = "windows", skia_backend_wgpu))]
fn direct3d_wgpu_surface_factory(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    default_wgpu_surface_factory(
        context,
        window_handle,
        display_handle,
        size,
        Some(requested_graphics_api.unwrap_or(RequestedGraphicsAPI::Direct3D)),
        transparent,
    )
}

#[cfg(skia_windowed)]
fn create_default_surface(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    #[cfg(feature = "unstable-wgpu-29")]
    if matches!(requested_graphics_api, Some(RequestedGraphicsAPI::WGPU29(..))) {
        // user explicitly asked for wgpu29 even if 30 is enabled
        return surface_factory::<wgpu_29_surface::WGPUSurface>(
            context,
            window_handle,
            display_handle,
            size,
            requested_graphics_api,
            transparent,
        );
    }
    #[cfg(feature = "unstable-wgpu-30")]
    if matches!(requested_graphics_api, Some(RequestedGraphicsAPI::WGPU30(..))) {
        // this is also what would happen if we got the default wgpu surface since 30 is newest
        return surface_factory::<wgpu_30_surface::WGPUSurface>(
            context,
            window_handle,
            display_handle,
            size,
            requested_graphics_api,
            transparent,
        );
    }

    let candidates: [(&str, SurfaceFactoryFn); _] = [
        // vulkan feature enables but also prioritizes vulkan
        #[cfg(all(feature = "vulkan", skia_wgpu_vulkan))]
        ("wgpu", vulkan_wgpu_surface_factory),
        // opengl feature enables but also prioritizes opengl
        #[cfg(all(feature = "opengl", any(not(target_vendor = "apple"), target_os = "macos")))]
        ("opengl", surface_factory::<opengl_surface::OpenGLSurface>),
        #[cfg(skia_backend_wgpu)]
        ("wgpu", default_wgpu_surface_factory),
        #[cfg(all(not(feature = "opengl"), skia_backend_opengl))]
        ("opengl", surface_factory::<opengl_surface::OpenGLSurface>),
        #[cfg(skia_backend_softbuffer)]
        ("software", surface_factory::<software_surface::SoftwareSurface>),
    ];

    let mut errors = Vec::new();
    for (index, (name, factory)) in candidates.iter().enumerate() {
        match factory(
            context,
            window_handle.clone(),
            display_handle.clone(),
            size,
            requested_graphics_api.clone(),
            transparent,
        ) {
            Ok(surface) => return Ok(surface),
            Err(err) => {
                i_slint_core::debug_log!(
                    "Failed to initialize Skia {} surface: {} .{}",
                    name,
                    err,
                    if index != candidates.len().saturating_sub(1) {
                        " Falling back to the next surface candidate"
                    } else {
                        ""
                    }
                );
                errors.push(format!("{name}: {err}"));
            }
        }
    }

    Err(if errors.is_empty() {
        "No Skia surface implementation was enabled at compile time".into()
    } else {
        format!("Could not initialize any Skia surface. Tried {}", errors.join(", ")).into()
    })
}

enum DirtyRegionDebugMode {
    NoDebug,
    Visualize,
    Log,
}

impl Default for DirtyRegionDebugMode {
    fn default() -> Self {
        match std::env::var("SLINT_SKIA_PARTIAL_RENDERING").as_deref() {
            Ok("visualize") => DirtyRegionDebugMode::Visualize,
            Ok("log") => DirtyRegionDebugMode::Log,
            _ => DirtyRegionDebugMode::NoDebug,
        }
    }
}

/// NOXEN OS: partial rendering also with a rendering notifier that draws
/// nothing (the shell's frame counter)
pub static NOXEN_PARTIAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// NOXEN OS: the next frame is drawn whole (an app window's texture changed
/// in place, which the dirty tracking cannot see)
static NOXEN_FULL_NEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// NOXEN OS: what took long in the frame just drawn (NOXEN_FRAME_STATS=1)
pub fn noxen_notes() -> String {
    itemrenderer::notes::take()
}

/// NOXEN OS: every letter a little heavier (Settings, Accessibility)
pub(crate) static NOXEN_BOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn noxen_bold(on: bool) {
    NOXEN_BOLD.store(on, std::sync::atomic::Ordering::Relaxed);
    NOXEN_FULL_NEXT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// NOXEN OS: redraw only what changed even with the shell's frame counter on
pub fn noxen_partial(on: bool) {
    NOXEN_PARTIAL.store(on, std::sync::atomic::Ordering::Relaxed);
    NOXEN_FULL_NEXT.store(true, std::sync::atomic::Ordering::Relaxed);
}

thread_local! {
    /// the size `noxen_picture` asks for, in percent; 0: a plain snapshot
    static NOXEN_PICTURE_PCT: Cell<u32> = const { Cell::new(0) };
    static NOXEN_PICTURE: RefCell<Option<i_slint_core::graphics::Image>> = const { RefCell::new(None) };
    static NOXEN_IN_PICTURE: Cell<bool> = const { Cell::new(false) };
}

/// NOXEN OS: the window as it is now, `pct` percent of its size, drawn by the
/// GPU and kept there: nothing is drawn on the CPU or read back, and the
/// windows of other programs are in it. None on a surface without a GPU
pub fn noxen_picture(
    window: &i_slint_core::api::Window,
    pct: u32,
) -> Option<i_slint_core::graphics::Image> {
    NOXEN_PICTURE.with(|p| p.borrow_mut().take());
    NOXEN_PICTURE_PCT.with(|p| p.set(pct.clamp(10, 100)));
    NOXEN_IN_PICTURE.with(|p| p.set(true));
    let drawn = window.take_snapshot();
    NOXEN_IN_PICTURE.with(|p| p.set(false));
    // another renderer never looks at it
    NOXEN_PICTURE_PCT.with(|p| p.set(0));
    let picture = NOXEN_PICTURE.with(|p| p.borrow_mut().take());
    drawn.ok().and(picture)
}

/// NOXEN OS: draw the whole window next frame
pub fn noxen_full_redraw() {
    NOXEN_FULL_NEXT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// NOXEN OS: test only. Every frame is drawn a second time, whole, off
/// screen, and compared with what the screen gets: how many 16 x 16 blocks
/// differ and where goes to the log. Numbers only, no picture is kept
static NOXEN_CHECK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub use itemrenderer::view::Seen as NoxenView;
/// NOXEN OS: the picture of the app on the screen is this texture (0: none)
pub fn noxen_view_watch(texture: u32) {
    itemrenderer::view::watch(texture);
}

/// ... and what the last frame did with it
pub fn noxen_view() -> NoxenView {
    itemrenderer::view::seen()
}

/// NOXEN OS: saved pictures stay as they are from now on (see `hold`), or not.
/// Only from the interface's thread
pub fn noxen_hold_pictures(on: bool) {
    itemrenderer::hold::set(on);
}

/// NOXEN OS: turn that comparison on or off
pub fn noxen_check(on: bool) {
    NOXEN_CHECK.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// NOXEN OS: blocks of 16 x 16 pixels in which more than a quarter of the
/// pixels are clearly different, and the box around them all
fn noxen_blocks(a: &[u8], b: &[u8], w: usize, h: usize) -> (usize, [usize; 4]) {
    let (mut n, mut at) = (0, [usize::MAX, usize::MAX, 0, 0]);
    for by in (0..h).step_by(16) {
        for bx in (0..w).step_by(16) {
            let (x1, y1) = ((bx + 16).min(w), (by + 16).min(h));
            let mut off = 0;
            for y in by..y1 {
                for x in bx..x1 {
                    let i = (y * w + x) * 4;
                    if (0..3).any(|c| a[i + c].abs_diff(b[i + c]) > 24) {
                        off += 1;
                    }
                }
            }
            if off * 4 > (x1 - bx) * (y1 - by) {
                n += 1;
                at = [at[0].min(bx), at[1].min(by), at[2].max(x1), at[3].max(y1)];
            }
        }
    }
    (n, at)
}

fn create_partial_renderer_state(
    maybe_surface: Option<&dyn Surface>,
) -> Option<PartialRenderingState> {
    maybe_surface
        .map_or_else(
            || std::env::var("SLINT_SKIA_PARTIAL_RENDERING").as_deref().is_ok(),
            |surface| surface.use_partial_rendering(),
        )
        .then(PartialRenderingState::default)
}

#[derive(Default)]
struct SkiaSharedContextInner {
    // Weak: the surfaces own these, see `SharedWgpuState`.
    #[cfg(feature = "wgpu-29")]
    wgpu_29_state: RefCell<Weak<wgpu_29_surface::SharedWgpuState>>,
    #[cfg(feature = "wgpu-30")]
    wgpu_30_state: RefCell<Weak<wgpu_30_surface::SharedWgpuState>>,
}

/// This data structure contains data that's intended to be shared across several instances of SkiaRenderer.
/// For example, for Vulkan rendering, this shares the Vulkan instance.
///
/// Create an instance once and pass clones of it to the difference constructor functions, to ensure most
/// efficient resource usage.
#[derive(Clone, Default)]
pub struct SkiaSharedContext(#[allow(dead_code)] Rc<SkiaSharedContextInner>);

/// Use the SkiaRenderer when implementing a custom Slint platform where you deliver events to
/// Slint and want the scene to be rendered using Skia as underlying graphics library.
pub struct SkiaRenderer {
    maybe_window_adapter: RefCell<Option<Weak<dyn WindowAdapter>>>,
    rendering_notifier: RefCell<Option<Box<dyn RenderingNotifier>>>,
    has_rendering_notifier: Cell<bool>,
    image_cache: ItemCache<Option<skia_safe::Image>>,
    layer_cache: ItemCache<Option<(PhysicalPoint, skia_safe::Image)>>,
    path_cache: ItemCache<Option<(Vector2D<f32, PhysicalPx>, skia_safe::Path)>>,
    box_shadow_cache: itemrenderer::SkiaBoxShadowCache,
    text_layout_cache: sharedparley::TextLayoutCache,
    rendering_metrics_collector: RefCell<Option<Rc<RenderingMetricsCollector>>>,
    rendering_first_time: Cell<bool>,
    surface: RefCell<Option<Box<dyn Surface>>>,
    surface_factory: SurfaceFactoryFn,
    pre_present_callback: RefCell<Option<Box<dyn FnMut()>>>,
    partial_rendering_state: Option<PartialRenderingState>,
    dirty_region_debug_mode: DirtyRegionDebugMode,
    /// Tracking dirty regions indexed by buffer age - 1. More than 3 back buffers aren't supported, but also unlikely to happen.
    dirty_region_history: RefCell<[DirtyRegion; 3]>,
    shared_context: SkiaSharedContext,
}

/// Function pointer for creating the surface to render on, when needed.
type SurfaceFactoryFn = fn(
    &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Send + Sync>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Send + Sync>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError>;

/// Creates a boxed surface of the concrete type `S`, in the shape of [`SurfaceFactoryFn`].
fn surface_factory<S: Surface + 'static>(
    context: &SkiaSharedContext,
    window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Send + Sync>,
    display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Send + Sync>,
    size: PhysicalWindowSize,
    requested_graphics_api: Option<RequestedGraphicsAPI>,
    transparent: bool,
) -> Result<Box<dyn Surface>, PlatformError> {
    S::new(context, window_handle, display_handle, size, requested_graphics_api, transparent)
        .map(|r| Box::new(r) as Box<dyn Surface>)
}

impl SkiaRenderer {
    fn new_with_surface_factory(
        context: &SkiaSharedContext,
        surface_factory: SurfaceFactoryFn,
        partial_rendering_state: Option<PartialRenderingState>,
    ) -> Self {
        Self {
            maybe_window_adapter: Default::default(),
            rendering_notifier: Default::default(),
            has_rendering_notifier: Default::default(),
            image_cache: Default::default(),
            layer_cache: Default::default(),
            path_cache: Default::default(),
            box_shadow_cache: Default::default(),
            text_layout_cache: Default::default(),
            rendering_metrics_collector: Default::default(),
            rendering_first_time: Default::default(),
            surface: Default::default(),
            surface_factory,
            pre_present_callback: Default::default(),
            partial_rendering_state,
            dirty_region_debug_mode: Default::default(),
            dirty_region_history: Default::default(),
            shared_context: context.clone(),
        }
    }

    #[cfg(skia_windowed)]
    pub fn default(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            create_default_surface,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(skia_backend_software)]
    /// Creates a new SkiaRenderer that will always use Skia's software renderer.
    pub fn default_software(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            surface_factory::<software_surface::SoftwareSurface>,
            PartialRenderingState::default().into(),
        )
    }

    #[cfg(any(not(target_vendor = "apple"), target_os = "macos"))]
    /// Creates a new SkiaRenderer that will always use Skia's OpenGL renderer.
    pub fn default_opengl(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            surface_factory::<opengl_surface::OpenGLSurface>,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(all(target_vendor = "apple", skia_backend_wgpu))]
    /// Creates a new SkiaRenderer that will always render using Metal, through WGPU.
    pub fn default_metal(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            metal_wgpu_surface_factory,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(skia_wgpu_vulkan)]
    /// Creates a new SkiaRenderer that will always render using Vulkan, through WGPU.
    pub fn default_vulkan(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            vulkan_wgpu_surface_factory,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(all(target_family = "windows", skia_backend_wgpu))]
    /// Creates a new SkiaRenderer that will always render using Direct3D 12, through WGPU.
    pub fn default_direct3d(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            direct3d_wgpu_surface_factory,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(feature = "wgpu-30")]
    /// Creates a new SkiaRenderer that will always use Skia's WGPU 30.x renderer.
    pub fn default_wgpu_30(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            surface_factory::<wgpu_30_surface::WGPUSurface>,
            create_partial_renderer_state(None),
        )
    }

    #[cfg(feature = "wgpu-29")]
    /// Creates a new SkiaRenderer that will always use Skia's WGPU 29.x renderer.
    pub fn default_wgpu_29(context: &SkiaSharedContext) -> Self {
        Self::new_with_surface_factory(
            context,
            surface_factory::<wgpu_29_surface::WGPUSurface>,
            create_partial_renderer_state(None),
        )
    }

    /// Creates a new renderer is associated with the provided window adapter.
    #[cfg(skia_windowed)]
    pub fn new(
        context: &SkiaSharedContext,
        window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Send + Sync>,
        display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Send + Sync>,
        size: PhysicalWindowSize,
    ) -> Result<Self, PlatformError> {
        Ok(Self::new_with_surface(
            context,
            create_default_surface(context, window_handle, display_handle, size, None, false)?,
        ))
    }

    /// Creates a new renderer with the given surface trait implementation.
    pub fn new_with_surface(
        context: &SkiaSharedContext,
        surface: Box<dyn Surface + 'static>,
    ) -> Self {
        let renderer = Self::new_with_surface_factory(
            context,
            |_, _, _, _, _, _| {
                Err("Skia renderer constructed with surface does not support dynamic surface re-creation".into())
            },
            create_partial_renderer_state(Some(surface.as_ref())),
        );
        renderer.rendering_first_time.set(true);
        *renderer.surface.borrow_mut() = Some(surface);
        renderer
    }

    /// Returns true if the current surface will be presented with transparency enabled
    /// See [`Surface::presentation_may_use_transparency`].
    pub fn presentation_may_use_transparency(&self) -> bool {
        // Called from the window procedure, which Windows can enter while the surface is borrowed.
        self.surface.try_borrow().ok().is_some_and(|surface| {
            surface.as_ref().is_some_and(|surface| surface.presentation_may_use_transparency())
        })
    }

    /// Releases every cache that holds a GPU-backed resource.
    fn clear_graphics_caches(&self) {
        self.image_cache.clear_all();
        self.layer_cache.clear_all();
        self.path_cache.clear_all();
        self.box_shadow_cache.clear();
        self.text_layout_cache.clear_all();
    }

    /// Reset the surface to a new surface. (destroy the previously set surface if any)
    pub fn set_surface(&self, surface: Box<dyn Surface + 'static>) {
        self.clear_graphics_caches();
        self.rendering_first_time.set(true);
        *self.surface.borrow_mut() = Some(surface);
    }

    /// Releases the graphics caches and destroys the surface.
    fn clear_surface(&self) {
        self.clear_graphics_caches();

        let Some(surface) = self.surface.borrow_mut().take() else {
            return;
        };

        // If we've rendered a frame before, then we need to invoke the RenderingTearDown notifier.
        if !self.rendering_first_time.get() {
            self.with_rendering_notifier(|callback| {
                surface
                    .with_active_surface(&mut || {
                        surface.with_graphics_api(&mut |api| {
                            callback.notify(RenderingState::RenderingTeardown, &api)
                        })
                    })
                    .ok();
            });
        }

        drop(surface);
    }

    /// Suspends the renderer by freeing all graphics related resources as well as the underlying
    /// rendering surface. Call [`Self::set_window_handle()`] to re-associate the renderer with a new
    /// window surface for subsequent rendering.
    pub fn suspend(&self) -> Result<(), PlatformError> {
        // Destroy the old surface before allocating the new one, to work around
        // the vivante drivers using zwp_linux_explicit_synchronization_v1 and
        // trying to create a second synchronization object and that's not allowed.
        self.clear_surface();
        Ok(())
    }

    /// Reset the surface to the window given the window handle
    pub fn set_window_handle(
        &self,
        window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Send + Sync>,
        display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Send + Sync>,
        size: PhysicalWindowSize,
        requested_graphics_api: Option<RequestedGraphicsAPI>,
        transparent: bool,
    ) -> Result<(), PlatformError> {
        // just in case
        self.suspend()?;
        let surface = (self.surface_factory)(
            &self.shared_context,
            window_handle,
            display_handle,
            size,
            requested_graphics_api,
            transparent,
        )?;
        self.set_surface(surface);
        Ok(())
    }

    /// Adjusts the surface for a window that became transparent or opaque after it was created,
    /// so that the scene's alpha is kept or discarded to match.
    pub fn set_transparent(&self, transparent: bool) -> Result<(), PlatformError> {
        match self.surface.borrow().as_ref() {
            Some(surface) => surface.set_transparent(transparent),
            None => Ok(()),
        }
    }

    /// Drops the GPU resources Skia caches, so that the next frame uploads glyphs and images again.
    pub fn free_gpu_resources(&self) {
        if let Some(surface) = self.surface.borrow().as_ref() {
            surface.free_gpu_resources();
        }
    }

    /// Render the scene in the previously associated window.
    pub fn render(&self) -> Result<DrawOutcome, i_slint_core::platform::PlatformError> {
        let window_adapter = self.window_adapter()?;
        let size = window_adapter.window().size();
        self.internal_render_transformed(0., (0., 0.), size)
    }

    fn invoke_rendering_notifier_setup(
        &self,
        surface: &dyn Surface,
    ) -> Result<(), i_slint_core::platform::PlatformError> {
        if self.rendering_first_time.take() {
            *self.rendering_metrics_collector.borrow_mut() =
                RenderingMetricsCollector::new(&format!(
                    "Skia renderer (skia backend {}; surface: {} bpp)",
                    surface.name(),
                    surface.bits_per_pixel()?
                ));

            self.with_rendering_notifier(|callback| {
                surface.with_graphics_api(&mut |api| {
                    callback.notify(RenderingState::RenderingSetup, &api)
                })
            });
        }
        Ok(())
    }

    fn internal_render_transformed(
        &self,
        rotation_angle_degrees: f32,
        translation: (f32, f32),
        surface_size: PhysicalWindowSize,
    ) -> Result<DrawOutcome, i_slint_core::platform::PlatformError> {
        let surface = self.surface.borrow();
        let Some(surface) = surface.as_ref() else { return Ok(DrawOutcome::Success) };
        self.invoke_rendering_notifier_setup(surface.as_ref())?;

        let window_adapter = self.window_adapter()?;
        let window = window_adapter.window();

        surface.render(
            window,
            surface_size,
            &|skia_canvas, gr_context, back_buffer_age| {
                self.render_to_canvas(
                    skia_canvas,
                    rotation_angle_degrees,
                    translation,
                    gr_context,
                    back_buffer_age,
                    Some(surface.as_ref()),
                    window,
                    true,
                )
            },
            &self.pre_present_callback,
        )
    }

    fn render_to_canvas(
        &self,
        skia_canvas: &skia_safe::Canvas,
        rotation_angle_degrees: f32,
        translation: (f32, f32),
        gr_context: Option<&mut skia_safe::gpu::DirectContext>,
        back_buffer_age: u8,
        surface: Option<&dyn Surface>,
        window: &i_slint_core::api::Window,
        invoke_rendering_notifier: bool,
    ) -> Result<Option<DirtyRegion>, PlatformError> {
        skia_canvas.rotate(rotation_angle_degrees, None);
        skia_canvas.translate(translation);

        let window_inner = WindowInner::from_pub(window);

        let dirty_region = window_inner
            .draw_contents(|components, post_render| {
                self.render_components_to_canvas(
                    skia_canvas,
                    gr_context,
                    back_buffer_age,
                    surface,
                    window,
                    invoke_rendering_notifier,
                    components,
                    post_render,
                )
            })
            .unwrap_or(Ok(None));

        if invoke_rendering_notifier && let Some(surface) = surface {
            self.with_rendering_notifier(|callback| {
                surface.with_graphics_api(&mut |api| {
                    callback.notify(RenderingState::AfterRendering, &api)
                })
            });
        }

        dirty_region
    }

    fn render_components_to_canvas(
        &self,
        skia_canvas: &skia_safe::Canvas,
        mut gr_context: Option<&mut skia_safe::gpu::DirectContext>,
        back_buffer_age: u8,
        surface: Option<&dyn Surface>,
        window: &i_slint_core::api::Window,
        invoke_rendering_notifier: bool,
        components: &[(ItemTreeWeak, LogicalPoint)],
        post_render: &dyn Fn(&mut dyn ItemRenderer),
    ) -> Result<Option<DirtyRegion>, PlatformError> {
        let window_inner = WindowInner::from_pub(window);
        let window_adapter = window_inner.window_adapter();

        self.image_cache.clear_cache_if_scale_factor_changed(window);
        self.path_cache.clear_cache_if_scale_factor_changed(window);
        self.box_shadow_cache.clear_cache_if_scale_factor_changed(window);

        // NOXEN OS: a snapshot drawn on the CPU (the picture of an app for the
        // recent apps) keeps its saved pictures to itself. Left in the common
        // store they were CPU pictures as big as the screen, sent to the GPU
        // in the first frame of the motion that came next
        let own_layers = ItemCache::default();
        // (the same for a small one drawn on the GPU: saved at half the size)
        let layer_cache = if (gr_context.is_none() && surface.is_none())
            || NOXEN_IN_PICTURE.with(|p| p.get())
        {
            &own_layers
        } else {
            &self.layer_cache
        };

        let mut skia_item_renderer = itemrenderer::SkiaItemRenderer::new(
            skia_canvas,
            window,
            surface,
            &self.image_cache,
            layer_cache,
            &self.path_cache,
            &self.text_layout_cache,
            &self.box_shadow_cache,
        );

        let scale_factor = ScaleFactor::new(window_inner.scale_factor());
        let logical_window_size = i_slint_core::lengths::logical_size_from_api(
            window.size().to_logical(window_inner.scale_factor()),
        );

        let mut dirty_region = None;

        {
            let mut item_renderer: &mut dyn ItemRenderer = &mut skia_item_renderer;
            let mut partial_renderer;
            let mut dirty_region_to_visualize = None;

            // NOXEN OS: a whole frame when asked for, or when the window size
            // changed (turned) since the last one
            thread_local! { static LAST_SIZE: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) }; }
            let size_now = (logical_window_size.width, logical_window_size.height);
            let resized = LAST_SIZE.with(|l| l.replace(size_now)) != size_now;
            if (NOXEN_FULL_NEXT.swap(false, std::sync::atomic::Ordering::Relaxed) || resized)
                && let Some(p) = self.partial_rendering_state()
            {
                p.force_screen_refresh();
                *self.dirty_region_history.borrow_mut() = Default::default();
            }
            if let Some(partial_rendering_state) = self.partial_rendering_state() {
                partial_renderer =
                    partial_rendering_state.create_partial_renderer(skia_item_renderer);

                let mut dirty_region_history = self.dirty_region_history.borrow_mut();

                let buffer_dirty_region = if back_buffer_age > 0
                    && back_buffer_age as usize - 1 < dirty_region_history.len()
                {
                    // The dirty region is the union of all the previous dirty regions
                    Some(
                        dirty_region_history[0..back_buffer_age as usize - 1]
                            .iter()
                            .fold(DirtyRegion::default(), |acc, region| acc.union(region)),
                    )
                } else {
                    Some(LogicalRect::from_size(logical_window_size).into())
                };

                let begun = itemrenderer::notes::begin();
                let dirty_region_for_this_frame = partial_rendering_state.apply_dirty_region(
                    &mut partial_renderer,
                    components,
                    logical_window_size,
                    buffer_dirty_region,
                );
                itemrenderer::notes::end(begun, "what-changed", String::new);

                // NOXEN OS: a few rectangles that cover most of the box around
                // them are drawn as that box: the clip is then a plain
                // scissor, not a path tested for every pixel
                if partial_renderer.dirty_region.iter().count() > 1 {
                    let whole = partial_renderer.dirty_region.bounding_rect();
                    let parts: f32 = partial_renderer.dirty_region.iter().map(|b| b.area()).sum();
                    if parts >= whole.area() * 0.8 {
                        partial_renderer.dirty_region = whole.into();
                    }
                }

                if matches!(self.dirty_region_debug_mode, DirtyRegionDebugMode::Log) {
                    let area_to_repaint: f32 =
                        partial_renderer.dirty_region.iter().map(|b| b.area()).sum();
                    i_slint_core::debug_log!(
                        "repainting {:.2}%",
                        area_to_repaint * 100. / logical_window_size.area()
                    );
                }

                dirty_region = partial_renderer.dirty_region.clone().into();

                dirty_region_history.rotate_right(1);
                dirty_region_history[0] = dirty_region_for_this_frame;

                let visualize =
                    matches!(self.dirty_region_debug_mode, DirtyRegionDebugMode::Visualize);
                if !visualize && partial_renderer.dirty_region.iter().count() == 1 {
                    let dirty_rect = partial_renderer.dirty_region.iter().next().unwrap();
                    let physical_rect = (dirty_rect * scale_factor).to_rect().round_out();
                    skia_canvas.clip_rect(to_skia_rect(&physical_rect), None, false);
                } else {
                    let mut clip_path_builder = skia_safe::PathBuilder::new();
                    for dirty_rect in partial_renderer.dirty_region.iter() {
                        let physical_rect = (dirty_rect * scale_factor).to_rect().round_out();
                        clip_path_builder.add_rect(to_skia_rect(&physical_rect), None, None);
                    }
                    let clip_path = clip_path_builder.detach();
                    skia_canvas.clip_path(&clip_path, None, false);
                    if visualize {
                        dirty_region_to_visualize = Some(clip_path);
                    }
                }

                item_renderer = &mut partial_renderer;
            }

            if let Some(window_item_rc) = window_inner.window_item_rc() {
                let window_item =
                    window_item_rc.downcast::<i_slint_core::items::WindowItem>().unwrap();
                let background = window_item.as_pin_ref().background();
                if let Brush::SolidColor(clear_color) = background {
                    skia_canvas.clear(itemrenderer::to_skia_color(&clear_color));
                } else {
                    // The gradient blends over what the target holds, which may be undefined.
                    if !background.is_opaque() {
                        skia_canvas.clear(skia_safe::Color::TRANSPARENT);
                    }
                    // Draws the window background as gradient
                    item_renderer.draw_rectangle(
                        window_item.as_pin_ref(),
                        &window_item_rc,
                        i_slint_core::lengths::logical_size_from_api(
                            window.size().to_logical(window_inner.scale_factor()),
                        ),
                        &window_item.as_pin_ref().cached_rendering_data,
                    );
                }
            }

            if invoke_rendering_notifier && self.has_rendering_notifier.get() {
                // For the BeforeRendering rendering notifier callback it's important that this happens *after* clearing
                // the back buffer, in order to allow the callback to provide its own rendering of the background.
                // Skia's clear() will merely schedule a clear call, so flush right away to make it immediate.
                // NOXEN OS: not here. The shell's callback draws nothing before
                // the frame, and the flush cost every frame an extra trip
                // through Skia; NOXEN_SKIA_PREFLUSH=1 brings it back
                static PREFLUSH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                if *PREFLUSH.get_or_init(|| std::env::var_os("NOXEN_SKIA_PREFLUSH").is_some())
                    && let Some(ctx) = gr_context.as_mut()
                {
                    ctx.flush(None).map_err(|err| format!("Skia renderer: {err}"))?;
                }

                if let Some(surface) = surface {
                    self.with_rendering_notifier(|callback| {
                        surface.with_graphics_api(&mut |api| {
                            callback.notify(RenderingState::BeforeRendering, &api)
                        })
                    });
                }
            }

            // NOXEN OS: Glide's frame (see itemrenderer::glide)
            itemrenderer::glide::frame_start(&self.layer_cache);
            itemrenderer::view::frame(invoke_rendering_notifier && surface.is_some());
            let begun = itemrenderer::notes::begin();
            for (component, origin) in components {
                if let Some(component) = ItemTreeWeak::upgrade(component) {
                    i_slint_core::item_rendering::render_component_items(
                        &component,
                        item_renderer,
                        *origin,
                        &window_adapter,
                    );
                }
            }
            itemrenderer::notes::end(begun, "all-items", String::new);

            post_render(item_renderer);
            itemrenderer::view::end();
            itemrenderer::glide::sweep(&self.layer_cache);

            if let Some(path) = dirty_region_to_visualize {
                let mut paint = skia_safe::Paint::new(
                    skia_safe::Color4f { a: 0.5, r: 1.0, g: 0., b: 0. },
                    None,
                );
                paint.set_style(skia_safe::PaintStyle::Stroke);
                skia_canvas.draw_path(&path, &paint);
            }

            if let Some(collector) = &self.rendering_metrics_collector.borrow_mut().as_ref() {
                collector.measure_frame_rendered(item_renderer, Default::default());
                if collector.refresh_mode()
                    == i_slint_core::graphics::rendering_metrics_collector::RefreshMode::FullSpeed
                    && let Some(partial_rendering_state) = self.partial_rendering_state()
                {
                    partial_rendering_state.force_screen_refresh();
                }
            }
        }

        if NOXEN_CHECK.load(std::sync::atomic::Ordering::Relaxed)
            && let Some(ctx) = gr_context.as_mut()
        {
            self.noxen_compare(skia_canvas, ctx, surface, window, components);
        }

        if let Some(ctx) = gr_context.as_mut() {
            // NOXEN OS: a failed flush drops this frame, it does not end the
            // shell. GPU caches are freed so the next frame has room, and the
            // whole window is redrawn
            let _note = itemrenderer::notes::Until(itemrenderer::notes::begin(), "flush");
            if let Err(err) = ctx.flush(None) {
                eprintln!("Skia renderer: {err} (frame dropped, GPU caches freed)");
                ctx.free_gpu_resources();
                if let Some(p) = self.partial_rendering_state() {
                    p.force_screen_refresh();
                }
                return Ok(None);
            }
        }

        Ok(dirty_region)
    }

    /// NOXEN OS: see `NOXEN_CHECK`. Once with the caches the screen used and
    /// once with empty ones: a difference only in the second is a cache that
    /// holds an old picture, one in both a part that was not drawn again
    fn noxen_compare(
        &self,
        canvas: &skia_safe::Canvas,
        ctx: &mut skia_safe::gpu::DirectContext,
        surface: Option<&dyn Surface>,
        window: &i_slint_core::api::Window,
        components: &[(ItemTreeWeak, LogicalPoint)],
    ) {
        let size = canvas.base_layer_size();
        let (w, h) = (size.width as usize, size.height as usize);
        let info = skia_safe::ImageInfo::new(
            size,
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut shown = vec![0u8; w * h * 4];
        if !canvas.read_pixels(&info, &mut shown, w * 4, (0, 0)) {
            eprintln!("check: the frame cannot be read");
            return;
        }
        let window_inner = WindowInner::from_pub(window);
        let window_adapter = window_inner.window_adapter();
        let empty = (
            ItemCache::default(),
            ItemCache::default(),
            ItemCache::default(),
            itemrenderer::SkiaBoxShadowCache::default(),
        );
        let mut said = String::new();
        for fresh in [false, true] {
            let Some(mut off) = skia_safe::gpu::surfaces::render_target(
                ctx,
                skia_safe::gpu::Budgeted::No,
                &info,
                None,
                skia_safe::gpu::SurfaceOrigin::TopLeft,
                None,
                false,
                None,
            ) else {
                eprintln!("check: no room for the second drawing");
                return;
            };
            let c = off.canvas();
            c.clear(skia_safe::Color::BLACK);
            c.set_matrix(&canvas.local_to_device());
            if let Some(rc) = window_inner.window_item_rc() {
                let item = rc.downcast::<i_slint_core::items::WindowItem>().unwrap();
                if let Brush::SolidColor(color) = item.as_pin_ref().background() {
                    c.clear(itemrenderer::to_skia_color(&color));
                }
            }
            {
                let mut r = itemrenderer::SkiaItemRenderer::new(
                    c,
                    window,
                    surface,
                    if fresh { &empty.0 } else { &self.image_cache },
                    if fresh { &empty.1 } else { &self.layer_cache },
                    if fresh { &empty.2 } else { &self.path_cache },
                    &self.text_layout_cache,
                    if fresh { &empty.3 } else { &self.box_shadow_cache },
                );
                for (component, origin) in components {
                    if let Some(component) = ItemTreeWeak::upgrade(component) {
                        i_slint_core::item_rendering::render_component_items(
                            &component,
                            &mut r,
                            *origin,
                            &window_adapter,
                        );
                    }
                }
            }
            let mut whole = vec![0u8; w * h * 4];
            if !off.read_pixels(&info, &mut whole, w * 4, (0, 0)) {
                eprintln!("check: the second drawing cannot be read");
                return;
            }
            let (n, at) = noxen_blocks(&shown, &whole, w, h);
            said += &format!(" {} {n}", if fresh { "new caches" } else { "same caches" });
            if n > 0 {
                said += &format!(" at {},{}..{},{}", at[0], at[1], at[2], at[3]);
            }
        }
        eprintln!("check: blocks off:{said}");
    }

    fn window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        self.maybe_window_adapter.borrow().as_ref().and_then(|w| w.upgrade()).ok_or_else(|| {
            "Renderer must be associated with component before use".to_string().into()
        })
    }

    /// Sets the specified callback, that's invoked before presenting the rendered buffer to the windowing system.
    /// This can be useful to implement frame throttling, i.e. for requesting a frame callback from the wayland compositor.
    pub fn set_pre_present_callback(&self, callback: Option<Box<dyn FnMut()>>) {
        *self.pre_present_callback.borrow_mut() = callback;
    }

    /// Calls `f` with the rendering notifier, unless none is set or it's already running.
    fn with_rendering_notifier(&self, f: impl FnOnce(&mut dyn RenderingNotifier)) {
        let Some(mut notifier) = self.rendering_notifier.take() else { return };
        f(notifier.as_mut());
        *self.rendering_notifier.borrow_mut() = Some(notifier);
    }

    fn partial_rendering_state(&self) -> Option<&PartialRenderingState> {
        // We don't know where the application might render to, so disable partial rendering.
        // NOXEN OS: the shell's notifier only counts frames and draws
        // nothing, so it may keep partial rendering (noxen_partial)
        if self.has_rendering_notifier.get() && !NOXEN_PARTIAL.load(std::sync::atomic::Ordering::Relaxed) {
            None
        } else {
            self.partial_rendering_state.as_ref()
        }
    }
}

impl i_slint_core::renderer::RendererSealed for SkiaRenderer {
    fn text_layout_cache(&self) -> Option<&sharedparley::TextLayoutCache> {
        Some(&self.text_layout_cache)
    }

    fn set_rendering_notifier(
        &self,
        callback: Box<dyn RenderingNotifier>,
    ) -> std::result::Result<(), SetRenderingNotifierError> {
        if self.has_rendering_notifier.replace(true) {
            return Err(SetRenderingNotifierError::AlreadySet);
        }
        *self.rendering_notifier.borrow_mut() = Some(callback);
        Ok(())
    }

    fn free_graphics_resources(
        &self,
        component: i_slint_core::item_tree::ItemTreeRef,
        items: &mut dyn Iterator<Item = std::pin::Pin<i_slint_core::items::ItemRef<'_>>>,
    ) -> Result<(), i_slint_core::platform::PlatformError> {
        self.image_cache.component_destroyed(component);
        self.layer_cache.component_destroyed(component);
        self.path_cache.component_destroyed(component);
        self.text_layout_cache.component_destroyed(component);

        if let Some(partial_rendering_state) = self.partial_rendering_state() {
            partial_rendering_state.free_graphics_resources(component, items);
        }

        Ok(())
    }

    fn set_window_adapter(&self, window_adapter: &Rc<dyn WindowAdapter>) {
        *self.maybe_window_adapter.borrow_mut() = Some(Rc::downgrade(window_adapter));
        self.clear_graphics_caches();

        if let Some(partial_rendering_state) = self.partial_rendering_state() {
            partial_rendering_state.clear_cache();
        }
    }

    fn window_adapter(&self) -> Option<Rc<dyn WindowAdapter>> {
        self.maybe_window_adapter
            .borrow()
            .as_ref()
            .and_then(|window_adapter| window_adapter.upgrade())
    }

    fn resize(&self, size: i_slint_core::api::PhysicalSize) -> Result<(), PlatformError> {
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        if let Some(surface) = self.surface.borrow().as_ref() {
            surface.resize_event(size)
        } else {
            Ok(())
        }
    }

    /// Returns an image buffer with the contents of the window, obtained by re-rendering the scene,
    /// on the GPU if the surface supports it, otherwise into a CPU-side surface.
    fn take_snapshot(
        &self,
    ) -> Result<SharedPixelBuffer<i_slint_core::graphics::Rgba8Pixel>, PlatformError> {
        let window_adapter = self.window_adapter()?;
        let window = window_adapter.window();
        let size = window_adapter.window().size();

        // NOXEN OS: asked for by `noxen_picture`: drawn by the GPU and left there
        let pct = NOXEN_PICTURE_PCT.with(|p| p.replace(0));
        if pct > 0 {
            let small = PhysicalWindowSize::new(
                (size.width * pct / 100).max(1),
                (size.height * pct / 100).max(1),
            );
            let guard = self.surface.borrow();
            let surface = guard.as_deref().ok_or("no surface for a picture")?;
            // drawn at the size of the screen, with the letters and icons already
            // on the GPU, and made smaller there: at half size each of them had
            // to be drawn anew (48 ms in the first frame of closing, 26/12)
            let whole = PhysicalWindowSize::new(size.width.max(1), size.height.max(1));
            let image = surface
                .noxen_picture(whole, small, &mut |canvas, gr_context| {
                    self.render_to_canvas(
                        canvas,
                        0.,
                        (0., 0.),
                        Some(gr_context),
                        0,
                        Some(surface),
                        window,
                        false,
                    )
                    .map(|_| ())
                })
                .ok_or("this surface makes no pictures")??;
            // the picture used up what was marked as changed for the screen
            noxen_full_redraw();
            NOXEN_PICTURE.with(|p| *p.borrow_mut() = Some(cached_image::from_skia(image)));
            return Ok(SharedPixelBuffer::new(1, 1));
        }

        if let Some(surface) = self.surface.borrow().as_deref()
            && let Some(snapshot) = surface.render_snapshot(size, &mut |canvas, gr_context| {
                self.render_to_canvas(
                    canvas,
                    0.,
                    (0., 0.),
                    Some(gr_context),
                    0,
                    Some(surface),
                    window,
                    false,
                )
                .map(|_| ())
            })
        {
            return snapshot;
        }

        // NOXEN OS: a smaller snapshot when asked (SNAPSHOT_SCALE_PERCENT,
        // for one call): a quarter of the pixels to draw on the CPU for the
        // app picture of the opening and closing animations
        let pct = SNAPSHOT_SCALE_PERCENT.swap(100, std::sync::atomic::Ordering::Relaxed).clamp(10, 100);
        let size = if pct < 100 {
            PhysicalWindowSize::new((size.width * pct / 100).max(1), (size.height * pct / 100).max(1))
        } else {
            size
        };
        let mut target = skia_safe::surfaces::raster(
            &image_info(
                (size.width as i32, size.height as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
            ),
            None,
            None,
        )
        .ok_or_else(|| "Error creating a Skia surface for the snapshot".to_string())?;

        if pct < 100 {
            target.canvas().scale((pct as f32 / 100.0, pct as f32 / 100.0));
        }
        self.render_to_canvas(target.canvas(), 0., (0.0, 0.0), None, 0, None, window, false)?;

        read_snapshot_pixels(&mut target, size)
    }

    fn mark_dirty_region(&self, region: DirtyRegion) {
        if let Some(partial_rendering_state) = self.partial_rendering_state() {
            partial_rendering_state.mark_dirty_region(region);
        }
    }

    fn supports_transformations(&self) -> bool {
        true
    }
}

impl Drop for SkiaRenderer {
    fn drop(&mut self) {
        self.clear_surface()
    }
}

/// This trait represents the interface between the Skia renderer and the underlying rendering surface, such as a window
/// with a metal layer, a wayland window with an OpenGL context, etc.
pub trait Surface {
    /// Creates a new surface with the given window, display, and size.
    /// `transparent` selects whether the window shows what's behind it where the scene has alpha.
    fn new(
        shared_context: &SkiaSharedContext,
        window_handle: Arc<dyn raw_window_handle::HasWindowHandle + Sync + Send>,
        display_handle: Arc<dyn raw_window_handle::HasDisplayHandle + Sync + Send>,
        size: PhysicalWindowSize,
        requested_graphics_api: Option<RequestedGraphicsAPI>,
        transparent: bool,
    ) -> Result<Self, PlatformError>
    where
        Self: Sized;
    /// Returns the name of the surface, for diagnostic purposes.
    fn name(&self) -> &'static str;

    /// If supported, this invokes the specified callback with access to the platform graphics API.
    fn with_graphics_api(&self, _callback: &mut dyn FnMut(GraphicsAPI<'_>)) {}
    /// Invokes the callback with the surface active. This has only a meaning for OpenGL rendering, where
    /// the implementation must make the GL context current.
    fn with_active_surface(
        &self,
        callback: &mut dyn FnMut(),
    ) -> Result<(), i_slint_core::platform::PlatformError> {
        callback();
        Ok(())
    }
    /// Prepares the surface for rendering and invokes the provided callback with access to a Skia canvas and
    /// rendering context. Returning `DrawOutcome::Occluded` or `Timeout` lets the caller
    /// re-arm its redraw flag without rendering.
    fn render(
        &self,
        window: &Window,
        size: PhysicalWindowSize,
        render_callback: &dyn Fn(
            &skia_safe::Canvas,
            Option<&mut skia_safe::gpu::DirectContext>,
            u8,
        ) -> Result<Option<DirtyRegion>, PlatformError>,
        pre_present_callback: &RefCell<Option<Box<dyn FnMut()>>>,
    ) -> Result<DrawOutcome, i_slint_core::platform::PlatformError>;
    /// Called when the surface should be resized.
    fn resize_event(
        &self,
        size: PhysicalWindowSize,
    ) -> Result<(), i_slint_core::platform::PlatformError>;
    fn bits_per_pixel(&self) -> Result<u8, PlatformError>;

    fn use_partial_rendering(&self) -> bool {
        false
    }

    fn import_opengl_texture(
        &self,
        _canvas: &skia_safe::Canvas,
        _texture: &i_slint_core::graphics::BorrowedOpenGLTexture,
    ) -> Option<skia_safe::Image> {
        None
    }

    #[cfg(any(feature = "unstable-wgpu-29", feature = "unstable-wgpu-30"))]
    fn import_wgpu_texture(
        &self,
        _canvas: &skia_safe::Canvas,
        _texture: &i_slint_core::graphics::WGPUTexture,
    ) -> Option<skia_safe::Image> {
        None
    }

    /// Renders a snapshot of the window on the GPU, with `render_callback` drawing the scene.
    /// Unlike a snapshot rendered on the CPU, it includes the textures the surface imports,
    /// such as imported WGPU textures.
    /// Returns `None` if the surface doesn't render on the GPU.
    fn render_snapshot(
        &self,
        _size: PhysicalWindowSize,
        _render_callback: &mut dyn FnMut(
            &skia_safe::Canvas,
            &mut skia_safe::gpu::DirectContext,
        ) -> Result<(), PlatformError>,
    ) -> Option<Result<SharedPixelBuffer<i_slint_core::graphics::Rgba8Pixel>, PlatformError>> {
        None
    }

    /// NOXEN OS: draw off screen and keep the result as a texture
    fn noxen_picture(
        &self,
        _size: PhysicalWindowSize,
        _shown: PhysicalWindowSize,
        _render: &mut dyn FnMut(
            &skia_safe::Canvas,
            &mut skia_safe::gpu::DirectContext,
        ) -> Result<(), PlatformError>,
    ) -> Option<Result<skia_safe::Image, PlatformError>> {
        None
    }

    /// Implementations should return self to allow upcasting.
    fn as_any(&self) -> &dyn core::any::Any {
        &()
    }

    /// Returns whether the OS composites this surface with its alpha channel,
    /// so that transparent pixels show what's behind the window.
    fn presentation_may_use_transparency(&self) -> bool {
        false
    }

    fn set_transparent(&self, _: bool) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Drops the GPU resources Skia caches, such as glyph atlases and uploaded images.
    fn free_gpu_resources(&self) {}
}

pub trait SkiaRendererExt {
    fn render_transformed(
        &self,
        rotation_angle_degrees: f32,
        translation: (f32, f32),
        surface_size: PhysicalWindowSize,
    ) -> Result<DrawOutcome, i_slint_core::platform::PlatformError>;
}

impl SkiaRendererExt for SkiaRenderer {
    fn render_transformed(
        &self,
        rotation_angle_degrees: f32,
        translation: (f32, f32),
        surface_size: PhysicalWindowSize,
    ) -> Result<DrawOutcome, i_slint_core::platform::PlatformError> {
        self.internal_render_transformed(rotation_angle_degrees, translation, surface_size)
    }
}
