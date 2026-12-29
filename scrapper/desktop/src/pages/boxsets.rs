//! Box sets: finding the albums inside each one and linking them to it.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab as Segment, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::commands::display;
use scrapper::workbench::views::BoxsetRow;

use super::Screen;
use crate::artwork::{self, Picture};
use crate::format::{self, fold, matches, plural};
use crate::shell::{self, Route};
use crate::ui::{self, Cover, Loaded};
use crate::desk;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shelf {
    /// The albums inside haven't been looked for.
    Closed,
    Opened,
    /// One album in a box: there is nothing to look for.
    Single,
}

impl Shelf {
    const ALL: [Self; 3] = [Self::Closed, Self::Opened, Self::Single];

    /// Where a box belongs. One whose tracklist names no albums can't be opened, so isn't listed.
    fn of(row: &BoxsetRow) -> Option<Self> {
        match (row.summary.single_release, row.processed) {
            (true, _) => Some(Self::Single),
            (_, true) => Some(Self::Opened),
            _ => row.summary.has_headers.then_some(Self::Closed),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Closed => "To open",
            Self::Opened => "Opened",
            Self::Single => "Single albums",
        }
    }
}

pub struct BoxsetsPage {
    boxes: Loaded<Vec<BoxsetRow>>,
    shelf: Shelf,
    query: Entity<InputState>,
    shown: Vec<usize>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl BoxsetsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Title, artist or Discogs ID").clean_on_escape());
        let store = desk::store(cx).clone();
        let mut page = Self {
            _subscriptions: vec![
                cx.subscribe(&query, |page: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.pick(cx);
                    }
                }),
                cx.observe(&store, |_, _, cx| cx.notify()),
                artwork::follow(cx),
            ],
            boxes: Loaded::Loading,
            shelf: Shelf::Closed,
            query,
            shown: Vec::new(),
            scroll: UniformListScrollHandle::new(),
        };
        page.read(cx);
        page
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let boxes = desk::read(cx, |wb| wb.boxsets());
        cx.spawn(async move |page, cx| {
            let boxes = boxes.await;
            let _ = page.update(cx, |page, cx| {
                page.boxes = boxes.into();
                page.pick(cx);
            });
        })
        .detach();
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let needle = fold(self.query.read(cx).value().trim());
        let boxes = self.boxes.ready().map(Vec::as_slice).unwrap_or_default();
        self.shown = (0..boxes.len())
            .filter(|i| Shelf::of(&boxes[*i]) == Some(self.shelf))
            .filter(|i| {
                let b = &boxes[*i].summary;
                matches(&fold(&format!("{} {} {}", b.title, b.artist_names.join(" "), b.discogs_id)), &needle)
            })
            .collect();
        cx.notify();
    }

    fn set_single(&mut self, id: String, single: bool, window: &mut Window, cx: &mut Context<Self>) {
        let set = desk::read(cx, move |wb| wb.set_boxset_single(&id, single));
        cx.spawn_in(window, async move |page, cx| {
            let set = set.await;
            let _ = page.update_in(cx, |page, window, cx| match set {
                Ok(()) => page.read(cx),
                Err(fault) => desk::complain("Couldn’t change that", &fault, window, cx),
            });
        })
        .detach();
    }

    fn row(&self, b: &BoxsetRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = b.summary.discogs_id.clone();
        let slug = b.slug.clone();
        let about = [Some(b.summary.artist_names.join(", ")), b.summary.year.map(|y| y.to_string()), b.summary.date_added.as_deref().map(|d| format!("added {}", format::date(d)))];
        let about = about.into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let args: Vec<String> = ["release", "--boxset", &id, "--save"].map(String::from).to_vec();
        let again: Vec<String> = args.iter().cloned().chain(["--force-refresh".to_string()]).collect();
        let doing = |args: &[String]| desk::store(cx).read(cx).doing(&display(args));
        let (busy, busy_again) = (doing(&args), doing(&again));
        let named = |what: &str| SharedString::from(format!("{what}-{id}"));
        let single = {
            let id = id.clone();
            move |on: bool, label: &'static str, name: SharedString, cx: &mut Context<Self>| {
                Button::new(name).small().label(label).on_click(cx.listener(move |page, _, window, cx| page.set_single(id.clone(), on, window, cx)))
            }
        };
        div().px_4().child(
            h_flex()
                .gap_3()
                .px_2()
                .py_1p5()
                .rounded(cx.theme().radius)
                .hover(|s| s.bg(cx.theme().list_hover))
                .child(
                    h_flex()
                        .id(named("box"))
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .when_some(slug.clone(), |h, slug| h.cursor_pointer().role(Role::Button).aria_label(b.summary.title.clone()).on_click(move |_, window, cx| shell::go(Route::record(&slug), window, cx)))
                        .child(Cover::new(slug.as_deref().map(Picture::cover)).size_10())
                        .child(ui::lines(b.summary.title.clone(), about, cx)),
                )
                .when(b.summary.member_count > 0, |h| h.child(ui::note(plural(b.summary.member_count, "album"), cx).flex_none()))
                .map(|h| match self.shelf {
                    Shelf::Single => h.child(single(false, "It’s a box set after all", named("box-again"), cx)),
                    shelf => h
                        .when(shelf == Shelf::Closed, |h| h.child(single(true, "It’s a single album", named("single"), cx)))
                        .child(Button::new(named("again")).small().label("Fetch and open").tooltip("Fetch the box from Discogs again first").loading(busy_again).on_click(move |_, window, cx| desk::run(again.clone(), window, cx)))
                        .child(Button::new(named("open")).small().label(if shelf == Shelf::Closed { "Open it" } else { "Open it again" }).tooltip("Find the albums inside and link them").loading(busy).on_click(move |_, window, cx| desk::run(args.clone(), window, cx))),
                }),
        )
    }
}

