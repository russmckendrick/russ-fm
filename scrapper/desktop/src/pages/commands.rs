//! Every scrapper command as a form, made from the command line's own definitions, and a line
//! to type any of them on.

use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use scrapper::workbench::commands::{catalog, display, ArgSpec, CommandSpec};

use super::records::{choices, Choice, Choices};
use super::Screen;
use crate::{desk, ui};

/// Where each command belongs; one added to the command line since is under "Other".
const GROUPS: [(&str, &[&str]); 5] = [
    ("Bring in", &["collection", "release", "artist", "artist-batch"]),
    ("Fill gaps", &["enrich-description", "backfill-videos", "backfill-original-years", "backfill-formats", "backfill-tracklists", "backfill-credits", "backfill-identities", "backfill-artist-discogs"]),
    ("Write", &["generate-collection", "report"]),
    ("Database", &["status", "backup", "db", "maintenance"]),
    ("Services", &["test"]),
];

/// The commands that run: `db` is a group of them.
fn runnable(commands: Vec<CommandSpec>) -> Vec<CommandSpec> {
    commands
        .into_iter()
        .flat_map(|c| if c.subcommands.is_empty() { vec![c] } else { runnable(c.subcommands) })
        .collect()
}

fn grouped() -> Vec<(&'static str, Vec<CommandSpec>)> {
    let mut rest = catalog();
    let mut groups = Vec::new();
    for (title, names) in GROUPS {
        let (mine, others): (Vec<_>, Vec<_>) = rest.into_iter().partition(|c| names.contains(&c.name.as_str()));
        let mut mine = mine;
        mine.sort_by_key(|c| names.iter().position(|n| *n == c.name));
        rest = others;
        groups.push((title, runnable(mine)));
    }
    groups.push(("Other", runnable(rest)));
    groups.retain(|(_, commands)| !commands.is_empty());
    groups
}

/// Words as a shell would split them: `artist "Talk Talk" --save`. A leading `scrapper` is dropped.
pub fn split_words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quote, mut any) = (Vec::new(), String::new(), None, false);
    for c in line.trim().chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, any) = (Some(c), true),
            None if c.is_whitespace() => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            None => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    if words.first().is_some_and(|w| w == "scrapper") {
        words.remove(0);
    }
    words
}

fn flag(arg: &ArgSpec) -> String {
    match (&arg.long, arg.short) {
        (Some(long), _) => format!("--{long}"),
        (None, Some(short)) => format!("-{short}"),
        _ => arg.id.clone(),
    }
}

/// The words for a command and what has been filled in. Defaults go without saying.
fn words(command: &CommandSpec, values: &HashMap<String, String>, flags: &HashMap<String, bool>) -> Vec<String> {
    let value = |arg: &ArgSpec| values.get(&arg.id).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let mut out = command.path.clone();
    for arg in command.args.iter().filter(|a| a.kind == "positional") {
        match value(arg) {
            // Several go in as separate words, quoted where they hold spaces.
            Some(v) if arg.multiple => out.extend(split_words(&v)),
            Some(v) => out.push(v),
            None => {}
        }
    }
    for arg in command.args.iter().filter(|a| a.kind != "positional") {
        if arg.kind == "flag" {
            if flags.get(&arg.id).copied().unwrap_or_default() {
                out.push(flag(arg));
            }
        } else if let Some(v) = value(arg).filter(|v| Some(v) != arg.default.as_ref()) {
            out.extend([flag(arg), v]);
        }
    }
    out
}

enum Field {
    Text(Entity<InputState>),
    Choice(Choices),
}

/// One command, being filled in.
struct Form {
    command: CommandSpec,
    fields: HashMap<String, Field>,
    values: HashMap<String, String>,
    flags: HashMap<String, bool>,
    _subscriptions: Vec<Subscription>,
}

pub struct CommandsPage {
    groups: Vec<(&'static str, Vec<CommandSpec>)>,
    form: Option<Form>,
    line: Entity<InputState>,
    list: ScrollHandle,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl CommandsPage {
    pub fn new(command: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| InputState::new(window, cx).placeholder("release 123456 --save --interactive"));
        let store = desk::store(cx).clone();
        let mut page = Self {
            _subscriptions: [
                cx.subscribe_in(&line, window, |page: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => page.run_line(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }),
                cx.observe(&store, |_, _, cx| cx.notify()),
            ],
            groups: grouped(),
            form: None,
            line,
            list: ScrollHandle::new(),
            scroll: ScrollHandle::new(),
        };
        // One that only looks, so that nothing long is a click away.
        let wanted = command.unwrap_or_else(|| "status".into());
        page.open(&wanted, window, cx);
        page
    }

    fn run_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = split_words(&self.line.read(cx).value());
        if !words.is_empty() {
            desk::run(words, window, cx);
        }
    }

