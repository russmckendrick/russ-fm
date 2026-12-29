//! The screens. Each is an entity that reads what it shows when it opens, and again when the
//! shell says something changed.

pub mod activity;
pub mod arrivals;
pub mod artist;
pub mod artists;
pub mod assets;
pub mod boxsets;
pub mod commands;
pub mod database;
pub mod diff;
pub mod editor;
pub mod gaps;
pub mod images;
pub mod json;
pub mod overview;
pub mod record;
pub mod records;
pub mod services;

use gpui_kit::component::tab::{Tab as Segment, TabBar};
use gpui_kit::component::{h_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::shell::{self, Route};

/// Drop what the services sent word for word, which a page doesn't show and is most of a record:
/// every page gone back to is kept. What was set by hand stays; the Data side reads its own.
fn lighten(published: &mut Option<serde_json::Value>, stored: Option<&mut serde_json::Value>) {
    if let Some(published) = published.as_mut().and_then(serde_json::Value::as_object_mut) {
        published.remove("raw_data");
    }
    if let Some(raw) = stored.and_then(serde_json::Value::as_object_mut) {
        raw.retain(|key, _| key == "overrides");
    }
}

/// What the shell needs of a screen.
pub trait Screen: Render + Sized {
    /// For the toolbar and the window's title.
    fn title(&self, cx: &App) -> SharedString;

    /// Something was saved or a job finished: read again, keeping the user's place.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>);

    /// ⌘F: move to the screen's own search field, if it has one.
    fn find(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// Changes that closing the window would lose.
    fn unsaved(&self, _: &App) -> bool {
        false
    }
}

/// A screen of any kind, as the shell holds it.
pub trait AnyScreen {
    fn view(&self) -> AnyView;
    fn title(&self, cx: &App) -> SharedString;
    fn refresh(&self, window: &mut Window, cx: &mut App);
    fn find(&self, window: &mut Window, cx: &mut App) -> bool;
    fn unsaved(&self, cx: &App) -> bool;
}

impl<S: Screen> AnyScreen for Entity<S> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn title(&self, cx: &App) -> SharedString {
        self.read(cx).title(cx)
    }

    fn refresh(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |screen, cx| screen.refresh(window, cx));
    }

    fn find(&self, window: &mut Window, cx: &mut App) -> bool {
        self.update(cx, |screen, cx| screen.find(window, cx))
    }

    fn unsaved(&self, cx: &App) -> bool {
        self.read(cx).unsaved(cx)
    }
}

/// Two kinds of record share an editor, a picture list and a viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Release,
    Artist,
}

impl Kind {
    /// Its folder under the data directory.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Release => "album",
            Self::Artist => "artist",
        }
    }

    /// As jobs and the database commands name it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Artist => "artist",
        }
    }

    pub fn route(self, slug: &str, tab: Tab) -> Route {
        let slug = slug.to_string().into();
        match self {
            Self::Release => Route::Record { slug, tab },
            Self::Artist => Route::Artist { slug, tab },
        }
    }
}

/// The sides of a record or an artist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Images,
    Edit,
    Data,
}

impl Tab {
    const ALL: [(Self, &'static str); 4] = [(Self::Overview, "Overview"), (Self::Images, "Images"), (Self::Edit, "Edit"), (Self::Data, "Data")];
}

/// The bar under the toolbar of a record or an artist: its sides, and what can be done to it.
/// Moving between sides is not a step in the history, so it goes to the view rather than the shell.
fn tab_bar(tab: Tab, chosen: impl Fn(Tab, &mut Window, &mut App) + 'static, actions: impl IntoElement, cx: &App) -> impl IntoElement {
    h_flex()
        .flex_none()
        .w_full()
        .justify_between()
        .gap_4()
        .px_6()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            TabBar::new("sides")
                .underline()
                // Its line and the bar's are one.
                .mb(px(-1.))
                .selected_index(Tab::ALL.iter().position(|(t, _)| *t == tab).unwrap_or_default())
                .children(Tab::ALL.map(|(_, label)| Segment::new().label(label)))
                .on_click(move |at, window, cx| chosen(Tab::ALL[*at].0, window, cx)),
        )
        .child(actions)
}

/// The words at `path` in a published file, when there are any.
fn text(value: &serde_json::Value, path: &str) -> Option<String> {
    let found = path.split('.').try_fold(value, |v, key| v.get(key))?;
    match found {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The names in a list of strings.
fn names(value: &serde_json::Value, key: &str) -> Vec<String> {
    let list = value.get(key).and_then(serde_json::Value::as_array);
    list.into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

/// Prose as published, in paragraphs. Some sources end them with one line break, some with two.
fn prose(text: &str) -> Div {
    component::v_flex().gap_3().max_w(rems(44.)).line_height(relative(1.55)).children(
        text.lines().map(str::trim).filter(|p| !p.is_empty()).map(|p| div().child(SharedString::from(p.to_string()))),
    )
}

/// The pages elsewhere that a record or an artist is matched with.
fn links(kind: Kind, slug: &str, public: &serde_json::Value) -> impl IntoElement {
    let site = format!("{}{}/{slug}/", crate::ui::SITE, kind.folder());
    let elsewhere = [("Discogs", "discogs_url"), ("Apple Music", "apple_music_url"), ("Spotify", "spotify_url"), ("Last.fm", "lastfm_url"), ("Wikipedia", "wikipedia_url")];
    h_flex()
        .flex_wrap()
        .gap_x_4()
        .gap_y_1()
        .child(crate::ui::external("site", "russ.fm", site))
        .children(elsewhere.into_iter().filter_map(|(label, key)| Some(crate::ui::external(key, label, text(public, key)?))))
}

/// Go to the records of a genre or a style.
fn genre_tags(genres: Vec<String>) -> impl IntoElement {
    use component::button::Button;
    use component::Sizable as _;
    h_flex().flex_wrap().gap_1().children(genres.into_iter().map(|genre| {
        let label = SharedString::from(genre.clone());
        Button::new(label.clone()).xsmall().label(label).on_click(move |_, window, cx| shell::go(Route::Records(records::Filter::genre(&genre)), window, cx))
    }))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn published_text_is_found_or_left_out() {
        let album = serde_json::json!({"services": {"perplexity": {"description": " Words. "}, "lastfm": "LastFmData(…)"}, "year": 1988, "country": null, "genres": ["Rock", 3]});
        assert_eq!(text(&album, "services.perplexity.description").as_deref(), Some("Words."));
        // Older files hold a service as a string.
        assert_eq!(text(&album, "services.lastfm.wiki_summary"), None);
        assert_eq!(text(&album, "year").as_deref(), Some("1988"));
        assert_eq!(text(&album, "country"), None);
        assert_eq!(names(&album, "genres"), ["Rock"]);
    }
}
