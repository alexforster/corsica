// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::any;
use std::cell;
use std::mem;
use std::rc;
use std::sync;
use std::time;

use objc2::rc as objc_rc;
use objc2_app_kit as app;
use objc2_app_kit::NSAppearanceCustomization;
use raw_window_handle::HasWindowHandle;
use thiserror::Error;
use winit::application::ApplicationHandler;
use winit::event;
use winit::event_loop;
use winit::window as winit_window;

use super::super::accessibility;
use super::super::appearance;
use super::super::drawing;
use super::super::interaction;
use super::super::native;
use super::super::target;
use super::delivery;
use crate::Contrast;
use crate::Dispatcher;
use crate::Theme;
use crate::View;
use crate::form;

type Subscribe<VM> = Box<dyn FnOnce(Dispatcher<VM>) -> Box<dyn any::Any>>;

enum ThemeSource<VM> {
    Static(Theme),
    Derived(fn(&VM) -> Theme),
}

impl<VM> ThemeSource<VM> {
    fn resolve(&self, form: &form::Form<VM>) -> Theme {
        match self {
            Self::Static(theme) => *theme,
            Self::Derived(read) => form.read(read).normalized(),
        }
    }
}

/// Failure starting, running, or rendering a macOS window.
#[derive(Debug, Error)]
#[error(transparent)]
pub struct WindowError(#[from] WindowErrorKind);

#[derive(Debug, Error)]
enum WindowErrorKind {
    #[error("a macOS window must run on the process main thread")]
    NotMainThread,
    #[error("winit did not supply an AppKit content view")]
    UnsupportedWindowHandle,
    #[error("event loop error: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("window creation failed: {0}")]
    Os(#[from] winit::error::OsError),
    #[error("window handle error: {0}")]
    Handle(#[from] raw_window_handle::HandleError),
    #[error("graphics initialization failed: {0}")]
    DrawingInit(#[from] drawing::DrawingInitError),
    #[error("graphics error: {0}")]
    MetalAccessRevoked(#[from] drawing::MetalAccessRevoked),
}

impl From<winit::error::EventLoopError> for WindowError {
    fn from(error: winit::error::EventLoopError) -> Self {
        Self(error.into())
    }
}

impl From<winit::error::OsError> for WindowError {
    fn from(error: winit::error::OsError) -> Self {
        Self(error.into())
    }
}

impl From<raw_window_handle::HandleError> for WindowError {
    fn from(error: raw_window_handle::HandleError) -> Self {
        Self(error.into())
    }
}

impl From<drawing::DrawingInitError> for WindowError {
    fn from(error: drawing::DrawingInitError) -> Self {
        Self(error.into())
    }
}

impl From<drawing::MetalAccessRevoked> for WindowError {
    fn from(error: drawing::MetalAccessRevoked) -> Self {
        Self(error.into())
    }
}

/// One view and its owned ViewModel, ready to mount on the main thread.
pub struct Window<V: View> {
    view: V,
    view_model: V::ViewModel,
    theme: ThemeSource<V::ViewModel>,
    subscribe: Option<Subscribe<V::ViewModel>>,
}

impl<V: View> Window<V>
where
    V::ViewModel: 'static,
{
    /// Configure a macOS window without starting an event loop.
    /// Starts with a default logical size that grows to the form's computed minimum.
    pub fn new(view: V, view_model: V::ViewModel) -> Self {
        Self { view, view_model, theme: ThemeSource::Static(Theme::default()), subscribe: None }
    }

    /// Set a fixed theme for this window. Replaces any previously configured theme source.
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = ThemeSource::Static(theme.normalized());
        self
    }

    /// Derive the window's theme from the current ViewModel on mount and on every refresh.
    /// Replaces any previously configured theme source.
    pub fn theme_from(mut self, theme: fn(&V::ViewModel) -> Theme) -> Self {
        self.theme = ThemeSource::Derived(theme);
        self
    }

    /// Connect a producer once posting is possible. Runs on the main thread after mount and
    /// before the window becomes visible; its guard is dropped on the UI thread after close.
    /// Calling `on_mount` more than once replaces the previous callback.
    pub fn on_mount<G: 'static>(mut self, subscribe: impl FnOnce(Dispatcher<V::ViewModel>) -> G + 'static) -> Self {
        self.subscribe = Some(Box::new(move |dispatcher| Box::new(subscribe(dispatcher))));
        self
    }

    /// Run on the process main thread until the window closes.
    pub fn run(self) -> Result<(), WindowError>
    where
        V: 'static,
    {
        if objc2::MainThreadMarker::new().is_none() {
            return Err(WindowError(WindowErrorKind::NotMainThread));
        }
        Application::run(self)
    }
}

/// Current inputs to the native controls, accessibility tree, and drawing child. These
/// can advance while Metal has no drawable; only Drawing records a successful submission.
#[derive(Default)]
struct Projection {
    values: Vec<form::Value>,
    changed: Vec<bool>,
    frames: rc::Rc<Vec<form::Frame>>,
    measurements: Vec<form::LeafMeasurement>,
    reposition_content: Vec<bool>,
    minimum: Option<[f32; 2]>,
    available: [f32; 2],
    canvas: [f32; 2],
    scale: f64,
    focus: Option<target::Target>,
    window_focused: bool,
    pressed: Option<target::Target>,
    frame_revision: u64,
    retry: Option<time::Instant>,
}

impl Projection {
    fn new(values: Vec<form::Value>) -> Self {
        let count = values.len();
        Self {
            values,
            changed: vec![true; count],
            measurements: vec![form::LeafMeasurement::default(); count],
            reposition_content: vec![false; count],
            ..Default::default()
        }
    }

    fn bump_revision(&mut self) {
        self.frame_revision += 1;
    }

    fn clear_retry(&mut self) {
        self.retry = None;
    }

    fn schedule_retry(&mut self, after: time::Duration) {
        self.retry = Some(time::Instant::now() + after);
    }

    fn is_retry_pending(&self) -> bool {
        self.retry.is_some_and(|when| when > time::Instant::now())
    }
}

struct Mount<VM: 'static> {
    delivery: delivery::MountDelivery<VM>,
    guard: Option<Box<dyn any::Any>>,
    input: rc::Rc<cell::RefCell<interaction::Interaction<VM>>>,
    theme_source: ThemeSource<VM>,
    theme: Theme,
    resolved: appearance::ResolvedTheme,
    projection: Projection,
    // Drop adapter before the subclassed view; drop views before their winit window.
    ax: accessibility::Accessibility,
    drawing: drawing::Drawing,
    native: native::Native,
    window: winit_window::Window,
}

impl<VM: 'static> Mount<VM> {
    fn open<V: View<ViewModel = VM>>(
        settings: Window<V>,
        events: &event_loop::ActiveEventLoop,
        delivery: delivery::MountDelivery<VM>,
    ) -> Result<Self, WindowError> {
        let window = events.create_window(
            winit_window::Window::default_attributes()
                .with_title("Corsica")
                .with_inner_size(winit::dpi::LogicalSize::new(460., 140.))
                .with_visible(false)
                .with_active(false),
        )?;
        let raw_window_handle::RawWindowHandle::AppKit(content) = window.window_handle()?.as_raw() else {
            return Err(WindowError(WindowErrorKind::UnsupportedWindowHandle));
        };
        let form = form::Form::new(settings.view.build(), settings.view_model);
        let theme = settings.theme.resolve(&form);
        let values = form.snapshot();
        let dispatcher = delivery.dispatcher();
        let subscription = settings.subscribe.map(|subscribe| (subscribe, dispatcher.clone()));
        let input = rc::Rc::new(cell::RefCell::new(interaction::Interaction::new(form, dispatcher)));
        let weak = rc::Rc::downgrade(&input);
        // SAFETY: The winit window owns this live AppKit content view. Retain it before leaving the handle boundary.
        let parent = unsafe { objc_rc::Retained::retain(content.ns_view.cast::<app::NSView>().as_ptr()) }
            .expect("AppKitWindowHandle supplies a non-null NSView");
        let unmounted = native::UnmountedNative::new(
            parent,
            move |event| {
                if let Some(input) = weak.upgrade() {
                    input.borrow_mut().handle_input(event);
                }
            },
            delivery.deferred_input_handler(),
            delivery.wake_handler(),
        );
        // SAFETY: This unattached canvas has not appeared in a window or answered any accessibility queries.
        let ax =
            unsafe { accessibility::Accessibility::new(unmounted.canvas(), &values, delivery.accessibility_handler()) };
        let drawing = drawing::Drawing::new(unmounted.canvas())?;
        let effective_appearance = unmounted.canvas().effectiveAppearance();
        let resolved = Self::resolve(&theme, &effective_appearance);
        let native = unmounted.mount(&values, &resolved, ax.contribution_order());
        let projection = Projection::new(values);
        let mut mount = Self {
            delivery,
            guard: None,
            input,
            theme_source: settings.theme,
            theme,
            resolved,
            projection,
            ax,
            drawing,
            native,
            window,
        };
        mount.flush()?;
        mount.native.focus_initial(&mount.projection.values);
        if let Some((subscribe, dispatcher)) = subscription {
            mount.guard = Some(subscribe(dispatcher));
        }
        Ok(mount)
    }

    fn window_id(&self) -> winit_window::WindowId {
        self.window.id()
    }

    fn control_flow(&self) -> event_loop::ControlFlow {
        if self.input.borrow().is_dirty() {
            event_loop::ControlFlow::Poll
        } else {
            self.projection.retry.map_or(event_loop::ControlFlow::Wait, event_loop::ControlFlow::WaitUntil)
        }
    }

    fn handle_user_event(&mut self, event: delivery::Event<VM>) {
        let Some(delivery) = self.delivery.receive(event) else { return };
        match delivery {
            delivery::Delivery::Write(update) => self.input.borrow_mut().update_model(update),
            delivery::Delivery::NativeInput(input) => self.input.borrow_mut().handle_input(input),
            delivery::Delivery::Accessible(accessibility::Action::Press(target)) => {
                if let Some(action) = self.native.activation(target) {
                    self.input.borrow_mut().handle_input(native::Input::Activate(action));
                }
            }
            delivery::Delivery::Accessible(accessibility::Action::Check { target, checked }) => {
                self.input
                    .borrow_mut()
                    .handle_input(native::Input::Activate(interaction::Activation::Check(target.id, checked)));
            }
            delivery::Delivery::Accessible(accessibility::Action::Focus(target)) => {
                let enabled = self.input.borrow().allows(target);
                if enabled {
                    self.native.focus_target(target);
                    self.input.borrow_mut().mark_dirty();
                }
            }
        }
    }

    /// Process a window event. Returns `true` if the window should close.
    fn handle_window_event(&mut self, window_event: event::WindowEvent) -> bool {
        match window_event {
            event::WindowEvent::CloseRequested | event::WindowEvent::Destroyed => return true,
            event::WindowEvent::Focused(false) => self.input.borrow_mut().deactivate(),
            event::WindowEvent::RedrawRequested => {
                self.projection.bump_revision();
                self.input.borrow_mut().mark_dirty();
            }
            event::WindowEvent::Resized(_)
            | event::WindowEvent::ScaleFactorChanged { .. }
            | event::WindowEvent::Focused(true) => self.input.borrow_mut().mark_dirty(),
            _ => (),
        }
        false
    }

    fn resolve(theme: &Theme, effective_appearance: &app::NSAppearance) -> appearance::ResolvedTheme {
        let increased_contrast = match theme.contrast {
            Contrast::Standard => false,
            Contrast::Increased => true,
            // A named "accessibility" appearance can alias ordinary Aqua. The
            // workspace preference, not the name of a color scheme, expresses user intent.
            Contrast::System => app::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast(),
        };
        appearance::ResolvedTheme::new(theme, effective_appearance, increased_contrast)
    }

    fn resolve_theme_if_changed(&mut self, refresh_requested: bool) -> Option<appearance::ResolvedTheme> {
        let appearance_changed = self.native.take_appearance_change();
        let next_theme =
            if refresh_requested { self.theme_source.resolve(self.input.borrow().form()) } else { self.theme };
        if !appearance_changed && next_theme == self.theme {
            return None;
        }
        let resolved = Self::resolve(&next_theme, &self.native.canvas().effectiveAppearance());
        self.theme = next_theme;
        Some(mem::replace(&mut self.resolved, resolved))
    }

    fn flush(&mut self) -> Result<(), drawing::MetalAccessRevoked> {
        let refresh_requested = self.input.borrow_mut().take_dirty();
        let resize = self.native.canvas().inLiveResize().then(drawing::ResizeTransaction::begin);
        let previous_theme = self.resolve_theme_if_changed(refresh_requested);
        let native_layout_changed = self.native.take_layout_change();
        if refresh_requested || previous_theme.is_some() || native_layout_changed {
            let projection = &mut self.projection;
            if refresh_requested {
                // AppKit can reenter. Refresh owned values and end the model borrow first.
                self.input.borrow().form().refresh(&mut projection.values, &mut projection.changed);
                self.native.reconcile(&projection.values);
            } else {
                projection.changed.fill(false);
            }

            let frames_recomputed = self.update_layout(previous_theme.as_ref());
            self.publish_presentation(frames_recomputed, previous_theme.as_ref());
        }
        // Retry the latest projection even when no presentation inputs changed.
        self.submit_frame_if_needed(resize.as_ref())
    }

    /// Update the window minimum before reading bounds, then place native views.
    /// Returns whether the form's frames were recomputed.
    fn update_layout(&mut self, previous_theme: Option<&appearance::ResolvedTheme>) -> bool {
        let projection = &mut self.projection;
        let initial = projection.minimum.is_none();
        let spacing_changed = previous_theme.is_some_and(|old| old.theme().spacing != self.theme.spacing);
        let mut preferred_changed = initial || spacing_changed;
        let mut usable_changed = false;
        for (id, value) in projection.values.iter().enumerate() {
            let effects =
                previous_theme.map_or_else(Default::default, |old| self.native.apply_theme(id, old, &self.resolved));
            projection.reposition_content[id] = effects.place;
            if initial
                || effects.measure
                || self.native.needs_measurement(id)
                || (projection.changed[id] && drawing::Drawing::value_affects_measurement(value))
            {
                let measured_size = self.native.measure(id, &self.theme).unwrap_or_else(|| {
                    let size = self
                        .drawing
                        .measure(id, value, &self.theme)
                        .expect("non-native leaves are measured by Drawing");
                    native::MeasuredSize { preferred: size, usable: size }
                });
                let measured = &mut projection.measurements[id];
                preferred_changed |= measured.preferred != measured_size.preferred;
                usable_changed |= measured.usable != measured_size.usable;
                *measured = form::LeafMeasurement { preferred: measured_size.preferred, usable: measured_size.usable };
            }
        }
        if preferred_changed || usable_changed {
            let minimum =
                self.input.borrow_mut().form_mut().minimum_size(&projection.measurements, &self.theme.spacing);
            if projection.minimum != Some(minimum) {
                projection.minimum = Some(minimum);
                self.window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(minimum[0], minimum[1])));
            }
        }
        // Installing a larger minimum can synchronously grow the content area.
        let available = self.window.inner_size().to_logical::<f32>(self.window.scale_factor());
        let available = [available.width, available.height];
        let frames_recomputed = preferred_changed || available != projection.available;
        if frames_recomputed {
            projection.frames = rc::Rc::new(self.input.borrow_mut().form_mut().layout(
                available,
                &projection.measurements,
                &self.theme.spacing,
            ));
            projection.available = available;
        }
        if frames_recomputed || projection.reposition_content.iter().any(|&reposition| reposition) {
            self.native.apply_layout(rc::Rc::clone(&projection.frames), &projection.reposition_content, &self.theme);
        }
        frames_recomputed
    }

    fn publish_presentation(&mut self, frames_recomputed: bool, previous_theme: Option<&appearance::ResolvedTheme>) {
        let projection = &mut self.projection;
        let focus = self.native.focused_target();
        let window_focused = self.window.has_focus();
        let pressed = self.input.borrow().pressed();
        let scale = self.window.scale_factor();
        let canvas = self.native.canvas_size();
        if frames_recomputed
            || focus != projection.focus
            || window_focused != projection.window_focused
            || pressed != projection.pressed
            || scale != projection.scale
            || canvas != projection.canvas
            || previous_theme.is_some_and(|old| old.affects_paint(&self.resolved))
            || projection
                .values
                .iter()
                .zip(&projection.changed)
                .any(|(value, &changed)| changed && drawing::Drawing::value_affects_paint(value))
        {
            projection.bump_revision();
        }
        let radio_layout = super::super::controls::RadioLayout::from_style(&self.theme.choice);
        self.ax.present(&projection.values, &projection.frames, radio_layout, focus, scale, window_focused);
        projection.window_focused = window_focused;
        projection.focus = focus;
        projection.pressed = pressed;
        projection.scale = scale;
        projection.canvas = canvas;
    }

    fn submit_frame_if_needed(
        &mut self,
        resize: Option<&drawing::ResizeTransaction>,
    ) -> Result<(), drawing::MetalAccessRevoked> {
        let projection = &mut self.projection;
        if projection.canvas.contains(&0.) {
            projection.clear_retry(); // Restoring bounds will invalidate the canvas; don't wake a zero-sized layer.
            return Ok(());
        }
        if self.drawing.submitted_revision() == Some(projection.frame_revision) || projection.is_retry_pending() {
            return Ok(());
        }
        let frame = drawing::FrameRequest {
            resolved: &self.resolved,
            revision: projection.frame_revision,
            values: &projection.values,
            frames: &projection.frames,
            focus: projection.focus.filter(|_| projection.window_focused),
            pressed: projection.pressed,
            size: projection.canvas,
            scale: projection.scale,
        };
        let result = self.drawing.draw(frame, resize);
        if matches!(result, Ok(drawing::DrawResult::Retry)) {
            projection.schedule_retry(time::Duration::from_millis(16));
        } else {
            projection.clear_retry();
        }
        result.map(|_| ())
    }
}

