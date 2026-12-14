//! The command palette (Ctrl+Shift+P): every action, and every machine, found by typing a
//! few letters of it, as in Zed.

use super::{State, Workspace};
use crate::actions::*;
use crate::text_input::TextInput;
use crate::ui::{IconName, icon, indicator, kbd, theme};
use gpui::{Action, Context, Entity, FocusHandle, Focusable, SharedString, Subscription, Window, div, prelude::*, px};
use std::rc::Rc;

pub struct Palette {
    input: Entity<TextInput>,
    selected: usize,
    /// Where the keyboard was, to give it back.
    previous_focus: Option<FocusHandle>,
    _changes: Subscription,
}

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

struct Command {
    label: String,
    keys: Option<&'static str>,
    dot: Option<gpui::Hsla>,
    run: Run,
}

fn action<A: Action + Default>(label: &str, keys: Option<&'static str>) -> Command {
    Command { label: label.to_owned(), keys, dot: None, run: Rc::new(|_, window, cx| window.dispatch_action(Box::new(A::default()), cx)) }
}

/// How well `query` matches `text`: its characters in order, ignoring case; earlier, word
/// starting and adjacent matches score higher. `None` when they do not all appear.
pub fn score(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let mut score = 0;
    let mut at = 0;
    let mut last: Option<usize> = None;
    for q in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let found = (at..text.len()).find(|&i| text[i] == q)?;
        score += 10;
        if found == 0 || !text[found - 1].is_alphanumeric() {
            score += 8;
        }
        if last.is_some_and(|l| l + 1 == found) {
            score += 5;
        }
        score -= (found - at) as i32;
        last = Some(found);
        at = found + 1;
    }
    Some(score)
}

impl Workspace {
    fn commands(&self) -> Vec<Command> {
        let mut out = Vec::new();
        if let Some(id) = self.active_machine() {
            let name = self.entry(id).map(|e| e.config.name.clone()).unwrap_or_default();
            match self.state(id) {
                State::Off => out.push(action::<StartMachine>(&format!("Machine: Start {name}"), Some("ctrl-enter"))),
                State::Starting => {}
                State::Running | State::Paused => {
                    out.push(action::<OpenScreen>(&format!("Machine: Show {name}'s screen"), None));
                    out.push(action::<PauseMachine>(&format!("Machine: {} {name}", if self.state(id) == State::Paused { "Resume" } else { "Pause" }), None));
                    out.push(action::<ShutDownMachine>(&format!("Machine: Shut down {name}"), None));
                    out.push(action::<ResetMachine>(&format!("Machine: Reset {name}"), None));
                    out.push(action::<TurnOffMachine>(&format!("Machine: Turn off {name}"), None));
                    out.push(action::<ToggleHeadsetView>(&format!("VR: Show {name} in the headset (or stop)"), None));
                }
            }
            out.push(action::<OpenSettings>(&format!("Machine: Settings of {name}"), Some("ctrl-,")));
        }
        out.extend([
            action::<NewMachine>("Machine: New", Some("ctrl-n")),
            action::<OpenHost>("Host: Show hardware", None),
            action::<Rescan>("Host: Rescan hardware", None),
            action::<OpenWelcome>("Workspace: Welcome", None),
            action::<ToggleSidebar>("Workspace: Toggle sidebar", Some("ctrl-b")),
            action::<ToggleZoom>("Workspace: Zoom the active tab", Some("shift-escape")),
            action::<CloseTab>("Workspace: Close tab", Some("ctrl-w")),
            action::<NextTab>("Workspace: Next tab", Some("ctrl-tab")),
            action::<PreviousTab>("Workspace: Previous tab", Some("ctrl-shift-tab")),
            action::<ToggleFullscreen>("Window: Toggle full screen", Some("f11")),
            action::<Quit>("VirtualCUBE: Quit", Some("ctrl-q")),
        ]);
        for e in &self.entries {
            let id = e.config.id;
            let state = self.state(id);
            out.push(Command {
                label: format!("Go to: {}", e.config.name),
                keys: None,
                dot: Some(state.color()),
                run: Rc::new(move |this, window, cx| this.select_machine(id, window, cx)),
            });
        }
        out
    }

