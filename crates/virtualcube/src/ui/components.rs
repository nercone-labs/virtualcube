//! Controls, as builders that render once: `Button::new("start", t("Start")).icon(Icon::Play)`.

use super::icon::{Icon, icon};
use super::theme::{self, p};
use gpui::{AnyElement, AnyView, App, ClickEvent, Div, ElementId, FontWeight, Hsla, IntoElement, SharedString, Stateful, Window, div, prelude::*, px};
use std::rc::Rc;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Variant {
    /// The one main action of a view.
    Primary,
    /// Bordered: secondary actions.
    #[default]
    Secondary,
    /// No background until hovered: toolbars and lists.
    Ghost,
    /// Destructive, quiet until hovered.
    Danger,
    /// Destructive, the main action of a confirmation.
    DangerSolid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Size {
    Small,
    #[default]
    Medium,
}

impl Size {
    fn height(self) -> gpui::Pixels {
        match self {
            Self::Small => px(24.),
            Self::Medium => px(30.),
        }
    }
}

/// A button with a label, an icon, or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<Icon>,
    icon_color: Option<Hsla>,
    variant: Variant,
    size: Size,
    disabled: bool,
    selected: bool,
    tooltip: Option<SharedString>,
    shortcut: Option<SharedString>,
    on_click: Option<Handler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            icon_color: None,
            variant: Variant::Secondary,
            size: Size::Medium,
            disabled: false,
            selected: false,
            tooltip: None,
            shortcut: None,
            on_click: None,
        }
    }

    /// A square button with only an icon, ghost by default; give it a tooltip.
    pub fn icon_only(id: impl Into<ElementId>, name: Icon) -> Self {
        Self { label: None, icon: Some(name), variant: Variant::Ghost, ..Self::new(id, "") }
    }

    pub fn icon(mut self, name: Icon) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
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
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    /// The key binding, shown in the tooltip (or after the label).
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let th = p();
        let (bg, hover, fg, border) = match self.variant {
            Variant::Primary => (Some(th.accent), th.accent_hover, th.on_accent, None),
            Variant::Secondary => (Some(th.element), th.element_hover, th.text, Some(th.border_strong)),
            Variant::Ghost => (None, th.element_hover, th.text, None),
            Variant::Danger => (None, th.danger.opacity(0.14), th.danger, None),
            Variant::DangerSolid => (Some(th.danger), th.danger.opacity(0.85), gpui::white(), None),
        };
        let bg = if self.selected { Some(th.element_active) } else { bg };
        let icon_only = self.label.is_none();
        let fg = if self.disabled { th.text_faint } else { fg };
        let icon_color = if self.disabled { th.text_faint } else { self.icon_color.unwrap_or(if icon_only && !self.selected { th.text_muted } else { fg }) };
        let h = self.size.height();
        let tooltip = match (&self.tooltip, &self.shortcut, icon_only) {
            (Some(text), Some(keys), _) => Some((text.clone(), Some(keys.clone()))),
            (Some(text), None, _) => Some((text.clone(), None)),
            _ => None,
        };
        let shortcut_inline = (!icon_only && self.tooltip.is_none()).then_some(self.shortcut.clone()).flatten();
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(h)
            .when(icon_only, |d| d.w(h))
            .when(!icon_only, |d| d.px(if self.size == Size::Small { px(8.) } else { px(12.) }))
            .rounded(theme::radius())
            .text_size(if self.size == Size::Small { theme::text_small() } else { theme::text_size() })
            .font_weight(if matches!(self.variant, Variant::Primary | Variant::DangerSolid) { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(fg)
            .when_some(bg, |d, bg| d.bg(bg))
            .when_some(border, |d, b| d.border_1().border_color(b))
            .when(self.disabled, |d| d.opacity(0.55))
            .when(!self.disabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover)).active(|s| s.opacity(0.85)))
            .when_some(self.on_click.filter(|_| !self.disabled), |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .when_some(tooltip, |d, (text, keys)| d.tooltip(move |_, cx| Tooltip::view(text.clone(), keys.clone(), cx)))
            .when_some(self.icon, |d, name| d.child(icon(name, icon_color).size(if self.size == Size::Small { px(14.) } else { px(16.) })))
            .when_some(self.label, |d, l| d.child(l))
            .when_some(shortcut_inline, |d, k| d.child(kbd(k)))
    }
}

