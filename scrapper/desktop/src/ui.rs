//! The small pieces screens share.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::link::Link;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::artwork::{Picture, Shown};
use crate::desk::{self, Fault, Outcome};
use crate::look;

pub const SITE: &str = "https://www.russ.fm/";

/// Something a screen reads before it can show it.
pub enum Loaded<T> {
    Loading,
    Ready(T),
    Failed(Fault),
}

impl<T> Loaded<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }
}

impl<T> From<Outcome<T>> for Loaded<T> {
    fn from(outcome: Outcome<T>) -> Self {
        match outcome {
            Ok(value) => Self::Ready(value),
            Err(fault) => Self::Failed(fault),
        }
    }
}

/// Artwork, square: the sleeve's colour until it arrives, a mark when there is none.
#[derive(IntoElement)]
pub struct Cover {
    picture: Option<Picture>,
    tint: Option<Hsla>,
    round: bool,
    whole: bool,
    style: StyleRefinement,
}

impl Cover {
    pub fn new(picture: impl Into<Option<Picture>>) -> Self {
        Self { picture: picture.into(), tint: None, round: false, whole: false, style: StyleRefinement::default() }
    }

    pub fn tint(mut self, hex: Option<&str>) -> Self {
        self.tint = hex.and_then(look::sleeve);
        self
    }

    /// An artist rather than a sleeve.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Show all of the picture rather than filling the space.
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }
}

impl Styled for Cover {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Cover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = match &self.picture {
            Some(picture) => desk::artwork(cx).clone().update(cx, |artwork, cx| artwork.show(picture, cx)),
            None => Shown::Missing,
        };
        let theme = cx.theme();
        let (round, fit) = (self.round, if self.whole { ObjectFit::Contain } else { ObjectFit::Cover });
        let shape = move |e: Div| if round { e.rounded_full() } else { e.rounded_sm() };
        shape(div())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(self.tint.unwrap_or(theme.muted))
            .text_color(theme.muted_foreground.opacity(0.6))
            .refine_style(&self.style)
            .map(|this| match shown {
                Shown::Ready(image) => this.child(img(image).size_full().object_fit(fit).map(|i| if round { i.rounded_full() } else { i.rounded_sm() })),
                Shown::Missing => this.child(Icon::new(if round { IconName::MicVocal } else { IconName::Disc3 }).size(relative(0.36))),
                Shown::Loading => this,
            })
    }
}

/// A page's scrolling body, in a column no wider than reads well.
pub fn scroller(id: impl Into<ElementId>, scroll: &ScrollHandle, content: impl IntoElement) -> impl IntoElement {
    div().relative().flex_1().min_h_0().w_full().child(
        div().id(id).size_full().overflow_y_scroll().track_scroll(scroll).child(div().w_full().px_6().pt_4().pb_10().child(content)),
    ).vertical_scrollbar(scroll)
}

/// A titled part of a page.
pub fn section(title: impl Into<SharedString>) -> Div {
    v_flex().gap_2().child(heading(title))
}

pub fn heading(title: impl Into<SharedString>) -> Div {
    div().text_sm().font_semibold().child(title.into())
}

/// The box around a list of rows.
pub fn panel(cx: &App) -> Div {
    v_flex().w_full().rounded(cx.theme().radius_lg).border_1().border_color(cx.theme().border).bg(cx.theme().group_box).overflow_hidden()
}

/// One row of a panel; every one but the first is ruled off from the last.
pub fn row(first: bool, cx: &App) -> Div {
    h_flex().w_full().min_w_0().gap_3().px_3().py_2().when(!first, |r| r.border_t_1().border_color(cx.theme().border))
}

/// Text that explains, a step quieter than what it explains.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_xs().text_color(cx.theme().muted_foreground).child(text.into())
}

/// Two lines that share a row with other things: what it is, and what about it.
pub fn lines(title: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &App) -> Div {
    let detail = detail.into();
    v_flex()
        .flex_1()
        .min_w_0()
        .child(div().text_sm().truncate().child(title.into()))
        .when(!detail.is_empty(), |v| v.child(note(detail, cx).truncate()))
}

