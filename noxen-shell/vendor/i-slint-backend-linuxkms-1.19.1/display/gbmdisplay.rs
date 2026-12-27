// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

// cSpell: ignore SCANOUT
use gbm::AsRaw;
use i_slint_core::platform::PlatformError;

use crate::drmoutput::{DrmOutput, OwnedFramebufferHandle, SharedFd};

pub struct GbmDisplay {
    pub drm_output: DrmOutput,
    gbm_surface: gbm::Surface<OwnedFramebufferHandle>,
    gbm_device: gbm::Device<SharedFd>,
    surface_format: drm::buffer::DrmFourcc,
    display_takes_modifiers: bool,
    /// NOXEN OS: a frame rendered while the previous one still waited for
    /// its flip. The GPU starts on it at once instead of after that flip
    /// (triple buffering); it goes on the screen at the next flip
    queued: std::cell::RefCell<Option<(gbm::BufferObject<OwnedFramebufferHandle>, drm::control::framebuffer::Handle)>>,
    queue: bool,
    courier: Option<crate::drmoutput::Courier>,
    /// an app's picture is with the courier (over.rs)
    over_out: std::cell::Cell<bool>,
    /// it was refused once: the interface draws the apps from then on
    over_bad: std::cell::Cell<bool>,
    over_buffers: crate::over::Buffers,
}

/// Frames queued behind a flip in flight (NOXEN_KMS_QUEUE=0: wait for
/// the flip before each swap, as Slint does)
pub fn queue_frames() -> bool {
    std::env::var("NOXEN_KMS_QUEUE").map(|v| v != "0").unwrap_or(true)
}

impl GbmDisplay {
    pub fn new(drm_output: DrmOutput) -> Result<GbmDisplay, PlatformError> {
        //eprintln!("mode {}/{}", width, height);

        let gbm_device = drm_output.create_gbm_device()?;

        let surface_format = gbm::Format::Xrgb8888;

        let (width, height) = drm_output.size();
        let gbm_surface = gbm_device
            .create_surface::<OwnedFramebufferHandle>(
                width,
                height,
                surface_format,
                gbm::BufferObjectFlags::SCANOUT | gbm::BufferObjectFlags::RENDERING,
            )
            .map_err(|e| format!("Error creating gbm surface: {e}"))?;

        let display_takes_modifiers = drm_output.takes_modifiers();

        let courier = if queue_frames() { drm_output.courier() } else { None };
        eprintln!("Frames handed over by their own thread: {}", courier.is_some());
        Ok(GbmDisplay {
            courier,
            over_out: Default::default(),
            over_bad: std::cell::Cell::new(std::env::var("NOXEN_OVER").is_ok_and(|v| v == "0")),
            over_buffers: Default::default(),
            drm_output,
            gbm_surface,
            gbm_device,
            surface_format,
            display_takes_modifiers,
            queued: Default::default(),
            queue: queue_frames(),
        })
    }

    pub fn config_template_builder(&self) -> glutin::config::ConfigTemplateBuilder {
        let mut config_template_builder = glutin::config::ConfigTemplateBuilder::new();

        // Some drivers (like mali) report BAD_MATCH when trying to create a window surface for an xrgb backed
        // gbm surface with an EGL config that has an alpha size of 8. Disable alpha explicitly to accommodate.
        if matches!(self.surface_format, drm::buffer::DrmFourcc::Xrgb8888) {
            config_template_builder =
                config_template_builder.with_transparency(false).with_alpha_size(0);
        }

        config_template_builder
    }

    pub fn filter_gl_config(&self, config: &glutin::config::Config) -> bool {
        match &config {
            glutin::config::Config::Egl(egl_config) => {
                drm::buffer::DrmFourcc::try_from(egl_config.native_visual())
                    == Ok(self.surface_format)
            }
            _ => false,
        }
    }
}

impl super::Presenter for GbmDisplay {
    fn present(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut front_buffer = unsafe {
            self.gbm_surface
                .lock_front_buffer()
                .map_err(|err| format!("Could not lock gbm front buffer: {err}"))?
        };

        let fb = super::add_framebuffer(
            &self.drm_output.drm_device,
            &front_buffer,
            self.display_takes_modifiers,
        )
        .map_err(|e| format!("Error adding gbm buffer as framebuffer: {e}"))?;

        front_buffer.set_userdata(OwnedFramebufferHandle {
            handle: fb,
            device: self.drm_output.drm_device.clone(),
        });

        if self.queue {
            // one frame queued at most: an older one goes first
            self.flush_queued()?;
            if !self.drm_output.page_flip_done() {
                *self.queued.borrow_mut() = Some((front_buffer, fb));
                if let Some(c) = &self.courier {
                    self.drm_output.hand(c, self.drm_output.page(fb), None);
                }
                return Ok(());
            }
        }
        self.drm_output.present(front_buffer, fb)
    }