    fn open(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.groups.iter().flat_map(|(_, c)| c).find(|c| c.path.join(" ") == path).cloned() else { return };
        let mut fields = HashMap::new();
        let mut subscriptions = Vec::new();
        for arg in command.args.iter().filter(|a| a.kind != "flag") {
            let id = arg.id.clone();
            if arg.choices.is_empty() {
                let says = arg.default.clone().unwrap_or_default();
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(says));
                subscriptions.push(cx.subscribe(&state, move |page: &mut Self, state, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.set(&id, state.read(cx).value().to_string(), cx);
                    }
                }));
                fields.insert(arg.id.clone(), Field::Text(state));
            } else {
                let none = arg.default.as_ref().map_or_else(|| "Not set".to_string(), |d| format!("{d} (as usual)"));
                let list = std::iter::once(Choice::new("", none)).chain(arg.choices.iter().map(|c| Choice::new(c.clone(), c.clone())));
                let (state, chosen) = choices(SearchableVec::new(list.collect::<Vec<_>>()), &"".into(), false, window, cx, move |page: &mut Self, value, _, cx| page.set(&id, value.to_string(), cx));
                subscriptions.push(chosen);
                fields.insert(arg.id.clone(), Field::Choice(state));
            }
        }
        self.form = Some(Form { command, fields, values: HashMap::new(), flags: HashMap::new(), _subscriptions: subscriptions });
        self.scroll = ScrollHandle::new();
        cx.notify();
    }

    fn set(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.values.insert(id.to_string(), value);
            cx.notify();
        }
    }

    fn commands(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.form.as_ref().map(|f| f.command.path.join(" ")).unwrap_or_default();
        let theme = cx.theme();
        let list = v_flex().id("commands").size_full().p_3().gap_4().overflow_y_scroll().track_scroll(&self.list).children(self.groups.iter().map(|(title, commands)| {
            v_flex().gap_0p5().child(ui::note(*title, cx).px_2().pb_1()).children(commands.iter().map(|command| {
                let path = command.path.join(" ");
                let chosen = path == shown;
                div()
                    .id(SharedString::from(path.clone()))
                    .px_2()
                    .py_1()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(path.clone())
                    .font_family(theme.mono_font_family.clone())
                    .text_size(theme.mono_font_size)
                    .truncate()
                    .when(chosen, |r| r.bg(theme.list_active))
                    .when(!chosen, |r| r.hover(|s| s.bg(theme.list_hover)))
                    .child(SharedString::from(path.clone()))
                    .on_click(cx.listener(move |page, _, window, cx| page.open(&path, window, cx)))
            }))
        }));
        div().relative().w(rems(16.)).flex_none().h_full().border_r_1().border_color(theme.border).child(list).vertical_scrollbar(&self.list)
    }

    fn fill_in(&self, form: &Form, cx: &mut Context<Self>) -> impl IntoElement {
        let command = &form.command;
        let mono = |text: String, cx: &App| div().font_family(cx.theme().mono_font_family.clone()).text_size(cx.theme().mono_font_size).child(SharedString::from(text));
        let about = [command.about.clone(), command.long_about.clone().filter(|l| Some(l) != command.about.as_ref())];
        let (flags, others): (Vec<&ArgSpec>, Vec<&ArgSpec>) = command.args.iter().partition(|a| a.kind == "flag");
        v_flex()
            .max_w(rems(52.))
            .gap_6()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().font_semibold().child(SharedString::from(format!("scrapper {}", command.path.join(" ")))))
                    .children(about.into_iter().flatten().map(|a| ui::note(a, cx).text_sm())),
            )
            .children(others.into_iter().map(|arg| {
                let label = if arg.kind == "positional" { arg.value_name.clone().unwrap_or_else(|| arg.id.clone()).to_lowercase() } else { flag(arg) };
                let id = SharedString::from(format!("arg-{}", arg.id));
                v_flex()
                    .gap_1()
                    .child(h_flex().gap_2().child(mono(label.clone(), cx)).when(arg.required, |h| h.child(ui::note("needed", cx))))
                    .child(match form.fields.get(&arg.id) {
                        Some(Field::Text(state)) => Input::new(state).id(id).small().max_w(rems(28.)).aria_label(label).into_any_element(),
                        Some(Field::Choice(state)) => div().max_w(rems(28.)).child(Select::new(state).small().accessibility_label(label)).into_any_element(),
                        None => div().into_any_element(),
                    })
                    .children(arg.help.clone().map(|help| ui::note(help, cx)))
            }))
            .when(!flags.is_empty(), |v| {
                v.child(v_flex().gap_3().children(flags.into_iter().map(|arg| {
                    let id = arg.id.clone();
                    v_flex()
                        .gap_0p5()
                        .child(Checkbox::new(SharedString::from(format!("flag-{id}"))).label(flag(arg)).checked(form.flags.get(&id).copied().unwrap_or_default()).on_change(cx.listener(move |page, on: &bool, _, cx| {
                            if let Some(form) = &mut page.form {
                                form.flags.insert(id.clone(), *on);
                                cx.notify();
                            }
                        })))
                        .children(arg.help.clone().map(|help| ui::note(help, cx).pl(rems(1.6))))
                })))
            })
    }
}

