//! Where to start: what came in last, what needs seeing to, and what the collection is made of.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::views::{Counts, Overview};

use super::records::Filter;
use super::Screen;
use crate::format::{count, plural};
use crate::shelf::{self, Width, GAP};
use crate::shell::{self, Route};
use crate::ui::{self, Loaded};
use crate::{artwork, desk};

pub struct OverviewPage {
    overview: Loaded<Overview>,
    width: Width,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl OverviewPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        let mut page = Self { overview: Loaded::Loading, width: Width::default(), scroll: ScrollHandle::new(), _subscriptions: [artwork::follow(cx), cx.observe(&store, |_, _, cx| cx.notify())] };
        page.read(cx);
        page
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let overview = desk::read(cx, |wb| wb.overview());
        cx.spawn(async move |page, cx| {
            let overview = overview.await;
            let _ = page.update(cx, |page, cx| {
                page.overview = overview.into();
                cx.notify();
            });
        })
        .detach();
    }

    fn gaps(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let store = desk::store(cx).read(cx);
        let mut open: Vec<_> = store.gaps.iter().flat_map(|g| g.iter()).filter(|c| c.count > 0).collect();
        open.sort_by_key(|c| std::cmp::Reverse(c.count));
        let body = match (&store.gaps, open.is_empty()) {
            (None, _) if store.gaps_error.is_some() => ui::note("They couldn’t be looked for.", cx).p_3().into_any_element(),
            (None, _) => ui::loading("Looking for gaps", cx).into_any_element(),
            (Some(_), true) => ui::empty(IconName::Check, "Nothing is missing", "", cx).into_any_element(),
            (Some(_), false) => v_flex()
                .children(open.into_iter().take(7).enumerate().map(|(i, check)| {
                    let id = check.id;
                    ui::row(i == 0, cx)
                        .id(id)
                        .cursor_pointer()
                        .role(Role::Button)
                        .aria_label(format!("{}, {}", check.label, check.count))
                        .hover(|s| s.bg(cx.theme().list_hover))
                        .on_click(move |_, window, cx| shell::go(Route::Gaps(Some(id.into())), window, cx))
                        .child(div().flex_1().min_w_0().truncate().text_sm().child(SharedString::from(format!("{}{}", if check.group == "Artists" { "Artists: " } else { "" }, check.label))))
                        .child(ui::note(count(check.count as i64), cx))
                        .child(Icon::new(IconName::ChevronRight).size_4().text_color(cx.theme().muted_foreground))
                }))
                .into_any_element(),
        };
        ui::section("Gaps to fill").flex_1().min_w_0().child(ui::panel(cx).child(body))
    }

    /// The commonest of something, each a way to the records that have it.
    fn bars(&self, title: &'static str, counts: &Counts, most: usize, filter: fn(SharedString) -> Filter, cx: &App) -> impl IntoElement + use<> {
        let top = counts.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1) as f32;
        let theme = cx.theme();
        ui::section(title).flex_1().min_w_0().child(v_flex().gap_0p5().children(counts.iter().take(most).map(|(name, n)| {
            let name = SharedString::from(name.clone());
            let wanted = name.clone();
            h_flex()
                .id(SharedString::from(format!("{title}-{name}")))
                .gap_3()
                .px_2()
                .mx(px(-8.))
                .py_1()
                .rounded(theme.radius)
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(format!("{name}, {n}"))
                .hover(|s| s.bg(theme.list_hover))
                .on_click(move |_, window, cx| shell::go(Route::Records(filter(wanted.clone())), window, cx))
                .child(div().w(rems(7.5)).flex_none().truncate().text_sm().child(name))
                .child(div().flex_1().h_1p5().rounded_full().bg(theme.muted).child(div().h_full().rounded_full().bg(theme.foreground.opacity(0.55)).w(relative(*n as f32 / top))))
                .child(ui::note(count(*n as i64), cx).w(rems(2.8)).flex_none().text_right())
        })))
    }
}

impl Screen for OverviewPage {
    fn title(&self, _: &App) -> SharedString {
        "Overview".into()
    }

    fn refresh(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read(cx);
    }
}

impl Render for OverviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overview = match &self.overview {
            Loaded::Loading => return v_flex().child(ui::loading("Reading the collection", cx)),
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
            Loaded::Ready(overview) => overview,
        };
        let library = &overview.library;
        let headline = format!("{} by {}", plural(library.releases, "record"), plural(library.artists, "artist"));
        let detail = format!(
            "{} on coloured vinyl. {} of {} box sets are linked to the albums inside them, and {} of {} artists have been enriched.",
            count(library.coloured_vinyl as i64),
            count(overview.boxsets.processed as i64),
            count(overview.boxsets.total as i64),
            count(overview.artists.enriched),
            count(overview.artists.total),
        );
        let (columns, tile) = self.width.fit(px(140.), window);
        let mut newest_first = library.decades.clone();
        newest_first.reverse();
        let content = v_flex()
            .gap_8()
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap_6()
                    .child(v_flex().gap_1().min_w_0().child(div().text_2xl().font_semibold().child(SharedString::from(headline))).child(ui::note(detail, cx).text_sm().max_w(rems(44.))))
                    .child(Button::new("check-discogs").flex_none().icon(Icon::new(IconName::Inbox)).label("Check Discogs for arrivals").on_click(|_, window, cx| shell::go(Route::Arrivals, window, cx))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(h_flex().justify_between().child(ui::heading("Latest in")).child(Button::new("all-records").small().label("Every record").on_click(|_, window, cx| shell::go(Route::Records(Filter::default()), window, cx))))
                    .child(self.width.of(div().h_0(), cx.entity_id()))
                    // Two rows, both full.
                    .child(h_flex().items_start().flex_wrap().gap(GAP).children(overview.recent.iter().take((columns * 2).min(overview.recent.len() / columns.max(1) * columns).max(1)).map(|r| shelf::record(r, None, tile, cx)))),
            )
            .child(h_flex().items_start().gap_8().child(self.gaps(cx)).child(self.bars("Genres", &library.genres, 9, |v| Filter { genre: v, ..Filter::default() }, cx)))
            .child(
                h_flex()
                    .items_start()
                    .gap_8()
                    .child(self.bars("Decades", &newest_first, 9, |v| Filter { decade: v, ..Filter::default() }, cx))
                    .child(self.bars("Formats", &library.formats, 9, |v| Filter { format: v, ..Filter::default() }, cx)),
            )
            .when(library.releases == 0, |v| v.child(ui::empty(IconName::Disc3, "No records yet", "Check Discogs for arrivals to bring in the first ones.", cx)));
        v_flex().size_full().child(ui::scroller("overview", &self.scroll, content))
    }
}
