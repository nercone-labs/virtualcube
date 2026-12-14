//! VirtualCUBE's own preferences.

use super::Workspace;
use crate::actions::keys;
use crate::i18n::{LangChoice, t, tf};
use crate::input::HostLayout;
use crate::prefs::Scaling;
use crate::ui::theme::{self, ThemeChoice};
use crate::ui::{card, kbd, muted, section_title, segmented, setting_row, stepper, switch};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_preferences(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.prefs.clone();
        let this = cx.entity();
        let detected = match crate::input::detect() {
            crate::input::Layout::Us => "US",
            crate::input::Layout::Japanese => t("Japanese"),
        };
        let shortcuts: [(&str, &str); 9] = [
            (keys::PALETTE, t("Search machines and commands")),
            (keys::NEW, t("New machine")),
            (keys::START, t("Start, or show the screen")),
            (keys::SCREEN, t("Screen")),
            (keys::OVERVIEW, t("Overview")),
            (keys::SETTINGS, t("Settings")),
            (keys::RELEASE, t("Give the keyboard back from the guest")),
            ("ctrl-alt-end", t("Send Ctrl+Alt+Delete to the guest")),
            ("ctrl-alt-f", t("Full screen, from the guest's screen")),
        ];
        div()
            .id("preferences")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .max_w(px(860.))
                    .p_8()
                    .flex()
                    .flex_col()
                    .child(div().text_size(theme::text_title()).font_weight(FontWeight::BOLD).child(t("Preferences")))
                    .child(muted(t("How VirtualCUBE looks and behaves. Each machine has its own settings.")))
                    .child(section_title(t("Appearance")))
                    .child(
                        card()
                            .overflow_hidden()
                            .child(setting_row(
                                t("Theme"),
                                t("Follow the desktop, or always dark or light."),
                                segmented(
                                    "pref-theme",
                                    &[
                                        (ThemeChoice::System, SharedString::from(t("System"))),
                                        (ThemeChoice::Dark, t("Dark").into()),
                                        (ThemeChoice::Light, t("Light").into()),
                                    ],
                                    p.theme,
                                    true,
                                    {
                                        let this = this.clone();
                                        move |v, w, cx| this.update(cx, |this, cx| this.set_prefs(w, cx, |p| p.theme = v))
                                    },
                                ),
                            ))
                            .child(setting_row(
                                t("Language"),
                                t("The language of VirtualCUBE's own text."),
                                segmented(
                                    "pref-lang",
                                    &[
                                        (LangChoice::System, SharedString::from(t("System"))),
                                        (LangChoice::English, "English".into()),
                                        (LangChoice::Japanese, "日本語".into()),
                                    ],
                                    p.language,
                                    true,
                                    {
                                        let this = this.clone();
                                        move |v, w, cx| this.update(cx, |this, cx| this.set_prefs(w, cx, |p| p.language = v))
                                    },
                                ),
                            ))
                            .child(setting_row(
                                t("Previews"),
                                t("Show running machines' screens in the library, refreshed every second."),
                                switch("pref-previews", p.previews, true, cx.listener(|this, _, w, cx| this.set_prefs(w, cx, |p| p.previews = !p.previews))),
                            )),
                    )
                    .child(section_title(t("Screen and input")))
                    .child(
                        card()
                            .overflow_hidden()
                            .child(setting_row(
                                t("Scaling"),
                                t("Fit the guest's screen into the window, or show it pixel for pixel when it fits."),
                                segmented(
                                    "pref-scale",
                                    &[(Scaling::Fit, SharedString::from(t("Fit"))), (Scaling::Native, t("Pixel for pixel").into())],
                                    p.scaling,
                                    true,
                                    {
                                        let this = this.clone();
                                        move |v, w, cx| this.update(cx, |this, cx| this.set_prefs(w, cx, |p| p.scaling = v))
                                    },
                                ),
                            ))
                            .child(setting_row(
                                t("Host keyboard layout"),
                                tf("The guest gets the keys as they are on this keyboard. Detected: {layout}.", &[("layout", &detected)]),
                                segmented(
                                    "pref-layout",
                                    &[
                                        (HostLayout::Auto, SharedString::from(t("Detect"))),
                                        (HostLayout::Us, "US".into()),
                                        (HostLayout::Japanese, t("Japanese").into()),
                                    ],
                                    p.keyboard_layout,
                                    true,
                                    {
                                        let this = this.clone();
                                        move |v, w, cx| this.update(cx, |this, cx| this.set_prefs(w, cx, |p| p.keyboard_layout = v))
                                    },
                                ),
                            ))
                            .child(setting_row(
                                t("Share the clipboard"),
                                t("Copy on one side, paste on the other (needs the guest agent)."),
                                switch("pref-clip", p.clipboard, true, cx.listener(|this, _, w, cx| this.set_prefs(w, cx, |p| p.clipboard = !p.clipboard))),
                            )),
                    )
                    .child(section_title(t("Quitting")))
                    .child(card().overflow_hidden().child(setting_row(
                        t("Time to shut down"),
                        t("When quitting, how long machines get to shut down before they are turned off."),
                        stepper(
                            "pref-timeout",
                            tf("{n} s", &[("n", &p.shutdown_timeout)]),
                            true,
                            cx.listener(|this, _, w, cx| this.set_prefs(w, cx, |p| p.shutdown_timeout = p.shutdown_timeout.saturating_sub(15).max(15))),
                            cx.listener(|this, _, w, cx| this.set_prefs(w, cx, |p| p.shutdown_timeout = p.shutdown_timeout.saturating_add(15).min(600))),
                        ),
                    )))
                    .child(section_title(t("Keyboard shortcuts")))
                    .child(card().overflow_hidden().children(shortcuts.iter().map(|(keys, what)| setting_row(*what, "", kbd(*keys))))),
            )
            .into_any_element()
    }
}
