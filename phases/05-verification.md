# Phase 5 — Verification

- [x] `just test` green (Rust + `bun run test:scripts` + base tests).
- [x] `cargo clippy` / `fmt` per upstream `just check`.
- [x] `just api-update` diff reviewed (`api/` updated, `api/released/` untouched until a
      release).
- [x] `CHANGELOG.md` entry.
- [ ] Sandbox (`scripts/sandbox up`, isolated home/core):
      - [x] Start screen lists a seeded workspace; Connect opens it.
      - [x] Multi-select hosts exactly the checked workspaces; Select all hosts all.
      - [x] New workspace creates one and hosts it.
      - [x] Create a tab-group; move tabs into/out of it; switch workspace ↔ group in
            the side panel; only the selected container's tabs render; each container
            restores its own active tab.
      - [x] Restart the app → groups, selection, and per-window hosting restored.
      - [x] `space.attach` / `space.detach` host/unhost without ending terminals.
      - [x] A second launch opens a second window without disturbing the first;
            `herdr-custom ls` / `do tab-group.*` work against the focused window.
      - [ ] `scripts/sandbox down` when done.
