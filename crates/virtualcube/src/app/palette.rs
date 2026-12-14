//! The command palette: every machine and every action, found by typing.

use super::{Pane, Route, State, Workspace};
use crate::actions::*;
use crate::i18n::t;
use crate::ui::text_input::TextInputEvent;
use crate::ui::theme::{self, p};
use crate::ui::{Icon, TextInput, icon, kbd};
use gpui::{Action, AnyElement, Context, Entity, Focusable, FontWeight, MouseButton, SharedString, Subscription, Window, div, prelude::*, px};
use std::rc::Rc;

/// The most items the palette lists; typing narrows them down.
const SHOWN: usize = 50;

pub struct Palette {
    query: Entity<TextInput>,
    selected: usize,
    _subscription: Subscription,
}

type Run = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

struct Item {
    icon: Icon,
    label: SharedString,
    detail: SharedString,
    keys: Option<&'static str>,
    run: Run,
}

fn action(icon: Icon, label: &'static str, keys: Option<&'static str>, a: impl Action + Clone) -> Item {
    Item { icon, label: label.into(), detail: SharedString::default(), keys, run: Rc::new(move |_, window, cx| window.dispatch_action(a.boxed_clone(), cx)) }
}

/// Whether every word of `query` is in `text`, ignoring case.
fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query.split_whitespace().all(|w| text.contains(&w.to_lowercase()))
}

