// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::error;
use std::fmt;
use std::marker;

use objc2::rc;
use objc2::runtime;
use objc2_app_kit as app;
use objc2_core_foundation as cf;
use objc2_foundation as ns;
use objc2_metal as metal;
use objc2_metal::MTLCommandBuffer;
use objc2_metal::MTLCommandQueue;
use objc2_metal::MTLDevice;
use objc2_metal::MTLDrawable;
use objc2_metal::MTLTexture;
use objc2_quartz_core as ca;
use objc2_quartz_core::CAMetalDrawable;
use skia_safe as skia;
use skia_safe::gpu;
use skia_safe::textlayout;
use thiserror::Error;

use super::appearance;
use super::controls;
use super::target;
use crate::form;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawResult {
    /// Skia submitted its work and presentation was requested, on the queue or in the resize transaction.
    /// This does not assert that the compositor displayed the frame.
    Submitted,
    /// Wait for the drawing view to acquire space, not for another rendering opportunity.
    Empty,
    /// Nonempty, but no frame was submitted. Schedule another rendering opportunity.
    Retry,
}

/// Failure initializing the Metal / Skia drawing surface.
#[derive(Debug, Error)]
pub enum DrawingInitError {
    /// The system did not provide a Metal device.
    #[error("no Metal device available")]
    MetalDeviceUnavailable,
    /// The device could not supply a command queue.
    #[error("could not create a Metal command queue")]
    CommandQueueCreationFailed,
    /// Skia could not initialize a context for the device and queue.
    #[error("could not create the Skia Metal context")]
    SkiaContextCreationFailed,
}

/// Metal confirmed this process lost access to its device. Retrying on the current queue cannot recover.
#[derive(Debug)]
pub struct MetalAccessRevoked(rc::Retained<ns::NSError>);

impl fmt::Display for MetalAccessRevoked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Metal revoked GPU access: {}", self.0)
    }
}

impl error::Error for MetalAccessRevoked {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        Some(&*self.0)
    }
}

/// Scope native frame changes and drawable presentation to one main-thread CA commit.
/// If AppKit already has a transaction open, this nests inside it; don't flush its transaction.
pub struct ResizeTransaction(marker::PhantomData<*const ()>);

impl ResizeTransaction {
    pub fn begin() -> Self {
        ca::CATransaction::begin();
        ca::CATransaction::setDisableActions(true);
        Self(marker::PhantomData)
    }
}

impl Drop for ResizeTransaction {
    fn drop(&mut self) {
        ca::CATransaction::commit();
    }
}

/// Borrowed inputs for one draw attempt; the native editor, not the drawable, paints textbox text.
/// `values` and `frames` must have equal length. `size` is `[width, height]` in logical points;
/// `scale` is backing pixels per logical point (`> 0.0`).
pub struct FrameRequest<'a> {
    pub revision: u64,
    pub values: &'a [form::Value],
    pub frames: &'a [form::Frame],
    pub resolved: &'a appearance::ResolvedTheme,
    pub focus: Option<target::Target>,
    pub pressed: Option<target::Target>,
    pub size: [f32; 2],
    pub scale: f64,
}

pub struct Drawing {
    context: gpu::DirectContext,
    queue: rc::Retained<runtime::ProtocolObject<dyn MTLCommandQueue>>,
    layer: rc::Retained<ca::CAMetalLayer>,
    submitted: Option<u64>,
    captions: CaptionCache,
}

struct LeafCaptions {
    leaf: Option<Caption>,
    options: Vec<Option<Caption>>,
}

pub struct CaptionCache {
    fonts: textlayout::FontCollection,
    leaves: Vec<LeafCaptions>,
}

pub struct Caption {
    text: String,
    font_size: f32,
    width: f32,
    height: f32,
    glyphs: Option<skia::TextBlob>,
}

pub struct ControlPaint<'a> {
    pub canvas: &'a skia::Canvas,
    pub colors: &'a appearance::Palette,
    pub focus: Option<target::Target>,
    pub pressed: Option<target::Target>,
}

