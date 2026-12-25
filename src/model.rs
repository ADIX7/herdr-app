//! The app's shared world, the same for every layout: spaces, each with
//! tabs (named pieces of work), each tab holding its terminals and
//! how they're split. Plus which pane has focus and agent attention (done vs
//! seen) with Herdr's rollup. Pure data; the window drives it.

use crate::layout::{Axis, Content, Node};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// A space's id (`sp` prefix, minted by `fresh_id_on`).
pub type SpaceId = String;
/// A tab's id (`tb` prefix, minted by `fresh_id_on`).
pub type TabId = String;
/// A tab-group's id (`tg` prefix, minted by `fresh_id_on`).
pub type TabGroupId = String;

/// A named piece of work in a space: its terminals and how they're split.
#[derive(Clone, Debug)]
pub struct Tab {
    pub id: TabId,
    pub name: String,
    /// The arrangement: a row/column tree of terminal blocks. Its id is the tab's.
    pub root: Node,
    pub focused: Option<String>,
    /// Panes focused before, most recent last: closing the focused pane goes back.
    pub before: Vec<String>,
    pub zoomed: Option<String>,
    /// Put away (ms since the epoch): out of the lists, still running. Comes
    /// back when it's shown or one of its agents needs the person.
    pub settled: Option<u64>,
    /// Fields of its document entry this build doesn't read (a newer build's),
    /// written back as they were.
    pub rest: serde_json::Map<String, serde_json::Value>,
}

/// A place to work, plus the folder its new terminals start in.
#[derive(Clone, Debug)]
pub struct Space {
    pub id: SpaceId,
    /// The name someone gave it; empty: named after where its first
    /// terminal is (Herdr's way, `Model::space_name`).
    pub name: String,
    pub folder: String,
    /// The machine its terminals run on (`hc machine ls`); None: this one.
    pub machine: Option<String>,
    pub tabs: Vec<Tab>,
    /// Tab-groups: non-recursive sub-workspaces holding tabs of their own.
    pub groups: Vec<TabGroup>,
    /// The selected tab in the top-level `tabs`; kept while a group is shown.
    pub active: Option<TabId>,
    /// The selected tab-group; `None`: the workspace's top-level tabs render.
    pub active_tab_group: Option<TabGroupId>,
    /// Fields of its document entry this build doesn't read (a newer build's),
    /// written back as they were.
    pub rest: serde_json::Map<String, serde_json::Value>,
}

/// A sub-workspace of a space: its own tabs, with the one it was on
/// remembered while another container of the space is shown.
#[derive(Clone, Debug)]
pub struct TabGroup {
    pub id: TabGroupId,
    pub name: String,
    pub tabs: Vec<Tab>,
    /// The selected tab in this group.
    pub active: Option<TabId>,
    /// Fields of its document entry this build doesn't read (a newer build's),
    /// written back as they were.
    pub rest: serde_json::Map<String, serde_json::Value>,
}

/// A closed space, so opening it again doesn't ask for its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub name: String,
    pub folder: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alert {
    /// Needs the person (blocked or error).
    Blocked,
    /// Finished while the person wasn't looking.
    Done,
}

/// What core and the user's attention say about one terminal.
#[derive(Clone, Debug, Default)]
pub struct Agent {
    /// The program's 7501 word (working, idle, done, blocked, error), if it reports.
    pub word: Option<String>,
    /// The agent's name from its 7501 report (`app`), e.g. "claude-code".
    pub app: Option<String>,
    /// Whether the person has seen it since it last stopped working.
    pub seen: bool,
    /// Core's turn counter: goes up each time it stops working.
    pub turn: u64,
    /// The last turn a person looked at on any client (`herdr.seen`, docs/labels.md).
    /// None: no client shares it yet, so `seen` decides.
    pub seen_turn: Option<u64>,
    /// Bumped on every state change (for "most recent" ordering).
    pub seq: u64,
    /// When the state last changed, ms since the epoch (0: not since the app started).
    pub since: u64,
}

#[derive(Default)]
pub struct Model {
    pub spaces: Vec<Space>,
    /// The selected space.
    pub active: Option<SpaceId>,
    pub recent: Vec<Recent>,
    /// Each pane's live folder, for its display name.
    pub pane_folders: BTreeMap<String, String>,
    pub agents: HashMap<String, Agent>,
    seq: u64,
    /// Where each terminal works now: its repo (worktrees included) and branch.
    pub folder_info: HashMap<String, FolderInfo>,
}

/// Herdr's attention priority: blocked > done > working > idle > nothing.
pub fn priority(status: Option<&str>) -> u8 {
    match status {
        Some("blocked") => 4,
        Some("done") => 3,
        Some("working") => 2,
        Some("idle") => 1,
        _ => 0,
    }
}

impl Tab {
    /// A tab with one terminal pane.
    pub fn new(id: &str, name: &str, pane_id: &str, address: &str) -> Tab {
        Tab::with_pane(id, name, pane(pane_id, address))
    }

    /// A tab with one pane (a terminal or a mod).
    pub fn with_pane(id: &str, name: &str, pane: Node) -> Tab {
        Tab {
            id: id.to_owned(),
            name: name.to_owned(),
            focused: Some(pane.id.clone()),
            before: Vec::new(),
            root: Node::container(id, Axis::Row, vec![pane]),
            zoomed: None,
            settled: None,
            rest: Default::default(),
        }
    }

    /// Focuses a pane and remembers the one it leaves. A zoomed tab shows the
    /// pane it focuses, never a hidden one.
    pub fn focus(&mut self, pane: &str) {
        if self.zoomed.is_some() {
            self.zoomed = Some(pane.to_owned());
        }
        if let Some(old) = self.focused.take().filter(|o| o != pane) {
            self.before.retain(|p| *p != old && p != pane);
            self.before.push(old);
            if self.before.len() > 32 {
                self.before.remove(0);
            }
        }
        self.focused = Some(pane.to_owned());
    }

    /// The focused pane, else the first one.
    pub fn focused_pane(&self) -> Option<String> {
        self.focused.clone().filter(|p| self.root.find(p).is_some()).or_else(|| self.root.panes().first().map(|n| n.id.clone()))
    }

    /// What's drawn: only the zoomed pane when one is zoomed.
    pub fn shown(&self) -> &Node {
        self.zoomed.as_deref().and_then(|z| self.root.find(z)).unwrap_or(&self.root)
    }
}

impl TabGroup {
    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|c| c.id == id)
    }

    /// The selected tab, else the first.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.as_deref().and_then(|a| self.tab(a)).or_else(|| self.tabs.first())
    }
}

impl Space {
    pub fn group(&self, id: &str) -> Option<&TabGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: &str) -> Option<&mut TabGroup> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// The tabs that render: the selected group's, else the top-level ones.
    pub fn shown_tabs(&self) -> &[Tab] {
        self.active_tab_group.as_deref().and_then(|id| self.group(id)).map(|g| &g.tabs[..]).unwrap_or(&self.tabs)
    }

    /// Every tab: top-level first, then each group's.
    pub fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().chain(self.groups.iter().flat_map(|g| g.tabs.iter()))
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|c| c.id == id).or_else(|| self.groups.iter().flat_map(|g| g.tabs.iter()).find(|c| c.id == id))
    }

    pub fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        if self.tabs.iter().any(|c| c.id == id) {
            return self.tabs.iter_mut().find(|c| c.id == id);
        }
        self.groups.iter_mut().flat_map(|g| g.tabs.iter_mut()).find(|c| c.id == id)
    }

    /// The selected tab of the shown container, else its first.
    pub fn active_tab(&self) -> Option<&Tab> {
        match self.active_tab_group.as_deref().and_then(|id| self.group(id)) {
            Some(g) => g.active_tab(),
            None => self.active.as_deref().and_then(|a| self.tabs.iter().find(|c| c.id == a)).or_else(|| self.tabs.first()),
        }
    }

    /// Which container holds a tab: `Some(None)` is top-level, `Some(Some(i))`
    /// is group `i`; `None` is no such tab. Containers are never nested.
    fn container_of(&self, id: &str) -> Option<Option<usize>> {
        if self.tabs.iter().any(|c| c.id == id) {
            return Some(None);
        }
        self.groups.iter().position(|g| g.tabs.iter().any(|c| c.id == id)).map(Some)
    }

    fn container_tabs(&self, container: Option<usize>) -> &[Tab] {
        match container {
            None => &self.tabs,
            Some(i) => &self.groups[i].tabs,
        }
    }

    fn container_tabs_mut(&mut self, container: Option<usize>) -> &mut Vec<Tab> {
        match container {
            None => &mut self.tabs,
            Some(i) => &mut self.groups[i].tabs,
        }
    }

    fn container_active(&self, container: Option<usize>) -> Option<&str> {
        match container {
            None => self.active.as_deref(),
            Some(i) => self.groups[i].active.as_deref(),
        }
    }

    fn set_container_active(&mut self, container: Option<usize>, active: Option<String>) {
        match container {
            None => self.active = active,
            Some(i) => self.groups[i].active = active,
        }
    }

    /// The container's active tab falls back to its first when unset or gone.
    fn fix_container_active(&mut self, container: Option<usize>) {
        if self.container_active(container).and_then(|a| self.container_tabs(container).iter().find(|c| c.id == a)).is_none() {
            self.set_container_active(container, self.container_tabs(container).first().map(|c| c.id.clone()));
        }
    }

    /// Shows the first non-empty container starting at `start` (0 = top-level,
    /// `i + 1` = group `i`), wrapping through every container; nothing when
    /// all are empty. Callers pass a just-emptied container, which is probed
    /// first and skipped as empty, or, after a group is removed, `gi + 1`:
    /// the container that shifted into the vacated slot, or `count` when the
    /// last group went, which wraps to top-level.
    fn fallback_to_next_container(&mut self, start: usize) {
        let count = 1 + self.groups.len();
        for k in 0..count {
            let next = (start + k) % count;
            let container = if next == 0 { None } else { Some(next - 1) };
            if !self.container_tabs(container).is_empty() {
                self.active_tab_group = container.map(|i| self.groups[i].id.clone());
                self.fix_container_active(container);
                return;
            }
        }
    }

    fn has_tabs(&self) -> bool {
        !self.tabs.is_empty() || self.groups.iter().any(|g| !g.tabs.is_empty())
    }

    fn select(&mut self, ctx: &str) {
        if let Some(container) = self.container_of(ctx) {
            self.set_container_active(container, Some(ctx.to_owned()));
            self.active_tab_group = container.map(|i| self.groups[i].id.clone());
        }
    }
}

