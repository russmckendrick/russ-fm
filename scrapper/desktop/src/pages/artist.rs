//! One artist: who they are, their records here, and everything that can be done to them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::actions::SiteScript;
use scrapper::workbench::views::ArtistPage as Page;
use serde_json::Value;

use super::editor::Editor;
use super::images::Images;
use super::json::JsonViewer;
use super::{links, names, prose, tab_bar, text, Kind, Screen, Tab};
use crate::artwork::{self, Picture};
use crate::format::{self, plural};
use crate::shelf::{self, Width, GAP};
use crate::ui::{self, Cover, Loaded};
use crate::desk;

/// A biography longer than this starts folded.
const LONG: usize = 1100;

pub struct ArtistPage {
    slug: SharedString,
    tab: Tab,
    page: Loaded<Page>,
    unfolded: bool,
    editor: Option<Entity<Editor>>,
    images: Option<Entity<Images>>,
    data: Option<Entity<JsonViewer>>,
    width: Width,
    scroll: ScrollHandle,
    _artwork: Subscription,
}

impl ArtistPage {
    pub fn new(slug: SharedString, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            slug,
            tab: Tab::Overview,
            page: Loaded::Loading,
            unfolded: false,
            editor: None,
            images: None,
            data: None,
            width: Width::default(),
            scroll: ScrollHandle::new(),
            _artwork: artwork::follow(cx),
        };
        page.turn_to(tab, window, cx);
        page.read(cx);
        page
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let slug = self.slug.to_string();
        let page = desk::read(cx, move |wb| {
            let mut page = wb.artist_page(&slug)?;
            page.releases.sort_by_key(|r| r.year.unwrap_or(i64::MAX));
            super::lighten(&mut page.public, page.record.as_mut().map(|r| &mut r.raw_data));
            Ok(page)
        });
        cx.spawn(async move |this, cx| {
            let page = page.await;
            let _ = this.update(cx, |this, cx| {
                this.page = page.into();
                cx.notify();
            });
        })
        .detach();
    }

    fn turn_to(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        let slug = self.slug.clone();
        match tab {
            Tab::Edit if self.editor.is_none() => self.editor = Some(cx.new(|cx| Editor::new(Kind::Artist, slug, window, cx))),
            Tab::Images if self.images.is_none() => self.images = Some(cx.new(|cx| Images::new(Kind::Artist, slug, cx))),
            Tab::Data if self.data.is_none() => self.data = Some(cx.new(|cx| JsonViewer::new(Kind::Artist, slug, cx))),
            _ => {}
        }
        cx.notify();
    }

    fn name(&self) -> String {
        let page = self.page.ready();
        page.and_then(|p| text(p.public.as_ref()?, "name")).or_else(|| Some(page?.summary.as_ref()?.name.clone())).unwrap_or_else(|| self.slug.to_string())
    }

    fn actions(&self) -> impl IntoElement {
        let (fetch, write, slug, open) = (self.name(), self.name(), self.slug.clone(), self.slug.clone());
        h_flex()
            .gap_2()
            .child(
                Button::new("fetch-again")
                    .small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label("Fetch again")
                    .tooltip("Fetch everything from the services, asking about each match")
                    .on_click(move |_, window, cx| desk::run(["artist", &fetch, "--save", "--force-refresh", "--interactive"], window, cx)),
            )
            .child(ui::icon_button("more", IconName::Ellipsis, "More").dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (write, notes, open) = (write.clone(), slug.clone(), open.clone());
                menu.item(PopupMenuItem::new("Write a biography with Perplexity").on_click(move |_, window, cx| desk::run(["artist", &write, "--save", "--interactive", "--perplexity"], window, cx)))
                    .item(PopupMenuItem::new("Look for faces in the pictures again").on_click(move |_, window, cx| {
                        let slug = notes.clone();
                        desk::start(window, cx, move |wb| wb.site_script(SiteScript::ArtistImages, Some(&slug), false));
                    }))
                    .separator()
                    .item(PopupMenuItem::new("Show in Finder").on_click(move |_, _, cx| {
                        let dir = desk::workbench(cx).cfg.artists_dir().join(open.as_ref());
                        cx.reveal_path(&std::fs::canonicalize(&dir).unwrap_or(dir));
                    }))
            }))
    }

    fn overview(&self, page: &Page, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nothing = Value::Null;
        let public = page.public.as_ref().unwrap_or(&nothing);
        let line = [
            Some(plural(page.releases.len(), "record")),
            text(public, "country"),
            text(public, "formed_date").map(|d| format!("formed {d}")),
            text(public, "followers").and_then(|n| n.parse::<i64>().ok()).map(|n| format!("{} followers on Spotify", format::count(n))),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        let mut genres: Vec<String> = Vec::new();
        for genre in names(public, "genres") {
            if !genres.iter().any(|g| g.eq_ignore_ascii_case(&genre)) && genres.len() < 8 {
                genres.push(genre);
            }
        }
        let biography = text(public, "biography");
        let long = biography.as_ref().is_some_and(|b| b.len() > LONG);
        let (_, tile) = self.width.fit(px(140.), window);
        v_flex()
            .gap_8()
            .child(
                h_flex()
                    .items_start()
                    .gap_8()
                    .child(Cover::new(Picture::avatar(&self.slug)).round().size(rems(13.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_4()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(div().text_2xl().font_semibold().child(SharedString::from(self.name())))
                                    .child(ui::note(line, cx).text_sm())
                                    .child(div().mt_2().child(links(Kind::Artist, &self.slug, public))),
                            )
                            .when(!genres.is_empty(), |v| v.child(h_flex().flex_wrap().gap_1().children(genres.into_iter().map(ui::tag))))
                            .child(match biography {
                                Some(words) => {
                                    let words = if long && !self.unfolded { shortened(&words) } else { words };
                                    v_flex()
                                        .items_start()
                                        .gap_2()
                                        .child(prose(&words))
                                        .when(long, |v| {
                                            v.child(Button::new("unfold").ghost().small().ml(px(-8.)).label(if self.unfolded { "Show less" } else { "Show all of it" }).on_click(cx.listener(|page, _, _, cx| {
                                                page.unfolded = !page.unfolded;
                                                cx.notify();
                                            })))
                                        })
                                        .into_any_element()
                                }
                                None => ui::note("No biography yet.", cx).text_sm().into_any_element(),
                            }),
                    ),
            )
            .child(
                ui::section("Records")
                    .child(self.width.of(div().h_0(), cx.entity_id()))
                    .child(if page.releases.is_empty() {
                        ui::note("None in the collection.", cx).text_sm().into_any_element()
                    } else {
                        h_flex().items_start().flex_wrap().gap(GAP).children(page.releases.iter().map(|r| {
                            let about = [r.year.map(|y| y.to_string()), r.format.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
                            shelf::record(r, Some(about), tile, cx)
                        })).into_any_element()
                    }),
            )
    }
}

/// The start of a biography, to the end of a sentence.
fn shortened(words: &str) -> String {
    let end = words.char_indices().map(|(i, _)| i).take_while(|i| *i <= LONG).last().unwrap_or(0);
    let start = &words[..end];
    start.rfind(". ").map_or_else(|| format!("{start}…"), |stop| start[..=stop].to_string())
}

impl Screen for ArtistPage {
    fn title(&self, _: &App) -> SharedString {
        if self.page.ready().is_some() { self.name().into() } else { "Artist".into() }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = format!("artist/{}/", self.slug);
        desk::artwork(cx).clone().update(cx, |artwork, cx| artwork.forget(|p| p.starts_with(&folder), cx));
        self.read(cx);
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.refresh(window, cx));
        }
        if let Some(images) = &self.images {
            images.update(cx, |images, cx| images.refresh(cx));
        }
        if let Some(data) = &self.data {
            data.update(cx, |data, cx| data.refresh(cx));
        }
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.editor.as_ref().is_some_and(|e| e.read(cx).unsaved(cx))
    }
}

