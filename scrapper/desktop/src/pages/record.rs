//! One record: its sleeve, what is written about it, its pressing and tracks, and everything
//! that can be done to it.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::actions::SiteScript;
use scrapper::workbench::views::ReleasePage;
use serde_json::Value;

use super::editor::{save_field, Editor};
use super::images::Images;
use super::json::JsonViewer;
use super::{genre_tags, links, names, prose, tab_bar, text, Kind, Screen, Tab};
use crate::artwork::{self, Picture};
use crate::shell::{self, Route};
use crate::ui::{self, Cover, Loaded};
use crate::{desk, format};

/// What `scrapper release --field` can fetch on its own.
const FIELDS: [(&str, &str); 7] = [
    ("tracks", "Tracklist"),
    ("videos", "Videos"),
    ("images", "Artwork"),
    ("apple", "Apple Music match"),
    ("spotify", "Spotify match"),
    ("lastfm", "Last.fm match"),
    ("discogs", "Everything from Discogs"),
];

pub struct RecordPage {
    slug: SharedString,
    tab: Tab,
    page: Loaded<ReleasePage>,
    editor: Option<Entity<Editor>>,
    images: Option<Entity<Images>>,
    data: Option<Entity<JsonViewer>>,
    scroll: ScrollHandle,
    _artwork: Subscription,
}