impl Model {
    pub fn fresh_id(&mut self, prefix: &str) -> String {
        use std::hash::{BuildHasher, Hasher};
        let random = || std::collections::hash_map::RandomState::new().build_hasher().finish();
        format!("{prefix}{:016x}{:016x}", random(), random())
    }

    pub fn fresh_id_on(&mut self, prefix: &str, machine: Option<&str>) -> String {
        crate::mirror::qualify(&self.fresh_id(prefix), machine)
    }

    /// Machine blocks have one order on every screen; order inside each stays shared.
    pub fn order_spaces(&mut self) {
        self.spaces.sort_by(|a, b| a.machine.cmp(&b.machine));
    }

    pub fn move_space(&mut self, id: &str, index: usize) -> bool {
        self.order_spaces();
        let Some(from) = self.spaces.iter().position(|s| s.id == id) else { return false };
        let machine = self.spaces[from].machine.clone();
        let first = self.spaces.iter().position(|s| s.machine == machine).unwrap();
        let last = self.spaces.iter().rposition(|s| s.machine == machine).unwrap();
        let to = index.saturating_sub(1).clamp(first, last);
        let space = self.spaces.remove(from);
        self.spaces.insert(to, space);
        true
    }

    /// Moves a tab within its container (1 = first). Only a tab id: not `space_of`, which also
    /// finds the space of a pane or container, and those have no place in `tabs`.
    pub fn move_tab(&mut self, id: &str, index: usize) -> bool {
        self.move_tab_to(id, index, None)
    }

    /// Moves a tab to `index` (1 = first) in a container: `None` keeps its own,
    /// `Some("")` is top-level, `Some(id)` is that tab-group. The tab keeps its id;
    /// a source container whose active tab leaves falls back within itself.
    pub fn move_tab_to(&mut self, id: &str, index: usize, group: Option<&str>) -> bool {
        let Some(pi) = self.spaces.iter().position(|p| p.container_of(id).is_some()) else { return false };
        let from_container = self.spaces[pi].container_of(id).unwrap();
        let dest = match group {
            None => from_container,
            Some("") => None,
            Some(gid) => match self.spaces[pi].groups.iter().position(|g| g.id == gid) { Some(i) => Some(i), None => return false },
        };
        let was_active = self.spaces[pi].container_active(from_container) == Some(id);
        let from = {
            let tabs = self.spaces[pi].container_tabs_mut(from_container);
            let from = tabs.iter().position(|c| c.id == id).unwrap();
            (tabs.remove(from), from)
        };
        let (tab, from) = from;
        let to = index.saturating_sub(1).min(self.spaces[pi].container_tabs(dest).len());
        self.spaces[pi].container_tabs_mut(dest).insert(to, tab);
        if dest == from_container {
            return true;
        }
        let p = &mut self.spaces[pi];
        if was_active {
            let tabs = p.container_tabs(from_container);
            p.set_container_active(from_container, tabs.get(from).or_else(|| tabs.last()).map(|c| c.id.clone()));
        }
        if p.container_tabs(from_container).is_empty() && p.shown_tabs().is_empty() {
            // The shown container emptied: show the next non-empty one.
            p.fallback_to_next_container(match from_container { None => 0, Some(i) => i + 1 });
        }
        true
    }

    /// Moves a tab `by` places, skipping settled tabs as `tab.next` does, wrapping at
    /// either end, within its own container only.
    pub fn shift_tab(&mut self, id: &str, by: i64) -> bool {
        let Some(p) = self.spaces.iter().find(|p| p.container_of(id).is_some()) else { return false };
        let container = p.container_of(id).unwrap();
        let shown: Vec<_> = p.container_tabs(container).iter().enumerate().filter(|(_, c)| c.settled.is_none() || c.id == id).map(|(i, _)| i).collect();
        let from = shown.iter().position(|&i| p.container_tabs(container)[i].id == id).unwrap();
        let n = shown.len() as i64;
        let to = shown[(from as i64 + by.rem_euclid(n)).rem_euclid(n) as usize];
        self.move_tab(id, to + 1)
    }

    pub fn active_index(&self) -> Option<usize> {
        let id = self.active.as_deref()?;
        self.spaces.iter().position(|p| p.id == id).or((!self.spaces.is_empty()).then_some(0))
    }

    pub fn active_space(&self) -> Option<&Space> {
        self.active_index().map(|i| &self.spaces[i])
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_space()?.active_tab()
    }

    pub fn space(&self, id: &str) -> Option<&Space> {
        self.spaces.iter().find(|p| p.id == id)
    }

