//! Sending a plot to a cutter on a serial (COM) port with a chosen baud rate and flow control.
//!
//! craft-machine's `SerialTransport` takes a path and a baud rate only and gives up when a
//! write waits longer than five seconds, while a cutter with flow control holds the computer
//! off for as long as its buffer is full. So the port is handled here, as a craft-machine
//! `Transport`; the bytes still come from craft-machine's encoders.

use std::sync::atomic::AtomicBool;

use craft_machine::{Capabilities, CutProgram, MachineError, ProtocolId, SendReport};

/// The baud rate used when none is given.
pub const DEFAULT_BAUD: u32 = 9600;

/// How the cutter tells the computer to wait.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SerialFlow {
    #[default]
    None,
    /// RTS/CTS lines.
    Hardware,
    /// XON/XOFF bytes.
    Software,
}

/// A serial port this computer has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialPortEntry {
    /// The name that opens it, such as `COM3` or `/dev/ttyUSB0`.
    pub port: String,
    /// What a USB adapter calls itself.
    pub product: Option<String>,
    /// What the system says is on the port, to notice when the name passes to another device.
    /// Ports without a USB serial number can look alike.
    pub identity: String,
}

/// Windows opens COM3 and \\.\COM3 as the same port. Leave other paths alone.
pub fn same_serial_port(a: &str, b: &str) -> bool {
    a == b || (cfg!(windows) && same_windows_com_port(a, b))
}

