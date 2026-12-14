//! Controls. Each is a builder that renders once, like Zed's `ui` components: a button is
//! `Button::new("start", "Start").icon(IconName::Play).style(ButtonStyle::Filled)`.

use super::icon::{IconName, icon};
use super::theme;
use gpui::{AnyElement, App, ClickEvent, Div, ElementId, Hsla, IntoElement, SharedString, Stateful, Window, div, prelude::*, px};
use std::rc::Rc;

type ClickHandler = dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static;
type OnClick = Rc<ClickHandler>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonStyle {
    /// Filled with the accent colour: the one main action of a view.
    Filled,
    /// A bordered element background: secondary actions.
    Subtle,
    /// No background until hovered: toolbars and lists, where many buttons sit together.
    #[default]
    Ghost,
    /// Ghost, with the label in the error colour: destructive actions.
    Danger,
}

/// A button with a label, an icon, or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<IconName>,
    icon_color: Option<Hsla>,
    style: ButtonStyle,
    disabled: bool,
    selected: bool,
    compact: bool,
    key_hint: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            icon_color: None,
            style: ButtonStyle::Subtle,
            disabled: false,
            selected: false,
            compact: false,
            key_hint: None,
            on_click: None,
        }
    }

    /// A square button with only an icon, ghost by default.
    pub fn icon_only(id: impl Into<ElementId>, name: IconName) -> Self {
        Self { label: None, icon: Some(name), style: ButtonStyle::Ghost, ..Self::new(id, "") }
    }

    pub fn icon(mut self, name: IconName) -> Self {
        self.icon = Some(name);
        self
    }

    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Less padding, for title bars and tab bars.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// The key binding, shown after the label.
    pub fn key_hint(mut self, keys: impl Into<SharedString>) -> Self {
        self.key_hint = Some(keys.into());
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (bg, fg, border) = match self.style {
            ButtonStyle::Filled => (Some(theme::accent()), theme::on_accent(), None),
            ButtonStyle::Subtle => (Some(theme::element()), theme::text(), Some(theme::border())),
            ButtonStyle::Ghost => (None, theme::text(), None),
            ButtonStyle::Danger => (None, theme::error(), None),
        };
        let bg = if self.selected { Some(theme::element_selected()) } else { bg };
        let icon_only = self.label.is_none();
        let fg = if self.disabled { theme::text_placeholder() } else { fg };
        let icon_color = if self.disabled { theme::text_placeholder() } else { self.icon_color.unwrap_or(if icon_only { theme::text_muted() } else { fg }) };
        let filled = self.style == ButtonStyle::Filled;
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .h(if self.compact { px(22.) } else { px(26.) })
            .when(icon_only, |d| d.w(if self.compact { px(22.) } else { px(26.) }))
            .when(!icon_only, |d| d.px(if self.compact { px(6.) } else { px(10.) }))
            .rounded(px(4.))
            .text_size(theme::ui_text())
            .text_color(fg)
            .when_some(bg, |d, bg| d.bg(bg))
            .when_some(border, |d, b| d.border_1().border_color(b))
            .when(self.disabled, |d| d.opacity(0.6))
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| if filled { s.opacity(0.88) } else { s.bg(theme::element_hover()) })
                    .active(|s| s.bg(theme::element_selected()))
            })
            .when_some(self.on_click.filter(|_| !self.disabled), |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .when_some(self.icon, |d, name| d.child(icon(name, icon_color)))
            .when_some(self.label, |d, l| d.child(l))
            .when_some(self.key_hint, |d, k| d.child(kbd(k)))
    }
}

/// A key binding, `ctrl-shift-p`, as Zed shows it: each key in a small chip.
pub fn kbd(keys: impl Into<SharedString>) -> impl IntoElement {
    let keys: SharedString = keys.into();
    div().flex().gap_0p5().children(keys.split('-').map(|k| {
        let label = match k {
            "ctrl" => "Ctrl".to_owned(),
            "shift" => "Shift".to_owned(),
            "alt" => "Alt".to_owned(),
            "enter" => "↵".to_owned(),
            "escape" => "Esc".to_owned(),
            "tab" => "Tab".to_owned(),
            k if k.len() == 1 => k.to_uppercase(),
            k => k.to_owned(),
        };
        div()
            .px_1()
            .min_w(px(16.))
            .h(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .bg(theme::element())
            .border_1()
            .border_color(theme::border_variant())
            .text_size(theme::ui_text_xsmall())
            .text_color(theme::text_muted())
            .child(label)
    }))
}

/// A switch, as in Zed's settings.
pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let knob = div().size(px(12.)).rounded_full().bg(if on { theme::on_accent() } else { theme::text_muted() });
    div()
        .id(id.into())
        .flex_none()
        .w(px(28.))
        .h(px(16.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .items_center()
        .border_1()
        .when(on, |d| d.bg(theme::accent()).border_color(theme::accent()).justify_end())
        .when(!on, |d| d.bg(theme::element()).border_color(theme::border()).justify_start())
        .child(knob)
        .when(enabled, |d| d.cursor_pointer().on_click(on_click))
        .when(!enabled, |d| d.opacity(0.45))
}

/// A row of choices of which one is selected (Zed's toggle button group).
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &str,
    options: &[(T, &str)],
    current: T,
    enabled: bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_pick = Rc::new(on_pick);
    div().flex().flex_none().p(px(2.)).gap(px(2.)).rounded(px(5.)).bg(theme::element()).border_1().border_color(theme::border_variant()).children(
        options.iter().enumerate().map(|(i, &(value, label))| {
            let on_pick = on_pick.clone();
            let selected = value == current;
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .px_2()
                .h(px(20.))
                .flex()
                .items_center()
                .rounded(px(3.))
                .text_size(theme::ui_text_small())
                .when(selected, |d| d.bg(theme::element_selected()).text_color(theme::text()))
                .when(!selected, |d| d.text_color(theme::text_muted()))
                .when(enabled && !selected, |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme::element_hover()).text_color(theme::text())).on_click(move |_, w, cx| on_pick(value, w, cx))
                })
                .when(!enabled, |d| d.opacity(0.5))
                .child(label.to_owned())
        }),
    )
}

