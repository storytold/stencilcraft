//! Send › Network plotter: a plotter, print server or serial-to-Ethernet bridge at a typed
//! `HOST:PORT`, for machines the Send tab has no USB or Bluetooth connection to.

use craft_theme::TypeRole;
use craft_ui::buttons::Button;
use craft_ui::choice::Checkbox;
use craft_ui::contract::{Bind, Entry, Props as _, Show as _};
use craft_ui::display::{Divider, Text};
use craft_ui::pickers::Select;
use craft_ui::text::TextField;
use eframe::egui;
use stencilcraft_engine::HardwareCommand;
use stencilcraft_machine::{Capabilities, Mat};

use crate::{StencilApp, i18n};

/// Whether the Send tab shows the network section: the engine's rule, and not in a browser,
/// which has no raw sockets.
pub fn network_capable(caps: &Capabilities) -> bool {
    !cfg!(target_arch = "wasm32") && stencilcraft_machine::network_capable(caps)
}

impl StencilApp {
    /// Whether the chosen machine is reached by a typed network address only.
    pub(crate) fn network_machine(&self) -> bool {
        crate::machine_catalog::caps(self.send.model)
            .is_some_and(|c| !crate::machine_catalog::direct(c) && network_capable(c))
    }

    /// The jobs a cut sends to the chosen machine, over the network or its direct connection.
    pub(crate) fn chosen_jobs(
        &self,
        send: bool,
    ) -> Vec<(stencilcraft_doc::Document, HardwareCommand)> {
        if self.network_machine() {
            self.network_jobs(send)
        } else {
            self.send_jobs(send)
        }
    }

    /// The network cut (or validation, when `send` is false) of the whole design.
    pub fn network_cut_command(&self, send: bool) -> HardwareCommand {
        let mut command = self.cut_command(send);
        if let HardwareCommand::Cut {
            location,
            mat,
            bluetooth,
            depth,
            tool,
            holder,
            order,
            interior_first,
            overcut_mm,
            weld,
            track_enhancing,
            clip_inset_mm,
            ..
        } = &mut command
        {
            let typed = self.send.network_address.trim();
            *location = if typed.starts_with("tcp:") {
                typed.to_owned()
            } else {
                format!("tcp://{typed}")
            };
            // This section offers none of these, so nothing left over from another cutter
            // applies. These machines show no cut border, so nothing is clipped either.
            *mat = Mat::None;
            *bluetooth = None;
            *depth = None;
            *tool = None;
            *holder = 1;
            *order = None;
            *interior_first = true;
            *overcut_mm = 0.0;
            *weld = false;
            *track_enhancing = false;
            *clip_inset_mm = None;
        }
        command
    }

    pub(crate) fn network_jobs(
        &self,
        send: bool,
    ) -> Vec<(stencilcraft_doc::Document, HardwareCommand)> {
        self.jobs_for_command(self.network_cut_command(send))
    }

