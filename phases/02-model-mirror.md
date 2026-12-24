# Phase 2 — Tab-groups in the model + persistence (TDD first)

Write tests first (upstream style: one good test per behavior), then implement.

## Ids

- [x] Add aliases in `src/model.rs`: `pub type SpaceId = String;`, `pub type TabId = String;`,
      `pub type TabGroupId = String;` — runtime representation stays `String`, as upstream.
- [x] Mint tab-group ids as `Model::fresh_id_on("tg", machine)` (`tg<32 hex>`,
      machine-qualified via `mirror::qualify` on remote documents — same as `sp`/`tb`).
- [x] Group ids are globally unique (random mint, like tabs), not just unique within a
      space — so `Model::tab_group(id)` and command lookups need no space qualifier.
- [x] Moving a tab into/out of a group never re-mints its tab id; moving a group never
      re-mints its own or its tabs' ids.

## Model (`src/model.rs`)

- [x] Add `TabGroup { id: TabGroupId, name: String, tabs: Vec<Tab>, active: Option<TabId>, rest }`.
- [x] `Space` gains `groups: Vec<TabGroup>` and `active_tab_group: Option<TabGroupId>`.
      `Space.active: Option<TabId>` **stays** — it is the active top-level tab.
- [x] Selection semantics (exclusive, container-local actives):
      - [x] `active_tab_group == None` ⇒ workspace active: `Space.tabs` render, `Space.active` is the active tab.
      - [x] `active_tab_group == Some(id)` ⇒ that group's `tabs` render, `TabGroup.active` is the active tab.
      - [x] Switching containers preserves each container's active tab and restores it on return.
      - [x] `Space::shown_tabs() -> &[Tab]` dispatches on `active_tab_group`; `active_tab()` uses it.
- [x] Rebuild on `shown_tabs()`: `tabs()`/`tab()`/`tab_mut()`, `space_of()`, `tab_of()`,
      `insert_tab`/`add_tab`, `move_tab`/`shift_tab`, `settle` fallback, `remove_tab`
      (emptying a container falls back to the next non-empty container in the same space;
      emptying the space removes the space), `tab_name` numbering (per container).
- [x] `select_tab()` selects the tab's container as a side effect (sets
      `active_tab_group` and the owning container's `active`).
- [x] `select_group(id)` sets `active_tab_group`, falling back `TabGroup.active` to the
      first tab if `None`/invalid. Selecting the workspace sets `active_tab_group = None`,
      preserving `Space.active` (fallback to first top-level tab).
- [x] `tab.next`/`tab.prev`/`tab.select {index}` cycle only within the selected container.
- [x] `tab.new` defaults to the selected container; `tab.new {group: ""}` forces top-level,
      `tab.new {group: "<id>"}` forces that group.
- [x] `tab.move {id, index, group?}` moves within a container, or across containers when
      `group` is given; source container's active falls back if its active tab leaves.
- [x] No API accepts a group inside a group (non-recursive).

## Persistence (`src/mirror.rs`)

- [x] Add `SharedTabGroup` (id in local/unqualified form, `name`, `tabs`) to
      `Document`/`SharedSpace` with `#[serde(default)]` — old documents load with no groups;
      `rest` round-trip preserved.
- [x] `Document::capture` / `Document::replace` include groups, mapping ids through
      `local`/`qualify` like every other id. Tab focus/zoom/settled views are already
      keyed by tab id, so they work unchanged.
- [x] `View` gains per-space `active_tab_group` and per-group active tab (keyed by
      `TabGroupId`), view-local like `Space.active`.

## Tests

- [x] Group CRUD; move tab top-level ↔ group; move within group; select/active resolution;
      container fallback on removal; non-recursion rejected.
- [x] Round-trip through `Document`, including a legacy document without `groups`.
- [x] Machine-qualified round-trip for group ids (remote `mac/<id>`).
