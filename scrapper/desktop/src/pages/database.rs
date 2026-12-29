//! The scrapper's own database, including what the site doesn't show, and its backups.

use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::{Tab as Segment, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::views::Backups;

use super::records::{choices, Choice, Choices};
use super::{Kind, Screen, Tab};
use crate::format::{self, plural};
use crate::ui::{self, Loaded};
use crate::{desk, shell};

/// Rows read at once: a search is the way to the rest.
const MOST: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Records,
    Artists,
    Backups,
}

impl View {
    const ALL: [(Self, &'static str); 3] = [(Self::Records, "Records"), (Self::Artists, "Artists"), (Self::Backups, "Backups")];

    /// What each can be sorted by, as the database names it.
    fn orders(self) -> Vec<Choice> {
        match self {
            Self::Records => vec![Choice::new("date_added", "Recently added"), Choice::new("title", "Title"), Choice::new("year", "Year")],
            _ => vec![Choice::new("name", "Name"), Choice::new("created_at", "Recently created")],
        }
    }
}

/// A row of either table.
struct Row {
    kind: Kind,
    /// What `scrapper db delete` takes.
    id: Option<String>,
    discogs: Option<String>,
    title: String,
    about: String,
    date: Option<String>,
    slug: Option<String>,
}

pub struct DatabasePage {
    view: View,
    query: Entity<InputState>,
    order: SharedString,
    orders: Choices,
    rows: Loaded<Vec<Row>>,
    backups: Option<Backups>,
    file: PathBuf,
    /// Goes up with each search, so a slow one can't replace a later one's rows.
    asked: usize,
    scroll: UniformListScrollHandle,
    page_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl DatabasePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Title, name or Discogs ID").clean_on_escape());
        let (orders, on_order) = choices(SearchableVec::new(View::Records.orders()), &"date_added".into(), false, window, cx, |page: &mut Self, value, _, cx| {
            page.order = value;
            page.read(cx);
        });
        let mut page = Self {
            _subscriptions: vec![
                on_order,
                cx.subscribe(&query, |page: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.read(cx);
                    }
                }),
            ],
            view: View::Records,
            query,
            order: "date_added".into(),
            orders,
            rows: Loaded::Loading,
            backups: None,
            file: desk::workbench(cx).cfg.db_path(),
            asked: 0,
            scroll: UniformListScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
        };
        page.read(cx);
        page
    }

    fn turn_to(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if self.view == view {
            return;
        }
        self.view = view;
        if view != View::Backups {
            let orders = view.orders();
            self.order = component::searchable_list::SearchableListItem::value(&orders[0]).clone();
            let order = self.order.clone();
            self.orders.update(cx, |state, cx| {
                state.set_items(SearchableVec::new(orders), window, cx);
                state.set_selected_value(&order, window, cx);
            });
            self.rows = Loaded::Loading;
            self.scroll = UniformListScrollHandle::new();
        }
        self.read(cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.asked += 1;
        let asked = self.asked;
        if self.view == View::Backups {
            let backups = desk::read(cx, |wb| Ok(wb.backups()));
            cx.spawn(async move |page, cx| {
                let backups = backups.await;
                let _ = page.update(cx, |page, cx| {
                    page.backups = backups.ok();
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let (query, order, artists) = (self.query.read(cx).value().trim().to_string(), self.order.clone(), self.view == View::Artists);
        let rows = desk::read(cx, move |wb| {
            Ok(if artists {
                let row = |r: scrapper::workbench::views::ArtistRow| Row {
                    kind: Kind::Artist,
                    about: String::new(),
                    title: r.summary.name,
                    id: Some(r.summary.id),
                    discogs: r.summary.discogs_id,
                    date: r.summary.created_at,
                    slug: r.slug,
                };
                wb.db_artists(&query, &order, MOST)?.into_iter().map(row).collect::<Vec<_>>()
            } else {
                let row = |r: scrapper::workbench::views::ReleaseRow| {
                    let year = r.summary.year.map(|y| y.to_string());
                    let about = [Some(r.summary.artist_names.join(", ")), year].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                    Row { kind: Kind::Release, about, title: r.summary.title, id: r.summary.discogs_id.clone(), discogs: r.summary.discogs_id, date: r.summary.date_added, slug: r.slug }
                };
                wb.db_releases(&query, &order, MOST)?.into_iter().map(row).collect()
            })
        });
        cx.spawn(async move |page, cx| {
            let rows = rows.await;
            let _ = page.update(cx, |page, cx| {
                if page.asked == asked {
                    page.rows = rows.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = match &self.rows {
            Loaded::Loading => return ui::loading("Reading the database", cx).into_any_element(),
            Loaded::Failed(fault) => {
                let page = cx.weak_entity();
                return ui::failed(
                    fault,
                    move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.read(cx));
                    },
                    cx,
                )
                .into_any_element();
            }
            Loaded::Ready(rows) if rows.is_empty() => return ui::empty(IconName::SearchX, "Nothing matches", "Try fewer words.", cx).into_any_element(),
            Loaded::Ready(rows) => rows.len(),
        };
        let rows = uniform_list(
            "rows",
            count,
            cx.processor(|page: &mut Self, range: Range<usize>, _, cx| {
                let Some(rows) = page.rows.ready() else { return Vec::new() };
                range.filter_map(|i| Some(row(rows.get(i)?, cx).into_any_element())).collect::<Vec<_>>()
            }),
        );
        div().relative().size_full().child(rows.size_full().track_scroll(&self.scroll)).vertical_scrollbar(&self.scroll).into_any_element()
    }

    fn backups(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Backups { dir, backups }) = &self.backups else { return ui::loading("Looking for backups", cx).into_any_element() };
        let busy = desk::store(cx).read(cx).running().any(|j| j.kind == "backup");
        let folder = dir.clone();
        let rows = backups.iter().enumerate().map(|(i, backup)| {
            let file = dir.join(&backup.name);
            ui::row(i == 0, cx)
                .child(ui::lines(backup.name.clone(), backup.modified.as_deref().map(format::ago).unwrap_or_default(), cx))
                .child(ui::note(format::bytes(backup.bytes), cx).flex_none())
                .child(ui::icon_button(("reveal", i), IconName::FolderOpen, "Show in Finder").on_click(move |_, _, cx| cx.reveal_path(&file)))
        });
        let content = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(ui::note(format!("Copies of {}, in {}.", self.file.file_name().unwrap_or_default().to_string_lossy(), folder.display()), cx).text_sm().flex_1().min_w_0())
                    .child(Button::new("back-up").flex_none().label("Back up now").loading(busy).on_click(|_, window, cx| desk::run(["backup"], window, cx))),
            )
            .child(if backups.is_empty() {
                ui::empty(IconName::DatabaseBackup, "No backups yet", "", cx).into_any_element()
            } else {
                ui::panel(cx).children(rows).into_any_element()
            });
        v_flex().size_full().child(ui::scroller("backups", &self.page_scroll, content)).into_any_element()
    }
}

fn row(row: &Row, cx: &App) -> impl IntoElement + use<> {
    let key = row.id.clone().or_else(|| row.discogs.clone()).unwrap_or_else(|| row.title.clone());
    let named = |what: &str| SharedString::from(format!("{what}-{key}"));
    let (kind, title) = (row.kind, row.title.clone());
    let about = match (&row.slug, row.about.is_empty()) {
        (Some(_), _) => row.about.clone(),
        (None, true) => "Not on the site".into(),
        (None, false) => format!("{}, not on the site", row.about),
    };
    div().px_4().child(
        h_flex()
            .gap_3()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .hover(|s| s.bg(cx.theme().list_hover))
            .child(
                h_flex()
                    .id(named("row"))
                    .flex_1()
                    .min_w_0()
                    .when_some(row.slug.clone(), |h, slug| h.cursor_pointer().role(Role::Button).aria_label(title.clone()).on_click(move |_, window, cx| shell::go(kind.route(&slug, Tab::Overview), window, cx)))
                    .child(ui::lines(row.title.clone(), if about.is_empty() { " ".to_string() } else { about }, cx)),
            )
            .child(ui::note(row.discogs.clone().unwrap_or_default(), cx).w(rems(5.5)).flex_none())
            .child(ui::note(row.date.as_deref().map(format::date).unwrap_or_default(), cx).w(rems(6.)).flex_none().text_right())
            .when_some(row.id.clone(), |h, id| {
                let title = title.clone();
                h.child(ui::icon_button(named("delete"), IconName::Trash, format!("Delete {title}…")).on_click(move |_, window, cx| {
                    let id = id.clone();
                    ui::confirm_destroy(
                        format!("Delete {title} from the database?"),
                        format!("Row {id} goes for good. The site goes on listing it until the collection is next written, and its folder is then listed under Gaps. Back up first if you might want it again."),
                        "Delete",
                        window,
                        cx,
                        move |window, cx| desk::run(["db", "delete", kind.name(), &id, "--force"], window, cx),
                    );
                }))
            }),
    )
}

impl Screen for DatabasePage {
    fn title(&self, _: &App) -> SharedString {
        "Database".into()
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read(cx);
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.view == View::Backups {
            self.turn_to(View::Records, window, cx);
        }
        self.query.update(cx, |query, cx| query.focus(window, cx));
        true
    }
}

impl Render for DatabasePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let listing = self.view != View::Backups;
        let searching = !self.query.read(cx).value().trim().is_empty();
        let summary = match self.rows.ready().map(Vec::len) {
            Some(n) if n as u32 == MOST => format!("The first {n}"),
            Some(n) => plural(n, if self.view == View::Artists { "artist" } else { "record" }),
            None => String::new(),
        };
        let body = if listing { self.list(cx) } else { self.backups(cx) };
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .child(
                        TabBar::new("tables")
                            .segmented()
                            .small()
                            .selected_index(View::ALL.iter().position(|(v, _)| *v == self.view).unwrap_or_default())
                            .children(View::ALL.map(|(_, label)| Segment::new().label(label)))
                            .on_click(cx.listener(|page, at: &usize, window, cx| page.turn_to(View::ALL[*at].0, window, cx))),
                    )
                    .when(listing, |h| {
                        h.child(Input::new(&self.query).id("search-database").small().w(rems(17.)).cleanable(true).prefix(Icon::new(IconName::Search).size_3p5().text_color(cx.theme().muted_foreground)))
                            .child(ui::note(summary, cx))
                            .child(div().flex_1())
                            // A search is in order of how well it matches.
                            .when(!searching, |h| h.child(div().w(rems(10.)).child(Select::new(&self.orders).small().accessibility_label("Sort by"))))
                    }),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}
