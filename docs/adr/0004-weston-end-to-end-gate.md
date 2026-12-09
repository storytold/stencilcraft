# ADR 0004: The end-to-end gate runs the real window on a headless Weston

- **Status: accepted**
- **Date:** 2026-12-07
- **Deciders:** operator

## Context

`cargo xtask ci` ran everything in process. Two kinds of test stood in for "the user":

- `egui_kittest` (`ui_e2e.rs`, the Gherkin runner in `specs.rs`) mounts single panels. There is no
  window, no shell, no canvas hit-testing against the real selection box and no menus.
- Unit tests in `main.rs` call app methods directly (`app.place_image`, `app.select_all_shapes`,
  `select_image_ids_in_rect`).

Both prove that the logic is right and neither proves that a person can reach and use it. A picture
could be imported but not scaled or turned with the pointer and every test stayed green. The `--control`
port could not help: it exposed engine methods (`doc.*`, `app.screenshot`), no input, and answered
"the window is not drawing frames" whenever no window was visible.

Looking for what the suite already had: `craft-libs/crates/automation` (`craft-automation`) drives a
running Craft app with `ui.click`, `ui.drag`, `ui.key` and `ui.find` over the AccessKit tree, but it
injects through craft-ui's `WindowHost`. StencilCraft's shell is `eframe::run_native`, so adopting it
means porting the shell. That is a decision for its own ADR, not a prerequisite for a gate.

## Decision

1. **The gate that needs a real window runs StencilCraft on a headless Weston** (`--backend=headless`,
   pixman renderer) with software Vulkan (lavapipe, `vulkan-swrast`), in a private `XDG_RUNTIME_DIR`
   and socket, with `DISPLAY` unset and private `XDG_CONFIG/DATA/STATE/CACHE` homes. It never touches
   the user's session or preferences, and a machine with a display is not needed.
2. **The app is driven through `--control`, with two methods added in `e2e_bridge.rs`:**
   - `ui.input` queues pointer and key events (`move`, `down`, `up`, `click`, `key`) in window points.
     They reach egui one per frame from `raw_input_hook`, so every widget and the canvas do their own
     hit-testing, exactly as for a real pointer. After the last event the window keeps drawing a few
     frames, because egui hands a widget's click and drag results back a frame late and an idle
     window draws nothing.
   - `ui.state` reports what a test must aim at: the placed images and their corners in window points,
     the picks, the box part under the pointer, the number of events still queued.
   - `ui.find` `{name?, name_contains?, role?, within?, index?, limit?}` answers from the AccessKit tree of
     the last frame (an egui plugin keeps it while the control port is on): controls found by accessible
     name and role, with their place in window points, in reading order. A hidden node and what is below
     it are not listed, and a control with no size on screen is not "reachable" unless asked for. A control
     with no name cannot be found, which is what makes it a finding.
   Steps aim at what the app reports, never at a coordinate written in a feature file.
3. **Scenarios are Gherkin**, in `apps/stencilcraft/specs/weston/*.feature`, tagged `@weston`, run by
   the `stencilcraft-e2e` crate (`tests/weston.rs`, no libtest harness). Its step vocabulary
   (`steps.rs`) is small on purpose and grows with the scenarios.
4. **Where each kind of test lives:**

   | Test | Runs on | Use it for |
   |---|---|---|
   | Rust unit/integration tests, `cargo xtask ci` | in process | backend, engine, formats, geometry, G-code |
   | `egui_kittest` and the Gherkin of `specs/features` (`specs.rs`) | in process, one panel | a panel's rows, labels, buttons and their effect on the document |
   | `@weston` Gherkin, `cargo xtask e2e` | the real window on Weston | anything a pointer or a key must reach on the canvas or across panels: pick, scale, move, turn, marquee, drag between panels, menus |

   A bug found with a pointer gets its regression test in the third row. A rule that needs no window
   stays in the first two.
5. **`cargo xtask e2e` is a separate gate**, not part of `cargo xtask ci`: it builds the app, then runs
   the scenarios with `E2E_WESTON=1 E2E_REQUIRE=1`. Without `E2E_WESTON` the e2e test binary prints that it
   skipped and exits 0 (so `cargo test --workspace` needs no compositor). With `E2E_REQUIRE=1` a machine
   without Weston or lavapipe fails the gate and never passes a gate that ran nothing.
6. **A failed scenario saves a screenshot** to `target/e2e-artifacts/`.

## Consequences

- The first regression found this way is in this change: dragging a corner handle of a placed image
  scaled it freely, not in proportion. The box dropped its proportional rule a frame into the drag
  because the app read the part under the pointer (`hovered`), empty once the pointer leaves the
  handle, and not the part held through the drag (`held`). The shapes' selection box reads its part
  the same way and was left alone: its behaviour is today's, and changing it is a separate decision.
- Writing the first scenarios showed what a driver for egui must do: hover before a press, send a
  press and its release on consecutive frames, wait for the view to stop moving after start-up, keep
  drawing after the last event. `session.rs` and `e2e_bridge.rs` carry those rules.
- The existing Gherkin features start on `egui_kittest`; [ADR 0005](0005-weston-as-the-gherkin-runner.md)
  proposes moving all of them to Weston and retiring the kittest runner.
- Not covered yet, and the next steps: reaching every control with the keyboard (Tab order), a name and
  role on every control (an audit over AccessKit through `ui.find`; a first look at the window with a
  document open lists 234 reachable controls and none of the buttons, tabs, menu items or text inputs
  unnamed), and a check that every engine
  command is offered by some control. These need the app to publish accessible names, and the first
  audit will list the controls that have none.
- The CI job is not in this change. The repository's workflows call reusable ones from
  `craft-common-actions`; the e2e job needs `weston` and `mesa-vulkan-drivers` installed and then
  `cargo xtask e2e`, and belongs there.

## Requirements to run it

`weston` and a software Vulkan driver (Arch: `pacman -S weston vulkan-swrast`; Debian/Ubuntu:
`apt install weston mesa-vulkan-drivers`), then `cargo xtask e2e`.