    fn matches(&self, cx: &Context<Self>) -> Vec<Command> {
        let Some(p) = &self.palette else { return Vec::new() };
        let query = p.input.read(cx).text();
        let mut scored: Vec<(i32, usize, Command)> =
            self.commands().into_iter().enumerate().filter_map(|(i, c)| score(&query, &c.label).map(|s| (s, i, c))).collect();
        // Best first; ties keep the list's order.
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, c)| c).collect()
    }

    pub(super) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let input = cx.new(|cx| TextInput::new(cx, "Type a command or a machine's name", "").borderless());
        let changes = cx.observe(&input, |this, _, cx| {
            if let Some(p) = &mut this.palette {
                p.selected = 0;
            }
            cx.notify();
        });
        let previous_focus = window.focused(cx);
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.palette = Some(Palette { input, selected: 0, previous_focus, _changes: changes });
        cx.notify();
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.palette.take() {
            match p.previous_focus {
                Some(f) => window.focus(&f, cx),
                None => window.focus(&self.focus, cx),
            }
        }
        cx.notify();
    }

    fn confirm_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.palette.as_ref().map(|p| p.selected).unwrap_or(0);
        let command = self.matches(cx).into_iter().nth(selected);
        self.close_palette(window, cx);
        if let Some(c) = command {
            (c.run)(self, window, cx);
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.matches(cx).len();
        if let Some(p) = &mut self.palette
            && count > 0
        {
            p.selected = (p.selected as isize + delta).rem_euclid(count as isize) as usize;
            cx.notify();
        }
    }

    pub(super) fn render_palette(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = self.palette.as_ref()?;
        let input = p.input.clone();
        let selected = p.selected;
        let matches = self.matches(cx);
        let items = matches.iter().enumerate().take(14).map(|(i, c)| {
            let run = c.run.clone();
            div()
                .id(SharedString::from(format!("cmd-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(28.))
                .mx_1()
                .rounded(px(4.))
                .cursor_pointer()
                .when(i == selected, |d| d.bg(theme::element_selected()))
                .when(i != selected, |d| d.hover(|s| s.bg(theme::element_hover())))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_palette(window, cx);
                    run(this, window, cx);
                }))
                .when_some(c.dot, |d, color| d.child(indicator(color)))
                .child(div().flex_1().truncate().child(c.label.clone()))
                .when_some(c.keys, |d, k| d.child(kbd(k)))
        });
        let empty = matches.is_empty().then(|| div().px_3().py_2().text_color(theme::text_muted()).child("No matching commands"));
        Some(
            div()
                .id("palette-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| this.close_palette(window, cx)))
                .child(
                    div()
                        .id("palette")
                        .key_context("CommandPalette")
                        .mt(px(56.))
                        .w(px(580.))
                        .max_h(px(480.))
                        .flex()
                        .flex_col()
                        .bg(theme::elevated())
                        .border_1()
                        .border_color(theme::border())
                        .rounded(px(6.))
                        .shadow_lg()
                        .overflow_hidden()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
                        .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(-1, cx)))
                        .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm_palette(window, cx)))
                        .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_palette(window, cx)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(theme::border_variant())
                                .child(icon(IconName::Search, theme::text_muted()))
                                .child(div().flex_1().child(input)),
                        )
                        .child(div().id("palette-list").py_1().flex().flex_col().overflow_y_scroll().children(items).children(empty)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn fuzzy() {
        assert!(score("mn", "Machine: New").is_some());
        assert!(score("nm", "Machine: New").is_none());
        assert!(score("xyz", "Machine: New").is_none());
        assert!(score("start", "Machine: Start Fedora").unwrap() > score("start", "Workspace: Toggle sidebar").unwrap_or(i32::MIN));
        assert!(score("fed", "Go to: Fedora").unwrap() > score("fed", "Go to: Windows (fast, editable)").unwrap_or(i32::MIN));
        assert_eq!(score("", "anything"), Some(0));
    }
}