    fn flush_queued(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.flush_over();
        let Some((front_buffer, fb)) = self.queued.borrow_mut().take() else {
            return Ok(());
        };
        match self.courier.as_ref().and_then(|c| self.drm_output.handed(c)) {
            Some(true) => {
                self.drm_output.in_flight(front_buffer);
                return Ok(());
            }
            Some(false) => {}
            None => self.drm_output.wait_for_page_flip(),
        }
        self.drm_output.present(front_buffer, fb)
    }

    fn settle(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        if !self.queue || (self.queued.borrow().is_none() && !self.over_out.get() && self.drm_output.page_flip_done()) {
            return Ok(false);
        }
        self.flush_queued()?;
        self.drm_output.wait_for_page_flip();
        Ok(true)
    }
}

/// NOXEN OS: an app's picture over the interface's (see over.rs)
impl GbmDisplay {
    pub(crate) fn over_ready(&self) -> bool {
        !self.over_bad.get() && self.queue && self.courier.is_some() && self.drm_output.planes().is_some()
    }

    /// The app's picture given to the courier is on its way
    fn flush_over(&self) {
        if !self.over_out.replace(false) {
            return;
        }
        match self.courier.as_ref().and_then(|c| self.drm_output.handed(c)) {
            Some(true) => self.drm_output.over_in_flight(),
            _ => {
                eprintln!("over: the screen refused the picture, the interface draws the apps");
                self.over_bad.set(true);
            }
        }
    }

    pub(crate) fn over_show(&self, p: &crate::over::Picture, sent: crate::over::Sent) -> Option<usize> {
        if !self.over_ready() || !self.drm_output.shown() {
            return None;
        }
        // (ends with the older ones on their way)
        super::Presenter::flush_queued(self).ok()?;
        if self.over_bad.get() {
            return None;
        }
        let planes = self.drm_output.planes()?;
        let fb = self.over_buffers.get(&self.drm_output.drm_device, p)?;
        let flip = crate::over::Flip::Over { fb, planes, at: p.at, size: (p.w, p.h) };
        self.drm_output.over_off(false);
        if self.drm_output.page_flip_done() {
            if let Err(e) = self.drm_output.post_over(&flip) {
                eprintln!("over: the screen refused the picture ({e}), the interface draws the apps");
                self.over_bad.set(true);
                return None;
            }
            sent();
            return Some(1);
        }
        self.drm_output.hand(self.courier.as_ref()?, flip, Some(sent));
        self.over_out.set(true);
        Some(2)
    }

    pub(crate) fn over_blank(&self, w: u32, h: u32) -> Option<(std::os::fd::OwnedFd, u32, u32)> {
        let flags = gbm::BufferObjectFlags::SCANOUT | gbm::BufferObjectFlags::RENDERING | gbm::BufferObjectFlags::LINEAR;
        let bo = self.gbm_device.create_buffer_object::<()>(w, h, self.surface_format, flags).ok()?;
        Some((bo.fd().ok()?, bo.stride(), bo.offset(0)))
    }

    pub(crate) fn over_forget(&self) {
        self.over_buffers.clear(&self.drm_output.drm_device);
    }
}

impl raw_window_handle::HasWindowHandle for GbmDisplay {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Ok(unsafe {
            let gbm_surface_handle = raw_window_handle::GbmWindowHandle::new(
                std::ptr::NonNull::from(&*self.gbm_surface.as_raw()).cast(),
            );

            raw_window_handle::WindowHandle::borrow_raw(raw_window_handle::RawWindowHandle::Gbm(
                gbm_surface_handle,
            ))
        })
    }
}

impl raw_window_handle::HasDisplayHandle for GbmDisplay {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(unsafe {
            let gbm_display_handle = raw_window_handle::GbmDisplayHandle::new(
                std::ptr::NonNull::from(&*self.gbm_device.as_raw()).cast(),
            );

            raw_window_handle::DisplayHandle::borrow_raw(raw_window_handle::RawDisplayHandle::Gbm(
                gbm_display_handle,
            ))
        })
    }
}
