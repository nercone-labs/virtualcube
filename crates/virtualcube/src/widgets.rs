//! Small building blocks of the interface.

use crate::theme;
use gpui::{AnyElement, App, ClickEvent, ElementId, IntoElement, SharedString, Window, div, prelude::*, px};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A button; `primary` ones are filled with the accent colour.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_click: OnClick = Box::new(on_click);
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .when(primary, |d| d.bg(theme::accent()).text_color(gpui::white()))
        .when(!primary, |d| d.bg(theme::field()).text_color(theme::text()).border_1().border_color(theme::border()))
        .hover(|s| s.opacity(0.85))
        .on_click(on_click)
        .child(label.into())
}

/// A button that is shown but does nothing (an action that is not available now).
pub fn button_disabled(label: impl Into<SharedString>) -> impl IntoElement {
    div().px_3().py_1().rounded_md().text_sm().bg(theme::field()).text_color(theme::text_muted()).opacity(0.6).child(label.into())
}

/// A switch with a label.
pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_click: OnClick = Box::new(on_click);
    let knob = div().size(px(14.)).rounded_full().bg(gpui::white());
    let track = div()
        .w(px(30.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .flex()
        .when(on, |d| d.bg(theme::accent()).justify_end())
        .when(!on, |d| d.bg(theme::border()).justify_start())
        .child(knob);
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap_2()
        .py_1()
        .when(enabled, |d| d.cursor_pointer().on_click(on_click))
        .when(!enabled, |d| d.opacity(0.5))
        .child(track)
        .child(div().text_sm().text_color(theme::text()).child(label.into()))
}

/// A row of choices, one of which is selected.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &str,
    options: &[(T, &str)],
    current: T,
    enabled: bool,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_pick = std::rc::Rc::new(on_pick);
    div().flex().rounded_md().border_1().border_color(theme::border()).overflow_hidden().children(options.iter().enumerate().map(|(i, &(value, label))| {
        let on_pick = on_pick.clone();
        let selected = value == current;
        div()
            .id(SharedString::from(format!("{id}-{i}")))
            .px_3()
            .py_1()
            .text_sm()
            .when(selected, |d| d.bg(theme::accent()).text_color(gpui::white()))
            .when(!selected, |d| d.bg(theme::field()).text_color(theme::text()))
            .when(enabled && !selected, |d| d.cursor_pointer().hover(|s| s.bg(theme::hover())).on_click(move |_, w, cx| on_pick(value, w, cx)))
            .when(!enabled, |d| d.opacity(0.6))
            .child(label.to_owned())
    }))
}

/// "label  [-] value [+]".
pub fn stepper(
    id: &str,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    enabled: bool,
    on_minus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_plus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let small = |id: String, text: &'static str, f: OnClick| {
        div()
            .id(SharedString::from(id))
            .w(px(26.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(theme::field())
            .border_1()
            .border_color(theme::border())
            .text_color(theme::text())
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(theme::hover())).on_click(f))
            .when(!enabled, |d| d.opacity(0.5))
            .child(text)
    };
    row(label)
        .child(small(format!("{id}-minus"), "−", Box::new(on_minus)))
        .child(div().min_w(px(90.)).text_center().text_sm().text_color(theme::text()).child(value.into()))
        .child(small(format!("{id}-plus"), "+", Box::new(on_plus)))
}

/// A row: a label on the left, controls after it.
pub fn row(label: impl Into<SharedString>) -> gpui::Div {
    div().flex().items_center().gap_2().py_1().child(div().w(px(170.)).text_sm().text_color(theme::text_muted()).child(label.into()))
}

/// A titled panel.
pub fn section(title: impl Into<SharedString>, children: impl IntoIterator<Item = AnyElement>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_4()
        .rounded_lg()
        .bg(theme::panel())
        .border_1()
        .border_color(theme::border())
        .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).text_color(theme::text()).pb_1().child(title.into()))
        .children(children)
}

/// A key and its value.
pub fn fact(label: impl Into<SharedString>, value: impl Into<SharedString>) -> AnyElement {
    row(label).child(div().text_sm().text_color(theme::text()).child(value.into())).into_any_element()
}

/// A small coloured label.
pub fn badge(text: impl Into<SharedString>, color: gpui::Hsla) -> impl IntoElement {
    div().px_2().rounded_md().text_xs().border_1().border_color(color).text_color(color).child(text.into())
}
