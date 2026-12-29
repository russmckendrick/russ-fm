//! What is missing or mismatched across the database and the site's files, and what fixes it.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::commands::display;
use scrapper::workbench::health::{self, Check, Item};

use super::{Kind, Screen, Tab};
use crate::artwork::{self, Picture};
use crate::format::{count, plural};
use crate::ui::{self, Cover};
use crate::{desk, shell};

pub struct GapsPage {
    chosen: Option<SharedString>,
    list: ScrollHandle,
    scroll: UniformListScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl GapsPage {
    pub fn new(chosen: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        Self { chosen, list: ScrollHandle::new(), scroll: UniformListScrollHandle::new(), _subscriptions: [artwork::follow(cx), cx.observe(&store, |_, _, cx| cx.notify())] }
    }

    fn checks(&self, checks: &[Check], shown: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups: Vec<&str> = Vec::new();
        for check in checks {
            if !groups.contains(&check.group) {
                groups.push(check.group);
            }
        }
        let theme = cx.theme();
        let list = v_flex().id("checks").size_full().p_3().gap_4().overflow_y_scroll().track_scroll(&self.list).children(groups.into_iter().map(|group| {
            v_flex().gap_0p5().child(ui::note(group.to_string(), cx).px_2().pb_1()).children(checks.iter().filter(|c| c.group == group).map(|check| {
                let (id, chosen) = (check.id, check.id == shown);
                h_flex()
                    .id(id)
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(format!("{}, {}", check.label, check.count))
                    .when(chosen, |r| r.bg(theme.list_active))
                    .when(!chosen, |r| r.hover(|s| s.bg(theme.list_hover)))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.chosen = Some(id.into());
                        page.scroll = UniformListScrollHandle::new();
                        cx.notify();
                    }))
                    .child(div().flex_1().min_w_0().truncate().text_sm().when(check.count == 0, |d| d.text_color(theme.muted_foreground)).child(check.label))
                    .child(if check.count == 0 {
                        Icon::new(IconName::Check).size_4().text_color(theme.success).into_any_element()
                    } else {
                        ui::note(count(check.count as i64), cx).into_any_element()
                    })
            }))
        }));
        div().relative().w(rems(20.)).flex_none().h_full().border_r_1().border_color(theme.border).child(list).vertical_scrollbar(&self.list)
    }

    fn check(&self, checks: Arc<Vec<Check>>, at: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let check = &checks[at];
        let theme = cx.theme();
        let listed = check.items.len();
        let head = h_flex()
            .flex_none()
            .items_start()
            .gap_4()
            .px_6()
            .py_4()
            .child(v_flex().flex_1().min_w_0().gap_1().child(div().font_semibold().child(check.label)).child(ui::note(check.help, cx).text_sm()))
            .when_some(check.fix_all.clone().filter(|_| check.count > 0), |h, args| {
                let command = display(&args);
                let busy = desk::store(cx).read(cx).doing(&command);
                h.child(Button::new("fix-all").flex_none().label(check.fix_all_label.unwrap_or("Fix all")).tooltip(command).loading(busy).on_click(move |_, window, cx| desk::run(args.clone(), window, cx)))
            });
        let body = if check.count == 0 {
            ui::empty(IconName::Check, "Nothing to fix here", "", cx).into_any_element()
        } else if listed == 0 {
            ui::empty(IconName::Info, plural(check.count, "record"), "They aren’t listed one by one, but can be fixed together.", cx).into_any_element()
        } else {
            let (checks, scroll) = (checks.clone(), &self.scroll);
            let rows = uniform_list("gaps", listed, cx.processor(move |_: &mut Self, rows: Range<usize>, _, cx| rows.map(|i| item(&checks[at].items[i], cx).into_any_element()).collect::<Vec<_>>()));
            div().relative().size_full().child(rows.size_full().py_1().track_scroll(scroll)).vertical_scrollbar(scroll).into_any_element()
        };
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(head)
            .when(listed > 0 && listed < check.count, |v| v.child(ui::note(format!("The newest {} of {}.", count(listed as i64), count(check.count as i64)), cx).px_6().pb_2()))
            .child(div().flex_1().min_h_0().border_t_1().border_color(theme.border).child(body))
    }
}

