//! Everything the application can do from the keyboard or the command palette.
//!
//! Workspace bindings are off while a guest's screen has the keyboard (`!Console`), so the
//! guest gets every key; there, Ctrl+Alt+G gives the keyboard back, as a "host key" does in
//! other virtual machine managers.

use gpui::{App, KeyBinding, actions};

actions!(
    virtualcube,
    [
        CommandPalette,
        ToggleSidebar,
        ToggleZoom,
        NewMachine,
        CloseTab,
        NextTab,
        PreviousTab,
        OpenSettings,
        OpenScreen,
        OpenHost,
        OpenWelcome,
        StartMachine,
        ShutDownMachine,
        TurnOffMachine,
        PauseMachine,
        ResetMachine,
        ToggleHeadsetView,
        Rescan,
        ReleaseKeyboard,
        ToggleFullscreen,
        Quit,
    ]
);

actions!(palette, [SelectNext, SelectPrevious, Confirm, Dismiss]);

/// The workspace's key bindings, Zed's where Zed has the same action.
pub const BINDINGS: &[(&str, &str)] = &[
    ("ctrl-shift-p", "Command palette"),
    ("ctrl-b", "Toggle sidebar"),
    ("shift-escape", "Zoom"),
    ("ctrl-n", "New machine"),
    ("ctrl-w", "Close tab"),
    ("ctrl-,", "Settings"),
    ("ctrl-enter", "Start"),
    ("ctrl-alt-g", "Release keyboard"),
];

pub fn bind_keys(cx: &mut App) {
    let ws = Some("Workspace && !Console");
    let console = Some("Console");
    let palette = Some("CommandPalette");
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-p", CommandPalette, ws),
        KeyBinding::new("f1", CommandPalette, ws),
        KeyBinding::new("ctrl-b", ToggleSidebar, ws),
        KeyBinding::new("shift-escape", ToggleZoom, ws),
        KeyBinding::new("ctrl-n", NewMachine, ws),
        KeyBinding::new("ctrl-w", CloseTab, ws),
        KeyBinding::new("ctrl-tab", NextTab, ws),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, ws),
        KeyBinding::new("ctrl-pagedown", NextTab, ws),
        KeyBinding::new("ctrl-pageup", PreviousTab, ws),
        KeyBinding::new("ctrl-,", OpenSettings, ws),
        KeyBinding::new("ctrl-enter", StartMachine, ws),
        KeyBinding::new("f11", ToggleFullscreen, ws),
        KeyBinding::new("ctrl-q", Quit, ws),
        // While the guest has the keyboard, only chords no guest needs.
        KeyBinding::new("ctrl-alt-g", ReleaseKeyboard, console),
        KeyBinding::new("ctrl-alt-p", CommandPalette, console),
        KeyBinding::new("ctrl-alt-f", ToggleFullscreen, console),
        KeyBinding::new("ctrl-alt-z", ToggleZoom, console),
        KeyBinding::new("down", SelectNext, palette),
        KeyBinding::new("up", SelectPrevious, palette),
        KeyBinding::new("ctrl-n", SelectNext, palette),
        KeyBinding::new("ctrl-p", SelectPrevious, palette),
        KeyBinding::new("enter", Confirm, palette),
        KeyBinding::new("escape", Dismiss, palette),
    ]);
}
