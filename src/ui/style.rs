use super::*;

pub const INK: u32 = 0x19263b;
pub const SUB: u32 = 0x576879;
pub const MUTED: u32 = 0x69798e;
pub const LINE: u32 = 0xe0e6ee;
pub const PAGE: u32 = 0xf4f7fb;
pub const LIGHT: u32 = 0xf7f9fc;
pub const WHITE: u32 = 0xffffff;
pub const NAV: u32 = 0x18253d;
pub const NAV_TEXT: u32 = 0xc2cde0;
pub const BLUE: u32 = 0x305fdb;
pub const GREEN: u32 = 0x087d6a;
pub const ORANGE: u32 = 0xb25a0c;
pub const RED: u32 = 0xc83948;
pub const VIOLET: u32 = 0x7054c2;

pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    gpui_kit::component::set_locale("zh-CN");
    Theme::change(ThemeMode::Light, None, cx);
    let fonts = cx.text_system().all_font_names();
    let preferred = ["PingFang SC", "Microsoft YaHei UI", "Noto Sans CJK SC", "Source Han Sans SC"]
        .into_iter()
        .find(|name| fonts.iter().any(|s| s == name));
    Theme::update(cx, |t| {
        if let Some(font) = preferred {
            t.font_family = font.into();
        }
        t.radius = px(7.);
        t.radius_lg = px(12.);
        let p = &mut t.colors;
        p.background = rgb(WHITE).into();
        p.foreground = rgb(INK).into();
        p.primary = rgb(BLUE).into();
        p.primary_foreground = rgb(WHITE).into();
        p.button_primary = p.primary;
        p.button_primary_foreground = p.primary_foreground;
        p.primary_hover = rgb(0x254ec1).into();
        p.button_primary_hover = p.primary_hover;
        p.button_primary_active = rgb(0x193da9).into();
        p.muted_foreground = rgb(MUTED).into();
        p.border = rgb(LINE).into();
        p.input = rgb(0xd2dbe7).into();
    });
}

pub fn dim(size: f32) -> Rems {
    rems(size / 16.)
}
pub fn row() -> Div {
    div().flex().items_center().min_w_0()
}
pub fn col() -> Div {
    div().flex().flex_col().min_w_0()
}
pub fn spacer() -> Div {
    div().flex_1()
}

pub fn panel() -> Div {
    col().bg(rgb(WHITE)).border_1().border_color(rgb(LINE)).rounded(dim(12.)).flex_shrink_0()
}

pub fn label(value: impl Into<SharedString>) -> Div {
    div().min_w_0().text_ellipsis().overflow_hidden().whitespace_nowrap().child(value.into())
}

pub fn muted(value: impl Into<SharedString>) -> Div {
    label(value).text_size(dim(12.)).text_color(rgb(MUTED))
}

pub fn title(value: impl Into<SharedString>) -> Div {
    label(value).font_weight(FontWeight::SEMIBOLD).text_size(dim(16.))
}

pub fn icon(name: I, color: u32, size: f32) -> impl IntoElement {
    gpui::svg().path(name.path()).size(dim(size)).flex_shrink_0().text_color(rgb(color))
}

pub fn tile(name: I, color: u32) -> Div {
    row()
        .flex_shrink_0()
        .justify_center()
        .size(dim(36.))
        .rounded(dim(9.))
        .bg(tint(color))
        .child(icon(name, color, 19.))
}

pub fn tint(color: u32) -> Hsla {
    let color: Hsla = rgb(color).into();
    color.opacity(0.09)
}

pub fn badge(text: impl Into<SharedString>, color: u32) -> Div {
    label(text)
        .flex_shrink_0()
        .text_color(rgb(color))
        .bg(tint(color))
        .text_size(dim(12.))
        .font_weight(FontWeight::MEDIUM)
        .rounded(dim(5.))
        .px_2()
        .py(dim(3.))
}

pub fn btn(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    Button::new(id).label(text)
}

pub fn tool(id: impl Into<ElementId>, name: I, tip: &'static str) -> Button {
    Button::new(id).icon(name).ghost().small().tooltip(tip).accessibility_label(tip)
}

pub fn bar(fraction: f32, color: u32) -> Div {
    div()
        .w_full()
        .h(dim(6.))
        .rounded_full()
        .bg(rgb(0xe9eef5))
        .overflow_hidden()
        .child(div().h_full().w(relative(fraction.clamp(0., 1.))).rounded_full().bg(rgb(color)))
}

pub fn empty(name: I, heading: &'static str, hint: &'static str) -> Div {
    col()
        .items_center()
        .justify_center()
        .py_8()
        .px_5()
        .gap_2()
        .child(icon(name, 0x95a7c1, 32.))
        .child(label(heading).font_weight(FontWeight::MEDIUM).mt_1())
        .child(div().text_size(dim(13.)).text_color(rgb(MUTED)).text_center().child(hint))
}

pub fn status_color(s: Status) -> u32 {
    match s {
        Status::Active => GREEN,
        Status::Paused => ORANGE,
        Status::Completed => BLUE,
        Status::Archived => MUTED,
    }
}

pub fn priority_color(priority: Priority) -> u32 {
    match priority {
        Priority::Critical => RED,
        Priority::High => ORANGE,
        Priority::Normal => BLUE,
        Priority::Low => MUTED,
    }
}

pub fn color_code(text: &str) -> Option<u32> {
    let code = text.trim().strip_prefix('#').unwrap_or(text.trim());
    (code.len() == 6 && code.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(code, 16).ok())
        .flatten()
}

pub fn kind_icon(kind: Kind) -> I {
    match kind {
        Kind::TimeDown => I::Hourglass,
        Kind::TimeUp => I::Timer,
        Kind::CountDown => I::Target,
        Kind::CountUp => I::TrendingUp,
    }
}

pub fn kind_color(kind: Kind) -> u32 {
    match kind {
        Kind::TimeDown => BLUE,
        Kind::TimeUp => VIOLET,
        Kind::CountDown => GREEN,
        Kind::CountUp => ORANGE,
    }
}

pub fn unit_color(u: &Unit, now: Instant) -> u32 {
    match u.alert(now) {
        Some(Alert::Expired | Alert::Urgent) => RED,
        Some(Alert::Soon) => ORANGE,
        None => kind_color(u.kind),
    }
}

pub fn dropdown<T: Clone + PartialEq + 'static>(
    id: &'static str,
    text: impl Into<SharedString>,
    current: T,
    options: Vec<(T, String)>,
    apply: impl Fn(&mut Workspace, T, &mut Cx) + 'static,
    cx: &Cx,
) -> AnyElement {
    let view = cx.weak_entity();
    let apply = std::rc::Rc::new(apply);
    btn(id, text)
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            for (value, label) in &options {
                let view = view.clone();
                let value = value.clone();
                let apply = apply.clone();
                menu = menu.item(PopupMenuItem::new(label.clone()).checked(current == value).on_click(
                    move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            apply(this, value.clone(), cx);
                            cx.notify();
                        });
                    },
                ));
            }
            menu.max_h(px(320.))
        })
        .into_any_element()
}
