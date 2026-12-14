//! VirtualCUBE: a virtual machine manager for Linux.

#[cfg(target_os = "linux")]
mod actions;
#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod i18n;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod prefs;
#[cfg(target_os = "linux")]
mod ui;

#[cfg(target_os = "linux")]
fn main() {
    use gpui::{App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    // Every argument either answers and exits, or is an error.
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("VirtualCUBE {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" => {
                println!(
                    "Usage: virtualcube [--version]\n\n\
                     Environment:\n  \
                     VIRTUALCUBE_DECORATIONS=server  let the desktop draw the window's title bar\n  \
                     RUST_LOG=debug                  more detail in the log"
                );
                return;
            }
            other => {
                eprintln!("virtualcube: unknown argument {other:?} (see --help)");
                std::process::exit(2);
            }
        }
    }

    // A panic in a background thread must not leave machines without their CUBE device
    // silently: log it where the user can find it.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default_hook(info);
    }));

    let prefs = prefs::Prefs::load();
    i18n::set(prefs.language);
    let decorations = match std::env::var("VIRTUALCUBE_DECORATIONS").as_deref() {
        Ok("server") => WindowDecorations::Server,
        _ => WindowDecorations::Client,
    };
    gpui_platform::application().with_assets(ui::Assets).run(move |cx: &mut App| {
        ui::text_input::bind_keys(cx);
        actions::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1360.), px(880.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("VirtualCUBE".into()), appears_transparent: true, ..Default::default() }),
            app_id: Some("dev.nercone.VirtualCUBE".into()),
            window_min_size: Some(size(px(960.), px(620.))),
            window_decorations: Some(decorations),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| cx.new(|cx| app::Workspace::new(prefs, window, cx))).detach_and_log_err(cx);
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
