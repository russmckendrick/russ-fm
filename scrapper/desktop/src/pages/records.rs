//! Every record: searched, filtered and sorted as it's typed, as covers or as a list.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tab::{Tab as Segment, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IndexPath, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::library::{Library, LibraryItem};

use super::Screen;
use crate::artwork::{self, Picture};
use crate::format::{self, fold, matches, sort_name};
use crate::shelf::{self, Width, GAP};
use crate::shell::{self, Route};
use crate::store::Store;
use crate::ui::{self, Cover};
use crate::{desk, format::plural};

/// The smallest a cover gets.
const SMALLEST: Pixels = px(150.);

/// What to show; all of it by default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    /// A genre or a style.
    pub genre: SharedString,
    pub format: SharedString,
    /// `1980s`
    pub decade: SharedString,
    pub coloured: bool,
}

impl Filter {
    pub fn genre(genre: &str) -> Self {
        Self { genre: genre.to_string().into(), ..Self::default() }
    }

    fn admits(&self, item: &LibraryItem) -> bool {
        let any = |wanted: &SharedString, has: &[String]| has.iter().any(|h| *h == *wanted.as_ref());
        (self.genre.is_empty() || any(&self.genre, &item.genres) || any(&self.genre, &item.styles))
            && (self.format.is_empty() || item.format.as_deref() == Some(self.format.as_ref()))
            && (self.decade.is_empty() || item.decade().as_deref() == Some(self.decade.as_ref()))
            && (!self.coloured || !item.vinyl_colours.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Added,
    Artist,
    Title,
    Newest,
    Oldest,
    Listeners,
}

impl Sort {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Added, "Recently added"),
        (Self::Artist, "Artist"),
        (Self::Title, "Title"),
        (Self::Newest, "Newest release"),
        (Self::Oldest, "Oldest release"),
        (Self::Listeners, "Most listened to"),
    ];

    fn sort(self, items: &[LibraryItem], shown: &mut [usize]) {
        match self {
            Self::Added => shown.sort_by(|a, b| items[*b].date_added.cmp(&items[*a].date_added)),
            Self::Artist => shown.sort_by_cached_key(|i| (sort_name(&items[*i].artist), items[*i].year)),
            Self::Title => shown.sort_by_cached_key(|i| sort_name(&items[*i].title)),
            Self::Newest => shown.sort_by_key(|i| Reverse(items[*i].year)),
            Self::Oldest => shown.sort_by_key(|i| items[*i].year.unwrap_or(i64::MAX)),
            Self::Listeners => shown.sort_by_key(|i| Reverse(items[*i].listeners)),
        }
    }
}

/// An entry in one of the menus: what it stands for, and how many records it would leave.
#[derive(Clone)]
pub struct Choice {
    value: SharedString,
    title: SharedString,
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self { value: value.into(), title: title.into() }
    }

    fn counted(all: &'static str, counts: impl IntoIterator<Item = (String, usize)>) -> SearchableVec<Self> {
        let rest = counts.into_iter().map(|(name, n)| Self::new(name.clone(), format!("{name} ({})", format::count(n as i64))));
        SearchableVec::new(std::iter::once(Self::new("", all)).chain(rest).collect::<Vec<_>>())
    }
}

impl SearchableListItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

pub type Choices = Entity<SelectState<SearchableVec<Choice>>>;

/// A menu of choices, the one with `value` chosen.
pub fn choices<V: 'static>(
    items: SearchableVec<Choice>,
    value: &SharedString,
    searchable: bool,
    window: &mut Window,
    cx: &mut Context<V>,
    chosen: impl Fn(&mut V, SharedString, &mut Window, &mut Context<V>) + 'static,
) -> (Choices, Subscription) {
    let state = cx.new(|cx| SelectState::new(items, Some(IndexPath::default()), window, cx).searchable(searchable));
    state.update(cx, |state, cx| state.set_selected_value(value, window, cx));
    let subscription = cx.subscribe_in(&state, window, move |view, _, event: &SelectEvent<SearchableVec<Choice>>, window, cx| {
        let SelectEvent::Confirm(value) = event;
        chosen(view, value.clone().unwrap_or_default(), window, cx);
    });
    (state, subscription)
}