/// A tooltip: a line of text, and the key binding when there is one.
pub struct Tooltip {
    text: SharedString,
    keys: Option<SharedString>,
}

impl Tooltip {
    pub fn view(text: SharedString, keys: Option<SharedString>, cx: &mut App) -> AnyView {
        cx.new(|_| Self { text, keys }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let th = p();
        div().pl(px(8.)).pt(px(10.)).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(theme::radius())
                .bg(th.elevated)
                .border_1()
                .border_color(th.border_strong)
                .shadow_md()
                .font_family(theme::font())
                .text_size(theme::text_small())
                .text_color(th.text)
                .child(self.text.clone())
                .when_some(self.keys.clone(), |d, k| d.child(kbd(k))),
        )
    }
}

/// A key binding, `ctrl-shift-p`, each key in a small chip.
pub fn kbd(keys: impl Into<SharedString>) -> impl IntoElement {
    let keys: SharedString = keys.into();
    let th = p();
    div().flex().flex_none().gap(px(2.)).children(keys.split('-').map(|k| {
        let label = match k {
            "ctrl" => "Ctrl".to_owned(),
            "shift" => "Shift".to_owned(),
            "alt" => "Alt".to_owned(),
            "super" => "Super".to_owned(),
            "enter" => "Enter".to_owned(),
            "escape" => "Esc".to_owned(),
            "tab" => "Tab".to_owned(),
            "delete" => "Del".to_owned(),
            "space" => "Space".to_owned(),
            k if k.len() == 1 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
        };
        div()
            .px(px(4.))
            .min_w(px(18.))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .bg(th.element)
            .border_1()
            .border_color(th.border_strong)
            .text_size(theme::text_xsmall())
            .text_color(th.text_muted)
            .child(label)
    }))
}

/// An on/off switch.
pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool, on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let th = p();
    let knob = div().size(px(14.)).rounded_full().bg(if on { th.on_accent } else { th.text_muted }).shadow_sm();
    div()
        .id(id.into())
        .flex_none()
        .w(px(34.))
        .h(px(20.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .items_center()
        .border_1()
        .when(on, |d| d.bg(th.accent).border_color(th.accent).justify_end())
        .when(!on, |d| d.bg(th.element_active).border_color(th.border_strong).justify_start())
        .child(knob)
        .when(enabled, |d| d.cursor_pointer().on_click(on_click))
        .when(!enabled, |d| d.opacity(0.45))
}

/// A row of choices of which one is selected.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &str,
    options: &[(T, SharedString)],
    current: T,
    enabled: bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let th = p();
    let on_pick = Rc::new(on_pick);
    div().flex().flex_none().flex_wrap().p(px(2.)).gap(px(2.)).rounded(theme::radius()).bg(th.element_active.opacity(0.6)).children(
        options.iter().enumerate().map(|(i, (value, label))| {
            let (value, on_pick) = (*value, on_pick.clone());
            let selected = value == current;
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .px(px(10.))
                .h(px(24.))
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_size(theme::text_small())
                .when(selected, |d| d.bg(th.surface).text_color(th.text).font_weight(FontWeight::MEDIUM).shadow_sm())
                .when(!selected, |d| d.text_color(th.text_muted))
                .when(enabled && !selected, |d| d.cursor_pointer().hover(|s| s.text_color(th.text)).on_click(move |_, w, cx| on_pick(value, w, cx)))
                .when(!enabled, |d| d.opacity(0.5))
                .child(label.clone())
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
) -> Div {
    let th = p();
    let step = |id: String, text: &'static str, f: Handler| {
        div()
            .id(SharedString::from(id))
            .w(px(28.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(th.text_muted)
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(th.element_hover).text_color(th.text)).on_click(move |e, w, cx| f(e, w, cx)))
            .child(text)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(30.))
        .rounded(theme::radius())
        .overflow_hidden()
        .bg(th.element)
        .border_1()
        .border_color(th.border_strong)
        .when(!enabled, |d| d.opacity(0.5))
        .child(step(format!("{id}-minus"), "−", Rc::new(on_minus)))
        .child(div().min_w(px(72.)).px_2().flex().justify_center().text_size(theme::text_size()).child(value.into()))
        .child(step(format!("{id}-plus"), "+", Rc::new(on_plus)))
}

/// A small coloured dot.
pub fn dot(color: Hsla) -> impl IntoElement {
    div().flex_none().size(px(8.)).rounded_full().bg(color)
}

/// A rounded label with a tinted background.
pub fn badge(text: impl Into<SharedString>, color: Hsla) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .h(px(20.))
        .rounded_full()
        .bg(color.opacity(0.14))
        .text_color(color)
        .text_size(theme::text_xsmall())
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// The content of a page: a column centred in the view, never wider than `max` pixels, with
/// room around it.
pub fn page(max: f32) -> Div {
    div().w_full().max_w(px(max)).mx_auto().px_8().py_8().flex().flex_col()
}

/// A raised group of content.
pub fn card() -> Div {
    let th = p();
    div().flex().flex_col().rounded(theme::radius_large()).bg(th.surface).border_1().border_color(th.border)
}

/// A heading above a group of settings or facts.
pub fn section_title(text: impl Into<SharedString>) -> AnyElement {
    div().pt_5().pb_2().text_size(theme::text_small()).font_weight(FontWeight::SEMIBOLD).text_color(p().text_muted).child(text.into()).into_any_element()
}

/// A setting: its title and what it does on the left, its control on the right.
pub fn setting_row(title: impl Into<SharedString>, description: impl Into<SharedString>, control: impl IntoElement) -> AnyElement {
    let th = p();
    let description: SharedString = description.into();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_6()
        .gap_y_2()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(th.border)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(260.))
                .gap(px(2.))
                .child(div().text_size(theme::text_size()).font_weight(FontWeight::MEDIUM).child(title.into()))
                .when(!description.is_empty(), |d| d.child(div().text_size(theme::text_small()).text_color(th.text_muted).child(description))),
        )
        .child(div().flex_none().flex().items_center().child(control))
        .into_any_element()
}

