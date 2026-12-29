//! What the site is built from besides the records: files its own scripts make.

use gpui_kit::component::button::Button;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::actions::SiteScript;

use super::Screen;
use crate::{desk, ui};

pub struct AssetsPage {
    scroll: ScrollHandle,
    _store: Subscription,
}

struct Asset {
    name: &'static str,
    about: &'static str,
    /// The command that does the same in a terminal.
    command: &'static str,
    /// `None` rebuilds collection.json, which the scrapper does itself.
    script: Option<SiteScript>,
    run: &'static str,
    /// What redoing the ones already made is called, where that can be done.
    all: Option<&'static str>,
}

const ASSETS: [Asset; 4] = [
    Asset {
        name: "The collection",
        about: "collection.json, the list the whole site reads. It is written after every change here, so this is for when something else has changed the database.",
        command: "scrapper generate-collection",
        script: None,
        run: "Write it again",
        all: None,
    },
    Asset {
        name: "Sleeve colours",
        about: "The colours each record’s page takes from its sleeve. For one record, use the menu on its page.",
        command: "pnpm generate-colors",
        script: Some(SiteScript::Colors),
        run: "Read new sleeves",
        all: Some("Read every sleeve again"),
    },
    Asset {
        name: "Faces in artist pictures",
        about: "Where the faces are in each picture, so that none is cropped out. For one artist, use the menu on their page.",
        command: "pnpm generate-artist-images",
        script: Some(SiteScript::ArtistImages),
        run: "Look at new pictures",
        all: Some("Look at every picture again"),
    },
    Asset {
        name: "The map of who played with whom",
        about: "The Explore pages’ links, from album credits and Discogs’ band members, groups and aliases. The site makes its own when it is deployed; run this to see new records on it here.",
        command: "pnpm generate-explore",
        script: Some(SiteScript::Explore),
        run: "Draw it again",
        all: None,
    },
];

impl AssetsPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        Self { scroll: ScrollHandle::new(), _store: cx.observe(&store, |_, _, cx| cx.notify()) }
    }
}

fn start(script: Option<SiteScript>, all: bool, window: &mut Window, cx: &mut App) {
    desk::start(window, cx, move |wb| match script {
        Some(script) => wb.site_script(script, None, all),
        None => wb.generate_collection(),
    });
}

impl Screen for AssetsPage {
    fn title(&self, _: &App) -> SharedString {
        "Site assets".into()
    }

    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for AssetsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = desk::store(cx).read(cx);
        let running = |script: Option<SiteScript>| {
            let kind = script.map_or("generate-collection", SiteScript::name);
            store.running().any(|j| j.kind == kind)
        };
        let rows = ASSETS.iter().enumerate().map(|(i, asset)| {
            let busy = running(asset.script);
            let script = asset.script;
            ui::row(i == 0, cx)
                .items_start()
                .gap_6()
                .p_4()
                .child(v_flex().flex_1().min_w_0().gap_1().child(ui::heading(asset.name)).child(ui::note(asset.about, cx).text_sm().max_w(rems(40.))).child(ui::note(asset.command, cx).font_family(cx.theme().mono_font_family.clone())))
                .child(
                    h_flex()
                        .flex_none()
                        .gap_2()
                        .when_some(asset.all.filter(|_| !busy), |h, all| {
                            let (title, detail) = (format!("{all}?"), "That goes through the whole collection, and replaces what has been made so far with much the same.");
                            h.child(Button::new(("all", i)).small().label(format!("{all}…")).on_click(move |_, window, cx| {
                                ui::confirm(title.clone(), detail, "Start", component::button::ButtonVariant::Primary, window, cx, move |window, cx| start(script, true, window, cx));
                            }))
                        })
                        .child(Button::new(("run", i)).small().label(asset.run).loading(busy).on_click(move |_, window, cx| start(script, false, window, cx))),
                )
        });
        let content = v_flex().gap_3().child(ui::note("These are files in the site’s repository. Commit them along with the records.", cx).text_sm()).child(ui::panel(cx).children(rows));
        v_flex().size_full().child(ui::scroller("assets", &self.scroll, content))
    }
}
