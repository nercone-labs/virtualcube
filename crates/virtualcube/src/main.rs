//! VirtualCUBE: a virtual machine manager for Linux.

#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod console;
#[cfg(target_os = "linux")]
mod text_input;
#[cfg(target_os = "linux")]
mod theme;
#[cfg(target_os = "linux")]
mod widgets;

#[cfg(target_os = "linux")]
fn main() {
    use gpui::{App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("VirtualCUBE {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    gpui_platform::application().run(|cx: &mut App| {
        text_input::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("VirtualCUBE".into()), ..Default::default() }),
            app_id: Some("dev.nercone.VirtualCUBE".into()),
            window_min_size: Some(size(px(900.), px(600.))),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| cx.new(|cx| app::VirtualCube::new(window, cx))).detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("VirtualCUBE runs virtual machines with KVM, on Linux only.");
    std::process::exit(1);
}
