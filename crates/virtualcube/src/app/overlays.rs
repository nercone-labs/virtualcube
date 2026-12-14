//! What floats over the window: notifications, and dialogs that ask before something that
//! cannot be undone.

use super::Workspace;
use crate::i18n::{t, tf};
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, Variant, icon};
use gpui::{AnyElement, Context, FontWeight, MouseButton, SharedString, Window, div, prelude::*, px};
use std::time::Instant;
use uuid::Uuid;

/// A notification in the corner.
pub struct Toast {
    pub id: u64,
    pub text: SharedString,
    pub severity: Severity,
    pub at: Instant,
}

/// A question that needs an answer before anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Delete a machine and its files.
    Delete(Uuid),
    /// Turn a machine off without letting its guest shut down.
    TurnOff(Uuid),
    /// Quit with machines running.
    Quit,
    /// Give a machine a new name.
    Rename(Uuid),
}

impl Workspace {
    pub(super) fn finish_rename(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.rename.read(cx).text().trim().to_owned();
        if name.is_empty() {
            self.notify(t("Give the machine a name."), Severity::Warning);
            cx.notify();
            return;
        }
        self.close_dialog(window, cx);
        self.edit(id, cx, move |c| c.name = name);
        self.update_title(window);
    }

    pub(super) fn render_toasts(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let th = p();
        div().absolute().bottom_4().right_4().flex().flex_col().gap_2().w(px(380.)).children(self.toasts.iter().map(|toast| {
            let id = toast.id;
            let color = toast.severity.color();
            div()
                .id(SharedString::from(format!("toast-{id}")))
                .flex()
                .items_start()
                .gap_3()
                .p_3()
                .rounded(theme::radius_large())
                .bg(th.elevated)
                .border_1()
                .border_color(th.border_strong)
                .shadow_lg()
                .text_size(theme::text_small())
                .child(div().pt(px(1.)).child(icon(toast.severity.icon(), color)))
                .child(div().flex_1().min_w_0().child(toast.text.clone()))
                .child(Button::icon_only(SharedString::from(format!("toast-close-{id}")), Icon::Close).size(crate::ui::Size::Small).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toasts.retain(|x| x.id != id);
                        cx.notify();
                    },
                )))
        }))
    }

    pub(super) fn render_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog?;
        let name = |this: &Self, id: Uuid| this.name_of(id);
        let (title, body, actions): (String, String, Vec<AnyElement>) = match dialog {
            Dialog::Delete(id) => (
                tf("Delete {name}?", &[("name", &name(self, id))]),
                t("Its folder is removed: the configuration, its disks, UEFI variables and TPM state. CD images stored elsewhere are kept. This cannot be undone.").into(),
                vec![
                    Button::new("dlg-delete", t("Delete")).variant(Variant::DangerSolid).icon(Icon::Trash).on_click(cx.listener(move |this, _, window, cx| this.delete(id, window, cx))).into_any_element(),
                ],
            ),
            Dialog::TurnOff(id) => (
                tf("Turn off {name}?", &[("name", &name(self, id))]),
                t("This is like pulling the plug: unsaved work in the guest is lost, and its disks may need checking. Shut down lets the guest close itself.").into(),
                vec![
                    Button::new("dlg-shutdown", t("Shut down")).icon(Icon::Power).on_click(cx.listener(move |this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.shut_down(id, cx);
                    })).into_any_element(),
                    Button::new("dlg-off", t("Turn off")).variant(Variant::DangerSolid).icon(Icon::Stop).on_click(cx.listener(move |this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.turn_off(id, cx);
                    })).into_any_element(),
                ],
            ),
            Dialog::Rename(id) => (
                tf("Rename {name}", &[("name", &name(self, id))]),
                String::new(),
                vec![Button::new("dlg-rename", t("Rename")).variant(Variant::Primary).on_click(cx.listener(move |this, _, window, cx| this.finish_rename(id, window, cx))).into_any_element()],
            ),
            Dialog::Quit => {
                let n = self.running.len() + self.starting.len();
                let secs = self.prefs.shutdown_timeout().as_secs();
                (
                    match (self.quitting, n) {
                        (true, _) => t("Machines are shutting down").to_owned(),
                        (false, 1) => t("A machine is running").to_owned(),
                        (false, n) => tf("{n} machines are running", &[("n", &n)]),
                    },
                    tf("They run inside VirtualCUBE and stop when it quits. Shut them down first (they are turned off if they have not finished after {secs} seconds), or turn them off now.", &[("secs", &secs)]),
                    vec![
                        Button::new("dlg-quit-off", t("Turn off and quit")).variant(Variant::Danger).on_click(cx.listener(|this, _, _, cx| this.quit_after_shutdown(true, cx))).into_any_element(),
                        Button::new("dlg-quit", t("Shut down and quit")).variant(Variant::Primary).icon(Icon::Power).on_click(cx.listener(|this, _, _, cx| this.quit_after_shutdown(false, cx))).into_any_element(),
                    ],
                )
            }
        };
        let th = p();
        Some(
            div()
                .id("dialog-scrim")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(th.scrim)
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_dialog(window, cx)))
                .child(
                    div()
                        .id("dialog")
                        .w(px(460.))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_6()
                        .rounded(theme::radius_large())
                        .bg(th.elevated)
                        .border_1()
                        .border_color(th.border_strong)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().text_size(theme::text_large()).font_weight(FontWeight::SEMIBOLD).child(title))
                        .when(!body.is_empty(), |d| d.child(div().text_color(th.text_muted).child(body)))
                        .when(matches!(dialog, Dialog::Rename(_)), |d| d.child(self.rename.clone()))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .pt_3()
                                .child(Button::new("dlg-cancel", t("Cancel")).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                                .children(actions),
                        ),
                )
                .into_any_element(),
        )
    }
}
