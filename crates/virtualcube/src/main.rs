//! VirtualCUBE: a virtual machine manager for Linux.

#[cfg(target_os = "linux")]
mod actions;
#[cfg(target_os = "linux")]
mod console;
#[cfg(target_os = "linux")]
mod text_input;
#[cfg(target_os = "linux")]
mod ui;
#[cfg(target_os = "linux")]
mod workspace;

#[cfg(target_os = "linux")]
fn main() {
    use gpui::{App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    match std::env::args().nth(1).as_deref() {
        Some("--version") => {
            println!("VirtualCUBE {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help") => {
            println!("Usage: virtualcube [--version]\n\nSet VIRTUALCUBE_DECORATIONS=server to let the desktop draw the window's title bar.");
            return;
        }
        _ => {}
    }
    // The title bar is drawn by VirtualCUBE, like Zed's; a desktop that insists on its own
    // decorations (or the user, with VIRTUALCUBE_DECORATIONS=server) gets them instead, and
    // the title bar remains as a toolbar.
    let decorations = match std::env::var("VIRTUALCUBE_DECORATIONS").as_deref() {
        Ok("server") => WindowDecorations::Server,
        _ => WindowDecorations::Client,
    };
    gpui_platform::application().with_assets(ui::Assets).run(move |cx: &mut App| {
        text_input::bind_keys(cx);
        actions::bind_keys(cx);
        cx.on_action(|_: &actions::Quit, cx| cx.quit());
        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("VirtualCUBE".into()), appears_transparent: true, ..Default::default() }),
            app_id: Some("dev.nercone.VirtualCUBE".into()),
            window_min_size: Some(size(px(900.), px(600.))),
            window_decorations: Some(decorations),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| cx.new(|cx| workspace::Workspace::new(window, cx))).detach_and_log_err(cx);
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