fn item(item: &Item, cx: &App) -> impl IntoElement + use<> {
    let artist = item.kind == "artist";
    let kind = if artist { Kind::Artist } else { Kind::Release };
    let slug = item.slug.clone();
    let named = |what: &str| SharedString::from(format!("{what}-{slug}"));
    let open = |tab: Tab| {
        let route = kind.route(&slug, tab);
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| shell::go(route.clone(), window, cx)
    };
    let orphan = item.action == Some("remove-folder");
    div().px_4().child(
        h_flex()
            .gap_3()
            .px_2()
            .py_1p5()
            .rounded(cx.theme().radius)
            .hover(|s| s.bg(cx.theme().list_hover))
            .child(
                h_flex()
                    .id(named("gap"))
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(item.title.clone())
                    .on_click(open(Tab::Overview))
                    .child(if artist { Cover::new(Picture::avatar(&item.slug)).round() } else { Cover::new(Picture::cover(&item.slug)) }.size_9())
                    .child(ui::lines(item.title.clone(), item.subtitle.clone(), cx)),
            )
            .when(!orphan, |h| h.child(Button::new(named("edit")).small().label("Edit").on_click(open(Tab::Edit))))
            .when(orphan, |h| {
                let folder = slug.clone();
                h.child(Button::new(named("remove")).small().label("Delete the folder…").on_click(move |_, window, cx| {
                    let slug = folder.clone();
                    ui::confirm_destroy(format!("Delete public/album/{slug}/?"), "The folder and the pictures in it go. Nothing in the database refers to it.", "Delete", window, cx, move |window, cx| {
                        let slug = slug.clone();
                        let removed = desk::read(cx, move |wb| health::remove_orphan_folder(wb, &slug));
                        window
                            .spawn(cx, async move |cx| {
                                let removed = removed.await;
                                let _ = cx.update(|window, cx| match removed {
                                    Ok(()) => shell::changed(window, cx),
                                    Err(fault) => desk::complain("Couldn’t delete it", &fault, window, cx),
                                });
                            })
                            .detach();
                    });
                }))
            })
            .when_some(item.fix.clone(), |h, args| {
                let command = display(&args);
                let busy = desk::store(cx).read(cx).doing(&command);
                h.child(Button::new(named("fix")).small().label("Fix").tooltip(command).loading(busy).on_click(move |_, window, cx| desk::run(args.clone(), window, cx)))
            }),
    )
}

impl Screen for GapsPage {
    fn title(&self, _: &App) -> SharedString {
        "Gaps".into()
    }

    /// The store looks for them again itself.
    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for GapsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = desk::store(cx).read(cx);
        let Some(checks) = store.gaps.clone() else {
            return match &store.gaps_error {
                Some(why) => v_flex().child(ui::empty(IconName::TriangleAlert, "Couldn’t look for gaps", why.clone(), cx)),
                None => v_flex().child(ui::loading("Looking through every record and artist", cx)),
            };
        };
        // The one asked for, else the first with something to do.
        let at = self.chosen.as_ref().and_then(|id| checks.iter().position(|c| c.id == id.as_ref())).or_else(|| checks.iter().position(|c| c.count > 0)).unwrap_or(0);
        if checks.is_empty() {
            return v_flex().child(ui::empty(IconName::Check, "Nothing is missing", "", cx));
        }
        let shown = checks[at].id;
        v_flex().size_full().child(h_flex().flex_1().min_h_0().items_stretch().child(self.checks(&checks, shown, cx)).child(self.check(checks.clone(), at, cx)))
    }
}
