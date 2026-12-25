//! Machine-owned layout documents and this screen's private view.
use crate::{
    layout::{Content, Kind, Node},
    model::{Agent, Model, Recent, Space, Tab, TabGroup},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Which spaces a window hosts: the ones it shows, syncs and publishes.
/// Unhosted spaces stay in their machine's document but never enter the
/// model, so in this window they don't render, take focus, or appear in
/// `publish_model`, `ls` or alerts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hosted {
    /// Any space appearing in a document is hosted.
    All,
    /// Only these space ids, qualified as the model spells them.
    Only(BTreeSet<String>),
}

impl Default for Hosted {
    fn default() -> Self {
        Hosted::All
    }
}

impl Hosted {
    /// Whether `id` (qualified, as the model spells it) is hosted.
    pub fn hosts(&self, id: &str) -> bool {
        match self {
            Hosted::All => true,
            Hosted::Only(ids) => ids.contains(id),
        }
    }
}

/// What an "add workspace" list shows of a space: its id as spaces are
/// published (qualified), its name and its folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Brief {
    pub id: String,
    pub name: String,
    pub folder: String,
}

/// What the start screen's list shows of a space: its id as the model spells
/// it (qualified), its name, folder and machine, and how many tabs (the
/// shown container's and each tab-group's) and tab-groups it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct SpaceEntry {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub machine: Option<String>,
    pub tabs: usize,
    pub groups: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub spaces: Vec<SharedSpace>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedSpace {
    id: String,
    name: String,
    folder: String,
    tabs: Vec<SharedTab>,
    /// Tab-groups; absent in documents written before groups existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<SharedTabGroup>,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SharedTabGroup {
    id: String,
    name: String,
    tabs: Vec<SharedTab>,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SharedTab {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default = "empty_root")]
    root: Node,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

