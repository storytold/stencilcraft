# ADR 0005: Weston becomes the Gherkin runner, and the kittest runner is retired

- **Status: proposed** (needs the operator's yes; the plan below is what that yes buys)
- **Date:** 2026-12-07
- **Deciders:** operator

## Context

[ADR 0004](0004-weston-end-to-end-gate.md) put a real-window gate beside the existing one and left
the Gherkin scenarios of `specs/features` on `egui_kittest`. The operator's judgement after the first
scenarios: kittest is not mature enough next to Weston. The evidence in the repository:

- A kittest scenario mounts one or two panels in a harness (`boot`, `boot_profiles`, `boot_menu`, ...,
  ten boot functions), so the shell, the dock, the canvas, the menu bar and a real pointer are absent.
  Passing says the panel's logic is right, not that a person can use it.
- `specs.rs` is 1,566 lines and `ui_e2e.rs` carries `raw_click_*` and `drag_row_*` helpers that exist
  because the harness's own click did not reproduce what a pointer does. That is the harness being
  worked around.
- The Weston run found in its first hour a defect no kittest scenario could (a corner drag that dropped its
  proportional rule once the pointer left the handle) and a driver rule set (hover before press, press and
  release on consecutive frames, wait for the view to settle) that the harness hides.

## Decision (proposed)

Every UI scenario of `specs/features` runs on Weston, with the same `.feature` text. When all of them
do, the kittest Gherkin runner (`specs.rs`) and the boot functions only it uses are deleted. One source of
truth per scenario, never a kittest copy and a Weston copy.

The 20 kittest tests of `ui_e2e.rs` and the 8 of `uat_phase6.rs` that are not Gherkin are not in this
decision. They are reviewed in the last wave: a user journey moves to a scenario, a pure rendering or logic
assertion stays a unit test.

## The inventory (what has to move)

| Feature | Scenarios | Steps | What its steps do |
|---|---|---|---|
| `operations_panel` | 25 | 138 | select, expand, rename, recolour, set power and kind, double-click rows, drag and shift-drag member rows |
| `profiles_panel` | 16 | 148 | click profiles and swatches, the palette and colour picker, link glyphs, dialog buttons |
| `geometry_panel` | 12 | 62 | click geometry rows, expand groups, select on the canvas, bulk actions |
| `operation_assignment` | 8 | 44 | drag a geometry row or a placed image onto an operation row |
| `menus_and_panels` | 3 | 12 | open menus, choose items, reach the G-code preview |
| `inspector` | 2 (`@gap`) | 8 | the inspector header and operation |
| `bulk_operations` | 1 | 6 | the bulk confirm threshold |
| **Total** | **55 (53 baseline, 2 gaps)** | **418** | |

The 418 steps are about 70 distinct sentences. Counted by sentence: `I click "…"` 56, `"…" is on screen` 34,
`a nested fixture with groups "…" and "…"` 52 (Given, across the features), `an operation "…" over
shapes N, N` 31, `I select operation N` 15, `all groups are expanded` 14, `"…" is not on screen` 14,
`the operations panel shows "…"` 11, then a long tail of one to seven uses.

## How each kind of step moves

| Sentence family | kittest today | On Weston |
|---|---|---|
| `I click "X"`, `"X" is on screen`, `... is not on screen`, `a label containing "…"`, `the operations panel shows "…"` | accessibility-tree lookup in the harness | `ui.find` and a click at the control's centre (done in `steps.rs`) |
| `Given` fixtures: a nested fixture with groups, an operation over shapes, a raster operation over an image, a placed image | engine commands on the app held by the harness | the same engine commands over `--control` (the channel already exposes the engine: `group.create`, `layer.*`, `image.*`, ...), or a fixture document opened by `Given the app shows` |
| `I select / expand / rename / delete operation N`, `I set the power to N`, `I set operation N to kind "…"` | harness clicks on rows and fields | `ui.find` of the row (`within` the Operations panel) and pointer events; typing needs a `text` event |
| `I double-click …`, `I drag … onto …`, `I shift-drag …` | `raw_*` helpers | `ui.input` with a `double_click`, a `drag` macro (hover, press, steps, release) and event modifiers |
| `the document has N operations`, `operation N has members …`, `… has kind / colour / power`, `shape N is selected`, `the highlighted shapes are …`, `the status says "…"` | reads `StencilApp` directly | one new `app.state` method returning the operations, shapes, groups, selection, highlight and status |
| `the dry run has a burn move`, `the G-code preview is open` | engine call and panel state | `machine.dry_run` over the control port; `ui.find` for the preview |

## Waves

Each wave ends with its features green on Weston and their kittest steps deleted (a scenario is never
run twice). `cargo xtask e2e --report` (new) lists, per feature, the scenarios the Weston runner can run
and the sentences it does not know yet: the progress meter.

0. **Done:** `ui.input`, `ui.state`, `ui.find`, the session, five scenarios, `cargo xtask e2e`.
1. **Foundations.** `app.state`; event modifiers, `double_click` and `drag`; a `text` event; `Given`
   fixtures through engine commands; a scenario reuses the app (reset by opening its fixture) so a
   feature does not pay start-up per scenario; runner reads `specs/features` and treats a scenario with an
   unknown sentence as "not migrated" (reported, not failed) until its wave. Moves `bulk_operations` and
   `inspector` (the `@gap` report is regenerated from the Weston run).
2. **Operations panel** (25 scenarios, the largest and the one with the pointer work).
3. **Geometry panel and assignment** (12 + 8): row clicks, groups, canvas selection, row-to-row drags,
   the placed image.
4. **Profiles panel and menus** (16 + 3): colour picker, palette, link glyph, dialogs, menus and the
   G-code preview.
5. **Retire.** Delete the kittest runner and the boot functions only it used, review the 28 other kittest
   tests, move `specs/README.md` and `docs/development.md` to Weston only, CI job in
   `craft-common-actions` (`weston`, `mesa-vulkan-drivers`, `cargo xtask e2e`).

## Risks and what answers them

- **Time.** Measured today: 5 scenarios in 104 s, about 21 s each, nearly all start-up. At 55 scenarios that
  is 19 minutes serial against about 3 seconds for the same scenarios on kittest. Answers: reuse one app per
  feature (reset between scenarios), run several sessions in parallel (each has its own socket, port and homes
  already), and a budget of 6 minutes for the whole suite that the gate fails above. If the budget cannot be
  met, the fast path stays: a scenario tagged `@fast` may run in-process for local loops, but the gate runs all.
- **Flakiness.** The driver rules (hover before press, a click is one request, settle frames, wait for a steady
  view) are in `session.rs` and `e2e_bridge.rs`; a scenario that needs a sleep is a bug in them, not in the scenario.
- **Ambiguous names.** Several controls share a name ("Cut" is an operation, a profile and a menu item). `role`
  and `within` disambiguate; a step that matches more than one control fails and says so.
- **Lavapipe is not a GPU.** Rendering differences do not matter to these scenarios (they assert on the
  access tree and the document), and screenshots are evidence on failure, not oracles.
- **A step that cannot be driven by a pointer** (a control with no accessible name, a hit area too small) is
  a finding about the app and goes to the UI gaps list, not around the runner.

## Definition of done

All 55 scenarios run on Weston with the text they have today; the gap report matches the one in
`specs/GAPS.md`; `specs.rs` and its boot functions are gone; `cargo xtask ci` is unchanged and needs no
compositor; `cargo xtask e2e` stays under its budget on the CI runner.