impl Caption {
    fn new(text: &str, font_size: f32, fonts: &textlayout::FontCollection) -> Self {
        let mut text_style = textlayout::TextStyle::new();
        text_style.set_font_families(&["Helvetica Neue"]).set_font_size(font_size);
        let mut style = textlayout::ParagraphStyle::new();
        style.set_text_style(&text_style).set_text_align(textlayout::TextAlign::Left);
        let mut builder = textlayout::ParagraphBuilder::new(&style, fonts.clone());
        let mut paragraph = builder.add_text(text).build();
        paragraph.layout(f32::INFINITY);
        // Retain the shaped runs, not their ink. Paint-only appearance and control-state
        // changes then reuse the measured glyphs, including fallback fonts and bidi positions.
        let mut blob = skia::TextBlobBuilder::new();
        paragraph.visit(|_, run| {
            let Some(run) = run else { return };
            let (glyphs, positions) = blob.alloc_run_pos(run.font(), run.count(), None);
            glyphs.copy_from_slice(run.glyphs());
            let origin = run.origin();
            for (position, offset) in positions.iter_mut().zip(run.positions()) {
                *position = origin + *offset;
            }
        });
        Self {
            text: text.to_owned(),
            font_size,
            width: paragraph.max_intrinsic_width(),
            height: paragraph.height(),
            glyphs: blob.make(),
        }
    }

    /// Draw the shaped caption with `origin` at the paragraph's top-left corner in logical points.
    pub fn paint(&self, canvas: &skia::Canvas, [x, y]: [f32; 2], color: skia::Color) {
        if let Some(blob) = &self.glyphs {
            canvas.draw_text_blob(blob, (x, y), skia::Paint::default().set_color(color));
        }
    }

    /// Ceiling-rounded `[width, height]` in logical points for layout measurement.
    pub fn layout_size(&self) -> [f32; 2] {
        [self.width.ceil(), self.height.ceil()]
    }

    /// Exact unrounded width in logical points, for paint alignment.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Exact unrounded height in logical points, for paint alignment.
    pub fn height(&self) -> f32 {
        self.height
    }
}

impl Drawing {
    pub fn new(view: &app::NSView) -> Result<Self, DrawingInitError> {
        let device = metal::MTLCreateSystemDefaultDevice().ok_or(DrawingInitError::MetalDeviceUnavailable)?;
        let queue = device.newCommandQueue().ok_or(DrawingInitError::CommandQueueCreationFailed)?;
        // SAFETY: These are live MTLDevice and MTLCommandQueue objects. Skia retains both.
        let backend = unsafe {
            gpu::mtl::BackendContext::new(
                rc::Retained::as_ptr(&device) as gpu::mtl::Handle,
                rc::Retained::as_ptr(&queue) as gpu::mtl::Handle,
            )
        };
        let context =
            gpu::direct_contexts::make_metal(&backend, None).ok_or(DrawingInitError::SkiaContextCreationFailed)?;
        let layer = ca::CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(metal::MTLPixelFormat::BGRA8Unorm);
        // Our Skia paints carry sRGB components. Tell the compositor how to match the
        // adjacent color-managed AppKit views, including on a wide-gamut display.
        layer.setColorspace(app::NSColorSpace::sRGBColorSpace().CGColorSpace().as_deref());
        layer.setFramebufferOnly(false);
        layer.setPresentsWithTransaction(false);
        layer.setOpaque(true);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        Ok(Self { context, queue, layer, submitted: None, captions: CaptionCache::new() })
    }

    pub fn submitted_revision(&self) -> Option<u64> {
        self.submitted
    }

    /// Whether a change to `value` can alter its canvas-measured intrinsic size.
    /// Only `Label` text is dynamic after mount; button, checkbox, and radio captions are fixed.
    pub fn value_affects_measurement(value: &form::Value) -> bool {
        matches!(value, form::Value::Label { .. })
    }

    pub fn value_affects_paint(value: &form::Value) -> bool {
        // The canvas paints the frame of native controls, not their contents or selection.
        !matches!(value, form::Value::Textbox { .. } | form::Value::List { .. })
    }