    pub fn space_mut(&mut self, id: &str) -> Option<&mut Space> {
        self.spaces.iter_mut().find(|p| p.id == id)
    }

    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.spaces.iter().flat_map(|p| p.all_tabs())
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs().find(|c| c.id == id)
    }

    pub fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.spaces.iter_mut().find_map(|p| p.tab_mut(id))
    }

    /// The space holding a tab or a node inside one.
    pub fn space_of(&self, node: &str) -> Option<&Space> {
        self.spaces.iter().find(|p| p.all_tabs().any(|c| c.id == node || c.root.find(node).is_some()))
    }

    /// The space holding a tab-group.
    pub fn space_of_group(&self, id: &str) -> Option<&Space> {
        self.spaces.iter().find(|p| p.group(id).is_some())
    }

    /// The tab holding a node (pane, container).
    pub fn tab_of(&self, node: &str) -> Option<&Tab> {
        self.tabs().find(|c| c.root.find(node).is_some())
    }

    fn tab_of_mut(&mut self, node: &str) -> Option<&mut Tab> {
        self.spaces.iter_mut().find_map(|p| {
            if let Some(c) = p.tabs.iter_mut().find(|c| c.root.find(node).is_some()) {
                return Some(c);
            }
            p.groups.iter_mut().flat_map(|g| g.tabs.iter_mut()).find(|c| c.root.find(node).is_some())
        })
    }

    /// Adds a space at the end and selects it.
    /// What a space is called: its name, else its first terminal's checkout
    /// (a worktree's own folder; outside git its folder), as Herdr names workspaces.
    pub fn space_name(&self, p: &Space, home: &str) -> String {
        if !p.name.is_empty() {
            return p.name.clone();
        }
        let first = p.all_tabs().flat_map(|c| c.root.terminals()).next();
        let folder = first
            .and_then(|n| n.terminal().and_then(|a| self.folder_info.get(a)).map(|f| f.top.clone()).or_else(|| self.pane_folders.get(&n.id).cloned()))
            .unwrap_or_else(|| p.folder.clone());
        folder_name(&folder, home)
    }

    /// What a tab is called: its name, else its place in its container (1, 2, ...).
    pub fn tab_name(p: &Space, c: &Tab) -> String {
        if !c.name.is_empty() {
            return c.name.clone();
        }
        let container = p.container_of(&c.id).unwrap_or(None);
        (p.container_tabs(container).iter().position(|x| x.id == c.id).unwrap_or(0) + 1).to_string()
    }

    /// What a tab-group is called: its name, else its place in its space (1, 2, ...).
    pub fn group_name(p: &Space, g: &TabGroup) -> String {
        if !g.name.is_empty() {
            return g.name.clone();
        }
        (p.groups.iter().position(|x| x.id == g.id).unwrap_or(0) + 1).to_string()
    }

    pub fn add_space(&mut self, id: &str, name: &str, folder: &str, ctx: Tab) {
        self.insert_space(id, name, folder, ctx, true);
    }

    /// Adds a space without showing it; with no space shown yet, it is shown.
    pub fn add_space_unshown(&mut self, id: &str, name: &str, folder: &str, ctx: Tab) {
        self.insert_space(id, name, folder, ctx, false);
    }

    fn insert_space(&mut self, id: &str, name: &str, folder: &str, ctx: Tab, show: bool) {
        let show = show || self.active_index().is_none();
        let active = Some(ctx.id.clone());
        self.spaces.push(Space { id: id.to_owned(), name: name.to_owned(), folder: folder.to_owned(), machine: None, tabs: vec![ctx], groups: Vec::new(), active, active_tab_group: None, rest: Default::default() });
        self.recent.retain(|r| r.name != name);
        if show {
            self.active = Some(id.to_owned());
        }
    }

    /// Adds a tab after the selected container's selected one and selects it
    /// (not the space). The container is the one shown in the space.
    pub fn add_tab(&mut self, space: &str, ctx: Tab) -> bool {
        self.insert_tab(space, ctx, true, None)
    }

    /// Adds a tab at the end of the shown container, so several keep their order;
    /// its selected tab stays.
    pub fn add_tab_unselected(&mut self, space: &str, ctx: Tab) -> bool {
        self.insert_tab(space, ctx, false, None)
    }

    /// `add_tab` in a forced container: `None` is the shown one, `Some("")`
    /// is top-level, `Some(id)` is that tab-group.
    pub fn add_tab_in(&mut self, space: &str, ctx: Tab, group: Option<&str>) -> bool {
        self.insert_tab(space, ctx, true, group)
    }

    /// `add_tab_unselected` in a forced container, as `add_tab_in`.
    pub fn add_tab_unselected_in(&mut self, space: &str, ctx: Tab, group: Option<&str>) -> bool {
        self.insert_tab(space, ctx, false, group)
    }

    fn insert_tab(&mut self, space: &str, ctx: Tab, select: bool, group: Option<&str>) -> bool {
        let Some(p) = self.space_mut(space) else { return false };
        let container: Option<usize> = match group {
            None => p.active_tab_group.as_deref().and_then(|id| p.groups.iter().position(|g| g.id == id)),
            Some("") => None,
            Some(gid) => match p.groups.iter().position(|g| g.id == gid) { Some(i) => Some(i), None => return false },
        };
        if !select {
            p.container_tabs_mut(container).push(ctx);
            return true;
        }
        let at = p.container_active(container).and_then(|a| p.container_tabs(container).iter().position(|c| c.id == a)).map_or(p.container_tabs(container).len(), |i| i + 1);
        let id = ctx.id.clone();
        p.container_tabs_mut(container).insert(at, ctx);
        p.set_container_active(container, Some(id));
        p.active_tab_group = container.map(|i| p.groups[i].id.clone());
        true
    }

    /// Splits `target` (a pane) with a new terminal pane and focuses it.
    pub fn split(&mut self, target: &str, axis: Axis, new_pane: &str, address: &str) -> bool {
        self.split_with(target, axis, pane(new_pane, address))
    }

    pub fn split_terminal_unfocused(&mut self, target: &str, axis: Axis, new_pane: &str, address: &str) -> bool {
        self.insert_split(target, axis, pane(new_pane, address), false)
    }

    /// Splits a pane with any block: a terminal, or a mod (a viewer beside the shell).
    pub fn split_with(&mut self, target: &str, axis: Axis, block: Node) -> bool {
        self.insert_split(target, axis, block, true)
    }

    fn insert_split(&mut self, target: &str, axis: Axis, block: Node, focus: bool) -> bool {
        let machine = self.space_of(target).and_then(|s| s.machine.clone());
        let container = self.fresh_id_on("s", machine.as_deref());
        let new_pane = block.id.clone();
        let Some(c) = self.tab_of_mut(target) else { return false };
        if !c.root.split(target, axis, block, container) {
            return false;
        }
        if focus {
            c.zoomed = None;
            c.focus(&new_pane);
        }
        true
    }

    /// Rearranges existing panes in one tab without changing their terminal addresses.
    /// No edge swaps their places; an edge places the source beside the target.
    pub fn move_pane(&mut self, source: &str, target: &str, edge: Option<crate::layout::Edge>) -> bool {
        if source == target {
            return false;
        }
        let Some(tab) = self.tab_of(source) else { return false };
        if !tab.root.find(source).is_some_and(Node::is_pane) || !tab.root.find(target).is_some_and(Node::is_pane) {
            return false;
        }
        let mut root = tab.root.clone();
        if let Some(edge) = edge {
            use crate::layout::Edge;
            let mut pane = root.remove(source).unwrap();
            pane.size = None;
            let axis = if matches!(edge, Edge::Left | Edge::Right) { Axis::Row } else { Axis::Column };
            let machine = self.space_of(source).and_then(|s| s.machine.clone());
            let container = self.fresh_id_on("s", machine.as_deref());
            if !root.split(target, axis, pane, container) {
                return false;
            }
            if matches!(edge, Edge::Left | Edge::Top) {
                root.swap(source, target);
            }
        } else if !root.swap(source, target) {
            return false;
        }
        let tab = self.tab_of_mut(source).unwrap();
        tab.root = root;
        tab.focus(source);
        true
    }

    pub fn swap_panes(&mut self, pane: &str, target: &str) -> Result<(), String> {
        let is_pane = |m: &Model, id: &str| m.tab_of(id).and_then(|c| c.root.find(id)).is_some_and(Node::is_pane);
        if !is_pane(self, pane) {
            return Err(format!("no pane {pane:?}"));
        }
        if !is_pane(self, target) {
            return Err(format!("no target pane {target:?}"));
        }
        if pane == target {
            return Err("pane.swap target is the pane itself".into());
        }
        let Some(c) = self.tab_of_mut(pane) else { return Err(format!("no pane {pane:?}")) };
        if c.root.find(target).is_none() {
            return Err(format!("pane.swap target {target:?} is in another tab"));
        }
        c.root.swap(pane, target);
        Ok(())
    }

    /// Removes a pane. Returns what else closed: the tab, and the space if it was its last.
    pub fn remove_pane(&mut self, pane_id: &str) -> (bool, bool) {
        let Some(c) = self.tab_of_mut(pane_id) else { return (false, false) };
        c.root.remove(pane_id);
        // One pane left is all there is to show: the zoom ends with the split.
        if c.zoomed.as_deref() == Some(pane_id) || c.root.panes().len() < 2 {
            c.zoomed = None;
        }
        if !c.root.panes().is_empty() {
            c.before.retain(|p| p != pane_id);
            if c.focused.as_deref() == Some(pane_id) {
                // Back to the pane focused before it that's still here, else the first.
                let here: Vec<String> = c.root.panes().iter().map(|n| n.id.clone()).collect();
                c.before.retain(|p| here.contains(p));
                c.focused = c.before.pop().or_else(|| here.first().cloned());
            }
            return (false, false);
        }
        let id = c.id.clone();
        let (_, space_closed) = self.remove_tab(&id);
        (true, space_closed)
    }

    /// Removes a tab. Returns its terminal addresses and whether its space closed.
    /// Emptying a container falls back to the next non-empty one in the space;
    /// emptying the space removes it.
    pub fn remove_tab(&mut self, ctx: &str) -> (Vec<String>, bool) {
        let Some(pi) = self.spaces.iter().position(|p| p.container_of(ctx).is_some()) else { return (vec![], false) };
        let container = self.spaces[pi].container_of(ctx).unwrap();
        let was_active = self.spaces[pi].container_active(container) == Some(ctx);
        let was_shown = match container {
            None => self.spaces[pi].active_tab_group.is_none(),
            Some(i) => self.spaces[pi].active_tab_group.as_deref() == Some(self.spaces[pi].groups[i].id.as_str()),
        };
        let (removed, ci) = {
            let tabs = self.spaces[pi].container_tabs_mut(container);
            let ci = tabs.iter().position(|c| c.id == ctx).unwrap();
            (tabs.remove(ci), ci)
        };
        let p = &mut self.spaces[pi];
        if was_active && !p.container_tabs(container).is_empty() {
            // The tab that slides into the slot, or the last one.
            let tabs = p.container_tabs(container);
            p.set_container_active(container, tabs.get(ci).or_else(|| tabs.last()).map(|c| c.id.clone()));
        }
        if !p.has_tabs() {
            let id = p.id.clone();
            self.remove_space(&id);
            return (addresses(&removed.root), true);
        }
        if p.container_tabs(container).is_empty() {
            if was_active {
                p.set_container_active(container, None);
            }
            if was_shown {
                p.fallback_to_next_container(match container { None => 0, Some(i) => i + 1 });
            }
        }
        (addresses(&removed.root), false)
    }

    /// Removes a space (remembered in `recent`). Returns its terminal addresses.
    pub fn remove_space(&mut self, id: &str) -> Vec<String> {
        let Some(pi) = self.spaces.iter().position(|p| p.id == id) else { return vec![] };
        let was_active = self.active_index() == Some(pi);
        let p = self.spaces.remove(pi);
        self.recent.retain(|r| r.name != p.name);
        self.recent.insert(0, Recent { name: p.name.clone(), folder: p.folder.clone() });
        self.recent.truncate(20);
        if was_active {
            self.active = self.spaces.get(pi).or(self.spaces.last()).map(|p| p.id.clone());
        }
        p.all_tabs().flat_map(|c| addresses(&c.root)).collect()
    }

    /// The focused pane of the selected space's selected tab.
    pub fn focused_pane(&self) -> Option<String> {
        self.active_tab()?.focused_pane()
    }

    /// Selects a tab and its space, and the container holding it. Shown again,
    /// a settled tab is back.
    pub fn select_tab(&mut self, ctx: &str) -> bool {
        let Some(p) = self.spaces.iter_mut().find(|p| p.tab(ctx).is_some()) else { return false };
        p.select(ctx);
        self.active = Some(p.id.clone());
        self.unsettle(ctx);
        true
    }

    /// Selects a tab-group and its space; its active tab falls back to its first.
    pub fn select_group(&mut self, id: &str) -> bool {
        let Some(pi) = self.spaces.iter().position(|p| p.group(id).is_some()) else { return false };
        let p = &mut self.spaces[pi];
        let gi = p.groups.iter().position(|g| g.id == id).unwrap();
        p.active_tab_group = Some(id.to_owned());
        p.fix_container_active(Some(gi));
        self.active = Some(p.id.clone());
        true
    }

    /// Selects a space's top-level tabs, keeping its active tab (falling back
    /// to the first when unset or gone).
    pub fn select_workspace(&mut self, id: &str) -> bool {
        let Some(p) = self.space_mut(id) else { return false };
        p.active_tab_group = None;
        p.fix_container_active(None);
        self.active = Some(p.id.clone());
        true
    }

    /// Creates an empty tab-group in a space, minting its globally unique id
    /// from the space's machine. Returns the id.
    pub fn new_tab_group(&mut self, space: &str, name: &str) -> Option<TabGroupId> {
        let machine = self.space(space)?.machine.clone();
        let id = self.fresh_id_on("tg", machine.as_deref());
        self.add_tab_group(space, &id, name).then_some(id)
    }

    /// Adds an empty tab-group with a given id to a space.
    pub fn add_tab_group(&mut self, space: &str, id: &str, name: &str) -> bool {
        let Some(p) = self.space_mut(space) else { return false };
        if p.group(id).is_some() {
            return false;
        }
        p.groups.push(TabGroup { id: id.to_owned(), name: name.to_owned(), tabs: Vec::new(), active: None, rest: Default::default() });
        true
    }

    /// A tab-group by id, across all spaces: group ids are globally unique.
    pub fn tab_group(&self, id: &str) -> Option<&TabGroup> {
        self.spaces.iter().flat_map(|p| p.groups.iter()).find(|g| g.id == id)
    }

    pub fn tab_group_mut(&mut self, id: &str) -> Option<&mut TabGroup> {
        self.spaces.iter_mut().find_map(|p| p.group_mut(id))
    }

    pub fn rename_tab_group(&mut self, id: &str, name: &str) -> bool {
        match self.tab_group_mut(id) {
            Some(g) => {
                g.name = name.trim().to_owned();
                true
            }
            None => false,
        }
    }

    /// Moves a tab-group within its space (1 = first). Groups only, never tabs.
    pub fn move_tab_group(&mut self, id: &str, index: usize) -> bool {
        let Some(p) = self.spaces.iter_mut().find(|p| p.group(id).is_some()) else { return false };
        let from = p.groups.iter().position(|g| g.id == id).unwrap();
        let group = p.groups.remove(from);
        let to = index.saturating_sub(1).min(p.groups.len());
        p.groups.insert(to, group);
        true
    }

    /// Removes a tab-group. Returns its tabs' terminal addresses and whether
    /// its space closed; a selected group falls back to the next container.
    pub fn remove_tab_group(&mut self, id: &str) -> (Vec<String>, bool) {
        let Some(pi) = self.spaces.iter().position(|p| p.group(id).is_some()) else { return (vec![], false) };
        let gi = self.spaces[pi].groups.iter().position(|g| g.id == id).unwrap();
        let was_shown = self.spaces[pi].active_tab_group.as_deref() == Some(id);
        let removed = self.spaces[pi].groups.remove(gi);
        let addrs: Vec<String> = removed.tabs.iter().flat_map(|c| addresses(&c.root)).collect();
        if !self.spaces[pi].has_tabs() {
            let space = self.spaces[pi].id.clone();
            self.remove_space(&space);
            return (addrs, true);
        }
        if was_shown {
            let p = &mut self.spaces[pi];
            // The deleted group must not stay selected; probe from the
            // container that shifted into its slot (wrapping to top-level
            // when it was the last group).
            p.active_tab_group = None;
            if p.groups.is_empty() {
                p.fix_container_active(None);
            } else {
                p.fallback_to_next_container(gi + 1);
            }
        }
        (addrs, false)
    }

    /// Puts a tab away. The shown one hands over to the next unsettled
    /// tab of its space, if there is one.
    pub fn settle(&mut self, ctx: &str, now: u64) -> bool {
        let Some(c) = self.tab_mut(ctx) else { return false };
        c.settled = Some(now);
        let Some(p) = self.spaces.iter_mut().find(|p| p.tab(ctx).is_some()) else { return true };
        if p.active_tab().is_some_and(|c| c.id == ctx) {
            // The shown container hands over to its next unsettled tab.
            let container = p.active_tab_group.as_deref().and_then(|id| p.groups.iter().position(|g| g.id == id));
            let next = {
                let tabs = p.container_tabs(container);
                let i = tabs.iter().position(|c| c.id == ctx).unwrap_or(0);
                let n = tabs.len();
                (1..n).map(|k| &tabs[(i + k) % n]).find(|c| c.settled.is_none()).map(|c| c.id.clone())
            };
            if let Some(next) = next {
                p.set_container_active(container, Some(next));
            }
        }
        true
    }

    pub fn unsettle(&mut self, ctx: &str) -> bool {
        self.tab_mut(ctx).is_some_and(|c| c.settled.take().is_some())
    }

    /// Zooms a pane, or unzooms it when it's the zoomed one. A tab with one
    /// pane doesn't zoom. Zooming focuses the pane: a zoomed tab never hides
    /// the pane that has the keyboard. Returns whether the pane is now zoomed.
    pub fn toggle_zoom(&mut self, pane_id: &str) -> bool {
        let Some(c) = self.tab_of_mut(pane_id) else { return false };
        if c.root.panes().len() < 2 {
            return false;
        }
        if c.zoomed.as_deref() == Some(pane_id) {
            c.zoomed = None;
            return false;
        }
        c.zoomed = Some(pane_id.to_owned());
        c.focus(pane_id);
        true
    }

    /// Focuses a pane anywhere: selects its space and tab.
    pub fn focus_pane(&mut self, pane_id: &str) -> bool {
        let Some(c) = self.tab_of_mut(pane_id) else { return false };
        c.focus(pane_id);
        let ctx = c.id.clone();
        self.select_tab(&ctx)
    }

    /// The address shown in a pane block.
    pub fn address_of(&self, pane_id: &str) -> Option<String> {
        self.tabs().find_map(|c| c.root.find(pane_id)).and_then(|n| n.terminal()).map(str::to_owned)
    }

    pub fn pane_of(&self, address: &str) -> Option<String> {
        self.tabs().flat_map(|c| c.root.terminals()).find(|n| n.terminal() == Some(address)).map(|n| n.id.clone())
    }

    /// Every terminal in every tab, in space → tab → pane order.
    pub fn all_addresses(&self) -> Vec<String> {
        self.tabs().flat_map(|c| addresses(&c.root)).collect()
    }

    /// Applies a status word from core (Herdr's seen rules).
    pub fn set_word(&mut self, address: &str, word: Option<String>, app: Option<String>, looking: bool) -> bool {
        let a = self.agents.entry(address.to_owned()).or_insert_with(|| Agent { seen: true, ..Default::default() });
        a.app = app.or(a.app.take());
        if a.word == word {
            return false;
        }
        let was_busy = matches!(a.word.as_deref(), Some("working" | "blocked"));
        match word.as_deref() {
            Some("working" | "blocked") => a.seen = true,
            // A finish you didn't watch is "done" until you look at it.
            Some(_) if was_busy => a.seen = looking,
            _ => {}
        }
        a.word = word;
        self.seq += 1;
        a.seq = self.seq;
        a.since = now_ms();
        true
    }

    /// Herdr's attention rule for a change of 7501 word: needing you always
    /// alerts; finishing alerts only if the person wasn't looking.
    pub fn alert(prev: Option<&str>, new: Option<&str>, looking: bool) -> Option<Alert> {
        let blocked = |w: Option<&str>| matches!(w, Some("blocked" | "error"));
        let busy = |w: Option<&str>| matches!(w, Some("working" | "blocked" | "error"));
        if blocked(new) && !blocked(prev) {
            Some(Alert::Blocked)
        } else if busy(prev) && new.is_some() && !busy(new) && !looking {
            Some(Alert::Done)
        } else {
            None
        }
    }

    /// `alert` for one terminal: only ours ring. A sub-agent reports to its
    /// parent; a terminal in none of the spaces (another machine's, another
    /// app's) isn't the person's business here.
    pub fn alert_for(&self, addr: &str, sub_agent: bool, prev: Option<&str>, new: Option<&str>, looking: bool) -> Option<Alert> {
        if sub_agent || self.pane_of(addr).is_none() {
            return None;
        }
        Self::alert(prev, new, looking)
    }

    /// Marks what the person is looking at as seen.
    pub fn mark_seen(&mut self, addresses: &[String]) -> bool {
        let mut changed = false;
        for addr in addresses {
            if let Some(a) = self.agents.get_mut(addr)
                && !a.seen
            {
                a.seen = true;
                changed = true;
            }
        }
        changed
    }

    /// Core's turn and the shared seen turn for an agent; true when either changed.
    pub fn set_turn(&mut self, address: &str, turn: u64, seen_turn: Option<u64>) -> bool {
        let Some(a) = self.agents.get_mut(address) else { return false };
        let changed = (a.turn, a.seen_turn) != (turn, seen_turn);
        (a.turn, a.seen_turn) = (turn, seen_turn);
        changed
    }

    /// What the UI shows: working, blocked, done (finished, unseen), idle, or None (not an agent).
    pub fn status(&self, address: &str) -> Option<&'static str> {
        let a = self.agents.get(address)?;
        Some(match a.word.as_deref()? {
            "working" => "working",
            "blocked" | "error" => "blocked",
            _ if a.seen_turn.map_or(!a.seen, |s| a.turn > s) => "done",
            _ => "idle",
        })
    }

    /// When something in a tab last changed state, ms (None: nothing since the app started).
    pub fn changed_at(&self, c: &Tab) -> Option<u64> {
        addresses(&c.root).iter().filter_map(|a| self.agents.get(a)).map(|a| a.since).filter(|t| *t > 0).max()
    }

    /// Since when an agent in a tab has been working, ms (the earliest, if several).
    pub fn working_since(&self, c: &Tab) -> Option<u64> {
        addresses(&c.root)
            .iter()
            .filter_map(|a| self.agents.get(a))
            .filter(|a| a.word.as_deref() == Some("working") && a.since > 0)
            .map(|a| a.since)
            .min()
    }

    /// The most urgent status among some terminals.
    pub fn rollup<'a>(&self, addresses: impl IntoIterator<Item = &'a String>) -> Option<&'static str> {
        addresses.into_iter().filter_map(|a| self.status(a)).max_by_key(|s| priority(Some(s)))
    }


}