pub fn tag(text: impl Into<SharedString>) -> Tag {
    Tag::secondary().small().child(text.into())
}

/// Names and values, the values lined up on the right.
pub fn facts(rows: Vec<(SharedString, SharedString)>, cx: &App) -> Div {
    v_flex().gap_1().children(rows.into_iter().map(|(name, value)| {
        h_flex()
            .gap_4()
            .justify_between()
            .text_sm()
            .child(div().flex_none().text_color(cx.theme().muted_foreground).child(name))
            .child(div().min_w_0().truncate().child(value))
    }))
}

/// Nothing to show, and why.
pub fn empty(icon: IconName, title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &App) -> Div {
    let body = body.into();
    v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap_1()
        .py_12()
        .px_6()
        .text_center()
        .child(Icon::new(icon).size_6().text_color(cx.theme().muted_foreground).mb_2())
        .child(div().text_sm().font_medium().child(title.into()))
        .when(!body.is_empty(), |v| v.child(note(body, cx).max_w(rems(28.))))
}

pub fn loading(text: impl Into<SharedString>, cx: &App) -> Div {
    h_flex().w_full().justify_center().gap_2().py_12().child(Spinner::new().small()).child(note(text, cx).text_sm())
}

/// What went wrong reading a page, and a way to try again.
pub fn failed(fault: &Fault, retry: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Div {
    let icon = if fault.not_found { IconName::CircleQuestionMark } else { IconName::TriangleAlert };
    empty(icon, fault.message.clone(), "", cx).child(Button::new("retry").small().label("Try again").mt_3().on_click(move |_, window, cx| retry(window, cx)))
}

/// Opens in the browser.
pub fn external(id: impl Into<ElementId>, label: impl Into<SharedString>, url: impl Into<SharedString>) -> Link {
    Link::new(id).href(url).child(h_flex().gap_1().text_sm().child(label.into()).child(Icon::new(IconName::ArrowUpRight).size_3()))
}

/// A quiet button that is only an icon, so it says what it does on hover.
pub fn icon_button(id: impl Into<ElementId>, icon: IconName, says: impl Into<SharedString>) -> Button {
    let says = says.into();
    Button::new(id).ghost().small().icon(Icon::new(icon)).tooltip(says.clone()).accessibility_label(says)
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Something destructive: say what will go, and only then do it.
pub fn confirm_destroy(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    verb: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) {
    confirm(title, detail, verb, component::button::ButtonVariant::Danger, window, cx, act)
}

pub fn confirm(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    verb: impl Into<SharedString>,
    variant: component::button::ButtonVariant,
    window: &mut Window,
    cx: &mut App,
    act: impl Fn(&mut Window, &mut App) + 'static,
) {
    let (title, detail, verb, act): (_, _, _, Handler) = (title.into(), detail.into(), verb.into(), Rc::new(act));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let act = act.clone();
        dialog.title(title.clone()).description(detail.clone()).show_cancel(true).ok_text(verb.clone()).ok_variant(variant).on_ok(move |_, window, cx| {
            act(window, cx);
            true
        })
    });
}

/// Something filled in or looked over in a dialog, then sent.
pub trait Form: Render + Sized {
    /// The main button, or Return.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>);

    /// Sent and not answered yet. The dialog stays until it is, so that the answer is seen.
    fn busy(&self) -> bool {
        false
    }
}

/// Show a form, starting in `first`. It closes the dialog itself when it is done.
pub fn open_form<F: Form>(title: &'static str, width: Pixels, form: Entity<F>, first: FocusHandle, window: &mut Window, cx: &mut App) {
    let first = std::cell::Cell::new(Some(first));
    window.open_dialog(cx, move |dialog, window, cx| {
        if let Some(first) = first.take() {
            first.focus(window, cx);
        }
        let (sent, held) = (form.clone(), form.clone());
        dialog
            .title(title)
            .w(width)
            .overlay_closable(!form.read(cx).busy())
            .on_ok(move |_, window, cx| {
                sent.update(cx, |form, cx| form.submit(window, cx));
                false
            })
            .on_cancel(move |_, _, cx| !held.read(cx).busy())
            .child(form.clone())
    });
}