impl Screen for BoxsetsPage {
    fn title(&self, _: &App) -> SharedString {
        "Box sets".into()
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read(cx);
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.query.update(cx, |query, cx| query.focus(window, cx));
        true
    }
}

impl Render for BoxsetsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let boxes = match &self.boxes {
            Loaded::Loading => return v_flex().child(ui::loading("Reading the box sets", cx)),
            Loaded::Failed(fault) => {
                let page = cx.weak_entity();
                return v_flex().child(ui::failed(
                    fault,
                    move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.read(cx));
                    },
                    cx,
                ));
            }
            Loaded::Ready(boxes) => boxes,
        };
        let on = |shelf: Shelf| boxes.iter().filter(|b| Shelf::of(b) == Some(shelf)).count();
        let searching = !self.query.read(cx).value().trim().is_empty();
        let body = if self.shown.is_empty() {
            let (title, why) = match self.shelf {
                _ if searching => ("No box sets match", "Try fewer words."),
                Shelf::Closed => ("Every box has been opened", ""),
                Shelf::Opened => ("None opened yet", ""),
                Shelf::Single => ("None yet", "Some boxes hold one album in a special edition. Mark those as single albums and they’re left alone."),
            };
            ui::empty(IconName::Package, title, why, cx).into_any_element()
        } else {
            let rows = uniform_list(
                "boxes",
                self.shown.len(),
                cx.processor(|page: &mut Self, rows: Range<usize>, _, cx| {
                    let Some(boxes) = page.boxes.ready() else { return Vec::new() };
                    rows.filter_map(|i| Some(page.row(boxes.get(*page.shown.get(i)?)?, cx).into_any_element())).collect::<Vec<_>>()
                }),
            );
            div().relative().size_full().child(rows.size_full().track_scroll(&self.scroll)).vertical_scrollbar(&self.scroll).into_any_element()
        };
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .child(
                        TabBar::new("shelves")
                            .segmented()
                            .small()
                            .selected_index(Shelf::ALL.iter().position(|s| *s == self.shelf).unwrap_or_default())
                            .children(Shelf::ALL.map(|s| Segment::new().label(format!("{} ({})", s.label(), on(s)))))
                            .on_click(cx.listener(|page, at: &usize, _, cx| {
                                page.shelf = Shelf::ALL[*at];
                                page.scroll = UniformListScrollHandle::new();
                                page.pick(cx);
                            })),
                    )
                    .child(ui::note("Albums in a box keep their own pages, but aren’t counted twice.", cx).flex_1().min_w_0().truncate())
                    .child(Input::new(&self.query).id("search-boxes").small().w(rems(15.)).cleanable(true).prefix(Icon::new(IconName::Search).size_3p5().text_color(cx.theme().muted_foreground))),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}
