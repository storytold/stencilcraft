//! Send › Serial port: an HP-GL or DMPL cutter on a COM port (RS-232, or a USB adapter that
//! shows up as one), with its baud rate and flow control.

use craft_theme::TypeRole;
use craft_ui::buttons::Button;
use craft_ui::contract::{Bind, Entry, Props as _, Show as _};
use craft_ui::display::{Divider, Text};
use craft_ui::pickers::Select;
use craft_ui::text::TextField;
use eframe::egui;
use stencilcraft_engine::HardwareCommand;
use stencilcraft_engine::hardware::SerialSettings;
use stencilcraft_machine::{Capabilities, SerialFlow, same_serial_port};

use crate::{StencilApp, i18n};

/// The baud rates offered; sign cutters name one of these in their manual or panel menu.
const BAUD_RATES: [u32; 8] = [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200];

/// Whether the Send tab shows the serial section: the machine's rule, in a build with serial
/// support and not in a browser.
pub fn serial_capable(caps: &Capabilities) -> bool {
    cfg!(all(feature = "serial", not(target_arch = "wasm32")))
        && stencilcraft_machine::serial_capable(caps)
}

impl StencilApp {
    fn serial_identity(&self, port: &str) -> Option<&String> {
        self.send
            .serial_devices
            .iter()
            .find_map(|(name, identity)| same_serial_port(name, port).then_some(identity))
    }

    /// The serial cut (or validation, when `send` is false) of the whole design.
    pub fn serial_cut_command(&self, send: bool) -> HardwareCommand {
        let port = self.send.serial_port.trim();
        let location = format!("serial:{port}");
        let identity = self.serial_identity(port).cloned();
        let mut command = self.plotter_cut_command(send, location);
        if let HardwareCommand::Cut { serial, .. } = &mut command {
            *serial = Some(SerialSettings {
                baud: self.send.serial_baud,
                flow: self.send.serial_flow,
                identity,
            });
        }
        command
    }

    /// Remember what is on the chosen port, unless that is already known, so every row of this
    /// send and every later one is checked against the same device.
    fn bind_serial_port(&mut self) {
        let port = self.send.serial_port.trim();
        if self.serial_identity(port).is_some() {
            return;
        }
        // A list that cannot be read leaves the port unchecked; opening it reports what is wrong.
        let found = stencilcraft_machine::list_serial_ports()
            .ok()
            .and_then(|ports| ports.into_iter().find(|p| same_serial_port(&p.port, port)));
        if let Some(found) = found {
            self.send.serial_devices.insert(found.port, found.identity);
        }
    }

    /// The port, its line settings, and the validate and send buttons. `rows_ready` is false
    /// when a by-colour or by-layer send has no row to send.
    pub(crate) fn serial_send_ui(&mut self, ui: &mut egui::Ui, rows_ready: bool) {
        Divider::horizontal().show(ui);
        let _ = Text::new(i18n::t("Serial port"))
            .role(TypeRole::BodyStrong)
            .show(ui);
        if Button::new(i18n::t("Find serial ports"))
            .id_salt("send-serial-find")
            .show(ui)
            .clicked()
        {
            self.start_hardware(
                HardwareCommand::SerialPorts,
                crate::framework::root_wake(ui.ctx()),
            );
        }
        if !self.send.serial_ports.is_empty() {
            let ports: Vec<Entry<String>> = self
                .send
                .serial_ports
                .iter()
                .map(|(port, label)| Entry::new(port.clone(), label.clone()))
                .collect();
            let label = i18n::t("Ports found");
            let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
            let _ = Select::new(label, Bind::bound(&mut self.send.serial_port), &ports)
                .id_salt("send-serial-found")
                .show(ui);
        }
        let label = i18n::t("Port name");
        let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
        let _ = TextField::new(label, Bind::bound(&mut self.send.serial_port))
            .placeholder(if cfg!(windows) {
                "COM3"
            } else {
                "/dev/ttyUSB0"
            })
            .id_salt("send-serial-port")
            .show(ui);
        let rates: Vec<_> = BAUD_RATES
            .iter()
            .map(|&rate| Entry::new(rate, rate.to_string()))
            .collect();
        let label = i18n::t("Baud rate");
        let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
        let _ = Select::new(label, Bind::bound(&mut self.send.serial_baud), &rates)
            .id_salt("send-serial-baud")
            .show(ui);
        let flows = [
            Entry::new(SerialFlow::None, i18n::t("None")),
            Entry::new(SerialFlow::Hardware, i18n::t("Hardware (RTS/CTS)")),
            Entry::new(SerialFlow::Software, i18n::t("Software (XON/XOFF)")),
        ];
        let label = i18n::t("Flow control");
        let _ = Text::new(label.clone()).role(TypeRole::Label).show(ui);
        let _ = Select::new(label, Bind::bound(&mut self.send.serial_flow), &flows)
            .id_salt("send-serial-flow")
            .show(ui);
        let _ = Text::new(i18n::t(
            "Use the baud rate and flow control set on the cutter.",
        ))
        .show(ui);

        let ready = rows_ready && !self.send.serial_port.trim().is_empty();
        for (label, send) in [
            ("Validate serial cut", false),
            ("Send cut to serial port", true),
        ] {
            if Button::new(i18n::t(label))
                .enabled(ready)
                .id_salt(("send-serial", send))
                .show(ui)
                .clicked()
            {
                if send {
                    self.bind_serial_port();
                }
                let jobs = self.jobs_for_command(self.serial_cut_command(send));
                self.start_hardware_jobs(jobs, crate::framework::root_wake(ui.ctx()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_serial_port_keeps_the_listed_identity() {
        let mut app = StencilApp::new(None);
        app.send.model = "generic-hpgl";
        app.send
            .serial_devices
            .insert("COM13".into(), "original".into());
        for port in ["COM13", r"\\.\com13", "COM14"] {
            app.send.serial_port = port.into();
            let HardwareCommand::Cut {
                serial: Some(settings),
                ..
            } = app.serial_cut_command(true)
            else {
                panic!("expected a serial cut");
            };
            let known = port == "COM13" || (cfg!(windows) && port == r"\\.\com13");
            assert_eq!(settings.identity.as_deref(), known.then_some("original"));
        }
    }
}
