//! The start screen: what a bare launch opens, once the core check
//! (`setup.rs`) has passed. It lists every workspace the machines' documents
//! hold; the selection decides what the window opened from here hosts.
//! Connect opens one window with the checked workspaces (or all of them);
//! New workspace creates one first; Quit opens nothing. `do`/`ls`/`status`
//! and the other shell subcommands stay headless: they never come through here.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::hc::Core;
use crate::mirror::{Hosted, SpaceEntry};
use crate::{mirror, mirror_sync, place};
use crate::settings::{self, color as c};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use gpui_base::{Checkbox, CheckboxState};
use serde_json::{Value, json};

const ICON: &[u8] = include_bytes!("../assets/icons/herdr-ui-icon-clean.png");

pub struct Home {
    core: Arc<Core>,
    /// Every workspace the documents hold, the local machine first.
    entries: Vec<SpaceEntry>,
    loaded: bool,
    /// Qualified ids (`machine/space`, or the space's for local), in list order.
    selected: BTreeSet<String>,
    select_all: bool,
    /// The new workspace's name, as typed.
    name: Entity<InputState>,
    name_value: String,
    /// What setup couldn't save (the core choice), to say so here.
    warning: Option<String>,
    icon: Arc<Image>,
}

pub fn open(core: Arc<Core>, warning: Option<String>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(640.0), px(560.0)), cx))),
        titlebar: Some(TitlebarOptions { title: Some("Herdr".into()), ..Default::default() }),
        app_id: Some("herdr-custom".into()),
        ..Default::default()
    };
    let icon = Arc::new(Image::from_bytes(ImageFormat::Png, ICON.to_vec()));
    cx.open_window(options, |window, cx| cx.new(|cx| Home::new(core, warning, icon, window, cx)))
        .expect("cannot open the Herdr window");
    cx.activate(true);
}

/// Reads every machine's document off the UI thread: the local one first,
/// then each machine that isn't a temporary sandbox. A machine that can't
/// answer (offline, needs login, slow) contributes nothing: an empty list is
/// a usable state, not an error.
fn load(core: &Core) -> Vec<SpaceEntry> {
    let mut machines: Vec<String> = core
        .call("machine.list", json!({}))
        .ok()
        .and_then(|m| m.get("machines")?.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m.get("temporary").and_then(Value::as_bool) != Some(true))
        .filter_map(|m| m.get("name")?.as_str().map(str::to_owned))
        .collect();
    machines.sort();
    let mut entries = Vec::new();
    for machine in std::iter::once(String::new()).chain(machines) {
        let (machine, outcome) = mirror_sync::round(core, mirror_sync::Work { machine, version: 0, write: None });
        let on = (!machine.is_empty()).then_some(machine.as_str());
        if let mirror_sync::Outcome::Read(document, _) = outcome {
            entries.extend(document.entries(on));
        }
    }
    entries
}

impl Home {
    fn new(core: Arc<Core>, warning: Option<String>, icon: Arc<Image>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("New workspace name"));
        let this = Home { core: core.clone(), entries: Vec::new(), loaded: false, selected: BTreeSet::new(), select_all: false, name, name_value: String::new(), warning, icon };
        cx.subscribe(&this.name, |this, input, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.name_value = input.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let entries = cx.background_executor().spawn(async move { load(&core) }).await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.entries = entries;
                this.loaded = true;
                cx.notify();
            });
        })
        .detach();
        this
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selected.remove(id) {
            self.selected.insert(id.to_owned());
        }
        self.select_all = !self.entries.is_empty() && self.selected.len() == self.entries.len();
        cx.notify();
    }

    fn toggle_all(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.select_all = checked;
        if checked {
            self.selected = self.entries.iter().map(|e| e.id.clone()).collect();
        } else {
            self.selected.clear();
        }
        cx.notify();
    }

    /// The window the selection asks for: the checked spaces (or all of them
    /// when Select all is on), the first checked one active, and `command`
    /// (`space.new`, for New workspace) to run once the window is up.
    fn launch(&self, command: Option<Value>) -> crate::Launch {
        let selected: Vec<String> = self.entries.iter().filter(|e| self.selected.contains(&e.id)).map(|e| e.id.clone()).collect();
        let hosted = if self.select_all { Hosted::All } else { Hosted::Only(selected.iter().cloned().collect()) };
        crate::Launch {
            window_id: place::new_window_id(),
            hosted,
            view: selected.first().map(|id| mirror::View::with_active(id)),
            start_command: command.map(|args| ("space.new".to_owned(), args)),
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.select_all && self.selected.is_empty() {
            return;
        }
        let launch = self.launch(None);
        window.remove_window();
        crate::open_main(self.core.clone(), launch, cx);
    }

    fn new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_value.trim();
        if name.is_empty() {
            return;
        }
        let launch = self.launch(Some(json!({ "name": name })));
        window.remove_window();
        crate::open_main(self.core.clone(), launch, cx);
    }
}

