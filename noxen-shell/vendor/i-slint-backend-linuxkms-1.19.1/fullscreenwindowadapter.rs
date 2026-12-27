// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! This module contains the window adapter implementation to communicate between Slint and Vulkan + libinput

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use i_slint_core::api::PhysicalSize as PhysicalWindowSize;
use i_slint_core::cursor::{MouseCursorHandling, MouseCursorInner};
use i_slint_core::graphics::Image;
use i_slint_core::platform::WindowEvent;
use i_slint_core::renderer::DrawOutcome;
use i_slint_core::slice::Slice;
use i_slint_core::{platform::PlatformError, window::WindowAdapter, window::WindowAdapterInternal};

use crate::display::RenderingRotation;

#[cfg(all(test, enable_skia))]
mod tests;

pub trait FullscreenRenderer {
    fn as_core_renderer(&self) -> &dyn i_slint_core::renderer::Renderer;
    fn render_and_present(&self, rotation: RenderingRotation)
    -> Result<DrawOutcome, PlatformError>;
    /// Puts a frame that [`Self::render_and_present`] left pending on the screen.
    /// The event loop calls this when no frame follows right away, and when it ends.
    fn flush_pending_frame(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    /// NOXEN OS: waits until all that was presented is on the screen; whether
    /// there was anything to wait for
    fn settle(&self) -> Result<bool, PlatformError> {
        Ok(false)
    }
    fn size(&self) -> PhysicalWindowSize;
}

pub struct FullscreenWindowAdapter {
    window: i_slint_core::api::Window,
    renderer: Box<dyn FullscreenRenderer>,
    redraw_requested: Cell<bool>,
    rotation: RenderingRotation,
    drawn_rotation: Cell<RenderingRotation>,
    loop_signal: RefCell<Option<calloop::LoopSignal>>,
    mouse_cursor_image: OnceCell<Image>,
    /// NOXEN OS: frame rate cap (Settings > Display)
    pacer: crate::display::FramePacer,
    /// a redraw is waiting for the frame rate cap
    deferred: Cell<bool>,
}

impl WindowAdapter for FullscreenWindowAdapter {
    fn window(&self) -> &i_slint_core::api::Window {
        &self.window
    }

    fn size(&self) -> i_slint_core::api::PhysicalSize {
        self.current_rotation().screen_size_to_rotated_window_size(self.renderer.size())
    }

    fn renderer(&self) -> &dyn i_slint_core::renderer::Renderer {
        self.renderer.as_core_renderer()
    }

    fn request_redraw(&self) {
        self.redraw_requested.set(true);
        if let Some(signal) = self.loop_signal.borrow().as_ref() {
            signal.wakeup();
        }
    }

    fn set_visible(&self, visible: bool) -> Result<(), PlatformError> {
        if visible
            && let Some(scale_factor) =
                std::env::var("SLINT_SCALE_FACTOR").ok().and_then(|sf| sf.parse().ok())
        {
            self.window
                .dispatch_event_with_result(WindowEvent::ScaleFactorChanged { scale_factor })?;
        }
        Ok(())
    }

    fn internal(&self, _: i_slint_core::InternalToken) -> Option<&dyn WindowAdapterInternal> {
        Some(self)
    }
}

/// NOXEN OS: the text field that has the focus, for the on-screen keyboard
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Field {
    /// The text before the cursor (its end, when it is long)
    pub before: String,
    pub password: bool,
    pub number: bool,
    pub single_line: bool,
}

thread_local! {
    static FIELD: std::cell::RefCell<Option<Field>> = const { std::cell::RefCell::new(None) };
}

pub fn field() -> Option<Field> {
    FIELD.with(|f| f.borrow().clone())
}

impl WindowAdapterInternal for FullscreenWindowAdapter {
    fn input_method_request(&self, r: i_slint_core::window::InputMethodRequest) {
        use i_slint_core::items::InputType;
        use i_slint_core::window::InputMethodRequest as R;
        let now = match r {
            R::Enable(p) | R::Update(p) => {
                let password = p.input_type == InputType::Password;
                let all = p.text.as_str().get(..p.cursor_position).unwrap_or_default();
                let from = all.char_indices().rev().nth(63).map_or(0, |(i, _)| i);
                Some(Field {
                    // a password is not copied anywhere
                    before: if password { String::new() } else { all[from..].into() },
                    password,
                    number: matches!(p.input_type, InputType::Number | InputType::Decimal),
                    single_line: p.single_line,
                })
            }
            _ => None,
        };
        FIELD.with(|f| *f.borrow_mut() = now);
    }