impl<VM: 'static> Drop for Mount<VM> {
    fn drop(&mut self) {
        self.delivery.close();
        drop(self.guard.take());
    }
}

struct Application<V: View>
where
    V::ViewModel: 'static,
{
    settings: Option<Window<V>>,
    mount: Option<Mount<V::ViewModel>>,
    proxy: sync::Arc<event_loop::EventLoopProxy<delivery::Event<V::ViewModel>>>,
    failure: Option<WindowError>,
}

impl<V: View + 'static> Application<V>
where
    V::ViewModel: 'static,
{
    fn new(settings: Window<V>, proxy: event_loop::EventLoopProxy<delivery::Event<V::ViewModel>>) -> Self {
        Self { settings: Some(settings), mount: None, proxy: sync::Arc::new(proxy), failure: None }
    }

    fn run(settings: Window<V>) -> Result<(), WindowError> {
        let events = event_loop::EventLoop::with_user_event().build()?;
        let mut app = Self::new(settings, events.create_proxy());
        events.run_app(&mut app)?;
        app.mount.take();
        app.failure.map_or(Ok(()), Err)
    }

    fn mount_initial_window(&mut self, events: &event_loop::ActiveEventLoop) -> Option<&winit_window::Window> {
        let settings = self.settings.take()?;
        self.open(events, settings);
        self.mount.as_ref().map(|mount| &mount.window)
    }

    fn open(&mut self, events: &event_loop::ActiveEventLoop, settings: Window<V>) {
        let delivery = delivery::MountDelivery::new(self.proxy.clone());
        match Mount::open(settings, events, delivery) {
            Ok(mount) => self.mount = Some(mount),
            Err(cause) => self.fail(events, cause),
        }
    }

    fn fail(&mut self, events: &event_loop::ActiveEventLoop, cause: WindowError) {
        self.failure = Some(cause);
        self.close(events);
    }

    fn close(&mut self, events: &event_loop::ActiveEventLoop) {
        self.mount.take();
        events.exit();
    }

    fn control_flow(&self) -> event_loop::ControlFlow {
        self.mount.as_ref().map_or(event_loop::ControlFlow::Wait, Mount::control_flow)
    }
}

impl<V: View + 'static> ApplicationHandler<delivery::Event<V::ViewModel>> for Application<V>
where
    V::ViewModel: 'static,
{
    fn resumed(&mut self, events: &event_loop::ActiveEventLoop) {
        if let Some(window) = self.mount_initial_window(events) {
            window.set_visible(true);
            window.focus_window();
        }
    }

    fn user_event(&mut self, _: &event_loop::ActiveEventLoop, event: delivery::Event<V::ViewModel>) {
        if let Some(mount) = self.mount.as_mut() {
            mount.handle_user_event(event);
        }
    }

    fn window_event(
        &mut self,
        events: &event_loop::ActiveEventLoop,
        id: winit_window::WindowId,
        window_event: event::WindowEvent,
    ) {
        let Some(mount) = self.mount.as_mut().filter(|mount| mount.window_id() == id) else {
            return;
        };
        if mount.handle_window_event(window_event) {
            self.close(events);
        }
    }

    fn about_to_wait(&mut self, events: &event_loop::ActiveEventLoop) {
        if let Some(mount) = &mut self.mount
            && let Err(cause) = mount.flush()
        {
            self.fail(events, cause.into());
            return;
        }
        events.set_control_flow(self.control_flow());
    }
}