pub fn pane(id: &str, address: &str) -> Node {
    Node::block(id, Content::Terminal { terminal: address.to_owned() })
}

/// A folder as a name: its last part, `~` for the home folder (`/` and `\` both).
pub fn folder_name(path: &str, home: &str) -> String {
    let full = path;
    let path = path.trim_end_matches(['/', '\\']);
    let home = home.trim_end_matches(['/', '\\']);
    let same = if cfg!(windows) { path.eq_ignore_ascii_case(home) } else { path == home };
    if full.is_empty() || same {
        return "~".into();
    }
    if path.is_empty() {
        return full[..1].to_owned();
    }
    path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(path).to_owned()
}

/// Terminal addresses in a subtree, in tree order.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn addresses(node: &Node) -> Vec<String> {
    node.terminals().iter().filter_map(|n| n.terminal().map(str::to_owned)).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderInfo {
    /// The checkout's top folder (a worktree's own), else the folder itself.
    pub top: String,
    pub branch: Option<String>,
}

/// A space as mods see it. `name` is what to call it; `named`: someone gave it
/// (else it's Herdr's automatic name, which a mod may show its own way).
pub fn space_json(m: &Model, p: &Space, index: usize, branch: Option<&str>, home: &str) -> Value {
    let active = p.active_tab().map(|c| c.id.clone());
    // The shown container: its tabs render as the space's `tabs`; a group's tabs
    // ride along under `groups` with the container they belong to.
    let shown = p.active_tab_group.as_deref().and_then(|id| p.group(id));
    let tab_json = |group: Option<&str>, i: usize, c: &Tab, active: Option<&str>| {
        json!({
            "id": c.id,
            "index": i + 1,
            "name": Model::tab_name(p, c),
            "named": !c.name.is_empty(),
            "active": active == Some(c.id.as_str()),
            "group": group,
            "status": m.rollup(&addresses(&c.root)),
            "panes": c.root.panes().len(),
            "zoomed": c.zoomed.is_some(),
            "settled": c.settled.is_some(),
            "settled_at": c.settled,
            "changed_at": m.changed_at(c),
            "working_since": m.working_since(c),
        })
    };
    let tabs: Vec<Value> = p
        .shown_tabs()
        .iter()
        .enumerate()
        .map(|(i, c)| tab_json(shown.map(|g| g.id.as_str()), i, c, active.as_deref()))
        .collect();
    let groups: Vec<Value> = p
        .groups
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            // Only the shown group's tabs are shown; its active tab is shown with it.
            let g_shown = shown.is_some_and(|s| s.id == g.id);
            let g_active = g_shown.then(|| g.active_tab().map(|c| c.id.clone())).flatten();
            json!({
                "id": g.id,
                "index": gi + 1,
                "name": Model::group_name(p, g),
                "named": !g.name.is_empty(),
                "active": g_shown,
                "tabs": g.tabs.iter().enumerate().map(|(i, c)| tab_json(Some(g.id.as_str()), i, c, g_active.as_deref())).collect::<Vec<_>>(),
            })
        })
        .collect();
    let all: Vec<String> = p.all_tabs().flat_map(|c| addresses(&c.root)).collect();
    json!({
        "id": p.id,
        "index": index + 1,
        "name": m.space_name(p, home),
        "named": !p.name.is_empty(),
        "folder": p.folder,
        "machine": p.machine,
        "branch": branch,
        "active": m.active.as_deref() == Some(&p.id),
        "status": m.rollup(&all),
        "selection": match shown {
            Some(g) => json!({ "group": g.id }),
            None => json!("top"),
        },
        "tabs": tabs,
        "groups": groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_name_as_in_herdr_on_every_system() {
        assert_eq!(folder_name("/home/can", "/home/can"), "~");
        assert_eq!(folder_name("/home/can/", "/home/can"), "~");
        assert_eq!(folder_name("/Users/can/Projects/herdr", "/Users/can"), "herdr");
        assert_eq!(folder_name("/", "/home/can"), "/");
        assert_eq!(folder_name("", "/home/can"), "~");
        assert_eq!(folder_name(r"C:\Users\can\src\api", r"C:\Users\can"), "api");
        assert_eq!(folder_name(r"\\?\C:\Users\can\src\api\", r"C:\Users\can"), "api");
        assert_eq!(folder_name("C:/Users/can/src/web", r"C:\Users\can"), "web");
    }

    #[test]
    fn unnamed_spaces_follow_their_first_terminal_and_tabs_count() {
        let mut m = Model::default();
        m.add_space("p1", "", "/home/me", Tab::new("c1", "", "x1", "t1"));
        m.add_tab("p1", Tab::new("c2", "review", "x2", "t2"));
        m.add_tab("p1", Tab::new("c3", "", "x3", "t3"));
        let p = m.space("p1").unwrap().clone();
        assert_eq!(m.space_name(&p, "/home/me"), "~");
        m.pane_folders.insert("x1".into(), "/src/notes".into());
        assert_eq!(m.space_name(&p, "/home/me"), "notes");
        m.folder_info.insert("t1".into(), FolderInfo { top: "/src/herdr".into(), branch: Some("main".into()) });
        assert_eq!(m.space_name(&p, "/home/me"), "herdr");
        let names: Vec<String> = p.tabs.iter().map(|c| Model::tab_name(&p, c)).collect();
        assert_eq!(names.iter().map(String::as_str).collect::<Vec<_>>(), ["1", "review", "3"]);
        m.space_mut("p1").unwrap().name = "api".into();
        assert_eq!(m.space_name(m.space("p1").unwrap(), "/home/me"), "api");
    }

    #[test]
    fn alerts_follow_herdr() {
        let alert = Model::alert;
        assert_eq!(alert(Some("working"), Some("blocked"), true), Some(Alert::Blocked));
        assert_eq!(alert(Some("blocked"), Some("error"), false), None);
        assert_eq!(alert(Some("working"), Some("idle"), false), Some(Alert::Done));
        assert_eq!(alert(Some("blocked"), Some("done"), false), Some(Alert::Done));
        assert_eq!(alert(Some("working"), Some("idle"), true), None);
        assert_eq!(alert(None, Some("idle"), false), None);
        assert_eq!(alert(Some("working"), None, false), None);
    }

    #[test]
    fn only_our_own_agents_alert() {
        let m = model_with_one();
        // In a space: it rings.
        assert_eq!(m.alert_for("t1", false, Some("working"), Some("done"), false), Some(Alert::Done));
        // Another machine's, or another app's, in none of the spaces: quiet.
        assert_eq!(m.alert_for("vps/t7", false, Some("working"), Some("done"), false), None);
        assert_eq!(m.alert_for("t9", false, Some("working"), Some("blocked"), false), None);
        // A sub-agent reports to its parent, not to the person.
        assert_eq!(m.alert_for("t1", true, Some("working"), Some("blocked"), false), None);
    }

    #[test]
    fn tab_move_refuses_panes_and_containers_and_leaves_the_tabs_alone() {
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        m.split("x1", crate::layout::Axis::Column, "x2", "t2");
        m.add_tab("s1", Tab::new("c2", "", "x3", "t3"));
        // The column split wraps x1 and x2 in a container of their own, inside the tab's root.
        let inner = &m.tab("c1").unwrap().root.children()[0];
        assert!(!inner.is_pane() && inner.id != "c1");
        let container = inner.id.clone();
        let tabs = |m: &Model| m.space("s1").unwrap().tabs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        for id in ["x1", "x3", container.as_str(), "s1", "nope"] {
            assert!(!m.move_tab(id, 2), "{id}");
            assert_eq!(tabs(&m), ["c1", "c2"], "{id}");
        }
        assert!(m.move_tab("c2", 1));
        assert_eq!(tabs(&m), ["c2", "c1"]);
        assert!(m.move_tab("c2", 9));
        assert_eq!(tabs(&m), ["c1", "c2"]);
    }

    #[test]
    fn shift_tab_steps_over_the_shown_tabs_and_wraps() {
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        for (c, x) in [("c2", "x2"), ("c3", "x3"), ("c4", "x4")] {
            m.add_tab("s1", Tab::new(c, "", x, "t"));
        }
        let tabs = |m: &Model| m.space("s1").unwrap().tabs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        assert!(m.shift_tab("c2", 1));
        assert_eq!(tabs(&m), ["c1", "c3", "c2", "c4"]);
        assert!(m.shift_tab("c2", -1));
        assert_eq!(tabs(&m), ["c1", "c2", "c3", "c4"]);
        // Past either end: to the other end.
        assert!(m.shift_tab("c4", 1));
        assert_eq!(tabs(&m), ["c4", "c1", "c2", "c3"]);
        assert!(m.shift_tab("c4", -1));
        assert_eq!(tabs(&m), ["c1", "c2", "c3", "c4"]);
        // A settled tab isn't shown, so a step goes past it.
        m.space_mut("s1").unwrap().tabs[2].settled = Some(1);
        assert!(m.shift_tab("c2", 1));
        assert_eq!(tabs(&m), ["c1", "c3", "c4", "c2"]);
        assert!(m.shift_tab("c2", 0));
        assert_eq!(tabs(&m), ["c1", "c3", "c4", "c2"]);
        // Past the end with the settled one before it: to the front.
        assert!(m.shift_tab("c2", 1));
        assert_eq!(tabs(&m), ["c2", "c1", "c3", "c4"]);
        // The settled tab itself moves among the shown ones.
        assert!(m.shift_tab("c3", -1));
        assert_eq!(tabs(&m), ["c2", "c3", "c1", "c4"]);
        // More places than tabs wraps round; i64's ends don't overflow.
        assert!(m.shift_tab("c4", 7));
        assert_eq!(tabs(&m), ["c4", "c2", "c3", "c1"]);
        assert!(m.shift_tab("c4", i64::MAX));
        assert!(m.shift_tab("c4", i64::MIN));
        assert!(!m.shift_tab("x1", 1));
        assert!(!m.shift_tab("nope", 1));
    }

    fn model_with_one() -> Model {
        let mut m = Model::default();
        m.add_space("p1", "api", "/src/api", Tab::new("c1", "fix login", "x1", "t1"));
        m
    }

    #[test]
    fn unshown_spaces_and_unselected_tabs_keep_what_is_shown() {
        let mut m = Model::default();
        m.add_space_unshown("p1", "", "/a", Tab::new("c1", "", "x1", "t1"));
        assert_eq!(m.active.as_deref(), Some("p1"), "with nothing shown, the new space is");
        m.add_space_unshown("p2", "", "/b", Tab::new("c2", "", "x2", "t2"));
        assert_eq!(m.active.as_deref(), Some("p1"));
        assert_eq!(m.space("p2").unwrap().active.as_deref(), Some("c2"), "shown later, it opens on its tab");
        assert!(m.add_tab_unselected("p1", Tab::new("c3", "", "x3", "t3")));
        assert!(m.add_tab_unselected("p2", Tab::new("c4", "", "x4", "t4")));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));
        assert_eq!(m.space("p2").unwrap().active.as_deref(), Some("c2"));
        assert!(m.add_tab_unselected("p1", Tab::new("c5", "", "x5", "t5")));
        let order: Vec<&str> = m.space("p1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(order, ["c1", "c3", "c5"], "at the end, in the order they came");
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));

        let mut stale = Model { active: Some("gone".into()), ..Model::default() };
        stale.add_space_unshown("p9", "", "/c", Tab::new("c9", "", "x9", "t9"));
        assert_eq!(stale.active.as_deref(), Some("p9"), "a stale id shows nothing, so the new space is shown");
    }

    #[test]
    fn settling_the_shown_tab_hands_over_and_showing_it_brings_it_back() {
        let mut m = model_with_one();
        m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
        m.select_tab("c1");
        assert!(m.settle("c1", 5));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        assert_eq!(m.tab("c1").unwrap().settled, Some(5));
        // The last unsettled one stays shown, settled.
        assert!(m.settle("c2", 6));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        m.select_tab("c1");
        assert_eq!(m.tab("c1").unwrap().settled, None);
    }

    #[test]
    fn closing_the_last_pane_closes_tab_then_space_and_remembers_it() {
        let mut m = model_with_one();
        m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
        m.add_space("p2", "web", "/src/web", Tab::new("c3", "deploy", "x3", "t3"));
        assert_eq!(m.active.as_deref(), Some("p2"));
        assert_eq!(m.remove_pane("x3"), (true, true));
        assert_eq!(m.active.as_deref(), Some("p1"));
        assert_eq!(m.recent, [Recent { name: "web".into(), folder: "/src/web".into() }]);
        // A tab closes with its last pane; the space stays while it has another.
        assert_eq!(m.remove_pane("x2"), (true, false));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c1"));
        // Opening it again takes it off the recent list.
        m.add_space("p4", "web", "/src/web", Tab::new("c4", "x", "x4", "t4"));
        assert!(m.recent.is_empty());
    }

    #[test]
    fn a_mod_is_a_pane_beside_terminals() {
        let mut m = model_with_one();
        let viewer = Node::block("x2", Content::Mod { name: "markdown".into(), props: json!({ "file": "README.md" }) });
        assert!(m.split_with("x1", Axis::Row, viewer));
        let c = m.tab("c1").unwrap();
        assert_eq!(c.root.panes().len(), 2);
        assert_eq!(c.focused.as_deref(), Some("x2"));
        // It has no terminal: nothing to restart or kill, and the tab survives
        // its terminal pane closing.
        assert_eq!(m.address_of("x2"), None);
        assert_eq!(m.remove_pane("x1"), (false, false));
        assert_eq!(m.tab("c1").unwrap().root.panes().len(), 1);
    }

    #[test]
    fn pane_moves_preserve_terminals_and_focus_for_swap_and_every_edge() {
        use crate::layout::Edge;
        for edge in [None, Some(Edge::Left), Some(Edge::Right), Some(Edge::Top), Some(Edge::Bottom)] {
            let mut m = model_with_one();
            m.split("x1", Axis::Row, "x2", "t2");
            m.split("x2", Axis::Column, "x3", "t3");
            assert!(m.move_pane("x1", "x3", edge));
            assert_eq!(m.focused_pane().as_deref(), Some("x1"));
            for (pane, address) in [("x1", "t1"), ("x2", "t2"), ("x3", "t3")] {
                assert_eq!(m.address_of(pane).as_deref(), Some(address));
            }
            let root = &m.active_tab().unwrap().root;
            assert_eq!(root.panes().len(), 3);
            if let Some(edge) = edge {
                let parent = root.parent_of("x1").unwrap();
                let expected_axis = if matches!(edge, Edge::Left | Edge::Right) { Axis::Row } else { Axis::Column };
                assert_eq!(parent.axis(), Some(expected_axis));
                let ids: Vec<_> = parent.children().iter().map(|n| n.id.as_str()).collect();
                let source = ids.iter().position(|id| *id == "x1").unwrap();
                let target = ids.iter().position(|id| *id == "x3").unwrap();
                assert_eq!(source < target, matches!(edge, Edge::Left | Edge::Top));
                assert_eq!(source.abs_diff(target), 1);
            }
        }
    }

    #[test]
    fn cross_axis_pane_moves_split_equally_not_with_the_old_slot_size() {
        use crate::layout::{Edge, Size};
        for old_size in [Some(Size::Weight { weight: 0.5 }), Some(Size::Px { px: 200. })] {
            let mut m = model_with_one();
            m.split("x1", Axis::Row, "x2", "t2");
            m.tab_of_mut("x2").unwrap().root.find_mut("x2").unwrap().size = old_size;
            assert!(m.move_pane("x2", "x1", Some(Edge::Bottom)));
            let parent = m.active_tab().unwrap().root.parent_of("x2").unwrap();
            assert_eq!(parent.children()[0].size, None);
            assert_eq!(parent.children()[1].size, None);
        }
    }

    #[test]
    fn invalid_pane_moves_leave_the_model_alone() {
        let mut m = model_with_one();
        m.add_tab("p1", Tab::new("c2", "docs", "x2", "t2"));
        let before = format!("{:?}", m.spaces);
        for (source, target) in [("x1", "x1"), ("x1", "missing"), ("missing", "x1"), ("x1", "x2"), ("c1", "x1")] {
            assert!(!m.move_pane(source, target, None));
            assert_eq!(format!("{:?}", m.spaces), before);
        }
    }

    #[test]
    fn new_tabs_go_after_the_selected_one() {
        let mut m = model_with_one();
        m.add_tab("p1", Tab::new("c2", "b", "x2", "t2"));
        m.select_tab("c1");
        m.add_tab("p1", Tab::new("c3", "c", "x3", "t3"));
        let order: Vec<&str> = m.spaces[0].tabs.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(order, ["c1", "c3", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
    }

    fn three_panes_and_another_tab() -> Model {
        let mut m = model_with_one();
        m.split("x1", Axis::Row, "x2", "t2");
        m.split("x2", Axis::Row, "x3", "t3");
        m.add_tab("p1", Tab::new("c2", "docs", "x4", "t4"));
        m.select_tab("c1");
        m.focus_pane("x1");
        m
    }

    fn pane_order(m: &Model, tab: &str) -> Vec<String> {
        m.tab(tab).unwrap().root.panes().iter().map(|n| n.id.clone()).collect()
    }

    #[test]
    fn swapping_panes_by_id_trades_places_and_keeps_focus_on_the_same_id() {
        let mut m = three_panes_and_another_tab();
        assert_eq!(m.swap_panes("x1", "x3"), Ok(()));
        assert_eq!(pane_order(&m, "c1"), ["x3", "x2", "x1"]);
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        assert_eq!(m.address_of("x1").as_deref(), Some("t1"));
        assert_eq!(m.swap_panes("x2", "x3"), Ok(()));
        assert_eq!(pane_order(&m, "c1"), ["x2", "x3", "x1"]);
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    }

    #[test]
    fn swapping_panes_by_id_refuses_each_bad_pair_without_changes() {
        let mut m = three_panes_and_another_tab();
        let cases = [
            ("nope", "x2", "no pane \"nope\""),
            ("x1", "nope", "no target pane \"nope\""),
            ("x1", "x1", "pane.swap target is the pane itself"),
            ("x1", "x4", "pane.swap target \"x4\" is in another tab"),
        ];
        for (pane, target, error) in cases {
            assert_eq!(m.swap_panes(pane, target), Err(error.to_owned()), "{pane} {target}");
            assert_eq!(pane_order(&m, "c1"), ["x1", "x2", "x3"], "{pane} {target}");
            assert_eq!(pane_order(&m, "c2"), ["x4"], "{pane} {target}");
            assert_eq!(m.focused_pane().as_deref(), Some("x1"), "{pane} {target}");
        }
    }

    #[test]
    fn swapping_refuses_a_container_as_pane_or_target() {
        let mut m = three_panes_and_another_tab();
        let container = m.tab("c1").unwrap().root.id.clone();
        assert_eq!(m.swap_panes(&container, "x1"), Err(format!("no pane {container:?}")));
        assert_eq!(m.swap_panes("x1", &container), Err(format!("no target pane {container:?}")));
        assert_eq!(pane_order(&m, "c1"), ["x1", "x2", "x3"]);
    }

    #[test]
    fn splits_focus_the_new_pane_and_closing_it_moves_focus() {
        let mut m = model_with_one();
        assert!(m.split("x1", Axis::Row, "x9", "t9"));
        assert_eq!(m.focused_pane().as_deref(), Some("x9"));
        assert_eq!(m.remove_pane("x9"), (false, false));
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        // The arrangement keeps the tab's id with one pane left.
        assert_eq!(m.active_tab().unwrap().root.id, "c1");
    }

    #[test]
    fn closing_the_focused_pane_goes_back_to_the_one_before() {
        let mut m = model_with_one();
        m.split("x1", Axis::Row, "x2", "t2");
        m.split("x2", Axis::Row, "x3", "t3");
        // From x2 to x3; closing x3 lands on x2, not on the first pane.
        m.remove_pane("x3");
        assert_eq!(m.focused_pane().as_deref(), Some("x2"));
        // Clicked around: x1, then x2; close x2 and it's x1.
        m.split("x2", Axis::Row, "x4", "t4");
        m.focus_pane("x1");
        m.focus_pane("x4");
        m.remove_pane("x4");
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        // The one before is gone too: the next one back that's still there.
        m.split("x2", Axis::Row, "x5", "t5");
        m.focus_pane("x2");
        m.remove_pane("x5");
        m.remove_pane("x2");
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    }

    #[test]
    fn finishes_you_did_not_watch_are_done_until_seen() {
        let mut m = model_with_one();
        m.set_word("t1", Some("working".into()), Some("claude".into()), false);
        assert_eq!(m.status("t1"), Some("working"));
        m.set_word("t1", Some("idle".into()), None, false);
        assert_eq!(m.status("t1"), Some("done"));
        assert_eq!(m.rollup(&m.all_addresses()), Some("done"));
        m.mark_seen(&["t1".into()]);
        assert_eq!(m.status("t1"), Some("idle"));
        // Watching it finish: straight to idle.
        m.set_word("t1", Some("working".into()), None, true);
        m.set_word("t1", Some("done".into()), None, true);
        assert_eq!(m.status("t1"), Some("idle"));
        m.set_word("t1", Some("blocked".into()), None, true);
        assert_eq!(m.rollup(&m.all_addresses()), Some("blocked"));
    }

    #[test]
    fn a_shared_seen_turn_decides_over_this_screen() {
        let mut m = model_with_one();
        m.set_word("t1", Some("working".into()), None, true);
        m.set_word("t1", Some("idle".into()), None, true);
        assert_eq!(m.status("t1"), Some("idle"));
        // Another client hasn't seen turn 3 (marked unread): done, though we watched.
        assert!(m.set_turn("t1", 3, Some(2)));
        assert_eq!(m.status("t1"), Some("done"));
        assert!(!m.set_turn("t1", 3, Some(2)));
        // Seen elsewhere: idle, though we didn't watch.
        m.set_word("t1", Some("working".into()), None, false);
        m.set_word("t1", Some("idle".into()), None, false);
        m.set_turn("t1", 4, Some(4));
        assert_eq!(m.status("t1"), Some("idle"));
        // Needing you or working beats seen.
        m.set_word("t1", Some("blocked".into()), None, false);
        assert_eq!(m.status("t1"), Some("blocked"));
        // No label: this screen's own rule.
        m.set_word("t1", Some("idle".into()), None, false);
        m.set_turn("t1", 5, None);
        assert_eq!(m.status("t1"), Some("done"));
    }

    #[test]
    fn focusing_another_pane_in_a_zoomed_tab_moves_the_zoom() {
        let mut m = model_with_one();
        assert!(m.split("x1", Axis::Row, "x2", "t2"));
        m.tab_mut("c1").unwrap().zoomed = Some("x2".into());
        assert!(m.focus_pane("x1"));
        assert_eq!(m.tab("c1").unwrap().zoomed.as_deref(), Some("x1"));
        // A tab nobody zoomed stays unzoomed when focus moves.
        m.tab_mut("c1").unwrap().zoomed = None;
        assert!(m.focus_pane("x2"));
        assert_eq!(m.tab("c1").unwrap().zoomed, None);
    }

    #[test]
    fn zooming_a_pane_focuses_it() {
        let mut m = model_with_one();
        // A tab with one pane doesn't zoom.
        assert!(!m.toggle_zoom("x1"));
        assert!(m.split("x1", Axis::Row, "x2", "t2"));
        assert!(m.focus_pane("x2"));
        // Zooming the other pane (its header's button) shows it and gives it the keyboard.
        assert!(m.toggle_zoom("x1"));
        assert_eq!(m.tab("c1").unwrap().zoomed.as_deref(), Some("x1"));
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        assert_eq!(m.tab("c1").unwrap().before, ["x2"]);
        // Unzooming leaves focus where it is.
        assert!(!m.toggle_zoom("x1"));
        assert_eq!(m.tab("c1").unwrap().zoomed, None);
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
    }

    #[test]
    fn a_tab_left_with_one_pane_is_not_zoomed() {
        let mut m = model_with_one();
        m.split("x1", Axis::Row, "x2", "t2");
        m.split("x2", Axis::Row, "x3", "t3");
        // A hidden pane closes (its program exits): two are left, x1 stays zoomed.
        assert!(m.toggle_zoom("x1"));
        m.remove_pane("x3");
        assert_eq!(m.tab("c1").unwrap().zoomed.as_deref(), Some("x1"));
        // The last hidden pane closes: x1 is the tab's only pane, with nothing to unzoom to.
        m.remove_pane("x2");
        assert_eq!(m.tab("c1").unwrap().zoomed, None);
    }

    /// One space: top-level tabs c1, c2 (active) and group g1 with tabs
    /// c3, c4 (active, group selected).
    fn grouped_model() -> Model {
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        m.add_tab("s1", Tab::new("c2", "", "x2", "t2"));
        assert!(m.add_tab_group("s1", "g1", "backend"));
        assert!(m.add_tab_in("s1", Tab::new("c3", "", "x3", "t3"), Some("g1")));
        assert!(m.add_tab_in("s1", Tab::new("c4", "", "x4", "t4"), Some("g1")));
        m
    }

    fn shown_ids(m: &Model, space: &str) -> Vec<String> {
        m.space(space).unwrap().shown_tabs().iter().map(|c| c.id.clone()).collect()
    }

    #[test]
    fn tab_groups_hold_their_own_tabs_and_each_container_remembers_its_active() {
        let mut m = grouped_model();
        let p = m.space("s1").unwrap();
        assert_eq!(p.tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c1", "c2"]);
        assert_eq!(p.active.as_deref(), Some("c2"), "Space.active stays the top-level tab");
        assert_eq!(p.active_tab_group.as_deref(), Some("g1"));
        assert_eq!(shown_ids(&m, "s1"), ["c3", "c4"]);
        assert_eq!(p.group("g1").unwrap().active.as_deref(), Some("c4"));
        // Back to the workspace: its own active tab returns.
        assert!(m.select_workspace("s1"));
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        // And back to the group: its active tab returns too.
        assert!(m.select_group("g1"));
        assert_eq!(m.active.as_deref(), Some("s1"));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
    }

    #[test]
    fn selecting_a_tab_selects_the_container_that_holds_it() {
        let mut m = grouped_model();
        m.select_workspace("s1");
        assert!(m.select_tab("c3"));
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
        assert_eq!(m.space("s1").unwrap().group("g1").unwrap().active.as_deref(), Some("c3"));
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c2"), "top-level active is untouched");
        assert!(m.select_tab("c1"));
        assert_eq!(m.space("s1").unwrap().active_tab_group, None);
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c1"));
        assert!(m.focus_pane("x4"));
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
    }

    #[test]
    fn select_group_falls_back_to_the_first_tab_when_its_active_is_missing() {
        let mut m = grouped_model();
        m.tab_group_mut("g1").unwrap().active = None;
        assert!(m.select_group("g1"));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
        m.tab_group_mut("g1").unwrap().active = Some("gone".into());
        assert!(m.select_group("g1"));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
        assert!(!m.select_group("nope"));
        m.select_workspace("s1");
        m.space_mut("s1").unwrap().active = Some("gone".into());
        assert!(m.select_workspace("s1"));
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c1"));
    }

    #[test]
    fn tab_new_defaults_to_the_selected_container_and_group_forces_one() {
        let mut m = grouped_model();
        // Selected container is g1: a plain add lands there.
        assert!(m.add_tab("s1", Tab::new("c5", "", "x5", "t5")));
        assert_eq!(shown_ids(&m, "s1"), ["c3", "c4", "c5"]);
        assert_eq!(m.space("s1").unwrap().tabs.len(), 2);
        // "" forces top-level and shows it.
        assert!(m.add_tab_in("s1", Tab::new("c6", "", "x6", "t6"), Some("")));
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2", "c6"]);
        // An id forces that group; an unknown id adds nothing.
        assert!(m.add_tab_in("s1", Tab::new("c7", "", "x7", "t7"), Some("g1")));
        assert_eq!(shown_ids(&m, "s1"), ["c3", "c4", "c5", "c7"]);
        assert!(!m.add_tab_in("s1", Tab::new("c8", "", "x8", "t8"), Some("nope")));
        assert!(m.tab("c8").is_none());
        // Unselected adds append without switching containers.
        m.select_workspace("s1");
        assert!(m.add_tab_unselected_in("s1", Tab::new("c9", "", "x9", "t9"), Some("g1")));
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2", "c6"]);
        assert_eq!(m.tab_group("g1").unwrap().tabs.last().unwrap().id, "c9");
        assert_eq!(m.tab_group("g1").unwrap().active.as_deref(), Some("c7"));
    }

    #[test]
    fn move_tab_between_containers_keeps_its_id_and_falls_back_the_source_active() {
        let mut m = grouped_model();
        m.select_workspace("s1");
        // c2 is the top-level active: moving it into g1 leaves c1 active there.
        assert!(m.move_tab_to("c2", 1, Some("g1")));
        assert_eq!(m.space("s1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c1"]);
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c1"));
        assert_eq!(m.tab_group("g1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c2", "c3", "c4"]);
        // Back to top-level, at the end; the id never changed.
        assert!(m.move_tab_to("c2", 9, Some("")));
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.tab_group("g1").unwrap().tabs.len(), 2);
        // Within a container, and only there.
        assert!(m.move_tab("c4", 1));
        assert_eq!(m.tab_group("g1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c4", "c3"]);
        assert_eq!(m.space("s1").unwrap().tabs.len(), 2);
        assert!(!m.move_tab_to("c1", 1, Some("c2")));
        assert!(!m.move_tab_to("c1", 1, Some("nope")));
    }

    #[test]
    fn lookups_find_group_tabs_and_shift_stays_in_the_container() {
        let mut m = grouped_model();
        assert_eq!(m.tabs().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c1", "c2", "c3", "c4"]);
        assert_eq!(m.space_of("x4").map(|p| p.id.as_str()), Some("s1"));
        assert_eq!(m.tab_of("x3").map(|c| c.id.as_str()), Some("c3"));
        assert!(m.tab_mut("c3").is_some());
        assert!(m.space_of("g1").is_none(), "a group id is not a tab or pane");
        assert!(m.shift_tab("c3", 1));
        assert_eq!(m.tab_group("g1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c4", "c3"]);
        assert_eq!(m.space("s1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c1", "c2"]);
        assert!(m.shift_tab("c3", 1));
        assert_eq!(m.tab_group("g1").unwrap().tabs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["c3", "c4"]);
    }

    #[test]
    fn tab_names_count_within_their_container() {
        let m = grouped_model();
        let p = m.space("s1").unwrap().clone();
        let name = |id: &str| Model::tab_name(&p, m.tab(id).unwrap());
        assert_eq!(name("c1"), "1");
        assert_eq!(name("c2"), "2");
        assert_eq!(name("c3"), "1", "a group's first tab counts from one");
        assert_eq!(name("c4"), "2");
    }

    #[test]
    fn removing_the_last_tab_of_a_selected_container_falls_back_to_the_next() {
        let mut m = grouped_model();
        // c4 is the group's active: removing c3 keeps c4, removing c4 falls to c3.
        assert_eq!(m.remove_tab("c3"), (vec!["t3".to_owned()], false));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
        // The group empties: the workspace's top-level tabs show again.
        assert_eq!(m.remove_tab("c4"), (vec!["t4".to_owned()], false));
        assert_eq!(m.space("s1").unwrap().active_tab_group, None);
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        // Emptying top-level falls the other way: to the first group.
        let mut m = grouped_model();
        m.select_workspace("s1");
        m.remove_tab("c1");
        assert_eq!(m.remove_tab("c2"), (vec!["t2".to_owned()], false));
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
        // The last tab anywhere closes the space.
        m.remove_tab("c3");
        assert_eq!(m.remove_tab("c4"), (vec!["t4".to_owned()], true));
        assert!(m.space("s1").is_none());
    }

    #[test]
    fn settling_a_group_tab_hands_over_within_the_group() {
        let mut m = grouped_model();
        assert!(m.settle("c4", 7));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
        assert_eq!(m.tab_group("g1").unwrap().active.as_deref(), Some("c3"));
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c2"), "top-level active is untouched");
        m.select_tab("c4");
        assert_eq!(m.tab("c4").unwrap().settled, None);
    }

    /// One space: top-level c1, c2 (active c2) and groups g1 (c3, c4) and
    /// g2 (c5, c6), each group's last tab active. Shown: g2, from the last add.
    fn two_group_model() -> Model {
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        m.add_tab("s1", Tab::new("c2", "", "x2", "t2"));
        assert!(m.add_tab_group("s1", "g1", "first"));
        assert!(m.add_tab_in("s1", Tab::new("c3", "", "x3", "t3"), Some("g1")));
        assert!(m.add_tab_in("s1", Tab::new("c4", "", "x4", "t4"), Some("g1")));
        assert!(m.add_tab_group("s1", "g2", "second"));
        assert!(m.add_tab_in("s1", Tab::new("c5", "", "x5", "t5"), Some("g2")));
        assert!(m.add_tab_in("s1", Tab::new("c6", "", "x6", "t6"), Some("g2")));
        m
    }

    #[test]
    fn removing_the_only_shown_group_selects_the_top_level() {
        let mut m = grouped_model();
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
        assert_eq!(m.remove_tab_group("g1"), (vec!["t3".to_owned(), "t4".to_owned()], false));
        let p = m.space("s1").unwrap();
        assert!(p.groups.is_empty());
        assert_eq!(p.active_tab_group, None, "the deleted group must not stay selected");
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    }

    #[test]
    fn removing_the_first_of_two_shown_groups_selects_the_second() {
        let mut m = two_group_model();
        assert!(m.select_group("g1"));
        assert_eq!(m.remove_tab_group("g1"), (vec!["t3".to_owned(), "t4".to_owned()], false));
        let p = m.space("s1").unwrap();
        assert_eq!(p.active_tab_group.as_deref(), Some("g2"), "the group that shifted into the vacated slot");
        assert_eq!(shown_ids(&m, "s1"), ["c5", "c6"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c6"));
    }

    #[test]
    fn removing_the_last_of_two_shown_groups_wraps_to_the_top_level() {
        let mut m = two_group_model();
        assert!(m.select_group("g2"));
        assert_eq!(m.remove_tab_group("g2"), (vec!["t5".to_owned(), "t6".to_owned()], false));
        let p = m.space("s1").unwrap();
        assert_eq!(p.active_tab_group, None, "wrapping goes to top-level, not the previous group");
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    }

    #[test]
    fn removing_a_shown_group_skips_empty_containers_and_wraps_to_a_previous_group() {
        // The next group is empty: the fallback wraps to top-level.
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        m.add_tab("s1", Tab::new("c2", "", "x2", "t2"));
        assert!(m.add_tab_group("s1", "g1", "first"));
        assert!(m.add_tab_in("s1", Tab::new("c3", "", "x3", "t3"), Some("g1")));
        assert!(m.add_tab_group("s1", "g2", "empty"));
        assert!(m.select_group("g1"));
        assert_eq!(m.remove_tab_group("g1"), (vec!["t3".to_owned()], false));
        assert_eq!(m.space("s1").unwrap().active_tab_group, None);
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        // Top-level is empty and the last group goes: the previous group is
        // the only container left with a tab.
        let mut m = Model::default();
        m.add_space("s1", "api", "/src", Tab::new("c1", "", "x1", "t1"));
        assert!(m.add_tab_group("s1", "g1", "first"));
        assert!(m.add_tab_in("s1", Tab::new("c3", "", "x3", "t3"), Some("g1")));
        assert!(m.add_tab_group("s1", "g2", "last"));
        assert!(m.add_tab_in("s1", Tab::new("c5", "", "x5", "t5"), Some("g2")));
        assert!(m.select_group("g2"));
        assert_eq!(m.remove_tab("c1"), (vec!["t1".to_owned()], false));
        assert_eq!(m.remove_tab_group("g2"), (vec!["t5".to_owned()], false));
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
        assert_eq!(shown_ids(&m, "s1"), ["c3"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c3"));
    }

    #[test]
    fn emptying_a_non_shown_container_keeps_the_shown_container() {
        // Emptying top-level while a group is shown leaves the group shown.
        let mut m = grouped_model();
        assert_eq!(m.remove_tab("c1"), (vec!["t1".to_owned()], false));
        assert_eq!(m.remove_tab("c2"), (vec!["t2".to_owned()], false));
        let p = m.space("s1").unwrap();
        assert!(p.tabs.is_empty());
        assert_eq!(p.active, None);
        assert_eq!(p.active_tab_group.as_deref(), Some("g1"));
        assert_eq!(shown_ids(&m, "s1"), ["c3", "c4"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
        // Removing a group's active tab while the workspace is shown falls
        // back inside the group, without showing it.
        let mut m = grouped_model();
        assert!(m.select_workspace("s1"));
        assert_eq!(m.remove_tab("c4"), (vec!["t4".to_owned()], false));
        let p = m.space("s1").unwrap();
        assert_eq!(p.active_tab_group, None);
        assert_eq!(p.group("g1").unwrap().active.as_deref(), Some("c3"));
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    }

    #[test]
    fn moving_the_last_tab_of_a_shown_container_falls_back() {
        // Moving a group's last tab to top-level shows top-level.
        let mut m = grouped_model();
        assert!(m.move_tab_to("c3", 9, Some("")));
        assert!(m.move_tab_to("c4", 9, Some("")));
        let p = m.space("s1").unwrap();
        assert_eq!(p.active_tab_group, None);
        assert_eq!(shown_ids(&m, "s1"), ["c1", "c2", "c3", "c4"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        assert!(p.group("g1").unwrap().tabs.is_empty());
        assert_eq!(p.group("g1").unwrap().active, None);
        // Moving top-level's last tab into a group shows that group.
        let mut m = grouped_model();
        assert!(m.select_workspace("s1"));
        assert!(m.move_tab_to("c1", 9, Some("g1")));
        assert!(m.move_tab_to("c2", 9, Some("g1")));
        let p = m.space("s1").unwrap();
        assert_eq!(p.active_tab_group.as_deref(), Some("g1"));
        assert_eq!(shown_ids(&m, "s1"), ["c3", "c4", "c1", "c2"]);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
        assert!(p.tabs.is_empty());
        assert_eq!(p.active, None);
    }

    #[test]
    fn settling_a_tab_in_a_non_shown_container_keeps_the_shown_tab() {
        // The top-level active tab settles while a group is shown.
        let mut m = grouped_model();
        assert!(m.settle("c2", 9));
        assert_eq!(m.tab("c2").unwrap().settled, Some(9));
        assert_eq!(m.space("s1").unwrap().active.as_deref(), Some("c2"));
        assert_eq!(m.space("s1").unwrap().active_tab_group.as_deref(), Some("g1"));
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c4"));
        // The group's active tab settles while the workspace is shown.
        assert!(m.select_workspace("s1"));
        assert!(m.settle("c4", 10));
        assert_eq!(m.tab("c4").unwrap().settled, Some(10));
        assert_eq!(m.tab_group("g1").unwrap().active.as_deref(), Some("c4"));
        assert_eq!(m.space("s1").unwrap().active_tab_group, None);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
    }

    #[test]
    fn tab_group_crud_mints_global_ids_and_closing_falls_back() {
        let mut m = grouped_model();
        let id = m.new_tab_group("s1", "docs").unwrap();
        assert!(id.starts_with("tg"), "{id}");
        let other = m.new_tab_group("s1", "docs").unwrap();
        assert_ne!(id, other, "group ids are globally unique, not per-space");
        assert_eq!(m.tab_group(&id).unwrap().name, "docs");
        assert!(m.rename_tab_group(&id, "guides"));
        assert_eq!(m.tab_group(&id).unwrap().name, "guides");
        assert!(m.move_tab_group(&id, 1));
        assert_eq!(m.space("s1").unwrap().groups.first().unwrap().id, id);
        // Closing the selected group keeps its terminals' addresses and falls
        // back to the workspace.
        m.select_group("g1");
        assert_eq!(m.remove_tab_group("g1").0, ["t3".to_owned(), "t4".to_owned()]);
        assert!(m.tab_group("g1").is_none());
        assert_eq!(m.space("s1").unwrap().active_tab_group, None);
        assert_eq!(m.active_tab().map(|c| c.id.as_str()), Some("c2"));
        assert!(!m.rename_tab_group("g1", "x"));
        assert!(!m.move_tab_group("g1", 1));
    }

    #[test]
    fn space_json_shows_the_selected_container_and_every_group() {
        let mut m = grouped_model();
        let json = |m: &Model| space_json(m, m.space("s1").unwrap(), 0, None, "/home");
        fn ids(v: &Value) -> Vec<&str> { v["tabs"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect() }
        // The group is selected: its tabs are the space's tabs.
        let v = json(&m);
        assert_eq!(v["selection"], json!({ "group": "g1" }));
        assert_eq!(ids(&v), ["c3", "c4"]);
        assert_eq!(v["tabs"][0]["group"], "g1");
        assert_eq!(v["tabs"][1]["active"], true, "the group's active tab is the shown one");
        assert_eq!(v["groups"].as_array().unwrap().len(), 1);
        assert_eq!(v["groups"][0]["id"], "g1");
        assert_eq!(v["groups"][0]["name"], "backend");
        assert_eq!(v["groups"][0]["named"], true);
        assert_eq!(v["groups"][0]["active"], true);
        assert_eq!(v["groups"][0]["tabs"][0]["index"], 1, "a group's tabs count from one");
        // Back to the workspace: its own tabs render, the group waits in `groups`.
        m.select_workspace("s1");
        let v = json(&m);
        assert_eq!(v["selection"], json!("top"));
        assert_eq!(ids(&v), ["c1", "c2"]);
        assert!(v["tabs"][0]["group"].is_null());
        assert_eq!(v["groups"][0]["active"], false);
        assert_eq!(v["groups"][0]["tabs"].as_array().unwrap().len(), 2, "a group keeps its tabs while hidden");
        // An unnamed group is called by its place, like an unnamed tab.
        m.new_tab_group("s1", "");
        let v = json(&m);
        let last = v["groups"].as_array().unwrap().last().unwrap();
        assert_eq!(last["name"], "2");
        assert_eq!(last["named"], false);
        assert_eq!(last["tabs"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn focus_follows_panes_across_tabs_and_spaces() {
        let mut m = model_with_one();
        m.add_tab("p1", Tab::new("c2", "b", "x2", "t2"));
        assert_eq!(m.focused_pane().as_deref(), Some("x2"));
        m.add_space("p2", "web", "/w", Tab::new("c3", "c", "x3", "t3"));
        assert!(m.focus_pane("x1"));
        assert_eq!(m.active.as_deref(), Some("p1"));
        assert_eq!(m.focused_pane().as_deref(), Some("x1"));
        assert_eq!(m.active_tab().map(|c| addresses(c.shown())).unwrap_or_default(), ["t1"]);
    }
}