impl Workspace {
    pub(super) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_some() {
            self.focus_route(window, cx);
            cx.notify();
            return;
        }
        let query = cx.new(|cx| TextInput::new(cx, t("Search machines and commands"), "").borderless());
        let sub = cx.subscribe_in(&query, window, |this, _, ev: &TextInputEvent, window, cx| match ev {
            TextInputEvent::Changed => {
                if let Some(p) = &mut this.palette {
                    p.selected = 0;
                }
                cx.notify();
            }
            TextInputEvent::Submit => this.palette_confirm(window, cx),
        });
        let focus = query.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.palette = Some(Palette { query, selected: 0, _subscription: sub });
        cx.notify();
    }

    fn palette_items(&self, cx: &Context<Self>) -> Vec<Item> {
        let query = self.palette.as_ref().map(|p| p.query.read(cx).text()).unwrap_or_default();
        let mut items = Vec::new();
        for e in &self.entries {
            let id = e.config.id;
            let state = self.state(id);
            items.push(Item {
                icon: Icon::Monitor,
                label: e.config.name.clone().into(),
                detail: format!("{} · {}", t("Machine"), state.label()).into(),
                keys: None,
                run: Rc::new(move |this, window, cx| this.open_machine(id, window, cx)),
            });
            if state == State::Off {
                items.push(Item {
                    icon: Icon::Play,
                    label: format!("{}: {}", t("Start"), e.config.name).into(),
                    detail: SharedString::default(),
                    keys: None,
                    run: Rc::new(move |this, window, cx| this.start(id, window, cx)),
                });
            }
            items.push(Item {
                icon: Icon::Sliders,
                label: format!("{}: {}", t("Settings"), e.config.name).into(),
                detail: SharedString::default(),
                keys: None,
                run: Rc::new(move |this, window, cx| this.go(Route::Machine(id, Pane::Settings), window, cx)),
            });
        }
        let current = self.current_machine().map(|id| self.state(id));
        items.extend([
            action(Icon::Plus, t("New machine"), Some(keys::NEW), NewMachine),
            action(Icon::Grid, t("Library"), Some("ctrl-l"), GoLibrary),
            action(Icon::Server, t("Host"), None, GoHost),
            action(Icon::Settings, t("Preferences"), Some(keys::PREFERENCES), GoPreferences),
            action(Icon::Sidebar, t("Show or hide the sidebar"), Some(keys::SIDEBAR), ToggleSidebar),
            action(Icon::Maximize, t("Full screen"), Some(keys::FULLSCREEN), ToggleFullscreen),
            action(Icon::Refresh, t("Rescan the host's hardware"), Some("f5"), Rescan),
        ]);
        if let Some(state) = current {
            if state.is_on() {
                items.extend([
                    action(Icon::Monitor, t("Show the screen"), Some(keys::SCREEN), ShowScreen),
                    action(Icon::Pause, t("Pause or resume"), None, PauseMachine),
                    action(Icon::Power, t("Shut down"), None, ShutDownMachine),
                    action(Icon::Restart, t("Restart"), None, RestartMachine),
                    action(Icon::Restart, t("Reset (hard)"), None, ResetMachine),
                    action(Icon::Stop, t("Turn off"), None, TurnOffMachine),
                    action(Icon::Keyboard, t("Send Ctrl+Alt+Delete"), Some("ctrl-alt-end"), SendCtrlAltDel),
                    action(Icon::Headset, t("Show in a VR headset"), None, ToggleHeadsetView),
                    action(Icon::Expand, t("Fit or show pixel for pixel"), Some("ctrl-alt-s"), ToggleScaling),
                ]);
            } else if state == State::Off {
                items.push(action(Icon::Play, t("Start"), Some(keys::START), StartMachine));
            }
            items.push(action(Icon::Activity, t("Overview"), Some(keys::OVERVIEW), ShowOverview));
            items.push(action(Icon::Sliders, t("Settings"), Some(keys::SETTINGS), ShowSettings));
        }
        items.push(action(Icon::Close, t("Quit"), Some("ctrl-q"), Quit));
        items.retain(|i| query.trim().is_empty() || matches(&i.label, &query) || matches(&i.detail, &query));
        items.truncate(SHOWN);
        items
    }

    fn palette_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.palette_items(cx);
        let selected = self.palette.as_ref().map(|p| p.selected).unwrap_or(0);
        self.palette = None;
        self.focus_route(window, cx);
        if let Some(item) = items.get(selected) {
            (item.run)(self, window, cx);
        }
        cx.notify();
    }

    pub(super) fn render_palette_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.as_ref()?;
        let th = p();
        let items = self.palette_items(cx);
        let selected = palette.selected.min(items.len().saturating_sub(1));
        let rows = items.iter().enumerate().map(|(i, item)| {
            let run = item.run.clone();
            div()
                .id(SharedString::from(format!("palette-{i}")))
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .h(px(36.))
                .rounded(theme::radius())
                .cursor_pointer()
                .when(i == selected, |d| d.bg(th.accent_soft))
                .hover(|s| s.bg(th.element_hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.palette = None;
                    this.focus_route(window, cx);
                    run(this, window, cx);
                    cx.notify();
                }))
                .child(icon(item.icon, if i == selected { th.accent } else { th.text_muted }))
                .child(div().flex_1().min_w_0().truncate().child(item.label.clone()))
                .when(!item.detail.is_empty(), |d| d.child(div().text_size(theme::text_small()).text_color(th.text_faint).child(item.detail.clone())))
                .when_some(item.keys, |d, k| d.child(kbd(k)))
        });
        let count = items.len();
        Some(
            div()
                .id("palette-scrim")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .pt(px(90.))
                .bg(th.scrim.opacity(0.5))
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.palette = None;
                        this.focus_route(window, cx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("palette")
                        .key_context("CommandPalette")
                        .w(px(600.))
                        .max_h(px(480.))
                        .flex()
                        .flex_col()
                        .rounded(theme::radius_large())
                        .bg(th.elevated)
                        .border_1()
                        .border_color(th.border_strong)
                        .shadow_lg()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_action(cx.listener(move |this, _: &SelectNext, _, cx| {
                            if let Some(p) = &mut this.palette {
                                p.selected = if count == 0 { 0 } else { (p.selected + 1) % count };
                            }
                            cx.notify();
                        }))
                        .on_action(cx.listener(move |this, _: &SelectPrevious, _, cx| {
                            if let Some(p) = &mut this.palette {
                                p.selected = if count == 0 { 0 } else { (p.selected + count - 1) % count };
                            }
                            cx.notify();
                        }))
                        .on_action(cx.listener(|this, _: &Confirm, window, cx| this.palette_confirm(window, cx)))
                        .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                            this.palette = None;
                            this.focus_route(window, cx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .px_4()
                                .h(px(48.))
                                .border_b_1()
                                .border_color(th.border)
                                .text_size(theme::text_large())
                                .child(icon(Icon::Search, th.text_muted))
                                .child(palette.query.clone()),
                        )
                        .child(
                            div().id("palette-list").flex().flex_col().p_2().gap(px(2.)).overflow_y_scroll().children(rows).when(count == 0, |d| {
                                d.child(div().p_3().text_color(th.text_muted).font_weight(FontWeight::NORMAL).child(t("Nothing matches.")))
                            }),
                        ),
                )
                .into_any_element(),
        )
    }
}
