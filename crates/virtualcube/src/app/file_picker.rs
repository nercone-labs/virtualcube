//! Choosing a file: a browser drawn by VirtualCUBE itself. The desktop's file chooser portal
//! is not used, because it is missing or broken on many desktops, and a disk image is the
//! one thing a virtual machine manager cannot do without.

use super::{Workspace, bytes};
use crate::i18n::{t, tf};
use crate::ui::text_input::TextInputEvent;
use crate::ui::theme::{self, p};
use crate::ui::{Button, Icon, Severity, TextInput, Variant, icon, muted};
use gpui::{AnyElement, Context, Entity, Focusable, FontWeight, MouseButton, SharedString, Subscription, Window, div, prelude::*, px};
use std::path::{Path, PathBuf};

/// The most entries of a folder that are listed; a folder with more is narrowed with the path.
const SHOWN: usize = 2000;

type Then = Box<dyn FnOnce(&mut Workspace, PathBuf, &mut Context<Workspace>)>;

struct Item {
    name: String,
    dir: bool,
    size: u64,
}

pub struct FilePicker {
    title: SharedString,
    dir: PathBuf,
    items: Vec<Item>,
    /// Why the folder cannot be listed.
    error: Option<String>,
    path: Entity<TextInput>,
    selected: Option<String>,
    hidden: bool,
    truncated: bool,
    then: Option<Then>,
    _subscription: Subscription,
}

/// Folders worth jumping to: the home folder's usual ones, and what is mounted under
/// `/run/media`.
fn places() -> Vec<(Icon, String, PathBuf)> {
    let mut out = Vec::new();
    let mut add = |icon: Icon, label: String, path: Option<PathBuf>| {
        if let Some(path) = path.filter(|p| p.is_dir()) {
            out.push((icon, label, path));
        }
    };
    add(Icon::Home, t("Home").to_owned(), dirs::home_dir());
    add(Icon::Folder, t("Downloads").to_owned(), dirs::download_dir());
    add(Icon::Folder, t("Documents").to_owned(), dirs::document_dir());
    add(Icon::Folder, t("Desktop").to_owned(), dirs::desktop_dir());
    if let Some(user) = std::env::var_os("USER") {
        let media = Path::new("/run/media").join(user);
        if let Ok(read) = std::fs::read_dir(&media) {
            let mut mounts: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            mounts.sort();
            for m in mounts {
                let label = m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                add(Icon::Disk, label, Some(m));
            }
        }
    }
    add(Icon::Server, t("Computer").to_owned(), Some(PathBuf::from("/")));
    out
}

impl FilePicker {
    fn list(&mut self) {
        self.items.clear();
        self.error = None;
        self.truncated = false;
        self.selected = None;
        match std::fs::read_dir(&self.dir) {
            Ok(read) => {
                for entry in read.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !self.hidden && name.starts_with('.') {
                        continue;
                    }
                    // `metadata` follows links, so a link to a folder is a folder.
                    let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
                    self.items.push(Item { name, dir: meta.is_dir(), size: meta.len() });
                }
                self.items.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                if self.items.len() > SHOWN {
                    self.items.truncate(SHOWN);
                    self.truncated = true;
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
}

impl Workspace {
    /// Asks for a file in a browser over the window, then calls `then` with it.
    pub(super) fn pick_file(
        &mut self,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let start = self
            .last_pick_dir
            .clone()
            .filter(|d| d.is_dir())
            .or_else(dirs::download_dir)
            .filter(|d| d.is_dir())
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let path = cx.new(|cx| TextInput::new(cx, t("Path"), start.to_string_lossy().into_owned()));
        let sub = cx.subscribe_in(&path, window, |this, input, ev: &TextInputEvent, window, cx| {
            if *ev == TextInputEvent::Submit {
                let text = input.read(cx).text();
                this.picker_go_to(&text, window, cx);
            }
        });
        let focus = path.read(cx).focus_handle(cx);
        let mut picker = FilePicker {
            title: t(title).into(),
            dir: start,
            items: Vec::new(),
            error: None,
            path,
            selected: None,
            hidden: false,
            truncated: false,
            then: Some(Box::new(then)),
            _subscription: sub,
        };
        picker.list();
        self.picker = Some(picker);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        self.focus_route(window, cx);
        cx.notify();
    }

    /// Shows `dir`.
    fn picker_open_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else { return };
        picker.dir = dir.clone();
        picker.list();
        picker.path.update(cx, |input, cx| input.set_text(dir.to_string_lossy().into_owned(), cx));
        cx.notify();
    }

    /// What the path field holds: a folder is shown, a file is chosen.
    fn picker_go_to(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim();
        let path = match text.strip_prefix("~") {
            Some(rest) => dirs::home_dir().map(|h| h.join(rest.trim_start_matches('/'))).unwrap_or_else(|| PathBuf::from(text)),
            None => PathBuf::from(text),
        };
        if path.is_dir() {
            self.picker_open_dir(path, cx);
        } else if path.is_file() {
            self.picker_finish(path, window, cx);
        } else {
            self.notify(tf("{path} does not exist.", &[("path", &path.display())]), Severity::Warning);
            cx.notify();
        }
    }

    fn picker_finish(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut picker) = self.picker.take() else { return };
        self.last_pick_dir = path.parent().map(Path::to_path_buf);
        self.focus_route(window, cx);
        if let Some(then) = picker.then.take() {
            then(self, path, cx);
        }
        cx.notify();
    }

    pub(super) fn render_picker(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let th = p();
        let picker = self.picker.as_ref()?;
        let dir = picker.dir.clone();
        let selected = picker.selected.clone();
        let parent = dir.parent().map(Path::to_path_buf);

        let sidebar =
            div().flex().flex_col().flex_none().w(px(190.)).gap_0p5().p_2().border_r_1().border_color(th.border).bg(th.panel).overflow_hidden().children(
                places().into_iter().enumerate().map(|(i, (ic, label, path))| {
                    let active = path == dir;
                    div()
                        .id(SharedString::from(format!("place-{i}")))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(30.))
                        .rounded(theme::radius())
                        .cursor_pointer()
                        .text_size(theme::text_small())
                        .when(active, |d| d.bg(th.accent_soft).text_color(th.text))
                        .when(!active, |d| d.text_color(th.text_muted).hover(|s| s.bg(th.element_hover).text_color(th.text)))
                        .child(icon(ic, if active { th.accent } else { th.text_muted }))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .on_click(cx.listener(move |this, _, _, cx| this.picker_open_dir(path.clone(), cx)))
                }),
            );

        let rows: Vec<AnyElement> = picker
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let is_selected = selected.as_deref() == Some(item.name.as_str());
                let name = item.name.clone();
                let full = dir.join(&item.name);
                let is_dir = item.dir;
                div()
                    .id(SharedString::from(format!("pick-{i}")))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .px_2p5()
                    .h(px(32.))
                    .flex_none()
                    .rounded(theme::radius())
                    .cursor_pointer()
                    .text_size(theme::text_size())
                    .when(is_selected, |d| d.bg(th.accent_soft))
                    .when(!is_selected, |d| d.hover(|s| s.bg(th.element_hover)))
                    .child(icon(if is_dir { Icon::Folder } else { Icon::Disc }, if is_dir { th.accent } else { th.text_muted }))
                    .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
                    .when(!is_dir, |d| d.child(div().flex_none().text_size(theme::text_small()).text_color(th.text_faint).child(bytes(item.size))))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        if is_dir {
                            this.picker_open_dir(full.clone(), cx);
                        } else if ev.click_count() >= 2 {
                            this.picker_finish(full.clone(), window, cx);
                        } else if let Some(p) = &mut this.picker {
                            p.selected = Some(name.clone());
                            p.path.update(cx, |input, cx| input.set_text(full.to_string_lossy().into_owned(), cx));
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            })
            .collect();