    /// Intrinsic logical `[width, height]` for canvas-drawn controls, or `None` for AppKit-measured controls.
    pub fn measure(&mut self, id: usize, value: &form::Value, theme: &crate::Theme) -> Option<[f32; 2]> {
        match value {
            form::Value::Label { text } => Some(controls::LabelFace::measure(self.captions.get(
                target::Target::leaf(id),
                text,
                theme.window.font_size,
            ))),
            form::Value::Button { name, .. } => Some(controls::ButtonFace::measure(
                self.captions.get(target::Target::leaf(id), name, theme.button.font_size),
                &theme.button,
            )),
            form::Value::Checkbox { name, .. } => Some(controls::CheckboxFace::measure(
                self.captions.get(target::Target::leaf(id), name, theme.choice.font_size),
                &theme.choice,
            )),
            form::Value::RadioGroup { name, rows, .. } => {
                Some(controls::RadioFace::measure(&mut self.captions, id, name, rows, &theme.choice))
            }
            form::Value::Textbox { .. } | form::Value::List { .. } => None,
        }
    }

    /// All geometry is in logical points. The layer texture and scaled canvas are the sole pixel boundary.
    /// An error means Metal confirmed device access was revoked (detected during synchronous live-resize
    /// presentation). A retryable or terminal failure leaves the last submitted revision unchanged.
    pub fn draw(
        &mut self,
        request: FrameRequest<'_>,
        resize: Option<&ResizeTransaction>,
    ) -> Result<DrawResult, MetalAccessRevoked> {
        assert_eq!(request.values.len(), request.frames.len(), "one frame is required per value");
        let Some((drawable, mut surface)) = self.acquire_surface(request.size, request.scale, resize.is_some()) else {
            return Ok(if request.size[0] <= 0.0 || request.size[1] <= 0.0 {
                DrawResult::Empty
            } else {
                DrawResult::Retry
            });
        };
        self.paint_controls(surface.canvas(), &request);
        if self.context.flush_and_submit().is_err() {
            return Ok(DrawResult::Retry);
        }
        drop(surface);
        let result = self.present(&drawable, resize.is_some())?;
        if result == DrawResult::Submitted {
            self.submitted = Some(request.revision);
        }
        Ok(result)
    }

    fn acquire_surface(
        &mut self,
        size: [f32; 2],
        scale: f64,
        synchronous: bool,
    ) -> Option<(rc::Retained<runtime::ProtocolObject<dyn CAMetalDrawable>>, skia::Surface)> {
        if size[0] <= 0.0 || size[1] <= 0.0 {
            return None;
        }
        if self.layer.presentsWithTransaction() != synchronous {
            self.layer.setPresentsWithTransaction(synchronous);
        }
        let pixels = cf::CGSize::new(
            (f64::from(size[0]) * scale).round().max(1.0),
            (f64::from(size[1]) * scale).round().max(1.0),
        );
        if self.layer.contentsScale() != scale {
            self.layer.setContentsScale(scale);
        }
        if self.layer.drawableSize() != pixels {
            self.layer.setDrawableSize(pixels);
        }
        let drawable = self.layer.nextDrawable()?;
        let texture = drawable.texture();
        let dimensions = (texture.width() as i32, texture.height() as i32);
        if dimensions != (pixels.width as i32, pixels.height as i32) {
            return None;
        }
        // SAFETY: TextureInfo retains this drawable's MTLTexture for the wrapped Skia surface.
        let texture_info = unsafe { gpu::mtl::TextureInfo::new(rc::Retained::as_ptr(&texture) as gpu::mtl::Handle) };
        let render_target = gpu::backend_render_targets::make_mtl(dimensions, &texture_info);
        let surface = gpu::surfaces::wrap_backend_render_target(
            &mut self.context,
            &render_target,
            gpu::SurfaceOrigin::TopLeft,
            skia::ColorType::BGRA8888,
            None,
            None,
        )?;
        Some((drawable, surface))
    }