impl RecordPage {
    pub fn new(slug: SharedString, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            slug,
            tab: Tab::Overview,
            page: Loaded::Loading,
            editor: None,
            images: None,
            data: None,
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
            let mut page = wb.release_page(&slug)?;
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
            Tab::Edit if self.editor.is_none() => self.editor = Some(cx.new(|cx| Editor::new(Kind::Release, slug, window, cx))),
            Tab::Images if self.images.is_none() => self.images = Some(cx.new(|cx| Images::new(Kind::Release, slug, cx))),
            Tab::Data if self.data.is_none() => self.data = Some(cx.new(|cx| JsonViewer::new(Kind::Release, slug, cx))),
            _ => {}
        }
        cx.notify();
    }

    fn actions(&self, page: &ReleasePage) -> Div {
        let public = page.public.as_ref().unwrap_or(&Value::Null);
        let Some(id) = text(public, "discogs_id").or_else(|| page.item.as_ref()?.discogs_id.clone()) else { return h_flex() };
        let stored = page.record.is_some();
        let boxed = names(public, "formats").iter().any(|f| f.eq_ignore_ascii_case("box set")) || page.item.as_ref().and_then(|i| i.format.as_deref()) == Some("Box Set");
        let (fetch, field, more, slug) = (id.clone(), id.clone(), id, self.slug.clone());
        h_flex()
            .gap_2()
            .child(
                Button::new("fetch-again")
                    .small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label(if stored { "Fetch again" } else { "Add to the database" })
                    .tooltip("Fetch everything from Discogs and the services, asking about each match")
                    .on_click(move |_, window, cx| desk::run(["release", &fetch, "--force-refresh", "--interactive"], window, cx)),
            )
            .when(stored, |h| {
                h.child(Button::new("fetch-one").small().label("Fetch only").dropdown_caret(true).dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    FIELDS.iter().fold(menu, |menu, (key, label)| {
                        let (id, key) = (field.clone(), *key);
                        menu.item(PopupMenuItem::new(*label).on_click(move |_, window, cx| desk::run(["release", &id, "--field", key, "--interactive"], window, cx)))
                    })
                }))
            })
            .child(ui::icon_button("more", IconName::Ellipsis, "More").dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (describe, discover, colours, open) = (more.clone(), more.clone(), slug.clone(), slug.clone());
                menu.when(stored, |menu| menu.item(PopupMenuItem::new("Write a new description").on_click(move |_, window, cx| desk::run(["enrich-description", &describe, "--force"], window, cx))))
                    .when(stored && boxed, |menu| menu.item(PopupMenuItem::new("Find the albums in this box").on_click(move |_, window, cx| desk::run(["release", "--boxset", &discover, "--save"], window, cx))))
                    .item(PopupMenuItem::new("Read the sleeve’s colours again").on_click(move |_, window, cx| {
                        let slug = colours.clone();
                        desk::start(window, cx, move |wb| wb.site_script(SiteScript::Colors, Some(&slug), false));
                    }))
                    .separator()
                    .item(PopupMenuItem::new("Show in Finder").on_click(move |_, _, cx| {
                        let dir = desk::workbench(cx).cfg.releases_dir().join(open.as_ref());
                        cx.reveal_path(&std::fs::canonicalize(&dir).unwrap_or(dir));
                    }))
            }))
    }

    fn overview(&self, page: &ReleasePage, cx: &mut Context<Self>) -> impl IntoElement {
        let nothing = Value::Null;
        let public = page.public.as_ref().unwrap_or(&nothing);
        let item = page.item.as_ref();
        let title = text(public, "title").or_else(|| item.map(|i| i.title.clone())).unwrap_or_else(|| page.slug.clone());
        let year = item.and_then(|i| i.year).map(|y| y.to_string()).or_else(|| text(public, "year"));
        let line = [year, item.and_then(|i| i.format.clone()), text(public, "country"), Some(names(public, "labels").join(", "))].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let described = text(public, "services.perplexity.description").or_else(|| text(public, "services.lastfm.wiki_summary"));
        let dash = || "—".to_string();
        let facts = vec![
            ("Added".into(), format::date_or_dash(text(public, "date_added").or_else(|| item?.date_added.clone()).as_deref()).into()),
            ("This pressing".into(), format::date_or_dash(text(public, "released").as_deref()).into()),
            ("Discogs".into(), text(public, "discogs_id").or_else(|| item?.discogs_id.clone()).unwrap_or_else(dash).into()),
            ("Last.fm listeners".into(), item.and_then(|i| i.listeners).map(format::count).unwrap_or_else(dash).into()),
            ("In the database".into(), if page.record.is_some() { "Yes" } else { "No" }.into()),
        ];
        let genres: Vec<String> = names(public, "genres").into_iter().chain(names(public, "styles")).collect();
        let artists = item.map(|i| i.artists.clone()).unwrap_or_default();
        let credited = item.map(|i| i.artist.clone()).unwrap_or_default();
        h_flex()
            .items_start()
            .gap_8()
            .child(
                v_flex()
                    .w(rems(18.))
                    .flex_none()
                    .gap_4()
                    .child(Cover::new(Picture::large_cover(&self.slug)).tint(item.and_then(|i| i.color.as_deref())).size(rems(18.)))
                    .child(ui::facts(facts, cx))
                    .when(!genres.is_empty(), |v| v.child(genre_tags(genres))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_6()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().text_2xl().font_semibold().child(SharedString::from(title)))
                            .child(if artists.is_empty() {
                                div().text_base().child(SharedString::from(credited)).into_any_element()
                            } else {
                                h_flex()
                                    .flex_wrap()
                                    .gap_3()
                                    .children(artists.into_iter().enumerate().map(|(i, artist)| match artist.slug {
                                        Some(slug) => Button::new(("artist", i))
                                            .link()
                                            .label(artist.name)
                                            .on_click(move |_, window, cx| shell::go(Route::artist(&slug), window, cx))
                                            .into_any_element(),
                                        None => div().child(SharedString::from(artist.name)).into_any_element(),
                                    }))
                                    .into_any_element()
                            })
                            .child(ui::note(line, cx).text_sm())
                            .child(div().mt_2().child(links(Kind::Release, &self.slug, public))),
                    )
                    .child(match described {
                        Some(words) => prose(&words).into_any_element(),
                        None => ui::note("Nothing has been written about it yet.", cx).text_sm().into_any_element(),
                    })
                    .children(self.pressing(page, public, cx))
                    .children(tracks(public, cx))
                    .children(videos(public)),
            )
    }

    fn pressing(&self, page: &ReleasePage, public: &Value, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let details = public.get("format_details")?.as_array().filter(|d| !d.is_empty())?;
        let vinyl = page.record.is_some() && details.iter().any(|f| text(f, "name").as_deref() == Some("Vinyl"));
        // Set by hand, for pressings Discogs doesn't describe.
        let set = page.record.as_ref().and_then(|r| r.raw_data.get("overrides")?.get("vinyl")?.as_str().map(String::from)).unwrap_or_default();
        let slug = self.slug.clone();
        Some(
            v_flex()
                .gap_2()
                .child(h_flex().justify_between().child(ui::heading("Pressing")).when(vinyl, |h| {
                    h.child(Button::new("set-colour").small().label(if set.is_empty() { "Set the colour…" } else { "Change the colour…" }).on_click(move |_, window, cx| ColourForm::open(slug.clone(), set.clone(), window, cx)))
                }))
                .child(ui::panel(cx).children(details.iter().enumerate().map(|(i, f)| {
                    let name = text(f, "name").unwrap_or_default();
                    let name = match text(f, "qty").filter(|q| q != "1") {
                        Some(qty) => format!("{qty} × {name}"),
                        None => name,
                    };
                    ui::row(i == 0, cx)
                        .flex_wrap()
                        .gap_2()
                        .text_sm()
                        .child(SharedString::from(name))
                        .children(names(f, "descriptions").into_iter().map(ui::tag))
                        .children(text(f, "colour").map(|colour| h_flex().gap_1p5().child(Icon::new(IconName::Disc3).size_4().text_color(cx.theme().warning)).child(SharedString::from(colour))))
                        .children(text(f, "text").filter(|words| Some(words) != text(f, "colour").as_ref()).map(|words| ui::note(words, cx)))
                }))),
        )
    }
}