fn same_windows_com_port(a: &str, b: &str) -> bool {
    fn number(name: &str) -> Option<&str> {
        let name = name
            .strip_prefix(r"\\.\")
            .or_else(|| name.strip_prefix(r"\\?\"))
            .unwrap_or(name);
        let (prefix, digits) = name.split_at_checked(3)?;
        (prefix.eq_ignore_ascii_case("COM")
            && !digits.is_empty()
            && digits.bytes().all(|c| c.is_ascii_digit()))
        .then_some(digits)
    }

    number(a).is_some_and(|n| number(b) == Some(n))
}

/// Refuse when `port` no longer holds the device `expected` names.
pub fn check_serial_identity(
    port: &str,
    expected: &str,
    ports: &[SerialPortEntry],
) -> Result<(), MachineError> {
    if ports
        .iter()
        .any(|p| same_serial_port(&p.port, port) && p.identity == expected)
    {
        return Ok(());
    }
    Err(MachineError::Config(format!(
        "The device on {port} is not the one this job was prepared for, or it is gone, so nothing \
         was written to it. Check which cutter is connected, then list the serial ports again."
    )))
}

/// Whether the app may send this machine's jobs to a serial port: the HP-GL and DMPL cutters,
/// whose stream goes out as it is.
pub fn serial_capable(caps: &Capabilities) -> bool {
    caps.encodable() && matches!(caps.protocol, ProtocolId::Hpgl | ProtocolId::Dmpl)
}

/// The port of a device written `serial:PORT`; `None` for any other device.
pub fn serial_port(device: &str) -> Result<Option<&str>, MachineError> {
    let Some(port) = device.trim().strip_prefix("serial:") else {
        return Ok(None);
    };
    let port = port.trim();
    if port.is_empty() {
        return Err(MachineError::Config(
            "`serial:` needs a port, for example serial:COM3 or serial:/dev/ttyUSB0".into(),
        ));
    }
    // The CLI writes `serial:PATH@BAUD`; here the rate is its own setting.
    if port
        .rsplit_once('@')
        .is_some_and(|(_, rate)| rate.parse::<u32>().is_ok())
    {
        return Err(MachineError::Config(format!(
            "`{port}` ends in a baud rate; write `serial:PORT` and give the rate as `serial.baud`"
        )));
    }
    Ok(Some(port))
}

/// The serial ports of this computer. Nothing is opened.
#[cfg(all(feature = "serial-port", not(target_arch = "wasm32")))]
pub fn list_serial_ports() -> Result<Vec<SerialPortEntry>, MachineError> {
    let found = serialport::available_ports()
        .map_err(|e| MachineError::Transport(format!("Could not list serial ports: {e}")))?;
    let mut ports: Vec<_> = found
        .into_iter()
        .map(|info| {
            let identity = match &info.port_type {
                serialport::SerialPortType::UsbPort(usb) => format!(
                    "usb {:04x}:{:04x} serial={} product={}",
                    usb.vid,
                    usb.pid,
                    usb.serial_number.as_deref().unwrap_or_default(),
                    usb.product.as_deref().unwrap_or_default(),
                ),
                other => format!("{other:?}"),
            };
            SerialPortEntry {
                port: info.port_name,
                product: match info.port_type {
                    serialport::SerialPortType::UsbPort(usb) => usb.product,
                    _ => None,
                },
                identity,
            }
        })
        .collect();
    // Shorter names first, so COM2 comes before COM10.
    ports.sort_by(|a, b| (a.port.len(), &a.port).cmp(&(b.port.len(), &b.port)));
    Ok(ports)
}

/// The serial ports of this computer. This build has no serial support.
#[cfg(not(all(feature = "serial-port", not(target_arch = "wasm32"))))]
pub fn list_serial_ports() -> Result<Vec<SerialPortEntry>, MachineError> {
    Err(not_built_in())
}

/// Open `port` and write `program` to it. Returns once the port driver has passed everything
/// on, which does not mean the cutter has finished.
#[cfg(all(feature = "serial-port", not(target_arch = "wasm32")))]
pub fn send_serial(
    caps: &Capabilities,
    port: &str,
    baud: u32,
    flow: SerialFlow,
    program: &CutProgram,
    cancel: &AtomicBool,
) -> Result<SendReport, MachineError> {
    let mut link = device::SerialLink::open(port, baud, flow, cancel)?;
    craft_machine::protocol_for(caps.protocol).send(
        &mut link,
        caps,
        program,
        &mut craft_machine::NoHooks,
    )
}

/// Open `port` and write `program` to it. This build has no serial support.
#[cfg(not(all(feature = "serial-port", not(target_arch = "wasm32"))))]
pub fn send_serial(
    _caps: &Capabilities,
    _port: &str,
    _baud: u32,
    _flow: SerialFlow,
    _program: &CutProgram,
    _cancel: &AtomicBool,
) -> Result<SendReport, MachineError> {
    Err(not_built_in())
}

#[cfg(not(all(feature = "serial-port", not(target_arch = "wasm32"))))]
fn not_built_in() -> MachineError {
    MachineError::Config("Serial support is disabled in this build".into())
}

/// The write loop, apart from the port so it can be tested without one.
#[cfg(any(test, all(feature = "serial-port", not(target_arch = "wasm32"))))]
mod pump {
    use std::io::{Error, ErrorKind};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    /// Most bytes handed over in one write.
    const CHUNK: usize = 256;
    /// No more is written while this much is still waiting in the driver, so a write never
    /// blocks on a full buffer and Cancel stays responsive.
    const QUEUE_LIMIT: usize = 512;

    /// The sending side of a port.
    pub trait Line {
        /// Bytes written but still waiting in the driver.
        fn queued(&mut self) -> std::io::Result<usize>;
        /// Write some of `data` and say how much.
        fn push(&mut self, data: &[u8]) -> std::io::Result<usize>;
        /// Wait a moment for the cutter to take more.
        fn pause(&mut self);
        /// Drop what still waits in the driver.
        fn discard(&mut self) -> std::io::Result<()>;
    }

    /// Why a job did not all go out, after `sent` bytes were written.
    #[derive(Debug)]
    pub enum Stop {
        Cancelled { sent: usize },
        Stalled { sent: usize },
        Failed { sent: usize, error: Error },
    }

    /// Discard the output still waiting for a job of `total` bytes to `port` that did not all
    /// go out, and say what may have reached the cutter.
    pub fn give_up(
        line: &mut dyn Line,
        stop: Stop,
        total: usize,
        port: &str,
        stall: Duration,
    ) -> String {
        let discarded = line.discard();
        let (reason, sent) = match stop {
            Stop::Cancelled { sent } => ("Sending was cancelled".to_string(), sent),
            Stop::Stalled { sent } => (
                format!(
                    "The cutter took no data for {} seconds. Check the baud rate and flow \
                     control against the cutter's settings",
                    stall.as_secs()
                ),
                sent,
            ),
            Stop::Failed { sent, error } => (format!("{port}: {error}"), sent),
        };
        let rest = match discarded {
            Ok(()) => {
                "Part of the job may already be in the cutter: check it before sending again."
                    .to_string()
            }
            Err(error) => format!(
                "The output still waiting in the port driver could not be discarded ({error}), \
                 so more of the job may still reach the cutter: stop it at its panel and check \
                 it before sending again."
            ),
        };
        format!("{reason}, after {sent} of {total} bytes went to the port. {rest}")
    }

    /// Write all of `data` and wait for the driver to pass it on. A full buffer or a write
    /// that times out means the cutter is holding the computer off: it is retried until
    /// nothing has moved for `stall`.
    pub fn pump(
        line: &mut dyn Line,
        data: &[u8],
        cancel: &AtomicBool,
        stall: Duration,
    ) -> Result<(), Stop> {
        let mut sent = 0usize;
        let mut before = 0usize;
        let mut moved = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Stop::Cancelled { sent });
            }
            let queued = line
                .queued()
                .map_err(|error| Stop::Failed { sent, error })?;
            let rest = data.get(sent..).unwrap_or_default();
            if rest.is_empty() && queued == 0 {
                return Ok(());
            }
            if queued < before {
                moved = Instant::now();
            }
            before = queued;
            if !rest.is_empty() && queued <= QUEUE_LIMIT {
                match line.push(rest.get(..CHUNK).unwrap_or(rest)) {
                    Ok(0) => {}
                    Ok(n) => {
                        sent = sent.saturating_add(n).min(data.len());
                        before = queued.saturating_add(n);
                        moved = Instant::now();
                        continue;
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock
                        ) => {}
                    Err(error) => return Err(Stop::Failed { sent, error }),
                }
            }
            if moved.elapsed() >= stall {
                return Err(Stop::Stalled { sent });
            }
            line.pause();
        }
    }
}