    fn set_mouse_cursor(&self, cursor: MouseCursorInner) -> MouseCursorHandling {
        // There is no compositor to draw a cursor on top of the frame.
        MouseCursorHandling::render_with_default_image(&cursor, || {
            self.mouse_cursor_image.get_or_init(mouse_cursor_image).clone()
        })
    }
}

impl FullscreenWindowAdapter {
    pub fn new(
        renderer: Box<dyn FullscreenRenderer>,
        rotation: RenderingRotation,
    ) -> Result<Rc<Self>, PlatformError> {
        let size = renderer.size();
        let rotation_degrees = rotation.degrees();
        eprintln!(
            "Rendering at {}x{}{}",
            size.width,
            size.height,
            if rotation_degrees != 0. {
                format!(" with {} rotation_degrees rotation", rotation_degrees)
            } else {
                String::new()
            }
        );
        Ok(Rc::<FullscreenWindowAdapter>::new_cyclic(|self_weak| FullscreenWindowAdapter {
            window: i_slint_core::api::Window::new(self_weak.clone()),
            renderer,
            redraw_requested: Cell::new(true),
            rotation,
            drawn_rotation: Cell::new(rotation),
            loop_signal: RefCell::new(None),
            mouse_cursor_image: OnceCell::new(),
            pacer: Default::default(),
            deferred: Cell::new(false),
        }))
    }

    /// NOXEN OS: the shell can turn the screen while running
    fn current_rotation(&self) -> RenderingRotation {
        crate::display::runtime_rotation().unwrap_or(self.rotation)
    }

    pub fn set_loop_signal(&self, signal: calloop::LoopSignal) {
        *self.loop_signal.borrow_mut() = Some(signal);
    }

    pub fn render_if_needed(self: Rc<Self>) -> Result<(), PlatformError> {
        // NOXEN OS: frame rate cap. The redraw stays requested and a timer
        // wakes the loop when the frame may be drawn
        if self.redraw_requested.get() {
            if let Some(wait) = self.pacer.defer() {
                self.deferred.set(true);
                if !self.pacer.timer_armed.replace(true) {
                    let self_weak = Rc::downgrade(&self);
                    i_slint_core::timers::Timer::single_shot(wait, move || {
                        let Some(this) = self_weak.upgrade() else {
                            return;
                        };
                        this.pacer.timer_armed.set(false);
                        this.request_redraw();
                    });
                }
                return Ok(());
            }
        }
        self.deferred.set(false);
        if self.redraw_requested.replace(false) {
            let rotation = self.current_rotation();
            if rotation != self.drawn_rotation.replace(rotation) {
                let size = self.size().to_logical(self.window.scale_factor());
                self.window.dispatch_event(WindowEvent::Resized { size });
            }
            let outcome = self.renderer.render_and_present(rotation)?;
            if !matches!(outcome, DrawOutcome::Success) {
                self.redraw_requested.set(true);
            }
            // Check once after rendering if we have running animations and
            // remember that to trigger a redraw after the frame is on the screen.
            // Timers might have been updated if the event loop is woken up
            // due to other reasons, which would also reset has_active_animations.
            let animating = self.window.has_active_animations();
            self.pacer.frame_drawn(animating);
            crate::pace::motion(animating);
            crate::motion_clock::frame(animating, crate::pace::ahead());
            if animating {
                let self_weak = Rc::downgrade(&self);
                i_slint_core::timers::Timer::single_shot(
                    std::time::Duration::default(),
                    move || {
                        let Some(this) = self_weak.upgrade() else {
                            return;
                        };
                        this.request_redraw();
                    },
                )
            }
        }
        Ok(())
    }

    pub fn flush_unless_frame_follows(&self) -> Result<(), PlatformError> {
        // a frame deferred by the frame rate cap does not follow right away:
        // the one drawn last goes on the screen now
        if !self.deferred.get()
            && (self.redraw_requested.get() || self.window.has_active_animations())
        {
            return Ok(());
        }
        self.renderer.flush_pending_frame()
    }

    pub fn flush_pending_frame(&self) -> Result<(), PlatformError> {
        self.renderer.flush_pending_frame()
    }

    /// NOXEN OS: another frame is about to be drawn: the screen first, so that
    /// it is drawn with the newest touch (see pace.rs). Whether it waited
    pub fn wait_before_frame(&self) -> Result<bool, PlatformError> {
        if self.deferred.get()
            || !crate::pace::direct()
            || crate::pace::ahead()
            || !(self.redraw_requested.get() || self.window.has_active_animations())
        {
            return Ok(false);
        }
        self.renderer.settle()
    }
}

/// NOXEN OS: the size of the arrow in percent, read when it is first drawn
static POINTER_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

pub fn set_pointer_scale(percent: u32) {
    POINTER_SCALE.store(percent.clamp(50, 400), std::sync::atomic::Ordering::Relaxed);
}

/// The arrow drawn for the built-in cursors, rasterized once instead of in every frame.
fn mouse_cursor_image() -> Image {
    let svg = i_slint_core::graphics::load_image_from_embedded_data(
        Slice::from_slice(include_bytes!("mouse-pointer.svg")),
        Slice::from_slice(b"svg"),
    );
    let inner: &i_slint_core::ImageInner = (&svg).into();
    match inner {
        i_slint_core::ImageInner::Svg(inner) => i_slint_core::ImageInner::EmbeddedImage {
            cache_key: inner.cache_key().clone(),
            buffer: {
                // the arrow is 16 x 24
                let p = POINTER_SCALE.load(std::sync::atomic::Ordering::Relaxed);
                let size = (p != 100).then(|| (16 * p / 100, 24 * p / 100).into());
                inner.render(size).unwrap()
            },
        }
        .into(),
        _ => svg.clone(),
    }
}