pub struct RecordsPage {
    query: Entity<InputState>,
    filter: Filter,
    sort: Sort,
    listed: bool,
    genres: Choices,
    formats: Choices,
    decades: Choices,
    sorts: Choices,
    library: Option<Arc<Library>>,
    /// Each record's words, folded, in the library's order.
    words: Vec<String>,
    /// Which records to show, in order.
    shown: Vec<usize>,
    width: Width,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl RecordsPage {
    pub fn new(filter: Filter, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Title, artist, label or Discogs ID").clean_on_escape());
        let none = || Choice::counted("", []);
        let (genres, on_genre) = choices(none(), &filter.genre, true, window, cx, |page, value, _, cx| {
            page.filter.genre = value;
            page.look(cx);
        });
        let (formats, on_format) = choices(none(), &filter.format, false, window, cx, |page, value, _, cx| {
            page.filter.format = value;
            page.look(cx);
        });
        let (decades, on_decade) = choices(none(), &filter.decade, false, window, cx, |page, value, _, cx| {
            page.filter.decade = value;
            page.look(cx);
        });
        let orders = SearchableVec::new(Sort::ALL.map(|(_, name)| Choice::new(name, name)).to_vec());
        let (sorts, on_sort) = choices(orders, &Sort::ALL[0].1.into(), false, window, cx, |page, value, _, cx| {
            page.sort = Sort::ALL.iter().find(|(_, name)| *name == value.as_ref()).map_or(Sort::Added, |(sort, _)| *sort);
            page.look(cx);
        });
        let store = desk::store(cx).clone();
        let mut page = Self {
            _subscriptions: vec![
                on_genre,
                on_format,
                on_decade,
                on_sort,
                cx.subscribe(&query, |page, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.look(cx);
                    }
                }),
                cx.observe_in(&store, window, |page, store, window, cx| page.take(store, window, cx)),
                artwork::follow(cx),
            ],
            query,
            filter,
            sort: Sort::Added,
            listed: false,
            genres,
            formats,
            decades,
            sorts,
            library: None,
            words: Vec::new(),
            shown: Vec::new(),
            width: Width::default(),
            scroll: UniformListScrollHandle::new(),
        };
        page.take(store, window, cx);
        page
    }

    /// The library, when there is a new one.
    fn take(&mut self, store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) {
        let library = store.read(cx).library.clone();
        let same = match (&self.library, &library) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        let Some(library) = library.filter(|_| !same) else { return };
        let mut genres = tally(library.items.iter().flat_map(|i| {
            let mut all: Vec<&String> = i.genres.iter().chain(&i.styles).collect();
            all.sort();
            all.dedup();
            all.into_iter().cloned()
        }));
        genres.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut formats = tally(library.items.iter().filter_map(|i| i.format.clone()));
        formats.sort_by_key(|f| std::cmp::Reverse(f.1));
        let decades = tally(library.items.iter().filter_map(LibraryItem::decade));
        for (state, all, counts, value) in [
            (&self.genres, "Any genre", genres, &self.filter.genre),
            (&self.formats, "Any format", formats, &self.filter.format),
            (&self.decades, "Any decade", decades, &self.filter.decade),
        ] {
            state.update(cx, |state, cx| {
                state.set_items(Choice::counted(all, counts), window, cx);
                state.set_selected_value(value, window, cx);
            });
        }
        self.words = library
            .items
            .iter()
            .map(|i| fold(&format!("{} {} {} {} {}", i.title, i.artist, i.labels.join(" "), i.vinyl_colours.join(" "), i.discogs_id.as_deref().unwrap_or_default())))
            .collect();
        self.library = Some(library);
        self.pick(cx);
    }

    /// Something about what to show has changed: start again from the top.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.pick(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        let Some(library) = &self.library else { return };
        let needle = fold(self.query.read(cx).value().trim());
        self.shown = (0..library.items.len()).filter(|i| self.filter.admits(&library.items[*i]) && matches(&self.words[*i], &needle)).collect();
        self.sort.sort(&library.items, &mut self.shown);
        cx.notify();
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::default();
        for state in [&self.genres, &self.formats, &self.decades] {
            state.update(cx, |state, cx| state.set_selected_value(&"".into(), window, cx));
        }
        self.query.update(cx, |query, cx| query.set_value("", window, cx));
        self.look(cx);
    }

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .px_6()
            .py_3()
            .child(Input::new(&self.query).id("search-records").small().w(rems(17.)).cleanable(true).prefix(Icon::new(IconName::Search).size_3p5().text_color(cx.theme().muted_foreground)))
            .child(div().w(rems(10.)).child(Select::new(&self.genres).small().menu_width(rems(16.)).accessibility_label("Genre or style").search_placeholder("Find a genre or style")))
            .child(div().w(rems(8.5)).child(Select::new(&self.formats).small().accessibility_label("Format")))
            .child(div().w(rems(8.)).child(Select::new(&self.decades).small().accessibility_label("Decade")))
            .child(Checkbox::new("coloured").small().label("Coloured vinyl").checked(self.filter.coloured).on_change(cx.listener(|page, on: &bool, _, cx| {
                page.filter.coloured = *on;
                page.look(cx);
            })))
            .child(div().flex_1())
            .child(div().w(rems(10.)).child(Select::new(&self.sorts).small().accessibility_label("Sort by")))
            .child(
                TabBar::new("as")
                    .segmented()
                    .small()
                    .selected_index(self.listed as usize)
                    .child(Segment::new().icon(Icon::new(IconName::LayoutGrid)).aria_label("Covers"))
                    .child(Segment::new().icon(Icon::new(IconName::List)).aria_label("List"))
                    .on_click(cx.listener(|page, at: &usize, _, cx| {
                        page.listed = *at == 1;
                        page.scroll = UniformListScrollHandle::new();
                        cx.notify();
                    })),
            )
    }

    fn covers(&self, window: &Window, cx: &mut Context<Self>) -> UniformList {
        let (columns, tile) = self.width.fit(SMALLEST, window);
        let height = tile + shelf::caption_height(window) + GAP;
        uniform_list(
            "records",
            self.shown.len().div_ceil(columns),
            cx.processor(move |page: &mut Self, rows: Range<usize>, _, cx| {
                let Some(library) = page.library.clone() else { return Vec::new() };
                rows.map(|row| {
                    let these = page.shown.iter().skip(row * columns).take(columns);
                    h_flex().h(height).items_start().gap(GAP).px_6().children(these.map(|i| shelf::record(&library.items[*i], None, tile, cx)))
                })
                .collect::<Vec<_>>()
            }),
        )
    }

    fn list(&self, cx: &mut Context<Self>) -> UniformList {
        uniform_list(
            "records-list",
            self.shown.len(),
            cx.processor(|page: &mut Self, rows: Range<usize>, _, cx| {
                let Some(library) = page.library.clone() else { return Vec::new() };
                rows.map(|row| record_row(&library.items[page.shown[row]], cx).into_any_element()).collect::<Vec<_>>()
            }),
        )
    }
}

