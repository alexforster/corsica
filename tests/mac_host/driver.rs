use winit::platform::macos::ActivationPolicy;
use winit::platform::macos::EventLoopBuilderExtMacOS;

use super::*;

/// The real event loop dispatches to the real application. Only this driver inserts
/// observations at idle boundaries or a native edit between two posted writes.
struct Driver<V: View, F>
where
    V::ViewModel: 'static,
{
    app: Application<V>,
    step: F,
    edit_after_write: Option<(usize, &'static str)>,
}

pub(super) fn run_fixture<V, F>(settings: Window<V>, step: F) -> Result<(), WindowError>
where
    V: View + 'static,
    V::ViewModel: 'static,
    F: FnMut(&mut Application<V>, &event_loop::ActiveEventLoop, &mut Option<(usize, &'static str)>),
{
    let events = event_loop::EventLoop::with_user_event()
        .with_activation_policy(ActivationPolicy::Prohibited)
        .with_activate_ignoring_other_apps(false)
        .with_default_menu(false)
        .build()?;
    let app = Application::new(settings, events.create_proxy());
    let mut driver = Driver { app, step, edit_after_write: None };
    events.run_app(&mut driver)?;
    driver.app.mount.take();
    driver.app.failure.map_or(Ok(()), Err)
}

impl<V, F> ApplicationHandler<delivery::Event<V::ViewModel>> for Driver<V, F>
where
    V: View + 'static,
    V::ViewModel: 'static,
    F: FnMut(&mut Application<V>, &event_loop::ActiveEventLoop, &mut Option<(usize, &'static str)>),
{
    fn resumed(&mut self, events: &event_loop::ActiveEventLoop) {
        // Mount the real window, but never show it or take desktop focus.
        self.app.mount_initial_window(events);
    }
    fn user_event(&mut self, events: &event_loop::ActiveEventLoop, event: delivery::Event<V::ViewModel>) {
        let write = event.is_model_write();
        self.app.user_event(events, event);
        if write && let Some((id, text)) = self.edit_after_write.take() {
            self.app.mount.as_ref().unwrap().native.editor_replace(id, text);
        }
    }
    fn window_event(
        &mut self,
        events: &event_loop::ActiveEventLoop,
        id: winit_window::WindowId,
        event: event::WindowEvent,
    ) {
        self.app.window_event(events, id, event);
    }
    fn about_to_wait(&mut self, events: &event_loop::ActiveEventLoop) {
        self.app.about_to_wait(events);
        (self.step)(&mut self.app, events, &mut self.edit_after_write);
        // A scenario may have changed the retry deadline or replaced the mount.
        events.set_control_flow(self.app.control_flow());
    }
}