impl Render for ArtistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match &self.page {
            Loaded::Loading => return v_flex().child(ui::loading("Reading the artist", cx)),
            Loaded::Failed(fault) => {
                let this = cx.weak_entity();
                return v_flex().child(ui::failed(
                    fault,
                    move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.read(cx));
                    },
                    cx,
                ));
            }
            Loaded::Ready(page) => page,
        };
        let this = cx.weak_entity();
        let chosen = move |tab, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.turn_to(tab, window, cx));
        };
        let body = match (self.tab, &self.editor, &self.images, &self.data) {
            (Tab::Edit, Some(editor), ..) => editor.clone().into_any_element(),
            (Tab::Images, _, Some(images), _) => images.clone().into_any_element(),
            (Tab::Data, .., Some(data)) => data.clone().into_any_element(),
            _ => v_flex().size_full().child(ui::scroller("artist", &self.scroll, self.overview(page, window, cx))).into_any_element(),
        };
        v_flex().size_full().child(tab_bar(self.tab, chosen, self.actions(), cx)).child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_long_biography_stops_at_a_sentence() {
        let words = "They formed in 1981. ".repeat(100);
        let short = shortened(&words);
        assert!(short.len() <= LONG && short.ends_with("1981."));
        assert!(shortened(&"é".repeat(LONG)).ends_with('…'));
    }
}
