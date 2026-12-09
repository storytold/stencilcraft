//! The `--control` methods an end-to-end run needs to drive the real window like a user.
//!
//! `ui.input` queues pointer and key events that reach egui through [`StencilApp::feed_synthetic_event`]
//! one per frame, so the canvas, the selection box and every widget do their own hit-testing. `ui.state`
//! reports what is on screen in window points, so a test aims at a handle it was told about rather
//! than at a guess. See `docs/adr/0004-weston-end-to-end-gate.md`.

use eframe::egui;
use serde_json::{Value, json};

use crate::StencilApp;

/// The most events one `ui.input` request may queue.
const MAX_EVENTS: usize = 512;

/// Frames drawn after the last queued event reached egui.
const SETTLE_FRAMES: u8 = 4;

fn reply(id: &Value, result: Result<Value, String>) -> String {
    match result {
        Ok(result) => json!({"id": id, "ok": true, "result": result}),
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
    .to_string()
}

fn number(event: &Value, key: &str) -> Result<f32, String> {
    event
        .get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .ok_or_else(|| format!("`{key}` must be a finite number"))
}

impl StencilApp {
    /// Answers `ui.input` and `ui.state`; `None` for any other method.
    pub(crate) fn e2e_request(&mut self, line: &str) -> Option<String> {
        let value: Value = serde_json::from_str(line).ok()?;
        let method = value.get("method")?.as_str()?;
        if !["ui.input", "ui.state", "ui.find"].contains(&method) {
            return None;
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let result = match method {
            "ui.input" => self.queue_input(value.pointer("/params/events")),
            "ui.find" => self.find_controls(value.get("params")),
            _ => Ok(self.ui_state()),
        };
        Some(reply(&id, result))
    }

    fn find_controls(&self, params: Option<&Value>) -> Result<Value, String> {
        let shared = self
            .access_controls
            .as_ref()
            .ok_or("ui.find needs the control port")?;
        let controls = shared
            .lock()
            .map_err(|_| "the access snapshot is poisoned")?;
        if controls.is_empty() {
            return Err(
                "no accessibility tree yet: send the request after a frame was drawn".into(),
            );
        }
        crate::e2e_access::find(&controls, params)
    }

    /// `events`: `{"t":"move","x","y"}`, `{"t":"down"}`, `{"t":"up"}`, `{"t":"click","x","y"}` (a move,
    /// a press and a release, back to back) and `{"t":"key","key":"A","ctrl":true}`. Points are the
    /// window's, in egui points. The whole list is checked before any event is queued.
    fn queue_input(&mut self, events: Option<&Value>) -> Result<Value, String> {
        let events = events
            .and_then(Value::as_array)
            .ok_or("params.events must be a list")?;
        if events.len() > MAX_EVENTS {
            return Err(format!("more than {MAX_EVENTS} events"));
        }
        let mut pos = self.synthetic_pos;
        let mut queued = Vec::new();
        for event in events {
            let kind = event
                .get("t")
                .and_then(Value::as_str)
                .ok_or("each event needs `t`")?;
            let button = |pos: Option<egui::Pos2>, pressed| {
                pos.map(|pos| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                })
                .ok_or_else(|| "a press needs a pointer position: move first".to_string())
            };
            match kind {
                "move" | "click" => {
                    let at = egui::pos2(number(event, "x")?, number(event, "y")?);
                    pos = Some(at);
                    queued.push(egui::Event::PointerMoved(at));
                    if kind == "click" {
                        queued.push(button(pos, true)?);
                        queued.push(button(pos, false)?);
                    }
                }
                "down" | "up" => queued.push(button(pos, kind == "down")?),
                "key" => {
                    let name = event
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or("`key` must be a name")?;
                    let key = egui::Key::from_name(name)
                        .ok_or_else(|| format!("unknown key `{name}`"))?;
                    let ctrl = event.get("ctrl").and_then(Value::as_bool).unwrap_or(false);
                    let modifiers = egui::Modifiers {
                        command: ctrl,
                        ctrl,
                        ..Default::default()
                    };
                    for pressed in [true, false] {
                        queued.push(egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
                other => return Err(format!("unknown event type `{other}`")),
            }
        }
        let count = queued.len();
        self.synthetic_pos = pos;
        self.synthetic_events.extend(queued);
        Ok(json!({"queued": count}))
    }

    /// One queued event into egui's input for this frame.
    pub(crate) fn feed_synthetic_event(
        &mut self,
        ctx: &egui::Context,
        raw_input: &mut egui::RawInput,
    ) {
        if let Some(event) = self.synthetic_events.pop_front() {
            raw_input.events.push(event);
            self.synthetic_settle = SETTLE_FRAMES;
            ctx.request_repaint();
        } else if self.synthetic_settle > 0 {
            // egui hands a widget's click and drag results back a frame late and an idle window draws
            // nothing: keep drawing a few frames so the last event's effect is on screen and in `ui.state`.
            self.synthetic_settle -= 1;
            ctx.request_repaint();
        }
    }

    /// What a test needs to aim: the placed images with their corners in window points, the
    /// picks, the queue length (zero once every event reached egui) and the view.
    fn ui_state(&self) -> Value {
        let corner = |p: craft_behavior::kurbo::Point| {
            let at = self
                .view
                .world_to_screen(stencilcraft_geom::Point::new(p.x, p.y));
            json!([at.x, at.y])
        };
        let images: Vec<Value> = self
            .engine
            .doc
            .images
            .iter()
            .map(|image| {
                json!({
                    "id": image.id,
                    "x_mm": image.x_mm,
                    "y_mm": image.y_mm,
                    "width_mm": image.width_mm,
                    "height_mm": image.height_mm,
                    "rotation_deg": image.rotation_deg,
                    "corners": image.corners().map(corner),
                })
            })
            .collect();
        json!({
            "images": images,
            "selected_image": self.selected_image,
            "selected_shapes": self.selected_shapes,
            "box_part": format!("{:?}", self.box_part),
            "pending_events": self.synthetic_events.len() + usize::from(self.synthetic_settle),
            "view": {"zoom": self.view.zoom, "pan_mm": [self.view.pan_mm.x, self.view.pan_mm.y]},
        })
    }
}