/// A fact: a label and its value.
pub fn fact(label: impl Into<SharedString>, value: impl Into<SharedString>) -> AnyElement {
    let th = p();
    div()
        .flex()
        .gap_4()
        .px_4()
        .py(px(9.))
        .border_b_1()
        .border_color(th.border)
        .child(div().w(px(180.)).flex_none().text_color(th.text_muted).child(label.into()))
        .child(div().flex_1().min_w_0().child(value.into()))
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

impl Severity {
    pub fn color(self) -> Hsla {
        let th = p();
        match self {
            Self::Info => th.info,
            Self::Success => th.success,
            Self::Warning => th.warning,
            Self::Error => th.danger,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Info => Icon::Info,
            Self::Success => Icon::Check,
            Self::Warning | Self::Error => Icon::Warning,
        }
    }
}

/// A note in a view: what is wrong, or what to know.
pub fn callout(severity: Severity, text: impl Into<SharedString>) -> Div {
    let th = p();
    let color = severity.color();
    div()
        .flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .my_2()
        .rounded(theme::radius_large())
        .bg(color.opacity(0.09))
        .border_1()
        .border_color(color.opacity(0.35))
        .text_size(theme::text_small())
        .text_color(th.text)
        .child(div().pt(px(1.)).child(icon(severity.icon(), color)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div().text_color(p().text_muted).child(text.into())
}

/// A thin line between parts of a toolbar.
pub fn separator() -> impl IntoElement {
    div().w(px(1.)).h(px(18.)).mx_1().bg(p().border_strong)
}

/// A selectable row in a list.
pub fn list_row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    let th = p();
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2p5()
        .px_2p5()
        .h(px(34.))
        .rounded(theme::radius())
        .cursor_pointer()
        .text_size(theme::text_size())
        .when(selected, |d| d.bg(th.accent_soft).text_color(th.text))
        .when(!selected, |d| d.text_color(th.text_muted).hover(|s| s.bg(th.element_hover).text_color(th.text)))
}
