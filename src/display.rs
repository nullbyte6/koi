//! Placement and zoom of the application window.

use slint::platform::WindowEvent;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};
use slint::winit_030::winit::monitor::MonitorHandle;
use slint::winit_030::winit::window::Window as WinitWindow;
use slint::{PlatformError, Window};

/// Waits for the native window, centers it on its monitor and maximizes it.
///
/// Centering first means that restoring the window leaves it in the middle of the screen.
pub async fn open_maximized(window: &Window) -> Result<(), PlatformError> {
    let native: std::sync::Arc<WinitWindow> = window.winit_window().await?;
    if let Some(monitor) = native.current_monitor() {
        center(&native, &monitor);
    }
    window.set_maximized(true);
    Ok(())
}

/// Scales the whole interface by `percent` on top of the scaling of the monitor.
pub fn apply_zoom(window: &Window, percent: u32) {
    let Some(monitor_scale) =
        window.with_winit_window(|native: &WinitWindow| native.scale_factor())
    else {
        return;
    };
    let scale_factor: f32 = monitor_scale as f32 * percent as f32 / 100.0;
    let size: slint::PhysicalSize = window.size();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
    window.dispatch_event(WindowEvent::Resized {
        size: size.to_logical(scale_factor),
    });
}

/// Moves the window to the middle of a monitor.
fn center(window: &WinitWindow, monitor: &MonitorHandle) {
    let screen: PhysicalSize<u32> = monitor.size();
    let size: PhysicalSize<u32> = window.outer_size();
    let origin: PhysicalPosition<i32> = monitor.position();
    let offset = |screen_length: u32, window_length: u32| -> i32 {
        (screen_length.saturating_sub(window_length) / 2) as i32
    };
    window.set_outer_position(PhysicalPosition::new(
        origin.x + offset(screen.width, size.width),
        origin.y + offset(screen.height, size.height),
    ));
}