    /// The address, the settings `caps` takes from the app, and the validate and send buttons.
    pub fn network_send_ui(&mut self, ui: &mut egui::Ui, caps: &Capabilities) {
        Divider::horizontal().show(ui);
        let _ = Text::new(i18n::t("Network plotter"))
            .role(TypeRole::BodyStrong)
            .show(ui);
        let label = i18n::t("Plotter address (host:port)");
        let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
        let _ = TextField::new(label, Bind::bound(&mut self.send.network_address))
            .placeholder("192.168.1.20:9100")
            .id_salt("send-network-address")
            .show(ui);

        let actions = [
            Entry::new(false, i18n::t("Cut")),
            Entry::new(true, i18n::t("Draw with pen")),
        ];
        let action = i18n::t("Action");
        let _ = Text::new(action.clone()).role(TypeRole::Label).show(ui);
        let _ = Select::new(action, Bind::bound(&mut self.send.draw), &actions)
            .id_salt("send-network-action")
            .show(ui);
        for (label, id, range, value) in [
            (
                "Pressure",
                "send-network-pressure",
                caps.force.as_ref(),
                &mut self.send.pressure_override,
            ),
            (
                "Speed",
                "send-network-speed",
                caps.speed.as_ref(),
                &mut self.send.speed_override,
            ),
        ] {
            let Some(range) = range else { continue };
            let Ok(min) = u8::try_from(range.min) else {
                continue;
            };
            let max = u8::try_from(range.max).unwrap_or(u8::MAX);
            *value = (*value).clamp(min, max);
            let label = i18n::t(label);
            let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
            crate::panels::number_u8(ui, id, &label, value, min..=max);
        }
        let panel_only = match (caps.force.is_some(), caps.speed.is_some()) {
            (false, false) => {
                Some("Set force and speed on the plotter's panel; they are not sent.")
            }
            (false, true) => Some("Set force on the plotter's panel; it is not sent."),
            (true, false) => Some("Set speed on the plotter's panel; it is not sent."),
            (true, true) => None,
        };
        if let Some(note) = panel_only {
            let _ = Text::new(i18n::t(note)).show(ui);
        }
        let max_passes = if caps.multi_pass { 10 } else { 1 };
        self.send.passes = self.send.passes.clamp(1, max_passes);
        let passes = i18n::t("Passes");
        let _ = Text::new(passes.clone()).role(TypeRole::Label).show(ui);
        crate::panels::number_u8(
            ui,
            "send-network-passes",
            &passes,
            &mut self.send.passes,
            1..=max_passes,
        );
        let _ = Checkbox::new(Bind::bound(&mut self.send.mirror))
            .label(i18n::t("Mirror on material"))
            .id_salt("send-network-mirror")
            .show(ui);

        let grouped = self.send.mode != crate::send_modes::SendMode::Standard;
        let _ = Text::new(i18n::t(if grouped {
            "Load the material and selected tool. Only enabled rows will be sent, using each row’s settings."
        } else {
            "Load the material and selected tool. The action applies to all visible paths."
        })).show(ui);
        let (included, total) = crate::machine_catalog::make_export_counts(&self.engine.doc);
        if included < total {
            let _ = Text::new(i18n::t(
                "The network cut can include paths that Export leaves out.",
            ))
            .show(ui);
        }
        let ready = !self.send.network_address.trim().is_empty()
            && (!grouped
                || self
                    .send
                    .rows
                    .iter()
                    .any(|row| row.enabled && row.shapes > 0));
        for (label, send) in [
            ("Validate network cut", false),
            ("Send cut over network", true),
        ] {
            if Button::new(i18n::t(label))
                .enabled(ready)
                .id_salt(("send-network", send))
                .show(ui)
                .clicked()
            {
                let jobs = self.network_jobs(send);
                self.start_hardware_jobs(jobs, crate::framework::root_wake(ui.ctx()));
            }
        }
        self.send_queue_ui(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stencilcraft_engine::Command;

    #[test]
    fn a_queued_network_job_keeps_its_address_when_all_usb_cutters_are_chosen() {
        let mut app = StencilApp::new(None);
        app.send.model = "generic-hpgl";
        app.send.network_address = "192.168.1.20:9100".into();
        app.run_command(Command::ShapeAddRect {
            x: 10.0,
            y: 10.0,
            width: 30.0,
            height: 20.0,
        });
        app.queue_current(1);

        app.send.model = "cameo-4";
        app.send.devices = vec![
            ("1-1".into(), "cameo-4".into(), "Cameo 4".into()),
            ("1-2".into(), "cameo-4".into(), "Cameo 4".into()),
        ];
        app.send.all_cutters = true;
        let jobs = app.for_all_cutters(app.queue_jobs());
        assert_eq!(jobs.len(), 1);
        assert!(matches!(
            &jobs[0].1,
            HardwareCommand::Cut { location, model, .. }
                if location == "tcp://192.168.1.20:9100" && model == "generic-hpgl"
        ));
    }

    #[test]
    fn an_interrupted_queue_keeps_the_unsent_jobs_in_order() {
        let mut app = StencilApp::new(None);
        app.run_command(Command::ShapeAddRect {
            x: 10.0,
            y: 10.0,
            width: 30.0,
            height: 20.0,
        });
        app.send.network_address = "192.168.1.20:9100".into();
        for (title, model) in [
            ("Alpha", "cameo-4"),
            ("Bravo", "generic-hpgl"),
            ("Charlie", "cameo-4"),
        ] {
            app.engine.doc.meta.title = title.into();
            app.send.model = model;
            app.queue_current(1);
        }
        app.send.model = "cameo-4";
        app.send.devices = vec![
            ("1-1".into(), "cameo-4".into(), "Cameo 4".into()),
            ("1-2".into(), "cameo-4".into(), "Cameo 4".into()),
        ];
        app.send.all_cutters = true;
        let names = |app: &StencilApp| {
            app.queue_plan()
                .into_iter()
                .map(|q| q.name)
                .collect::<Vec<_>>()
        };
        // Stands in for the cutters: the first `ok` jobs go through, the next one fails.
        let send = |app: &mut StencilApp, ok: usize, part_way: bool| {
            app.send.queue_sent = Some(app.queue_plan());
            let jobs = crate::send_modes::queued_jobs(&app.queue_plan());
            let mut calls = 0;
            let result = crate::run_jobs(
                &Default::default(),
                &app.send.handover,
                jobs,
                |_, _, handed_over| {
                    calls += 1;
                    if calls > ok {
                        *handed_over = part_way;
                        return Err("connection lost".into());
                    }
                    Ok(stencilcraft_engine::Effect::Hardware(
                        serde_json::json!({"sent": true}),
                    ))
                },
            );
            assert!(result.is_err());
            app.settle_queue()
        };

        // The network job cannot connect: it and the jobs after it stay, and are not copied to
        // the cutters a second time.
        send(&mut app, 1, false);
        assert_eq!(names(&app), ["Bravo", "Charlie", "Alpha", "Charlie"]);
        // It breaks off part way: it leaves the queue and is named.
        let lines = send(&mut app, 0, true);
        assert_eq!(names(&app), ["Charlie", "Alpha", "Charlie"]);
        assert!(lines.iter().any(|line| line.contains("Bravo")));
    }
}
