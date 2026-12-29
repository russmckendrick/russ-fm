//! What an edit would change in a published file, value by value.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::*;
use scrapper::workbench::edit::FileChange;
use serde_json::Value;

use crate::ui;

/// More of a value than this says no more about what changed.
const LONGEST: usize = 600;

#[derive(Debug, PartialEq)]
pub struct Change {
    /// `tracklist[3].title`
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Every value that differs, and how many of them are only times that each save moves on.
pub fn changes(before: Option<&Value>, after: Option<&Value>) -> (Vec<Change>, usize) {
    let mut all = Vec::new();
    compare(before, after, String::new(), &mut all);
    let found = all.len();
    all.retain(|c| !matches!(c.path.rsplit('.').next(), Some("updated_at" | "processed_at")));
    let times = found - all.len();
    (all, times)
}

fn compare(before: Option<&Value>, after: Option<&Value>, path: String, out: &mut Vec<Change>) {
    if before == after {
        return;
    }
    match (before, after) {
        (Some(Value::Object(b)), Some(Value::Object(a))) => {
            let mut keys: Vec<&String> = b.keys().chain(a.keys().filter(|k| !b.contains_key(*k))).collect();
            keys.sort();
            for key in keys {
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                compare(b.get(key), a.get(key), path, out);
            }
        }
        // Lists of plain values read better as one change than item by item.
        (Some(Value::Array(b)), Some(Value::Array(a))) if b.iter().chain(a).any(|v| v.is_object() || v.is_array()) => {
            for i in 0..b.len().max(a.len()) {
                compare(b.get(i), a.get(i), format!("{path}[{i}]"), out);
            }
        }
        _ => out.push(Change { path, before: before.map(written), after: after.map(written) }),
    }
}

fn written(value: &Value) -> String {
    let whole = match value {
        Value::Null => "nothing".to_string(),
        Value::String(s) if s.is_empty() => "empty".to_string(),
        Value::String(s) => s.clone(),
        Value::Array(list) if list.iter().all(Value::is_string) => list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    match whole.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &whole[..end]),
        None => whole,
    }
}

pub fn file(change: &FileChange, cx: &App) -> impl IntoElement + use<> {
    let (changes, times) = changes(change.before.as_ref(), change.after.as_ref());
    let theme = cx.theme();
    let summary = match (change.before.is_some(), changes.len()) {
        (false, _) => "New file".to_string(),
        (_, 0) if times > 0 => "Only the time it was saved".into(),
        (_, 0) => "No change".into(),
        (_, n) => crate::format::plural(n, "change"),
    };
    let value = |text: String, sign: &'static str, colour: Hsla| {
        h_flex()
            .items_start()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_sm()
            .bg(colour.opacity(0.1))
            .child(div().flex_none().text_color(colour).child(sign))
            .child(div().flex_1().min_w_0().child(SharedString::from(text)))
    };
    ui::panel(cx)
        .child(
            h_flex()
                .gap_2()
                .px_3()
                .py_2()
                .child(Icon::new(IconName::FileBraces).size_4().text_color(theme.muted_foreground))
                .child(div().flex_1().min_w_0().truncate().text_sm().child(SharedString::from(change.path.clone())))
                .child(ui::note(summary, cx).flex_none()),
        )
        .children(changes.into_iter().map(|c| {
            ui::row(false, cx)
                .items_start()
                .child(ui::note(if c.path.is_empty() { "The whole file".to_string() } else { c.path }, cx).w(rems(11.)).flex_none().pt_1())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .text_sm()
                        .children(c.before.map(|b| value(b, "−", theme.danger)))
                        .children(c.after.map(|a| value(a, "+", theme.success))),
                )
        }))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use serde_json::json;

    use super::*;

    #[test]
    fn differences_are_named_by_where_they_are() {
        let before = json!({"title": "A", "genres": ["Rock"], "tracklist": [{"title": "One"}, {"title": "Two"}], "updated_at": "1", "gone": 1});
        let after = json!({"title": "B", "genres": ["Rock", "Pop"], "tracklist": [{"title": "One"}, {"title": "2"}, {"title": "Three"}], "updated_at": "2"});
        let (found, times) = changes(Some(&before), Some(&after));
        let paths: Vec<&str> = found.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["genres", "gone", "title", "tracklist[1].title", "tracklist[2]"]);
        assert_eq!((found[0].before.as_deref(), found[0].after.as_deref()), (Some("Rock"), Some("Rock, Pop")));
        assert_eq!(found[1].after, None);
        assert_eq!(times, 1);
        assert_eq!(changes(Some(&before), Some(&before)), (vec![], 0));
    }

    #[test]
    fn long_values_are_cut_between_characters() {
        let long = "é".repeat(LONGEST + 5);
        assert_eq!(written(&json!(long)).chars().count(), LONGEST + 1);
    }
}
