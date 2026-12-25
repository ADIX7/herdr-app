# Phase 3 — Commands, mod API, and default UI

## Commands (`src/commands.rs` + `src/window.rs::run_command`) — additive only

- [x] `tab-group.new {name?, space?, tab?}` — mints `fresh_id_on("tg", machine)`.
- [x] `tab-group.close {id?, confirmed?}` — ends the group's terminals (asks first
      unless confirmed); falls back selection to the workspace if it was active.
- [x] `tab-group.rename {id?, name?}`.
- [x] `tab-group.move {id, index}` — reorder within its space (groups only, never tabs).
- [x] `tab-group.select {id?}` — select parent space + set `active_tab_group`.
- [x] `tab.new {…, group?}` and `tab.move {…, group?}` per Phase 2 semantics.
- [x] `tab.close` / `tab.rename` resolve tabs in groups.
- [x] All old argument sets keep working.

## Mod API (`defaults/herdr.d.ts` → regenerate via `just api-update`; update `api/`)

- [x] `export type TabGroupId = string;`
- [x] `TabGroupInfo { id: TabGroupId, index, name, named, active, tabs: TabInfo[] }`.
- [x] `SpaceInfo` gains `groups: TabGroupInfo[]` and
      `selection: "top" | { group: TabGroupId }`.
- [x] `SpaceInfo.tabs` becomes **shown-container tabs only** (so `tabs`/`agents` mods
      need no container logic); `TabInfo` gains `group: TabGroupId | null`.
- [x] `publish_model()` and `world()` (`herdr-custom ls`) emit the new shape.

## Default UI

- [x] `defaults/mods/spaces/main.js`: render each hosted workspace row with its
      tab-groups indented underneath as workspace-like rows (avatar, name, status rollup).
      Clicking a workspace row → `space.select` (`active_tab_group = None`); clicking a
      group row → `tab-group.select {id}`. Only the selected container's row is highlighted.
- [x] `defaults/mods/tabs/main.js`: render `shown_tabs()` only. A workspace with all tabs
      grouped shows an empty tab strip (with a "new tab" affordance creating an ungrouped
      tab); a group shows only its tabs.
- [x] Same nesting where `sheet-side/spaces.js`, `picker`, `new-menu` list spaces/tabs.
- [x] JS test coverage in `scripts/spaces.test.ts` / `scripts/tabs.test.ts` for grouping.

## Docs (tests enforce these)

- [x] `defaults/AGENTS.md` — must name every command.
- [x] `src/SKILL.md`.
- [x] README.
