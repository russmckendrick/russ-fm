//! A record exactly as it is stored: the file the site reads, and the database's row.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::{Tab as Segment, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Serialize;

use super::Kind;
use crate::desk;
use crate::ui::{self, Loaded};

/// Laid out off the main thread: with everything the services said, one can be 50,000 lines.
struct Source {
    label: &'static str,
    text: Arc<str>,
    /// Where each line is in `text`.
    lines: Arc<Vec<Range<usize>>>,
    widest: Option<usize>,
    file: Option<PathBuf>,
}

pub struct JsonViewer {
    kind: Kind,
    slug: SharedString,
    sources: Loaded<Vec<Source>>,
    at: usize,
    scroll: UniformListScrollHandle,
}

impl JsonViewer {
    pub fn new(kind: Kind, slug: SharedString, cx: &mut Context<Self>) -> Self {
        let mut viewer = Self { kind, slug, sources: Loaded::Loading, at: 0, scroll: UniformListScrollHandle::new() };
        viewer.refresh(cx);
        viewer
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let (kind, slug) = (self.kind, self.slug.to_string());
        let sources = desk::read(cx, move |wb| {
            let (published, stored, dir) = match kind {
                Kind::Release => {
                    let page = wb.release_page(&slug)?;
                    (page.public, page.record.map(|r| Source::new("Database row", &r, None)), wb.cfg.releases_dir())
                }
                Kind::Artist => {
                    let page = wb.artist_page(&slug)?;
                    (page.public, page.record.map(|r| Source::new("Database row", &r, None)), wb.cfg.artists_dir())
                }
            };
            let file = dir.join(&slug).join(format!("{slug}.json"));
            let published = published.map(|p| Source::new("Published file", &p, Some(file)));
            Ok([published, stored].into_iter().flatten().collect::<Vec<_>>())
        });
        cx.spawn(async move |viewer, cx| {
            let sources = sources.await;
            let _ = viewer.update(cx, |viewer, cx| {
                viewer.at = viewer.at.min(sources.as_ref().map_or(0, |s| s.len().saturating_sub(1)));
                viewer.sources = sources.into();
                cx.notify();
            });
        })
        .detach();
    }
}

impl Source {
    fn new(label: &'static str, value: &impl Serialize, file: Option<PathBuf>) -> Self {
        let text: Arc<str> = serde_json::to_string_pretty(value).unwrap_or_default().into();
        let lines = line_ranges(&text);
        let widest = lines.iter().enumerate().max_by_key(|(_, l)| l.len()).map(|(i, _)| i);
        Self { label, text, lines: Arc::new(lines), widest, file }
    }
}

fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    text.split('\n')
        .map(|line| {
            let range = start..start + line.len();
            start = range.end + 1;
            range
        })
        .collect()
}

/// `    "name": ` and what follows it, for telling them apart.
fn split_key(line: &str) -> (&str, &str) {
    let indent = line.len() - line.trim_start().len();
    let key = line[indent..].starts_with('"').then(|| line[indent + 1..].find("\": ")).flatten();
    key.map_or(("", line), |end| line.split_at(indent + 1 + end + 3))
}

impl Render for JsonViewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sources = match &self.sources {
            Loaded::Loading => return ui::loading("Reading what is stored", cx).into_any_element(),
            Loaded::Failed(fault) => {
                let this = cx.weak_entity();
                let again = move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.refresh(cx));
                };
                return ui::failed(fault, again, cx).into_any_element();
            }
            Loaded::Ready(sources) => sources,
        };
        let Some(source) = sources.get(self.at) else {
            return ui::empty(IconName::Braces, "Nothing stored", "", cx).into_any_element();
        };
        let (lines, text, all) = (source.lines.clone(), source.text.clone(), source.text.clone());
        let theme = cx.theme();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .child(TabBar::new("sources").segmented().small().selected_index(self.at).children(sources.iter().map(|s| Segment::new().label(s.label))).on_click(cx.listener(
                        |viewer, at: &usize, _, cx| {
                            viewer.at = *at;
                            viewer.scroll = UniformListScrollHandle::new();
                            cx.notify();
                        },
                    )))
                    .child(div().flex_1())
                    .child(ui::icon_button("copy", IconName::Copy, "Copy all of it").on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(all.to_string()))))
                    .when_some(source.file.clone(), |h, file| {
                        h.child(ui::icon_button("reveal", IconName::FolderOpen, "Show in Finder").on_click(move |_, _, cx| cx.reveal_path(&std::fs::canonicalize(&file).unwrap_or(file.clone()))))
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.group_box)
                    .font_family(theme.mono_font_family.clone())
                    .text_size(theme.mono_font_size)
                    .child(
                        uniform_list("json", lines.len(), move |range: Range<usize>, _, cx| {
                            let theme = cx.theme();
                            range
                                .map(|i| {
                                    let (key, value) = split_key(&text[lines[i].clone()]);
                                    h_flex()
                                        .px_6()
                                        .line_height(rems(1.25))
                                        .whitespace_nowrap()
                                        .child(div().text_color(theme.muted_foreground).child(SharedString::from(key.to_string())))
                                        .child(div().text_color(theme.foreground).child(SharedString::from(value.to_string())))
                                })
                                .collect::<Vec<_>>()
                        })
                        .with_width_from_item(source.widest)
                        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                        .size_full()
                        .py_3()
                        .track_scroll(&self.scroll),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn lines_are_found_where_they_are() {
        let source = Source::new("", &serde_json::json!({ "a": "é", "b": [1] }), None);
        let lines: Vec<&str> = source.lines.iter().map(|l| &source.text[l.clone()]).collect();
        assert_eq!(lines, source.text.lines().collect::<Vec<_>>());
        assert_eq!(source.widest, Some(1));
    }

    #[test]
    fn keys_are_told_from_values() {
        assert_eq!(split_key("  \"title\": \"Spirit: Of\","), ("  \"title\": ", "\"Spirit: Of\","));
        assert_eq!(split_key("    \"Rock\","), ("", "    \"Rock\","));
        assert_eq!(split_key("}"), ("", "}"));
    }
}