fn empty_root() -> Node {
    Node::container("", crate::layout::Axis::Row, vec![])
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct View {
    active: Option<String>,
    spaces: BTreeMap<String, Option<String>>,
    /// Per-space: the selected tab-group (None: top-level), like `spaces`.
    #[serde(default)]
    active_tab_groups: BTreeMap<String, Option<String>>,
    /// Per tab-group: its selected tab, keyed by group id.
    #[serde(default)]
    group_active: BTreeMap<String, Option<String>>,
    tabs: BTreeMap<String, TabView>,
    recent: Vec<Recent>,
    attention: BTreeMap<String, Seen>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct TabView {
    focused: Option<String>,
    before: Vec<String>,
    zoomed: Option<String>,
    settled: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Seen {
    word: Option<String>,
    seen: bool,
}

pub fn qualify(id: &str, machine: Option<&str>) -> String {
    machine.map_or_else(|| id.to_owned(), |m| format!("{m}/{id}"))
}

pub fn local<'a>(id: &'a str, machine: Option<&str>) -> &'a str {
    machine.and_then(|m| id.strip_prefix(m).and_then(|s| s.strip_prefix('/'))).unwrap_or(id)
}

fn map_node(node: &mut Node, map: &impl Fn(&str) -> String) {
    node.id = map(&node.id);
    match &mut node.kind {
        Kind::Block { content: Content::Terminal { terminal } } => *terminal = map(terminal),
        Kind::Stack { active: Some(active), .. } => *active = map(active),
        _ => {}
    }
    for float in &mut node.floating {
        float.id = map(&float.id);
        if let Content::Terminal { terminal } = &mut float.content {
            *terminal = map(terminal);
        }
    }
    if let Some(children) = node.children_mut() {
        for child in children {
            map_node(child, map);
        }
    }
}

fn shared_tabs(tabs: &[Tab], map: &impl Fn(&str) -> String) -> Vec<SharedTab> {
    tabs.iter()
        .map(|t| {
            let mut root = t.root.clone();
            map_node(&mut root, map);
            SharedTab { id: map(&t.id), name: t.name.clone(), root, rest: t.rest.clone() }
        })
        .collect()
}

fn shared_tabs_back(tabs: &[SharedTab], map: &impl Fn(&str) -> String) -> Vec<Tab> {
    tabs.iter()
        .map(|t| {
            let mut root = t.root.clone();
            map_node(&mut root, map);
            Tab { id: map(&t.id), name: t.name.clone(), root, focused: None, before: vec![], zoomed: None, settled: None, rest: t.rest.clone() }
        })
        .collect()
}

impl Document {
    /// The document this screen would write: hosted spaces as the model has
    /// them; unhosted ones verbatim from `base` (the slot's last document),
    /// so a window hosting a subset never deletes the rest. Hosted places in
    /// the base keep their place and the model's order fills them; spaces the
    /// model holds beyond the base go last. With no base (nothing read yet),
    /// everything the model has is the document.
    pub fn capture(model: &Model, machine: Option<&str>, hosted: &Hosted, base: Option<&Self>) -> Self {
        let map = |s: &str| local(s, machine).to_owned();
        let shared = |s: &Space| SharedSpace {
            id: map(&s.id),
            name: s.name.clone(),
            folder: s.folder.clone(),
            tabs: shared_tabs(&s.tabs, &map),
            groups: s
                .groups
                .iter()
                .map(|g| SharedTabGroup { id: map(&g.id), name: g.name.clone(), tabs: shared_tabs(&g.tabs, &map), rest: g.rest.clone() })
                .collect(),
            rest: s.rest.clone(),
        };
        let mut queue: std::collections::VecDeque<&Space> = model.spaces.iter().filter(|s| s.machine.as_deref() == machine).collect();
        let Some(base) = base else {
            return Self { spaces: queue.into_iter().map(shared).collect() };
        };
        let mut spaces = Vec::with_capacity(base.spaces.len() + queue.len());
        for s in &base.spaces {
            if hosted.hosts(&qualify(&s.id, machine)) {
                // A hosted space the model no longer holds was closed here: its place goes.
                if let Some(space) = queue.pop_front() {
                    spaces.push(shared(space));
                }
            } else {
                // Unhosted: copied verbatim, this window doesn't own it.
                spaces.push(s.clone());
            }
        }
        spaces.extend(queue.into_iter().map(shared));
        Self { spaces }
    }

    /// Every space a document holds, as an "add workspace" list needs them.
    pub fn briefs(&self, machine: Option<&str>) -> Vec<Brief> {
        self.spaces.iter().map(|s| Brief { id: qualify(&s.id, machine), name: s.name.clone(), folder: s.folder.clone() }).collect()
    }

    /// Every space a document holds, as the start screen's list needs them.
    pub fn entries(&self, machine: Option<&str>) -> Vec<SpaceEntry> {
        self.spaces.iter().map(|s| SpaceEntry {
            id: qualify(&s.id, machine),
            name: s.name.clone(),
            folder: s.folder.clone(),
            machine: machine.map(str::to_owned),
            tabs: s.tabs.len() + s.groups.iter().map(|g| g.tabs.len()).sum::<usize>(),
            groups: s.groups.len(),
        }).collect()
    }

    /// Whether a document holds this id: a space, tab or tab-group (as given,
    /// qualified or local), or a node inside one of its tabs.
    pub fn holds(&self, machine: Option<&str>, id: &str) -> bool {
        let here = |raw: &str| raw == id || qualify(raw, machine) == id;
        self.spaces.iter().any(|s| {
            here(&s.id)
                || s.tabs.iter().any(|t| here(&t.id) || t.root.find(id).is_some())
                || s.groups.iter().any(|g| here(&g.id) || g.tabs.iter().any(|t| here(&t.id) || t.root.find(id).is_some()))
        })
    }

    /// Materializes the hosted spaces of this document into the model; the
    /// unhosted ones stay out of it (they live on in `base` documents).
    pub fn replace(&self, model: &mut Model, machine: Option<&str>, hosted: &Hosted) {
        let view = View::capture(model);
        let at = model.spaces.iter().position(|s| s.machine.as_deref() == machine).unwrap_or(model.spaces.len());
        model.spaces.retain(|s| s.machine.as_deref() != machine);
        let map = |s: &str| qualify(s, machine);
        let spaces = self.spaces.iter().filter(|s| hosted.hosts(&qualify(&s.id, machine))).map(|s| Space {
            id: map(&s.id),
            name: s.name.clone(),
            folder: s.folder.clone(),
            machine: machine.map(str::to_owned),
            active: None,
            tabs: shared_tabs_back(&s.tabs, &map),
            groups: s
                .groups
                .iter()
                .map(|g| TabGroup { id: map(&g.id), name: g.name.clone(), tabs: shared_tabs_back(&g.tabs, &map), active: None, rest: g.rest.clone() })
                .collect(),
            active_tab_group: None,
            rest: s.rest.clone(),
        });
        model.spaces.splice(at..at, spaces);
        model.order_spaces();
        view.apply(model);
    }
}

impl View {
    /// A view that makes `space` (qualified, as the model spells it) the
    /// active one when a document loads: what the start screen's first
    /// checked workspace asks for.
    pub fn with_active(space: &str) -> Self {
        Self { active: Some(space.to_owned()), ..Default::default() }
    }

    pub fn capture(model: &Model) -> Self {
        Self {
            active: model.active.clone(),
            recent: model.recent.clone(),
            spaces: model.spaces.iter().map(|s| (s.id.clone(), s.active.clone())).collect(),
            active_tab_groups: model.spaces.iter().map(|s| (s.id.clone(), s.active_tab_group.clone())).collect(),
            group_active: model.spaces.iter().flat_map(|s| s.groups.iter().map(|g| (g.id.clone(), g.active.clone()))).collect(),
            tabs: model.tabs().map(|t| (t.id.clone(), TabView { focused: t.focused.clone(), before: t.before.clone(), zoomed: t.zoomed.clone(), settled: t.settled })).collect(),
            attention: model.agents.iter().map(|(a, s)| (a.clone(), Seen { word: s.word.clone(), seen: s.seen })).collect(),
        }
    }

    /// Restore saved choices when a machine's first document arrives, without
    /// resetting choices already made on other machines during startup.
    pub fn apply_machine(&self, model: &mut Model, machine: Option<&str>) {
        let mut merged = Self::capture(model);
        for space in model.spaces.iter().filter(|s| s.machine.as_deref() == machine) {
            if let Some(active) = self.spaces.get(&space.id) {
                merged.spaces.insert(space.id.clone(), active.clone());
            }
            if let Some(group) = self.active_tab_groups.get(&space.id) {
                merged.active_tab_groups.insert(space.id.clone(), group.clone());
            }
            for group in &space.groups {
                if let Some(active) = self.group_active.get(&group.id) {
                    merged.group_active.insert(group.id.clone(), active.clone());
                }
            }
            for tab in space.all_tabs() {
                if let Some(view) = self.tabs.get(&tab.id) {
                    merged.tabs.insert(tab.id.clone(), view.clone());
                }
            }
            if self.active.as_deref() == Some(&space.id) {
                merged.active = self.active.clone();
            }
        }
        for (address, seen) in &self.attention {
            if address.split_once('/').map(|(m, _)| m) == machine {
                merged.attention.insert(address.clone(), seen.clone());
            }
        }
        if machine.is_none() {
            merged.recent = self.recent.clone();
        }
        merged.apply(model);
        for (address, seen) in &self.attention {
            if address.split_once('/').map(|(m, _)| m) == machine
                && let Some(agent) = model.agents.get_mut(address)
                && agent.word == seen.word
            {
                agent.seen = seen.seen;
            }
        }
    }

    pub fn preserve_unloaded(&mut self, saved: &Self, loaded: impl Fn(Option<&str>) -> bool) {
        let unloaded = |id: &str| !loaded(id.split_once('/').map(|(m, _)| m));
        self.spaces.extend(saved.spaces.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.active_tab_groups.extend(saved.active_tab_groups.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.group_active.extend(saved.group_active.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.tabs.extend(saved.tabs.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.attention.extend(saved.attention.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
    }

    pub fn apply(&self, model: &mut Model) {
        for s in &mut model.spaces {
            s.active = self.spaces.get(&s.id).cloned().flatten().filter(|id| s.tabs.iter().any(|t| &t.id == id)).or_else(|| s.tabs.first().map(|t| t.id.clone()));
            s.active_tab_group = self.active_tab_groups.get(&s.id).cloned().flatten().filter(|id| s.group(id).is_some());
            for g in &mut s.groups {
                g.active = self.group_active.get(&g.id).cloned().flatten().filter(|id| g.tabs.iter().any(|t| &t.id == id)).or_else(|| g.tabs.first().map(|t| t.id.clone()));
            }
            // Tab views apply to every container, not just the shown one.
            let tabs: Vec<&mut Tab> = s.tabs.iter_mut().chain(s.groups.iter_mut().flat_map(|g| g.tabs.iter_mut())).collect();
            for t in tabs {
                if let Some(v) = self.tabs.get(&t.id) {
                    t.focused = v.focused.clone().filter(|id| t.root.find(id).is_some());
                    t.zoomed = v.zoomed.as_ref().filter(|id| t.root.panes().len() >= 2 && t.root.find(id).is_some()).cloned();
                    t.before = v.before.iter().filter(|id| t.root.find(id).is_some()).cloned().collect();
                    t.settled = v.settled;
                }
                if t.focused.is_none() {
                    t.focused = t.root.panes().first().map(|n| n.id.clone());
                }
            }
        }
        model.active = self.active.clone().filter(|id| model.space(id).is_some()).or_else(|| model.spaces.first().map(|s| s.id.clone()));
        model.recent = self.recent.clone();
        for (a, s) in &self.attention {
            model.agents.entry(a.clone()).or_insert_with(|| Agent { word: s.word.clone(), seen: s.seen, ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Axis;
    fn model() -> Model {
        let mut m = Model::default();
        m.add_space("s", "work", "/work", Tab::new("t", "task", "p", "t1"));
        m
    }
    #[test]
    fn focus_zoom_and_settle_are_private() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        let before = Document::capture(&m, None, &Hosted::All, None);
        assert!(m.toggle_zoom("p"));
        m.settle("t", 12);
        assert_eq!(before, Document::capture(&m, None, &Hosted::All, None));
        let view = View::capture(&m);
        let mut other = Model::default();
        before.replace(&mut other, None, &Hosted::All);
        assert_eq!(other.tab("t").unwrap().zoomed, None);
        view.apply(&mut other);
        assert_eq!(other.tab("t").unwrap().zoomed.as_deref(), Some("p"));
        assert_eq!(other.tab("t").unwrap().settled, Some(12));
    }
    #[test]
    fn a_single_pane_does_not_restore_zoom() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        assert!(m.toggle_zoom("p"));
        let saved = View::capture(&m);

        Document::capture(&model(), None, &Hosted::All, None).replace(&mut m, None, &Hosted::All);
        assert_eq!(m.tab("t").unwrap().zoomed, None);

        saved.apply_machine(&mut m, None);
        assert_eq!(m.tab("t").unwrap().zoomed, None);
    }
    #[test]
    fn remote_roundtrip_qualifies_only_identity_not_mod_props() {
        let mut m = model();
        m.split_with("p", Axis::Row, Node::block("mod", Content::Mod { name: "test".into(), props: serde_json::json!({"terminal":"t1"}) }));
        let doc = Document::capture(&m, None, &Hosted::All, None);
        doc.replace(&mut m, Some("mac"), &Hosted::All);
        assert_eq!(m.address_of("mac/p").as_deref(), Some("mac/t1"));
        assert_eq!(doc, Document::capture(&m, Some("mac"), &Hosted::All, None));
        assert!(m.space("s").is_some());
        assert!(m.space("mac/s").is_some());
    }
    #[test]
    fn replacement_preserves_valid_view_and_falls_back_when_deleted() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        let doc = Document::capture(&m, None, &Hosted::All, None);
        m.focus_pane("p");
        doc.replace(&mut m, None, &Hosted::All);
        assert_eq!(m.focused_pane().as_deref(), Some("p"));
        let mut other = model();
        other.remove_pane("p");
        Document::capture(&other, None, &Hosted::All, None).replace(&mut m, None, &Hosted::All);
        assert!(m.active_space().is_none());
    }
    #[test]
    fn late_remote_load_restores_only_that_machines_view() {
        let mut m = model();
        Document::capture(&m, None, &Hosted::All, None).replace(&mut m, Some("mac"), &Hosted::All);
        m.split("mac/p", Axis::Row, "mac/p2", "mac/t2");
        assert!(m.toggle_zoom("mac/p"));
        m.active = Some("mac/s".into());
        let saved = View::capture(&m);
        let doc = Document::capture(&m, Some("mac"), &Hosted::All, None);
        m.spaces.retain(|s| s.machine.is_none());
        m.active = Some("s".into());
        m.tab_mut("t").unwrap().settled = Some(42);
        doc.replace(&mut m, Some("mac"), &Hosted::All);
        saved.apply_machine(&mut m, Some("mac"));
        assert_eq!(m.tab("t").unwrap().settled, Some(42));
        assert_eq!(m.tab("mac/t").unwrap().zoomed.as_deref(), Some("mac/p"));
        assert_eq!(m.active.as_deref(), Some("mac/s"));
    }
    #[test]
    fn seen_attention_survives_a_screen_restart_but_not_a_new_word() {
        let mut m = model();
        m.set_word("t1", Some("done".into()), None, false);
        m.agents.get_mut("t1").unwrap().seen = false;
        let saved = View::capture(&m);
        m.agents.clear();
        saved.apply_machine(&mut m, None);
        assert!(!m.agents["t1"].seen);
        m.set_word("t1", Some("working".into()), None, false);
        saved.apply_machine(&mut m, None);
        assert!(m.agents["t1"].seen);
    }
    /// A newer build may add fields to a space or tab (#718's `floating`): this
    /// build writes them back as they were, so a mixed-version machine keeps them.
    #[test]
    fn unknown_space_and_tab_fields_survive_a_read_and_write() {
        let text = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","color":"teal","tabs":[{"id":"t","name":"","root":
            {"id":"t","type":"row","children":[{"id":"p","type":"block","content":{"terminal":"t1"}}]},
            "floating":[{"pane":{"id":"q","type":"block","content":{"terminal":"t2"}},"rect":[0.2,0.2,0.6,0.6]}]}]}]});
        let read: Document = serde_json::from_value(text.clone()).unwrap();
        for machine in [None, Some("mac")] {
            let mut m = Model::default();
            read.replace(&mut m, machine, &Hosted::All);
            let id = |s: &str| qualify(s, machine);
            m.split(&id("p"), Axis::Row, &id("p2"), &id("t3"));
            let written = serde_json::to_value(Document::capture(&m, machine, &Hosted::All, None)).unwrap();
            assert_eq!(written["spaces"][0]["color"], "teal", "{machine:?}");
            assert_eq!(written["spaces"][0]["tabs"][0]["floating"], text["spaces"][0]["tabs"][0]["floating"], "{machine:?}");
        }
        // Read and written alone: the same document.
        let mut m = Model::default();
        read.replace(&mut m, None, &Hosted::All);
        assert_eq!(serde_json::to_value(Document::capture(&m, None, &Hosted::All, None)).unwrap(), text);
        assert!(!serde_json::to_string(&Document::capture(&model(), None, &Hosted::All, None)).unwrap().contains("rest"), "nothing extra: no field");
    }

    #[test]
    fn shared_fields_can_be_omitted() {
        let doc: Document = serde_json::from_value(serde_json::json!({"spaces":[{"id":"s","tabs":[{"id":"t"}]}]})).unwrap();
        assert_eq!(doc.spaces[0].name, "");
        assert_eq!(doc.spaces[0].folder, "");
        assert_eq!(doc.spaces[0].tabs[0].name, "");
        assert!(doc.spaces[0].tabs[0].root.children().is_empty());
        assert_eq!(serde_json::from_value::<Document>(serde_json::json!({})).unwrap(), Document::default());
    }
    #[test]
    fn machine_blocks_are_deterministic_and_moves_stay_inside_them() {
        let doc = Document::capture(&model(), None, &Hosted::All, None);
        let mut m = Model::default();
        doc.replace(&mut m, Some("z"), &Hosted::All);
        doc.replace(&mut m, Some("a"), &Hosted::All);
        doc.replace(&mut m, None, &Hosted::All);
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s", "a/s", "z/s"]);
        m.add_space("s2", "", "", Tab::new("t2", "", "p2", "t2"));
        m.order_spaces();
        assert!(m.move_space("s", usize::MAX));
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s", "a/s", "z/s"]);
        assert!(m.move_space("z/s", 1));
        assert_eq!(m.spaces.last().unwrap().id, "z/s");
        doc.replace(&mut m, Some("a"), &Hosted::All);
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s", "a/s", "z/s"]);
    }
    fn grouped_model() -> Model {
        let mut m = Model::default();
        m.add_space("s", "work", "/work", Tab::new("t", "task", "p", "t1"));
        assert!(m.add_tab_group("s", "g", "backend"));
        assert!(m.add_tab_in("s", Tab::new("t2", "api", "p2", "t2"), Some("g")));
        assert!(m.add_tab_in("s", Tab::new("t3", "db", "p3", "t3"), Some("g")));
        m.select_tab("t2");
        m
    }

    #[test]
    fn groups_round_trip_through_a_document_with_their_selection() {
        let m = grouped_model();
        let doc = Document::capture(&m, None, &Hosted::All, None);
        let view = View::capture(&m);
        let mut other = Model::default();
        doc.replace(&mut other, None, &Hosted::All);
        assert_eq!(other.space("s").unwrap().groups.len(), 1);
        let g = other.space("s").unwrap().group("g").unwrap();
        assert_eq!(g.name, "backend");
        assert_eq!(g.tabs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t2", "t3"]);
        assert_eq!(other.space("s").unwrap().tabs.len(), 1);
        view.apply(&mut other);
        assert_eq!(other.space("s").unwrap().active.as_deref(), Some("t"));
        assert_eq!(other.space("s").unwrap().active_tab_group.as_deref(), Some("g"));
        assert_eq!(other.space("s").unwrap().group("g").unwrap().active.as_deref(), Some("t2"));
        assert_eq!(Document::capture(&other, None, &Hosted::All, None), doc);
    }

    #[test]
    fn a_legacy_document_without_groups_loads_with_none_selected() {
        let text = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","tabs":[{"id":"t","name":"","root":
            {"id":"t","type":"row","children":[{"id":"p","type":"block","content":{"terminal":"t1"}}]}}]}]});
        let doc: Document = serde_json::from_value(text.clone()).unwrap();
        let mut m = Model::default();
        doc.replace(&mut m, None, &Hosted::All);
        assert!(m.space("s").unwrap().groups.is_empty());
        assert_eq!(m.space("s").unwrap().active_tab_group, None);
        assert_eq!(m.active_tab().map(|t| t.id.as_str()), Some("t"));
        // The whole document round-trips unchanged: no `groups` key is
        // invented for a document that never had one.
        assert_eq!(serde_json::to_value(Document::capture(&m, None, &Hosted::All, None)).unwrap(), text);
    }

    #[test]
    fn remote_round_trip_qualifies_group_ids_and_restores_their_view() {
        let m = grouped_model();
        let doc = Document::capture(&m, None, &Hosted::All, None);
        let mut other = Model::default();
        doc.replace(&mut other, Some("mac"), &Hosted::All);
        assert_eq!(other.space("mac/s").unwrap().groups[0].id, "mac/g");
        assert_eq!(other.tab_group("mac/g").unwrap().tabs.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["mac/t2", "mac/t3"]);
        assert_eq!(doc, Document::capture(&other, Some("mac"), &Hosted::All, None));
        // A view saved while the qualified ids were in use restores them.
        other.select_group("mac/g");
        other.select_tab("mac/t2");
        let view = View::capture(&other);
        other.select_workspace("mac/s");
        view.apply_machine(&mut other, Some("mac"));
        assert_eq!(other.space("mac/s").unwrap().active_tab_group.as_deref(), Some("mac/g"));
        assert_eq!(other.tab_group("mac/g").unwrap().active.as_deref(), Some("mac/t2"));
    }

    #[test]
    fn unknown_group_fields_survive_a_read_and_write() {
        let text = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","tabs":[],"groups":[{"id":"g","name":"backend","color":"teal","tabs":[{"id":"t","name":"","root":
            {"id":"t","type":"row","children":[{"id":"p","type":"block","content":{"terminal":"t1"}}]}}]}]}]});
        let read: Document = serde_json::from_value(text.clone()).unwrap();
        let mut m = Model::default();
        read.replace(&mut m, None, &Hosted::All);
        assert_eq!(m.tab_group("g").unwrap().name, "backend");
        assert_eq!(serde_json::to_value(Document::capture(&m, None, &Hosted::All, None)).unwrap(), text);
    }

    #[test]
    fn fresh_ids_are_not_a_per_screen_counter() {
        assert_ne!(Model::default().fresh_id("p"), Model::default().fresh_id("p"));
    }

    fn two_space_model() -> Model {
        let mut m = Model::default();
        m.add_space("s1", "one", "/one", Tab::new("t1", "", "p1", "a1"));
        m.add_space("s2", "two", "/two", Tab::new("t2", "", "p2", "a2"));
        m
    }

    #[test]
    fn unhosted_spaces_survive_a_capture_from_a_model_without_them() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        // A window hosting only "s1" materializes just that space.
        let hosted = Hosted::Only(["s1".to_owned()].into());
        let mut window = Model::default();
        doc.replace(&mut window, None, &hosted);
        assert_eq!(window.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s1"]);
        // Its flush keeps "s2" verbatim from the base document: a window
        // hosting one workspace must not delete the rest.
        let written = Document::capture(&window, None, &hosted, Some(&doc));
        assert_eq!(written, doc);
    }

    #[test]
    fn replace_materializes_only_the_hosted_spaces() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        let hosted = Hosted::Only(["s2".to_owned()].into());
        let mut window = Model::default();
        doc.replace(&mut window, None, &hosted);
        assert_eq!(window.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2"]);
        assert_eq!(window.active.as_deref(), Some("s2"));
        // An unhosted space is not in this window: it cannot be shown either.
        assert!(window.space("s1").is_none());
        assert!(!window.select_workspace("s1"));
    }

    #[test]
    fn detach_leaves_the_space_in_the_document_and_attach_brings_it_back() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        let mut window = Model::default();
        doc.replace(&mut window, None, &Hosted::Only(["s1".to_owned()].into()));
        // Detach "s1": the window stops hosting it; its terminals keep running.
        let none = Hosted::Only(BTreeSet::new());
        doc.replace(&mut window, None, &none);
        assert!(window.space("s1").is_none());
        // The flush still carries both spaces: "s1" is unhosted now, copied verbatim.
        let written = Document::capture(&window, None, &none, Some(&doc));
        assert_eq!(written, doc);
        // Attach "s1" again: it comes back with its tabs.
        doc.replace(&mut window, None, &Hosted::Only(["s1".to_owned()].into()));
        let back = window.space("s1").unwrap();
        assert_eq!((back.name.as_str(), back.tabs.len()), ("one", 1));
    }

    #[test]
    fn hosted_order_follows_the_model_and_unhosted_spaces_keep_their_place() {
        let mut m = Model::default();
        for id in ["a", "s1", "b", "s2"] {
            m.add_space(id, id, "", Tab::new(&format!("t{id}"), "", &format!("p{id}"), &format!("x{id}")));
        }
        let doc = Document::capture(&m, None, &Hosted::All, None);
        let hosted = Hosted::Only(["s1".to_owned(), "s2".to_owned()].into());
        let mut window = Model::default();
        doc.replace(&mut window, None, &hosted);
        // The person moves "s2" before "s1" in this window.
        assert!(window.move_space("s2", 1));
        let written = Document::capture(&window, None, &hosted, Some(&doc));
        // Hosted places keep their position in the base; the model's order fills them.
        assert_eq!(written.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a", "s2", "b", "s1"]);
    }

    #[test]
    fn a_closed_space_leaves_the_written_document_and_a_new_one_joins() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        let mut window = Model::default();
        doc.replace(&mut window, None, &Hosted::All);
        window.remove_space("s1");
        window.add_space("s3", "three", "/three", Tab::new("t3", "", "p3", "a3"));
        let written = Document::capture(&window, None, &Hosted::All, Some(&doc));
        assert_eq!(written.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s3"]);
    }

    #[test]
    fn hosting_everything_writes_what_the_model_has() {
        let mut window = Model::default();
        Document::capture(&two_space_model(), None, &Hosted::All, None).replace(&mut window, None, &Hosted::All);
        let doc = Document::capture(&window, None, &Hosted::All, None);
        assert!(window.move_space("s2", 1));
        let written = Document::capture(&window, None, &Hosted::All, Some(&doc));
        assert_eq!(written.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s1"]);
        assert_eq!(written, Document::capture(&window, None, &Hosted::All, None));
    }

    #[test]
    fn briefs_and_holds_name_what_a_document_keeps() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        assert_eq!(doc.briefs(None), vec![
            Brief { id: "s1".into(), name: "one".into(), folder: "/one".into() },
            Brief { id: "s2".into(), name: "two".into(), folder: "/two".into() },
        ]);
        assert!(doc.holds(None, "s1") && doc.holds(None, "t1") && doc.holds(None, "p1"));
        assert!(!doc.holds(None, "s3"));
        // Qualified and local spellings both match a document's machine.
        let mut remote = Model::default();
        doc.replace(&mut remote, Some("mac"), &Hosted::All);
        let written = Document::capture(&remote, Some("mac"), &Hosted::All, None);
        assert!(written.holds(Some("mac"), "mac/s1") && written.holds(Some("mac"), "s1"));
    }

    #[test]
    fn entries_list_what_the_start_screen_shows() {
        use serde_json::json;
        let doc: Document = serde_json::from_value(json!({ "spaces": [
            { "id": "s1", "name": "one", "folder": "/one", "tabs": [{"id":"t1"},{"id":"t2"}], "groups": [{"id":"g1","name":"backend","tabs":[{"id":"t3"}]}] },
            { "id": "s2", "name": "two", "folder": "/two" },
        ] })).unwrap();
        assert_eq!(doc.entries(None), vec![
            SpaceEntry { id: "s1".into(), name: "one".into(), folder: "/one".into(), machine: None, tabs: 3, groups: 1 },
            SpaceEntry { id: "s2".into(), name: "two".into(), folder: "/two".into(), machine: None, tabs: 0, groups: 0 },
        ]);
        let remote = doc.entries(Some("mac"));
        assert_eq!(remote.first().unwrap().id, "mac/s1");
        assert_eq!(remote.first().unwrap().machine.as_deref(), Some("mac"));
    }

    #[test]
    fn a_view_makes_one_space_active_when_a_document_loads() {
        let doc = Document::capture(&two_space_model(), None, &Hosted::All, None);
        let mut model = Model::default();
        doc.replace(&mut model, None, &Hosted::All);
        assert_eq!(model.active.as_deref(), Some("s1"), "the first space is active by default");
        View::with_active("s2").apply(&mut model);
        assert_eq!(model.active.as_deref(), Some("s2"));
        // An id this window doesn't hold falls back to the first space.
        View::with_active("nope").apply(&mut model);
        assert_eq!(model.active.as_deref(), Some("s1"));
    }
}