/// `[−] value [+]`.
pub fn stepper(
    id: &str,
    value: impl Into<SharedString>,
    enabled: bool,
    on_minus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_plus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let step = |id: String, text: &'static str, f: Box<ClickHandler>| {
        div()
            .id(SharedString::from(id))
            .w(px(22.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme::text_muted())
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(theme::element_hover()).text_color(theme::text())).on_click(f))
            .child(text)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.))
        .rounded(px(4.))
        .overflow_hidden()
        .bg(theme::element())
        .border_1()
        .border_color(theme::border_variant())
        .when(!enabled, |d| d.opacity(0.5))
        .child(step(format!("{id}-minus"), "−", Box::new(on_minus)))
        .child(div().min_w(px(72.)).text_center().text_size(theme::ui_text()).text_color(theme::text()).child(value.into()))
        .child(step(format!("{id}-plus"), "+", Box::new(on_plus)))
}

/// A setting: its name and what it does on the left, its control on the right, as in
/// Zed's settings editor.
pub fn setting(title: impl Into<SharedString>, description: impl Into<SharedString>, control: impl IntoElement) -> AnyElement {
    let description: SharedString = description.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .py_2p5()
        .border_b_1()
        .border_color(theme::border_variant())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_size(theme::ui_text()).text_color(theme::text()).child(title.into()))
                .when(!description.is_empty(), |d| d.child(div().text_size(theme::ui_text_small()).text_color(theme::text_muted()).child(description))),
        )
        .child(control)
        .into_any_element()
}

/// A heading over a group of settings.
pub fn group_title(title: impl Into<SharedString>) -> AnyElement {
    div()
        .pt_5()
        .pb_1()
        .text_size(theme::ui_text_small())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(title.into())
        .into_any_element()
}

/// A panel's small header, like Zed's `PROJECT` / `OUTLINE`.
pub fn panel_header(title: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(28.))
        .px_2()
        .text_size(theme::ui_text_xsmall())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(title.into())
}

/// A row of a list: hover and selection backgrounds, a slot before and after.
pub fn list_item(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .min_h(px(26.))
        .rounded(px(4.))
        .cursor_pointer()
        .text_size(theme::ui_text())
        .when(selected, |d| d.bg(theme::element_selected()))
        .when(!selected, |d| d.hover(|s| s.bg(theme::element_hover())))
}

/// A small coloured dot: a machine's state.
pub fn indicator(color: Hsla) -> impl IntoElement {
    div().flex_none().size(px(7.)).rounded_full().bg(color)
}

/// A key and its value.
pub fn fact(label: impl Into<SharedString>, value: impl Into<SharedString>) -> AnyElement {
    div()
        .flex()
        .gap_4()
        .py_1()
        .text_size(theme::ui_text())
        .child(div().w(px(150.)).flex_none().text_color(theme::text_muted()).child(label.into()))
        .child(div().flex_1().min_w_0().text_color(theme::text()).child(value.into()))
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
    Success,
}

impl Severity {
    pub fn color(self) -> Hsla {
        match self {
            Self::Info => theme::info(),
            Self::Warning => theme::warning(),
            Self::Error => theme::error(),
            Self::Success => theme::success(),
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Info => IconName::Info,
            Self::Warning | Self::Error => IconName::Warning,
            Self::Success => IconName::Check,
        }
    }
}

/// A boxed note in a view: an icon in the severity's colour and text.
pub fn callout(severity: Severity, text: impl Into<SharedString>) -> Div {
    let color = severity.color();
    div()
        .flex()
        .items_start()
        .gap_2()
        .my_2()
        .px_3()
        .py_2()
        .rounded(px(4.))
        .bg(color.opacity(0.08))
        .border_1()
        .border_color(color.opacity(0.35))
        .text_size(theme::ui_text())
        .text_color(theme::text())
        .child(div().pt(px(2.)).child(icon(severity.icon(), color)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// Muted small text.
pub fn muted(text: impl Into<SharedString>) -> Div {
    div().text_size(theme::ui_text_small()).text_color(theme::text_muted()).child(text.into())
}
