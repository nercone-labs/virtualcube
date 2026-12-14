//! Everything the application can do from the keyboard or the command palette.
//!
//! The window's bindings are off while a guest's screen has the keyboard (`!Screen`), so the
//! guest gets every key; there, only chords no guest needs are VirtualCUBE's, with
//! Ctrl+Alt+G (the "host key") giving the keyboard back.

use gpui::{App, KeyBinding, actions};

actions!(
    virtualcube,
    [
        CommandPalette,
        ToggleSidebar,
        GoLibrary,
        GoHost,
        GoPreferences,
        GoBack,
        NewMachine,
        ShowScreen,
        ShowOverview,
        ShowSettings,
        StartMachine,
        ShutDownMachine,
        RestartMachine,
        TurnOffMachine,
        PauseMachine,
        ResetMachine,
        SendCtrlAltDel,
        ToggleHeadsetView,
        ToggleScaling,
        Rescan,
        ReleaseKeyboard,
        ToggleFullscreen,
        NextMachine,
        PreviousMachine,
        Quit,
    ]
);

actions!(palette, [SelectNext, SelectPrevious, Confirm, Dismiss]);

/// The bindings shown in menus and tooltips.
pub mod keys {
    pub const PALETTE: &str = "ctrl-k";
    pub const SIDEBAR: &str = "ctrl-b";
    pub const NEW: &str = "ctrl-n";
    pub const START: &str = "ctrl-enter";
    pub const RELEASE: &str = "ctrl-alt-g";
    pub const FULLSCREEN: &str = "f11";
    pub const PREFERENCES: &str = "ctrl-,";
    pub const SCREEN: &str = "ctrl-1";
    pub const OVERVIEW: &str = "ctrl-2";
    pub const SETTINGS: &str = "ctrl-3";
}

pub fn bind_keys(cx: &mut App) {
    let app = Some("Workspace && !Screen && !Modal");
    let screen = Some("Screen");
    let palette = Some("CommandPalette");
    let modal = Some("Modal");
    cx.bind_keys([
        KeyBinding::new("ctrl-k", CommandPalette, app),
        KeyBinding::new("ctrl-shift-p", CommandPalette, app),
        KeyBinding::new("f1", CommandPalette, app),
        KeyBinding::new("ctrl-b", ToggleSidebar, app),
        KeyBinding::new("ctrl-n", NewMachine, app),
        KeyBinding::new("ctrl-,", GoPreferences, app),
        KeyBinding::new("ctrl-l", GoLibrary, app),
        KeyBinding::new("alt-left", GoBack, app),
        KeyBinding::new("ctrl-1", ShowScreen, app),
        KeyBinding::new("ctrl-2", ShowOverview, app),
        KeyBinding::new("ctrl-3", ShowSettings, app),
        KeyBinding::new("ctrl-enter", StartMachine, app),
        KeyBinding::new("ctrl-tab", NextMachine, app),
        KeyBinding::new("ctrl-shift-tab", PreviousMachine, app),
        KeyBinding::new("ctrl-pagedown", NextMachine, app),
        KeyBinding::new("ctrl-pageup", PreviousMachine, app),
        KeyBinding::new("f11", ToggleFullscreen, app),
        KeyBinding::new("f5", Rescan, app),
        KeyBinding::new("ctrl-q", Quit, app),
        // While the guest has the keyboard, only chords no guest needs.
        KeyBinding::new("ctrl-alt-g", ReleaseKeyboard, screen),
        KeyBinding::new("ctrl-alt-k", CommandPalette, screen),
        KeyBinding::new("ctrl-alt-f", ToggleFullscreen, screen),
        KeyBinding::new("ctrl-alt-s", ToggleScaling, screen),
        KeyBinding::new("ctrl-alt-end", SendCtrlAltDel, screen),
        KeyBinding::new("down", SelectNext, palette),
        KeyBinding::new("up", SelectPrevious, palette),
        KeyBinding::new("ctrl-n", SelectNext, palette),
        KeyBinding::new("ctrl-p", SelectPrevious, palette),
        KeyBinding::new("enter", Confirm, palette),
        KeyBinding::new("escape", Dismiss, modal),
    ]);
}
