# Phase 4 — Start screen + multi-window

## Start screen (`src/home.rs`, modeled on `src/setup.rs`)

- [x] Bare launch → core check → `home::open(...)` instead of `open_main`.
      `setup.rs` core-repair flow unchanged; on success, hand off to home.
- [x] Fetch existing workspaces off the UI thread via `mirror_sync::round` (read) and
      decode `mirror::Document`; list **all** workspaces (name, folder, machine,
      tab/group counts). "No documents yet / machine offline" is an empty-but-usable
      state, not an error.
- [x] Multi-select: checkboxes, **Select all** toggle, **New workspace** form.
- [x] **Connect** (disabled with no selection) opens one window with
      `hosted = Only(selected)` (or `All` if Select all) and the first selected
      workspace active. **New workspace** creates it via `space.new` and hosts it
      (plus any checked existing ones). Quit closes the start screen with no window.
- [x] Remove the `control::raise_running()` single-instance gate for bare launches.
      A second launch opens a second start screen; windows are independent.

## Per-window hosting

- [x] `AppWindow` gains `hosted: Hosted` — `Hosted::All` (any space appearing in a
      document is hosted) or `Hosted::Only(BTreeSet<SpaceId>)` (qualified ids).
- [x] `Document::replace(&mut model, machine, hosted)` materializes only hosted spaces;
      unhosted spaces stay in `Slot.document` but never enter `model.spaces` — they don't
      render, steal focus, or appear in `publish_model()` / `ls` / alerts in this window.
- [x] **Critical:** `Document::capture` takes the slot's base document — hosted spaces
      are captured from the model, unhosted spaces are copied verbatim from the base.
      Otherwise a window hosting one workspace would delete the rest on its first flush.
- [x] Adding/removing a workspace re-applies the slot's existing document with the new
      filter (no core round-trip needed), then publishes.
- [x] Commands: `space.attach {id}` (host an existing space from a document, select it)
      and `space.detach {id}` (stop hosting — **terminals keep running**, unlike
      `space.close`). `space.new` always hosts the new space. Commands targeting
      unhosted spaces fail with "not in this window".
- [x] Side panel: "Add workspace" affordance listing spaces present in loaded documents
      but not hosted (name, folder, machine), plus the existing `space.new` "+".
- [x] Persistence: `hosted` + per-window `View` (selection, active tab, focus, zoom,
      settled) move to per-window files, e.g. `windows/<window_id>/view.json` +
      `hosted.json`. `window_id` is generated when the start screen opens a window and
      stored with its `place.rs` placement.

## Multi-window plumbing

- [x] Today `mods::install_policy()` sets a single global `REQUESTS` `OnceLock` sender and
      `control::listen()` refuses a second socket owner, while each `AppWindow` has its
      own `Model`/documents. Change to a small window registry: per-window policy (or a
      registry keyed by window); `control::listen` keeps one socket but dispatches
      `do`/`ls`/`status` to the most-recently-focused registered window and `raise` to a
      specific window id (default: focused).

      Resolved (phase 4b): the registry is per process, and so is the socket — only the
      first process owns the control socket (`control::listen` returns when a live socket
      exists); a second launch is a second process whose windows `do`/`ls`/`status`/`raise`
      cannot reach. Accepted as the design: windows are independent, and each process
      serves its own windows.
- [x] `window.close` closes only that window; quit only when the last window closes.
      `on_app_quit` already iterates all windows — keep.
- [x] `place.rs` currently keeps one global `window.json`; make placement per-window
      (e.g. `window-<id>.json`, falling back to the legacy file).
- [x] Risk to resolve during implementation: mods' `ShellRuntime` and
      `mods::finish_shared()` are process-global; verify two `AppWindow`s can coexist.
      If the global runtime blocks it, fall back to one runtime shared by both windows
      with per-window `Model` (documents already sync per window).

      Resolved (phase 4b): two `AppWindow`s coexist — each keeps its own `ShellRuntime`
      (tested by `two_windows_coexist_in_one_process`), and `finish_shared()` stays
      process-global by design (`shared.json` is shared app state). The snapshot mods
      read is process-wide (last publish wins), so a window publishes on focus gain —
      matching where `do`/`ls`/`status` and mods' requests are routed.