impl Screen for CommandsPage {
    fn title(&self, _: &App) -> SharedString {
        "Commands".into()
    }

    fn refresh(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.line.update(cx, |line, cx| line.focus(window, cx));
        true
    }
}

impl Render for CommandsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = !self.line.read(cx).value().trim().is_empty();
        let theme = cx.theme();
        let (border, mono, mono_size) = (theme.border, theme.mono_font_family.clone(), theme.mono_font_size);
        let detail = self.form.as_ref().map(|form| {
            let words = words(&form.command, &form.values, &form.flags);
            let missing: Vec<String> = form.command.args.iter().filter(|a| a.required && form.values.get(&a.id).is_none_or(|v| v.trim().is_empty())).map(|a| a.id.replace('_', " ")).collect();
            let command = display(&words);
            let busy = desk::store(cx).read(cx).doing(&command);
            let copied = command.clone();
            v_flex().flex_1().min_w_0().h_full().child(ui::scroller("form", &self.scroll, self.fill_in(form, cx))).child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(border)
                    .child(div().flex_1().min_w_0().truncate().font_family(mono.clone()).text_size(mono_size).child(SharedString::from(command)))
                    .when(!missing.is_empty(), |h| h.child(ui::note(format!("Needs {}", missing.join(" and ")), cx).flex_none()))
                    .child(ui::icon_button("copy-command", IconName::Copy, "Copy the command").on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))))
                    .child(Button::new("run").primary().label("Run").loading(busy).disabled(!missing.is_empty()).on_click(move |_, window, cx| desk::run(words.clone(), window, cx))),
            )
        });
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .px_6()
                    .py_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Input::new(&self.line)
                            .id("command-line")
                            .small()
                            .font_family(mono)
                            .aria_label("Command line")
                            .prefix(ui::note("scrapper", cx).text_sm()),
                    )
                    .child(Button::new("run-line").small().icon(Icon::new(IconName::Play)).label("Run").disabled(!typed).on_click(cx.listener(|page, _, window, cx| page.run_line(window, cx)))),
            )
            .child(h_flex().flex_1().min_h_0().items_stretch().child(self.commands(cx)).children(detail))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_line_is_split_as_a_shell_would() {
        assert_eq!(split_words(r#"scrapper artist "Talk Talk" --save"#), ["artist", "Talk Talk", "--save"]);
        assert_eq!(split_words("release  1 'a b'"), ["release", "1", "a b"]);
        assert_eq!(split_words(r#"db search """#), ["db", "search", ""]);
        assert!(split_words("  ").is_empty() && split_words("scrapper").is_empty());
    }

    #[test]
    fn every_command_is_offered_once() {
        let offered: Vec<String> = grouped().into_iter().flat_map(|(_, c)| c).map(|c| c.path.join(" ")).collect();
        let mut all: Vec<String> = runnable(catalog()).into_iter().map(|c| c.path.join(" ")).collect();
        let mut sorted = offered.clone();
        sorted.sort();
        all.sort();
        assert_eq!(sorted, all);
        assert!(offered.iter().any(|c| c == "db search"));
    }

    #[test]
    fn a_form_becomes_a_command_the_scrapper_accepts() {
        let command = grouped().into_iter().flat_map(|(_, c)| c).find(|c| c.path == ["release"]).expect("release");
        let id = command.args.iter().find(|a| a.kind == "positional").expect("an ID").id.clone();
        let values = HashMap::from([(id, " 123 ".to_string())]);
        let flags = HashMap::from([("save".to_string(), true), ("interactive".to_string(), false)]);
        let words = words(&command, &values, &flags);
        assert_eq!(words, ["release", "123", "--save"]);
        assert!(scrapper::workbench::commands::parse(&words).is_ok());
    }
}
