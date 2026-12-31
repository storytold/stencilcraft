# Roadmap: a separate Make workspace

Status: proposal, open for comment. Nothing here is implemented. Facts were read from the code at
`cc183533` (2026-12-31); nothing was tried on a real machine.

## Goal

Two clear places. In **Design** you draw. In **Make** you prepare, check and run the job, without
being able to damage the drawing by accident, and the preview shows what will be sent.

## Where we are

- Make is a flag, `send_mode`, that swaps the inspector. Nothing central says what each mode allows.
- The G-code preview is a separate panel and is computed with `GcodeSettings::default()`.
- The "Stop" button stops waiting and skips the remaining rows; it does not stop the machine.
- G-code export keeps screen Y (downwards), while the encoder in `craft-machine` flips it. The desktop
  uses only the export for a Grbl laser; `hardware.cut` and `stencilcraft-cli cut` use the encoder, so
  the same drawing comes out mirrored between the two.
- `apps/stencilcraft/src/main.rs` is 16,414 lines, about 5,900 of them tests.

## One rule for settings

If changing a value changes the piece you get, it belongs to the **document**. If it describes the
apparatus, it belongs to the **machine**. If it is a choice for this run, it is a **send option**.

- Document: geometry, operations, power, speed, passes, focus, kerf, tabs, overcut, material, page
  mat and mirror, the tool assigned to a shape, and the order between operations (the operation
  stack; no send option changes it).
- Machine profile or user settings: origin, maximum S, work area, acceleration, the chosen machine.
  A document neither contains nor names a machine.
- Send options, not stored: copies, force range, physical tool and holder.

No "job" section is added to the file. Preview, export and send all use one **resolved job**, built
in the engine from the document, the machine profile and the send options, so it also works without
a window. An ADR would record this rule.

## Steps

One scope per pull request. Moving code and changing behaviour stay in separate pull requests.
Shared pieces go to storytold/craft-libs first, and a `rev` move is its own pull request.

| Order | Step | Depends on |
|---|---|---|
| 1 | Parity tests and an inventory of `main.rs`, before any code moves | nothing |
| 1 | G-code reader keeps travel moves, order and per-segment values | nothing |
| 1 | ADR for the settings rule | agreement here |
| 2 | Resolved job in the engine; export and then send use it | ADR |
| 2 | Move preferences, control requests and the send and hardware code out of `main.rs`, following ADR 0002 | parity tests |
| 3 | Workspace mode with one command policy (no visual change): Make cannot edit geometry | step 2 moves |
| 3 | Make panels on the resolved job; the preview, with travel and estimated time, moves into Make | resolved job, reader |
| 4 | Machine state, then start, pause, stop and frame | the control work below |

Work that can run alongside:

- **G-code output:** orientation option (needs a test on a real machine before merging), modal speed
  and `S0` instead of `M5` between contours, flattening by tolerance, travel ordering.
- **Machines:** laser profile fields, full status reading, detection, and a session that accepts
  pause and stop while it is sending. `craft-machine` already has `pause`, `resume` and `cancel`, but
  `send` holds the controller until it ends.
- **Performance:** measure first (open, pan, select, preview), then improve one thing per pull
  request. storytold/stencilcraft#292 (large profile import freezes the window) is the known case.

## Open questions

1. Does the split between Design and Make, with geometry read-only in Make, match what you want?
2. Is the settings rule right, in particular overcut and material values moving into the document?
3. #398, #400, #401, #402, #423 and #353 touch `main.rs` or the send tab. Which should land before
   code starts moving?
4. Should CI cap the size of `main.rs` once the first moves have landed?

## Public references

Read on 2026-12-03 for the workspace design:

- <https://docs.lightburnsoftware.com/2.2/Reference/LaserWindow/>
- <https://docs.lightburnsoftware.com/2.2/Reference/Preview/>
- <https://help.cricut.com/hc/en-us/articles/26762475430167-Prepare-screen-Design-Space-Guide>
- <https://help.cricut.com/hc/en-us/articles/26751753338007-Make-screen-Design-Space-Guide>
- <https://github.com/winder/Universal-G-Code-Sender/wiki/Usage>
- <https://resources.sienci.com/view/gs-using-gsender/>
