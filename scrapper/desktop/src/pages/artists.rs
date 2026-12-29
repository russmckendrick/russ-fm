//! Every artist, by name, by how many records they are on, or by the latest of them.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::*;
use scrapper::workbench::library::Library;

use super::records::{choices, Choice, Choices};
use super::Screen;
use crate::format::{self, fold, matches, plural, sort_name};
use crate::shelf::{self, Width, GAP};
use crate::{artwork, desk, ui};

const SMALLEST: Pixels = px(124.);
const SORTS: [&str; 3] = ["Name", "Most records", "Recently added to"];

pub struct ArtistsPage {
    query: Entity<InputState>,
    sort: SharedString,
    sorts: Choices,
    library: Option<Arc<Library>>,
    shown: Vec<usize>,
    width: Width,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ArtistsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Artist").clean_on_escape());
        let orders = SearchableVec::new(SORTS.map(|name| Choice::new(name, name)).to_vec());
        let (sorts, on_sort) = choices(orders, &SORTS[0].into(), false, window, cx, |page: &mut Self, value, _, cx| {
            page.sort = value;
            page.look(cx);
        });
        let store = desk::store(cx).clone();
        let mut page = Self {
            _subscriptions: vec![
                on_sort,
                cx.subscribe(&query, |page: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.look(cx);
                    }
                }),
                cx.observe(&store, |page, _, cx| page.take(cx)),
                artwork::follow(cx),
            ],
            query,
            sort: SORTS[0].into(),
            sorts,
            library: None,
            shown: Vec::new(),
            width: Width::default(),
            scroll: UniformListScrollHandle::new(),
        };
        page.take(cx);
        page
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        let library = desk::store(cx).read(cx).library.clone();
        let same = matches!((&self.library, &library), (Some(old), Some(new)) if Arc::ptr_eq(old, new));
        if !same && library.is_some() {
            self.library = library;
            self.pick(cx);
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.pick(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let Some(library) = &self.library else { return };
        let artists = &library.artists;
        let needle = fold(self.query.read(cx).value().trim());
        self.shown = (0..artists.len()).filter(|i| matches(&fold(&artists[*i].name), &needle)).collect();
        match self.sort.as_ref() {
            "Most records" => self.shown.sort_by_cached_key(|i| (Reverse(artists[*i].release_count), sort_name(&artists[*i].name))),
            "Recently added to" => self.shown.sort_by(|a, b| artists[*b].latest_added.cmp(&artists[*a].latest_added)),
            _ => self.shown.sort_by_cached_key(|i| sort_name(&artists[*i].name)),
        }
        cx.notify();
    }
}

impl Screen for ArtistsPage {
    fn title(&self, _: &App) -> SharedString {
        "Artists".into()
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.take(cx);
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.query.update(cx, |query, cx| query.focus(window, cx));
        true
    }
}

impl Render for ArtistsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (columns, tile) = self.width.fit(SMALLEST, window);
        let height = tile + shelf::caption_height(window) + GAP;
        let total = self.library.as_ref().map(|l| l.artists.len());
        let shown = self.shown.len();
        let body = match total {
            None => ui::loading("Reading the collection", cx).into_any_element(),
            Some(_) if shown == 0 => ui::empty(IconName::SearchX, "No artists match", "Try fewer words.", cx).into_any_element(),
            Some(_) => {
                let rows = uniform_list(
                    "artists",
                    shown.div_ceil(columns),
                    cx.processor(move |page: &mut Self, rows: Range<usize>, _, cx| {
                        let Some(library) = page.library.clone() else { return Vec::new() };
                        rows.map(|row| {
                            let these = page.shown.iter().skip(row * columns).take(columns);
                            h_flex().h(height).items_start().gap(GAP).px_6().children(these.map(|i| shelf::artist(&library.artists[*i], tile, cx)))
                        })
                        .collect::<Vec<_>>()
                    }),
                );
                div().relative().size_full().child(rows.size_full().track_scroll(&self.scroll)).vertical_scrollbar(&self.scroll).into_any_element()
            }
        };
        let summary = total.map(|total| if shown == total { plural(total, "artist") } else { format!("{} of {}", format::count(shown as i64), plural(total, "artist")) });
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .child(Input::new(&self.query).id("search-artists").small().w(rems(17.)).cleanable(true).prefix(Icon::new(IconName::Search).size_3p5().text_color(cx.theme().muted_foreground)))
                    .child(ui::note(summary.unwrap_or_default(), cx))
                    .child(div().flex_1())
                    .child(div().w(rems(11.)).child(Select::new(&self.sorts).small().accessibility_label("Sort by"))),
            )
            .child(self.width.of(div().mx_6().h_0(), cx.entity_id()))
            .child(div().flex_1().min_h_0().child(body))
    }
}