fn record_row(item: &LibraryItem, cx: &App) -> impl IntoElement + use<> {
    let slug: SharedString = item.slug.clone().into();
    let (menu_slug, discogs) = (slug.clone(), item.discogs_id.clone());
    let cell = |text: String, width: f32| ui::note(text, cx).flex_none().w(rems(width)).truncate();
    div().px_4().child(
        h_flex()
            .id(slug.clone())
            .w_full()
            .gap_3()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .role(Role::Button)
            .aria_label(format!("{}, {}", item.title, item.artist))
            .tab_index(0)
            .hover(|s| s.bg(cx.theme().list_hover))
            .focus_visible(|s| s.bg(cx.theme().list_active))
            .on_click(move |_, window, cx| shell::go(Route::record(&slug), window, cx))
            .child(Cover::new(Picture::cover(&item.slug)).tint(item.color.as_deref()).size_9())
            .child(ui::lines(item.title.clone(), item.artist.clone(), cx))
            .child(cell(item.vinyl_colours.join(", "), 11.))
            .child(cell(item.format.clone().unwrap_or_default(), 7.))
            .child(cell(item.year.map(|y| y.to_string()).unwrap_or_default(), 3.))
            .child(cell(item.date_added.as_deref().map(format::date).unwrap_or_default(), 6.5).text_right())
            .context_menu(move |menu, _, _| shelf::record_menu(menu, &menu_slug, discogs.as_deref())),
    )
}