fn tracks(public: &Value, cx: &App) -> Option<impl IntoElement + use<>> {
    let list = public.get("tracklist")?.as_array().filter(|t| !t.is_empty())?;
    let mut rows = Vec::new();
    for track in list {
        let heading = text(track, "type_").as_deref() == Some("heading");
        rows.push((track, heading, false));
        rows.extend(track.get("sub_tracks").and_then(Value::as_array).into_iter().flatten().map(|sub| (sub, false, true)));
    }
    Some(ui::section("Tracks").child(ui::panel(cx).children(rows.into_iter().enumerate().map(|(i, (track, heading, sub))| {
        let title = SharedString::from(text(track, "title").unwrap_or_default());
        if heading {
            return ui::row(i == 0, cx).bg(cx.theme().muted).text_sm().font_medium().child(title);
        }
        let by: Vec<String> = track.get("artists").and_then(Value::as_array).into_iter().flatten().filter_map(|a| text(a, "name")).collect();
        ui::row(i == 0, cx)
            .py_1p5()
            .when(sub, |r| r.pl_8())
            .child(ui::note(text(track, "position").unwrap_or_default(), cx).w(rems(2.6)).flex_none())
            .child(ui::lines(title, by.join(", "), cx))
            .child(ui::note(text(track, "duration").unwrap_or_default(), cx).flex_none())
    }))))
}

fn videos(public: &Value) -> Option<impl IntoElement + use<>> {
    let mut seen = Vec::new();
    for video in public.get("videos")?.as_array()? {
        let url = video.as_str().map(String::from).or_else(|| text(video, "uri")).or_else(|| text(video, "url"));
        if let Some(url) = url.filter(|u| !seen.iter().any(|(s, _)| s == u)) {
            let name = text(video, "title").unwrap_or_else(|| url.trim_start_matches("https://").trim_start_matches("www.").to_string());
            seen.push((url, name));
        }
    }
    (!seen.is_empty()).then(|| ui::section("Videos").child(v_flex().items_start().gap_1().children(seen.into_iter().enumerate().map(|(i, (url, name))| ui::external(("video", i), name, url)))))
}

impl Screen for RecordPage {
    fn title(&self, _: &App) -> SharedString {
        match self.page.ready() {
            Some(ReleasePage { item: Some(item), .. }) => format!("{} by {}", item.title, item.artist).into(),
            Some(ReleasePage { public: Some(public), .. }) => text(public, "title").unwrap_or_else(|| self.slug.to_string()).into(),
            _ => "Record".into(),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = format!("album/{}/", self.slug);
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

impl Render for RecordPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match &self.page {
            Loaded::Loading => return v_flex().child(ui::loading("Reading the record", cx)),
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
        let actions = self.actions(page);
        let body = match (self.tab, &self.editor, &self.images, &self.data) {
            (Tab::Edit, Some(editor), ..) => editor.clone().into_any_element(),
            (Tab::Images, _, Some(images), _) => images.clone().into_any_element(),
            (Tab::Data, .., Some(data)) => data.clone().into_any_element(),
            _ => v_flex().size_full().child(ui::scroller("record", &self.scroll, self.overview(page, cx))).into_any_element(),
        };
        v_flex().size_full().child(tab_bar(self.tab, chosen, actions, cx)).child(div().flex_1().min_h_0().child(body))
    }
}

/// The vinyl's colour, by hand. It stands in for Discogs' own words and outlives fetching again.
struct ColourForm {
    slug: SharedString,
    input: Entity<InputState>,
    /// Whether there is one to take off.
    set: bool,
    saving: bool,
    problem: Option<SharedString>,
}

impl ColourForm {
    fn open(slug: SharedString, set: String, window: &mut Window, cx: &mut App) {
        let form = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Red Translucent, 180 Gram").default_value(set.clone()));
            Self {
                slug,
                input,
                set: !set.is_empty(),
                saving: false,
                problem: None,
            }
        });
        let input = form.read(cx).input.focus_handle(cx);
        ui::open_form("Vinyl colour", px(460.), form, input, window, cx);
    }

    fn save(&mut self, text: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let text = text.map_or_else(|| self.input.read(cx).value().trim().to_string(), String::from);
        self.saving = true;
        cx.notify();
        let saved = save_field(Kind::Release, &self.slug, "vinyl", text, cx);
        cx.spawn_in(window, async move |form, cx| {
            let saved = saved.await;
            let _ = form.update_in(cx, |form, window, cx| {
                form.saving = false;
                match saved {
                    Ok(_) => {
                        window.close_dialog(cx);
                        shell::changed(window, cx);
                    }
                    Err(fault) => form.problem = Some(fault.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl ui::Form for ColourForm {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(None, window, cx);
    }

    fn busy(&self) -> bool {
        self.saving
    }
}

impl Render for ColourForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .pt_2()
            .gap_3()
            .child(Input::new(&self.input).id("vinyl-colour").aria_label("Vinyl colour"))
            .child(ui::note("Write it as Discogs would. For a set, “Disc 1 White, Disc 2 Black”; put | between separate vinyl entries. It is used instead of what Discogs says.", cx))
            .children(self.problem.clone().map(|p| div().text_sm().text_color(cx.theme().danger).child(p)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .when(self.set, |h| h.child(Button::new("clear-colour").label("Use Discogs’ words").on_click(cx.listener(|form, _, window, cx| form.save(Some(""), window, cx)))))
                    .child(Button::new("save-colour").primary().label("Save").loading(self.saving).on_click(cx.listener(|form, _, window, cx| form.save(None, window, cx)))),
            )
    }
}