/// A checkbox's mark: a bordered square, filled with the check when on.
fn indicator(checked: bool) -> Div {
    let d = div()
        .size(px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(if checked { c("accent") } else { c("border") })
        .text_size(px(11.0))
        .text_color(c("accent_foreground"));
    if checked { d.bg(c("accent")).child("✓") } else { d }
}

fn button(id: impl Into<ElementId>, label: &'static str, primary: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(38.0))
        .px(px(18.0))
        .flex()
        .items_center()
        .rounded(px(9.0))
        .cursor_pointer()
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .when(primary, |d| d.bg(c("accent")).text_color(c("accent_foreground")).hover(|s| s.opacity(0.9)))
        .when(!primary, |d| d.border_1().border_color(c("border")).text_color(c("foreground")).hover(|s| s.bg(c("raised"))))
        // Disabled reads as dim and its handler refuses; no click lands.
        .when(!enabled, |d| d.opacity(0.45))
        .child(label)
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {}{}", word, if n == 1 { "" } else { "s" })
}

impl Render for Home {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_connect = self.select_all || !self.selected.is_empty();
        let can_new = !self.name_value.trim().is_empty();
        let select_all = {
            let this = cx.weak_entity();
            Checkbox::new("select-all")
                .checked(self.select_all)
                .disabled(!self.loaded || self.entries.is_empty())
                .on_change(move |state: CheckboxState, _, _, cx| {
                    if let Some(this) = this.upgrade() {
                        this.update(cx, |this, cx| this.toggle_all(state != CheckboxState::Unchecked, cx));
                    }
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(indicator(self.select_all))
                        .child(div().text_size(px(13.0)).text_color(c("muted")).child("Select all")),
                )
                .into_any_element()
        };
        let list: AnyElement = if !self.loaded {
            div().text_size(px(13.0)).text_color(c("muted")).child("Loading workspaces…").into_any_element()
        } else if self.entries.is_empty() {
            div().text_size(px(13.0)).text_color(c("muted")).child("No workspaces yet — make one below.").into_any_element()
        } else {
            let rows: Vec<AnyElement> = self
                .entries
                .iter()
                .map(|entry| {
                    let checked = self.selected.contains(&entry.id);
                    let this = cx.weak_entity();
                    let id = entry.id.clone();
                    let machine = entry.machine.as_deref().unwrap_or("local");
                    Checkbox::new(entry.id.clone())
                        .checked(checked)
                        .on_change(move |_, _, _, cx| {
                            if let Some(this) = this.upgrade() {
                                this.update(cx, |this, cx| this.toggle(&id, cx));
                            }
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .py(px(5.0))
                                .px(px(6.0))
                                .rounded(px(6.0))
                                .hover(|s| s.bg(c("raised")))
                                .child(indicator(checked))
                                .child(div().flex_shrink_0().max_w(px(200.0)).text_size(px(14.0)).truncate().child(entry.name.clone()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.0))
                                        .text_color(c("muted"))
                                        .truncate()
                                        .child(format!("{} · {machine} · {} · {}", entry.folder, plural(entry.tabs, "tab"), plural(entry.groups, "group"))),
                                ),
                        )
                        .into_any_element()
                })
                .collect();
            div().id("workspace-list").flex().flex_col().gap(px(2.0)).max_h(px(240.0)).overflow_y_scroll().children(rows).into_any_element()
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(c("background"))
            .text_color(c("foreground"))
            .font_family(settings::get().ui_font_family.clone())
            .child(
                div()
                    .w(px(560.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(img(self.icon.clone()).w(px(48.0)).h(px(48.0)).flex_shrink_0())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_size(px(22.0)).font_weight(FontWeight::SEMIBOLD).child("Herdr"))
                                    .child(div().text_size(px(13.0)).text_color(c("muted")).child("Pick the workspaces this window shows.")),
                            ),
                    )
                    .when_some(self.warning.clone(), |d, warning| {
                        d.child(div().text_size(px(12.5)).text_color(c("blocked")).child(warning))
                    })
                    .child(select_all)
                    .child(list)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(div().flex_1().min_w_0().child(Input::new(&self.name)))
                            .child(
                                button("new-workspace", "New workspace", false, can_new)
                                    .when(can_new, |d| d.on_click(cx.listener(|this, _, w, cx| this.new_workspace(w, cx)))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                button("connect", "Connect", true, can_connect)
                                    .when(can_connect, |d| d.on_click(cx.listener(|this, _, w, cx| this.connect(w, cx)))),
                            )
                            .child(button("quit", "Quit", false, true).on_click(cx.listener(|_, _, window, cx| {
                                // Quit closes the start screen with no window: with
                                // other windows open, quitting the app would tear
                                // them down too, so only the start screen goes.
                                if cx.windows().len() > 1 {
                                    window.remove_window();
                                } else {
                                    cx.quit();
                                }
                            }))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use crate::hc;

    #[test]
    fn an_unreachable_core_leaves_the_list_empty_but_usable() {
        assert!(super::load(&hc::offline()).is_empty());
    }
}