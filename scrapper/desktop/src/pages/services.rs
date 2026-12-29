//! Whether each service the scrapper calls is set up and answering.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::*;
use scrapper::workbench::jobs::JobStatus;

use super::{text, Screen};
use crate::{desk, format, ui};

pub struct ServicesPage {
    scroll: ScrollHandle,
    _store: Subscription,
}

impl ServicesPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = desk::store(cx).clone();
        Self { scroll: ScrollHandle::new(), _store: cx.observe(&store, |_, _, cx| cx.notify()) }
    }
}

/// As each calls itself, rather than as the scrapper's own code does.
fn proper(name: &str) -> &str {
    match name {
        "discogs" => "Discogs",
        "apple_music" => "Apple Music",
        "spotify" => "Spotify",
        "lastfm" => "Last.fm",
        "wikipedia" => "Wikipedia",
        "theaudiodb" => "TheAudioDB",
        "perplexity" => "Perplexity",
        other => other,
    }
}

impl Screen for ServicesPage {
    fn title(&self, _: &App) -> SharedString {
        "Services".into()
    }

    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for ServicesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = desk::store(cx).read(cx);
        let tested = |status| store.jobs.iter().find(|j| j.kind == "probe" && j.status == status);
        let testing = tested(JobStatus::Running).is_some();
        let theme = cx.theme();
        let results = tested(JobStatus::Done).and_then(|job| Some((job.finished_at.clone(), job.result.as_ref()?.get("services")?.as_array()?.clone())));
        let body = match &results {
            None if testing => ui::loading("Asking each service", cx).into_any_element(),
            None => ui::empty(IconName::PlugZap, "Not tested since the app opened", "Each service is asked one small question with the keys in config.json.", cx).into_any_element(),
            Some((_, services)) => ui::panel(cx)
                .children(services.iter().enumerate().map(|(i, service)| {
                    let (icon, colour, state) = match text(service, "status").as_deref() {
                        Some("ok") => (IconName::Check, theme.success, "Working"),
                        Some("skipped") => (IconName::Minus, theme.muted_foreground, "Not set up"),
                        _ => (IconName::TriangleAlert, theme.danger, "Not working"),
                    };
                    // "Not set up" says all there is to say.
                    let detail = text(service, "detail").filter(|_| state != "Not set up").unwrap_or_default();
                    ui::row(i == 0, cx)
                        .child(if testing { Spinner::new().small().into_any_element() } else { Icon::new(icon).size_4().flex_none().text_color(colour).into_any_element() })
                        .child(ui::lines(proper(&text(service, "name").unwrap_or_default()).to_string(), detail, cx))
                        .child(ui::note(state, cx).flex_none())
                }))
                .into_any_element(),
        };
        let when = results.and_then(|(at, _)| at).map(|at| format!("Tested {}.", format::ago(&at))).unwrap_or_default();
        let content = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(ui::note(when, cx).text_sm())
                    .child(Button::new("test").label("Test the services").loading(testing).on_click(|_, window, cx| desk::start(window, cx, |wb| wb.probe_services()))),
            )
            .child(body);
        v_flex().size_full().child(ui::scroller("services", &self.scroll, content))
    }
}