/// How many of each, by name.
fn tally(names: impl Iterator<Item = String>) -> Vec<(String, usize)> {
    let mut counts = std::collections::BTreeMap::new();
    for name in names {
        *counts.entry(name).or_default() += 1;
    }
    counts.into_iter().collect()
}

impl Screen for RecordsPage {
    fn title(&self, _: &App) -> SharedString {
        "Records".into()
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take(desk::store(cx).clone(), window, cx);
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.query.update(cx, |query, cx| query.focus(window, cx));
        true
    }
}

impl Render for RecordsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (total, shown) = (self.library.as_ref().map(|l| l.items.len()), self.shown.len());
        let filtered = self.filter != Filter::default() || !self.query.read(cx).value().trim().is_empty();
        let body = match total {
            None => match &desk::store(cx).read(cx).library_error {
                Some(error) => ui::empty(IconName::TriangleAlert, "Couldn’t read collection.json", error.clone(), cx).into_any_element(),
                None => ui::loading("Reading the collection", cx).into_any_element(),
            },
            Some(_) if shown == 0 => ui::empty(IconName::SearchX, "No records match", "Try fewer words, or take off a filter.", cx)
                .child(Button::new("clear").small().mt_3().label("Show every record").on_click(cx.listener(|page, _, window, cx| page.clear(window, cx))))
                .into_any_element(),
            Some(_) => {
                let list = if self.listed { self.list(cx) } else { self.covers(window, cx) };
                div().relative().size_full().child(list.size_full().track_scroll(&self.scroll)).vertical_scrollbar(&self.scroll).into_any_element()
            }
        };
        let summary = total.map(|total| if filtered { format!("{} of {}", format::count(shown as i64), plural(total, "record")) } else { plural(total, "record") });
        v_flex()
            .size_full()
            .child(self.bar(cx))
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .h_7()
                    .px_6()
                    .pb_1()
                    .child(ui::note(summary.unwrap_or_default(), cx))
                    .when(filtered && shown > 0, |h| h.child(Button::new("clear-filters").xsmall().label("Clear filters").on_click(cx.listener(|page, _, window, cx| page.clear(window, cx))))),
            )
            // Measured inside the margins the rows have.
            .child(self.width.of(div().mx_6().h_0(), cx.entity_id()))
            .child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn library() -> Vec<LibraryItem> {
        let entry = |title: &str, artist: &str, year: i64, genre: &str, added: &str| {
            serde_json::json!({
                "release_name": title, "release_artist": artist, "genre_names": [genre], "uri_release": format!("/album/{}/", title.to_lowercase()),
                "date_added": added, "date_release_year": year.to_string(),
            })
        };
        let entries = [entry("Spirit", "Talk Talk", 1988, "Rock", "2024-01-01"), entry("Debut", "Björk", 1993, "Pop", "2025-01-01"), entry("Closer", "The Chills", 1980, "Rock", "2023-01-01")];
        scrapper::workbench::library::build(&entries, &Default::default()).items
    }

    #[test]
    fn sorting_and_filtering() {
        let items = library();
        assert_eq!(items.len(), 3, "the test's entries are read");
        let order = |sort: Sort| {
            let mut shown = vec![0, 1, 2];
            sort.sort(&items, &mut shown);
            shown.into_iter().map(|i| items[i].artist.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(order(Sort::Added), ["Björk", "Talk Talk", "The Chills"]);
        // "The Chills" is filed under C.
        assert_eq!(order(Sort::Artist), ["Björk", "The Chills", "Talk Talk"]);
        assert!(Filter::default().admits(&items[0]));
        assert!(Filter::genre("Rock").admits(&items[0]) && !Filter::genre("Rock").admits(&items[1]));
        assert!(!Filter { coloured: true, ..Filter::default() }.admits(&items[0]));
    }
}