#[cfg(all(feature = "serial-port", not(target_arch = "wasm32")))]
mod device {
    use std::io::Write as _;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use craft_machine::{MachineError, Transport};

    use super::SerialFlow;
    use super::pump::{Line, give_up, pump};

    /// How long one write may block before Cancel is looked at again.
    const WRITE_WAIT: Duration = Duration::from_millis(500);
    /// Pause while the driver's buffer is full.
    const POLL: Duration = Duration::from_millis(10);
    /// Give up when the cutter has taken nothing for this long.
    const STALL: Duration = Duration::from_secs(120);

    pub struct SerialLink<'a> {
        port: Box<dyn serialport::SerialPort>,
        name: String,
        cancel: &'a AtomicBool,
    }

    impl<'a> SerialLink<'a> {
        pub fn open(
            path: &str,
            baud: u32,
            flow: SerialFlow,
            cancel: &'a AtomicBool,
        ) -> Result<Self, MachineError> {
            let flow = match flow {
                SerialFlow::None => serialport::FlowControl::None,
                SerialFlow::Hardware => serialport::FlowControl::Hardware,
                SerialFlow::Software => serialport::FlowControl::Software,
            };
            let mut port = serialport::new(path, baud)
                .flow_control(flow)
                // Windows leaves DTR low unless asked, and some adapters wait for it.
                .dtr_on_open(true)
                .timeout(WRITE_WAIT)
                .open()
                .map_err(|e| {
                    MachineError::Transport(format!(
                        "Could not open serial port {path}. Check that the cutter is on, that no \
                         other program uses the port, and on Linux that your user may open it \
                         (often the dialout or uucp group). ({e})"
                    ))
                })?;
            // Windows also drops RTS when it does not do the flow control.
            if flow != serialport::FlowControl::Hardware {
                let _ = port.write_request_to_send(true);
            }
            Ok(Self {
                port,
                name: format!("serial:{path}@{baud}"),
                cancel,
            })
        }
    }

    impl Line for Box<dyn serialport::SerialPort> {
        fn queued(&mut self) -> std::io::Result<usize> {
            let bytes = self.bytes_to_write().map_err(std::io::Error::from)?;
            Ok(usize::try_from(bytes).unwrap_or(usize::MAX))
        }

        fn push(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.write(data)
        }

        fn pause(&mut self) {
            std::thread::sleep(POLL);
        }

        fn discard(&mut self) -> std::io::Result<()> {
            self.clear(serialport::ClearBuffer::Output)
                .map_err(std::io::Error::from)
        }
    }

    impl Transport for SerialLink<'_> {
        fn write(&mut self, data: &[u8]) -> Result<usize, MachineError> {
            let Err(stop) = pump(&mut self.port, data, self.cancel, STALL) else {
                return Ok(data.len());
            };
            // What still waits in the driver must not go out after the job was given up.
            Err(MachineError::Transport(give_up(
                &mut self.port,
                stop,
                data.len(),
                &self.name,
                STALL,
            )))
        }

        /// Plot streams ask the cutter nothing.
        fn read(&mut self, _buf: &mut [u8]) -> Result<usize, MachineError> {
            Ok(0)
        }

        fn interactive(&self) -> bool {
            false
        }

        fn describe(&self) -> String {
            self.name.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pump::{Line, Stop, give_up, pump};
    use super::{SerialPortEntry, check_serial_identity};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn windows_com_aliases_preserve_the_device_check() {
        let ports = [SerialPortEntry {
            port: "COM13".into(),
            identity: "original".into(),
            product: None,
        }];
        for alias in [r"\\.\COM13", "com13", r"\\?\Com13"] {
            assert!(super::same_windows_com_port("COM13", alias));
            assert_eq!(
                check_serial_identity(alias, "original", &ports).is_ok(),
                cfg!(windows)
            );
            assert!(check_serial_identity(alias, "replacement", &ports).is_err());
        }
        assert!(!super::same_serial_port("COM13", "COM3"));
        assert!(!super::same_serial_port("/dev/ttyUSB0", "/dev/ttyusb0"));
    }

    /// A cutter that takes a few bytes at a time and times out every other write.
    #[derive(Default)]
    struct Slow {
        received: Vec<u8>,
        queued: usize,
        writes: usize,
        /// The driver refuses to discard its output.
        stuck: bool,
    }

    impl Line for Slow {
        fn queued(&mut self) -> std::io::Result<usize> {
            Ok(self.queued)
        }

        fn push(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.writes += 1;
            if self.writes.is_multiple_of(2) {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            let n = data.len().min(100);
            self.received.extend_from_slice(&data[..n]);
            self.queued += n;
            Ok(n)
        }

        fn pause(&mut self) {
            self.queued = self.queued.saturating_sub(70);
        }

        fn discard(&mut self) -> std::io::Result<()> {
            if self.stuck {
                return Err(std::io::ErrorKind::Unsupported.into());
            }
            self.queued = 0;
            Ok(())
        }
    }

    #[test]
    fn a_slow_cutter_gets_every_byte_once_and_cancel_stops_the_job() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let cancel = AtomicBool::new(false);
        let mut line = Slow::default();
        pump(&mut line, &data, &cancel, Duration::from_secs(60)).unwrap();
        assert_eq!(line.received, data);
        assert_eq!(line.queued, 0, "the driver passed everything on");

        cancel.store(true, Ordering::Relaxed);
        let mut line = Slow::default();
        let stop = pump(&mut line, &data, &cancel, Duration::from_secs(60)).unwrap_err();
        assert!(matches!(stop, Stop::Cancelled { sent: 0 }));
        assert!(line.received.is_empty());
    }

    #[test]
    fn a_failed_discard_is_reported_and_another_device_is_refused() {
        for stuck in [false, true] {
            let mut line = Slow {
                queued: 9,
                stuck,
                ..Slow::default()
            };
            let stop = Stop::Cancelled { sent: 9 };
            let message = give_up(&mut line, stop, 20, "serial:COM3", Duration::from_secs(1));
            assert_eq!(message.contains("could not be discarded"), stuck);
        }

        let ports = [SerialPortEntry {
            port: "COM3".into(),
            product: None,
            identity: "usb 0001:0002 serial=A product=".into(),
        }];
        let check = |port, expected| check_serial_identity(port, expected, &ports);
        assert!(check("COM3", "usb 0001:0002 serial=A product=").is_ok());
        assert!(check("COM3", "usb 0001:0002 serial=B product=").is_err());
        assert!(check("COM4", "usb 0001:0002 serial=A product=").is_err());
    }
}