        let empty = picker.items.is_empty();
        let list = div()
            .id("picker-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_0p5()
            .overflow_y_scroll()
            .children(rows)
            .when(empty && picker.error.is_none(), |d| d.child(div().p_4().child(muted(t("This folder is empty.")))))
            .when_some(picker.error.clone(), |d, e| {
                d.child(div().p_4().text_color(th.danger).child(tf("The folder cannot be read: {error}", &[("error", &e)])))
            })
            .when(picker.truncated, |d| {
                d.child(div().p_3().text_size(theme::text_small()).child(muted(t("Only the first entries are listed. Type a path to go further."))))
            });

        let toolbar = div()
            .flex()
            .items_center()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(th.border)
            .child(Button::icon_only("pick-up", Icon::ArrowLeft).size(crate::ui::Size::Small).disabled(parent.is_none()).tooltip(t("Parent folder")).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(p) = parent.clone() {
                        this.picker_open_dir(p, cx);
                    }
                }),
            ))
            .child(div().flex_1().min_w_0().child(picker.path.clone()))
            .child(Button::new("pick-hidden", t("Hidden files")).size(crate::ui::Size::Small).selected(picker.hidden).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(p) = &mut this.picker {
                        p.hidden = !p.hidden;
                        p.list();
                    }
                    cx.notify();
                },
            )));

        let can_open = selected.is_some();
        let open_path = selected.as_ref().map(|n| dir.join(n));
        Some(
            div()
                .id("picker-scrim")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .bg(th.scrim)
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_picker(window, cx)))
                .child(
                    div()
                        .id("picker")
                        .flex()
                        .flex_col()
                        .w(px(820.))
                        .max_w_full()
                        .h(px(560.))
                        .max_h_full()
                        .rounded(theme::radius_large())
                        .bg(th.elevated)
                        .border_1()
                        .border_color(th.border_strong)
                        .shadow_lg()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().px_4().pt_4().pb_3().text_size(theme::text_large()).font_weight(FontWeight::SEMIBOLD).child(picker.title.clone()))
                        .child(toolbar)
                        .child(div().flex().flex_1().min_h_0().child(sidebar).child(list))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .p_3()
                                .border_t_1()
                                .border_color(th.border)
                                .child(Button::new("pick-cancel", t("Cancel")).on_click(cx.listener(|this, _, window, cx| this.close_picker(window, cx))))
                                .child(Button::new("pick-open", t("Open")).variant(Variant::Primary).disabled(!can_open).on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(path) = open_path.clone() {
                                            this.picker_finish(path, window, cx);
                                        }
                                    },
                                ))),
                        ),
                )
                .into_any_element(),
        )
    }
}