    fn paint_controls(&mut self, canvas: &skia::Canvas, request: &FrameRequest<'_>) {
        let colors = request.resolved.palette();
        let theme = request.resolved.theme();
        canvas.clear(colors.window);
        canvas.scale((request.scale as f32, request.scale as f32));
        let context = ControlPaint { canvas, colors, focus: request.focus, pressed: request.pressed };
        for (id, (value, frame)) in request.values.iter().zip(request.frames).enumerate() {
            let rect = skia::Rect::from_xywh(frame.x, frame.y, frame.width, frame.height);
            if rect.is_empty() {
                continue;
            }
            let saved = canvas.save();
            canvas.clip_rect(rect, None, false);
            match value {
                form::Value::Button { name, enabled } => {
                    controls::ButtonFace::paint(
                        &context,
                        id,
                        *frame,
                        self.captions.get(target::Target::leaf(id), name, theme.button.font_size),
                        *enabled,
                    );
                }
                form::Value::Label { text } => {
                    controls::LabelFace::paint(
                        &context,
                        *frame,
                        self.captions.get(target::Target::leaf(id), text, theme.window.font_size),
                    );
                }
                form::Value::Checkbox { name, checked, enabled } => {
                    controls::CheckboxFace::paint(
                        &context,
                        id,
                        *frame,
                        self.captions.get(target::Target::leaf(id), name, theme.choice.font_size),
                        *checked,
                        *enabled,
                    );
                }
                form::Value::RadioGroup { name, rows, enabled, selected } => {
                    controls::RadioFace::paint(
                        &context,
                        &mut self.captions,
                        controls::RadioGroupView {
                            id,
                            frame: *frame,
                            name,
                            rows,
                            enabled: *enabled,
                            selected: *selected,
                        },
                        &theme.choice,
                    );
                }
                form::Value::Textbox { .. } | form::Value::List { .. } => {
                    request.resolved.frame_layers().paint(
                        canvas,
                        rect,
                        &colors.frame,
                        request.focus == Some(target::Target::leaf(id)),
                    );
                }
            }
            canvas.restore_to_count(saved);
        }
    }

    fn present(
        &self,
        drawable: &rc::Retained<runtime::ProtocolObject<dyn CAMetalDrawable>>,
        synchronous: bool,
    ) -> Result<DrawResult, MetalAccessRevoked> {
        let Some(command) = self.queue.commandBuffer() else { return Ok(DrawResult::Retry) };
        if synchronous {
            // Skia has already committed its rendering buffers on this queue. Scheduling
            // this trailing buffer orders presentation after them without waiting for GPU
            // completion. Present on *this thread* to join the native views' CA transaction.
            command.commit();
            command.waitUntilScheduled();
            if command.status() == metal::MTLCommandBufferStatus::Error {
                return Self::failed_schedule(command.error());
            }
            drawable.present();
        } else {
            let drawable: rc::Retained<runtime::ProtocolObject<dyn metal::MTLDrawable>> = drawable.into();
            command.presentDrawable(&drawable);
            command.commit();
        }
        Ok(DrawResult::Submitted)
    }

    fn failed_schedule(cause: Option<rc::Retained<ns::NSError>>) -> Result<DrawResult, MetalAccessRevoked> {
        // SAFETY: Metal publishes a non-null NSError domain string for command buffers.
        let domain = unsafe { metal::MTLCommandBufferErrorDomain };
        if let Some(cause) = cause
            && cause.code() == metal::MTLCommandBufferError::AccessRevoked.0 as isize
            && cause.domain().isEqualToString(domain)
        {
            return Err(MetalAccessRevoked(cause));
        }
        Ok(DrawResult::Retry)
    }
}

impl CaptionCache {
    fn new() -> Self {
        let mut fonts = textlayout::FontCollection::new();
        fonts.set_default_font_manager(skia::FontMgr::new(), Some("Helvetica Neue"));
        Self { fonts, leaves: Vec::new() }
    }

    /// Return the shaped caption for `target`, reshaping only when `text` or `font_size` changed.
    pub fn get(&mut self, target: target::Target, text: &str, font_size: f32) -> &Caption {
        if self.leaves.len() <= target.id {
            self.leaves.resize_with(target.id + 1, || LeafCaptions { leaf: None, options: Vec::new() });
        }
        let entry = &mut self.leaves[target.id];
        let slot = match target.option {
            None => &mut entry.leaf,
            Some(option) => {
                if entry.options.len() <= option {
                    entry.options.resize_with(option + 1, || None);
                }
                &mut entry.options[option]
            }
        };
        if slot.as_ref().is_none_or(|cached| cached.text != text || cached.font_size != font_size) {
            *slot = Some(Caption::new(text, font_size, &self.fonts));
        }
        slot.as_ref().expect("caption slot was populated above")
    }
}

#[cfg(test)]
#[path = "drawing_test.rs"]
mod tests;
