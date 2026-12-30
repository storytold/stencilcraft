//! Experimental LOKLiK iCraft support: Grbl_ESP32 G-code over USB serial.
//!
//! Public evidence (jmscnc.com/kilkol, June 2026) shows the controller runs
//! Grbl_ESP32 1.3a (`Using machine:LOKLiK_iCraft`) at 115200 baud over USB
//! serial, with X/Y motion and a Z-axis blade carriage. The blade is up at
//! Z0 and plunges with negative Z; on the spring holder Z plunge is cutting
//! pressure. This module keeps the profile app-owned while it is experimental.

use std::sync::LazyLock;

use craft_gcode::grbl::{self, Ack, State};
use craft_machine::{
    Capabilities, Command, CutJob, CutProgram, CutSettings, DriverEvent, Framing, MachineDriver,
    MachineError, MachineStatus, PlotOptions, Range, SendReport, SessionHooks, Transport,
    apply_job_settings, validate,
};

/// Registry id of the LOKLiK iCraft profile.
pub const ICRAFT_ID: &str = "loklik-icraft";
/// Serial baud rate documented by the public boot capture.
pub const ICRAFT_SERIAL_BAUD: u32 = 115_200;
/// App-owned machine profiles layered over the shared craft-machine catalog.
pub const EXTRA_MACHINES_TOML: &str = include_str!("../machines-extra.toml");

/// Default pressure when a job leaves it unset: 10 x 0.01 mm = 0.10 mm plunge.
pub const DEFAULT_PRESSURE_STEP: u32 = 10;
/// Default speed when a job leaves it unset: 5 mm/s = 300 mm/min.
pub const DEFAULT_SPEED_STEP: u32 = 5;
/// One pressure step is 0.01 mm of Z plunge.
pub const PRESSURE_STEP_MM: f64 = 0.01;
/// One speed step is 1 mm/s (written as 60 mm/min to Grbl).
pub const SPEED_STEP_MM_PER_SEC: f64 = 1.0;
/// Feed used while moving the blade down into the material or back up.
const Z_PLUNGE_FEED_MM_PER_MIN: f64 = 300.0;
/// Reads to wait for one line's `ok`.
const ACK_READS: usize = 10;
/// Reads to wait for one status report.
const STATUS_READS: usize = 4;

static REGISTRY: LazyLock<Result<craft_machine::DeviceRegistry, MachineError>> =
    LazyLock::new(|| {
        if let Some(error) = craft_machine::DeviceRegistry::builtin_error() {
            return Err(error.clone());
        }
        craft_machine::DeviceRegistry::builtin().with_overrides(EXTRA_MACHINES_TOML)
    });

/// The shared catalog plus StencilCraft's own experimental profiles.
pub fn registry() -> &'static craft_machine::DeviceRegistry {
    static EMPTY: LazyLock<craft_machine::DeviceRegistry> =
        LazyLock::new(craft_machine::DeviceRegistry::default);
    REGISTRY.as_ref().unwrap_or(&EMPTY)
}

/// Why StencilCraft's extra machine table failed to load, if it did.
pub fn registry_error() -> Option<&'static MachineError> {
    REGISTRY.as_ref().err()
}

/// Whether this profile uses Grbl G-code over a USB serial port.
pub fn is_serial_gcode(caps: &Capabilities) -> bool {
    caps.id.eq_ignore_ascii_case(ICRAFT_ID)
}

/// Validate, apply job settings and encode for any profile. iCraft profiles
/// use the Z-axis blade encoder; every other profile is the shared driver.
pub fn dry_run(caps: &Capabilities, job: &CutJob) -> Result<CutProgram, MachineError> {
    if !is_serial_gcode(caps) {
        return craft_machine::dry_run(caps, job);
    }
    validate(caps, job)?;
    let job = apply_job_settings(caps, job)?;
    validate(caps, &job)?;
    encode(caps, &job)
}

/// One command of the Z-axis blade G-code program.
#[derive(Debug, Clone, Copy)]
struct BladeSettings {
    pressure_step: u32,
    speed_step: u32,
    passes: u32,
}

impl BladeSettings {
    fn from_operation(op: &craft_machine::Operation) -> Self {
        Self {
            pressure_step: op.settings.force.unwrap_or(DEFAULT_PRESSURE_STEP),
            speed_step: op.settings.speed.unwrap_or(DEFAULT_SPEED_STEP),
            passes: u32::from(op.settings.passes.clamp(1, craft_machine::MAX_PASSES)),
        }
    }

    fn feed_mm_per_min(self) -> f64 {
        f64::from(self.speed_step) * SPEED_STEP_MM_PER_SEC * 60.0
    }

    fn plunge_mm(self) -> f64 {
        f64::from(self.pressure_step) * PRESSURE_STEP_MM
    }
}

/// A coordinate with at most three decimals and no trailing zeros.
fn number(v: f64) -> String {
    let text = format!("{v:.3}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Encode a validated, job-settings-applied job as Grbl G-code that moves the
/// Z-axis blade. `G0 Z0` raises the blade, `G1 Z-<plunge>` presses it down.
fn encode(_caps: &Capabilities, job: &CutJob) -> Result<CutProgram, MachineError> {
    let Some(bb) = job.bbox() else {
        return Err(MachineError::Limit("job has no geometry".to_string()));
    };
    let mut commands: Vec<Command> = Vec::new();
    // Millimetres, absolute, XY plane, tool off, blade raised.
    for line in ["G21", "G90", "G17", "M5", "G0 Z0"] {
        commands.push(Command::Raw(line.to_string()));
    }
    if job.bbox_only {
        let settings = job
            .operations
            .first()
            .map(BladeSettings::from_operation)
            .unwrap_or(BladeSettings {
                pressure_step: DEFAULT_PRESSURE_STEP,
                speed_step: DEFAULT_SPEED_STEP,
                passes: 1,
            });
        emit_paths(&mut commands, &[bbox_rect(bb)], job, bb, settings);
    } else {
        for op in &job.operations {
            let settings = BladeSettings::from_operation(op);
            emit_paths(&mut commands, &op.paths, job, bb, settings);
        }
    }
    commands.push(Command::Raw("G0 Z0".to_string()));
    commands.push(Command::Raw("M5".to_string()));
    Ok(CutProgram {
        commands,
        bbox_mm: Some(bb),
        framing: Framing::Newline,
        registration_wait: None,
    })
}

/// The closed rectangle around a bounding box `(top, left, bottom, right)` in
/// the job's down-positive coordinates.
fn bbox_rect(bb: craft_machine::BBoxMm) -> Vec<(f64, f64)> {
    vec![
        (bb.1, bb.0),
        (bb.3, bb.0),
        (bb.3, bb.2),
        (bb.1, bb.2),
        (bb.1, bb.0),
    ]
}

fn emit_paths(
    commands: &mut Vec<Command>,
    paths: &[Vec<(f64, f64)>],
    job: &CutJob,
    bb: craft_machine::BBoxMm,
    settings: BladeSettings,
) {
    let feed = number(settings.feed_mm_per_min());
    let plunge = number(settings.plunge_mm());
    let z_feed = number(Z_PLUNGE_FEED_MM_PER_MIN);
    // G-code is y-up: flip about the design's bottom edge, then apply margins.
    let at = |(x, y): (f64, f64)| (x + job.origin_right_mm, bb.2 - y + job.origin_down_mm);
    let mut passes = 0u32;
    while passes < settings.passes {
        passes += 1;
        for path in paths {
            let Some(first) = path.first().filter(|_| path.len() >= 2) else {
                continue;
            };
            let (x, y) = at(*first);
            commands.push(Command::Raw("G0 Z0".to_string()));
            commands.push(Command::Raw(format!("G0 X{} Y{}", number(x), number(y))));
            commands.push(Command::Raw(format!("G1 Z-{plunge} F{z_feed}")));
            for point in path.iter().skip(1) {
                let (x, y) = at(*point);
                commands.push(Command::Raw(format!(
                    "G1 X{} Y{} F{feed}",
                    number(x),
                    number(y)
                )));
            }
            commands.push(Command::Raw("G0 Z0".to_string()));
        }
    }
}

/// Preview encoding for the desktop dry run: force and speed are clamped into
/// the catalog range and no area check runs, matching `craft-machine`.
pub fn encode_cut_for_caps(
    caps: &Capabilities,
    settings: &CutSettings,
    paths: &[Vec<(f64, f64)>],
    opts: &PlotOptions,
    bbox_only: bool,
) -> CutProgram {
    if !caps.encodable() {
        return CutProgram::default();
    }
    if !is_serial_gcode(caps) {
        return craft_machine::encode_cut_for_caps(caps, settings, paths, opts, bbox_only);
    }
    let clamp = |v: Option<u8>, r: &Option<Range>| -> Option<u8> {
        let r = r.as_ref()?;
        let lo = u8::try_from(r.min).unwrap_or(u8::MAX);
        let hi = u8::try_from(r.max).unwrap_or(u8::MAX);
        v.map(|v| v.clamp(lo, hi.max(lo)))
    };
    let mut adjusted = settings.clone();
    adjusted.pressure = clamp(adjusted.pressure, &caps.force);
    adjusted.speed = clamp(adjusted.speed, &caps.speed);
    adjusted.passes = adjusted.passes.clamp(1, craft_machine::MAX_PASSES);
    let job = adjusted.to_job(paths, opts, bbox_only);
    let job = apply_job_settings(caps, &job).unwrap_or(job);
    encode(caps, &job).unwrap_or_default()
}

/// A USB serial port seen on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialDevice {
    /// OS port name (`COM11`, `/dev/ttyUSB0`).
    pub port: String,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
}

impl SerialDevice {
    /// The `serial:PORT@BAUD` location hardware commands use.
    pub fn location(&self, baud: u32) -> String {
        format!("serial:{}@{baud}", self.port)
    }
}

/// USB serial ports currently attached. The iCraft's USB-serial bridge id is
/// not published, so callers list these as candidates when the iCraft is
/// selected rather than claiming a vendor match.
#[cfg(all(feature = "serial", not(target_arch = "wasm32")))]
pub fn list_usb_serial_devices() -> Result<Vec<SerialDevice>, MachineError> {
    let ports = serialport::available_ports()
        .map_err(|error| MachineError::Transport(format!("list serial ports: {error}")))?;
    let mut devices: Vec<SerialDevice> = ports
        .into_iter()
        .filter_map(|port| match port.port_type {
            serialport::SerialPortType::UsbPort(info) => Some(SerialDevice {
                port: port.port_name,
                vendor_id: Some(info.vid),
                product_id: Some(info.pid),
                manufacturer: info.manufacturer,
                product: info.product,
                serial_number: info.serial_number,
            }),
            _ => None,
        })
        .collect();
    devices.sort_by(|a, b| a.port.cmp(&b.port));
    Ok(devices)
}

#[cfg(not(all(feature = "serial", not(target_arch = "wasm32"))))]
pub fn list_usb_serial_devices() -> Result<Vec<SerialDevice>, MachineError> {
    Err(MachineError::Config(
        "Serial support is not built in: rebuild with --features serial".to_string(),
    ))
}

/// Parse a Grbl status report from `reply`.
fn parse_status_report(reply: &str) -> Option<MachineStatus> {
    let start = reply.find('<')?;
    let rest = reply.get(start..)?;
    let end = rest.find('>')?;
    let report = rest.get(..=end)?;
    match grbl::parse_status(report)? {
        State::Idle => Some(MachineStatus::Ready),
        State::Run | State::Jog | State::Home => Some(MachineStatus::Busy),
        State::Hold | State::Door => Some(MachineStatus::Paused),
        State::Alarm => Some(MachineStatus::Error("alarm".to_string())),
        State::Check => Some(MachineStatus::Unknown("Check".to_string())),
        State::Sleep => Some(MachineStatus::Unknown("Sleep".to_string())),
        State::Other(word) => Some(MachineStatus::Unknown(word)),
    }
}

/// Ask a Grbl controller for `?` and decode its status report.
pub fn grbl_status(transport: &mut dyn Transport) -> Result<MachineStatus, MachineError> {
    transport.write(&[grbl::STATUS_QUERY])?;
    let mut reply = String::new();
    let mut reads = 0usize;
    while reads < STATUS_READS {
        reads += 1;
        let mut buf = [0u8; 256];
        let n = transport.read(&mut buf)?;
        if let Some(chunk) = buf.get(..n) {
            reply.push_str(&String::from_utf8_lossy(chunk));
        }
        if let Some(status) = parse_status_report(&reply) {
            return Ok(status);
        }
    }
    Ok(MachineStatus::Unknown(reply.trim().to_string()))
}

/// Put the blade back up and switch the laser/spindle output off.
fn raise_blade(transport: &mut dyn Transport) {
    let _ = transport.write(b"G0 Z0\r\n");
    let _ = transport.write(b"M5\r\n");
}

/// The program stream framed with CRLF. The iCraft's modified Grbl_ESP32
/// firmware acknowledges CRLF-terminated lines but ignores bare-LF lines.
pub fn program_stream(program: &CutProgram) -> Vec<u8> {
    let mut out = Vec::new();
    for command in &program.commands {
        out.extend_from_slice(command.to_ascii().as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Stream the program line by line, waiting for each Grbl `ok`. On a refusal
/// or missing reply the blade is raised and the send stops with an error.
fn send(
    transport: &mut dyn Transport,
    program: &CutProgram,
    hooks: &mut dyn SessionHooks,
) -> Result<SendReport, MachineError> {
    let bytes = program_stream(program);
    let total = bytes.len();
    if !transport.interactive() {
        let bytes = transport.write(&bytes)?;
        hooks.event(DriverEvent::Sent { bytes, total });
        hooks.event(DriverEvent::Done);
        return Ok(SendReport {
            version: None,
            bytes,
        });
    }
    let mut written = 0usize;
    for command in &program.commands {
        let text = command.to_ascii();
        let line = format!("{text}\r\n");
        written = written.saturating_add(transport.write(line.as_bytes())?);
        let mut reply = String::new();
        let mut acked = false;
        let mut reads = 0usize;
        while reads < ACK_READS {
            reads += 1;
            let mut buf = [0u8; 128];
            let n = transport.read(&mut buf)?;
            if n == 0 {
                hooks.wait();
                continue;
            }
            if let Some(chunk) = buf.get(..n) {
                reply.push_str(&String::from_utf8_lossy(chunk));
            }
            match grbl::parse_ack(&reply) {
                Some(Ack::Rejected) => {
                    raise_blade(transport);
                    return Err(MachineError::Protocol(format!(
                        "controller rejected `{text}`: {}",
                        reply.trim()
                    )));
                }
                Some(Ack::Ok) => {
                    acked = true;
                    break;
                }
                None => {}
            }
        }
        if !acked {
            raise_blade(transport);
            return Err(MachineError::Protocol(format!(
                "no `ok` for `{text}`; blade raised"
            )));
        }
        hooks.event(DriverEvent::Sent {
            bytes: written,
            total,
        });
    }
    hooks.event(DriverEvent::Done);
    Ok(SendReport {
        version: None,
        bytes: written,
    })
}

/// The exact byte stream for a machine: the iCraft uses CRLF-framed G-code;
/// every other profile keeps the shared encoder's framing.
pub fn program_bytes(caps: &Capabilities, program: &CutProgram) -> Vec<u8> {
    if is_serial_gcode(caps) {
        program_stream(program)
    } else {
        program.to_stream()
    }
}

/// A machine bound to an open transport. Shared profiles use `craft-machine`'s
/// driver; the iCraft profile runs the Grbl blade session above.
pub struct Driver {
    inner: Inner,
}

enum Inner {
    Craft(MachineDriver),
    ICraft {
        caps: Capabilities,
        transport: Box<dyn Transport>,
    },
}

impl Driver {
    /// Bind a machine to an open transport. Nothing is sent.
    pub fn new(caps: Capabilities, transport: Box<dyn Transport>) -> Self {
        if is_serial_gcode(&caps) {
            Self {
                inner: Inner::ICraft { caps, transport },
            }
        } else {
            Self {
                inner: Inner::Craft(MachineDriver::new(caps, transport)),
            }
        }
    }

    /// Validate and encode only (no transport traffic).
    pub fn dry_run(&self, job: &CutJob) -> Result<CutProgram, MachineError> {
        match &self.inner {
            Inner::Craft(driver) => driver.dry_run(job),
            Inner::ICraft { caps, .. } => dry_run(caps, job),
        }
    }

    /// The deliberate hardware step: validate against the capabilities, then
    /// run the protocol's send session over the transport.
    pub fn send(
        &mut self,
        job: &CutJob,
        hooks: &mut dyn SessionHooks,
    ) -> Result<SendReport, MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.send(job, hooks),
            Inner::ICraft { caps, transport } => {
                let program = dry_run(caps, job)?;
                send(transport.as_mut(), &program, hooks)
            }
        }
    }

    pub fn status(&mut self) -> Result<MachineStatus, MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.status(),
            Inner::ICraft { transport, .. } => grbl_status(transport.as_mut()),
        }
    }

    pub fn pause(&mut self) -> Result<(), MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.pause(),
            Inner::ICraft { transport, .. } => transport.write(&[grbl::FEED_HOLD]).map(|_| ()),
        }
    }

    pub fn resume(&mut self) -> Result<(), MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.resume(),
            Inner::ICraft { transport, .. } => transport.write(&[grbl::CYCLE_START]).map(|_| ()),
        }
    }

    pub fn cancel(&mut self) -> Result<(), MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.cancel(),
            Inner::ICraft { transport, .. } => transport.write(&[grbl::SOFT_RESET]).map(|_| ()),
        }
    }

    pub fn close(&mut self) -> Result<(), MachineError> {
        match &mut self.inner {
            Inner::Craft(driver) => driver.close(),
            Inner::ICraft { transport, .. } => transport.close(),
        }
    }

    pub fn describe(&self) -> String {
        match &self.inner {
            Inner::Craft(driver) => driver.describe(),
            Inner::ICraft { caps, transport } => {
                format!("{} via {}", caps.id, transport.describe())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_machine::{CutOrder, MockTransport, OpKind, OpSettings, Operation};

    fn icraft() -> &'static Capabilities {
        registry()
            .by_id(ICRAFT_ID)
            .expect("loklik-icraft profile loads")
    }

    fn job(force: Option<u32>, speed: Option<u32>, passes: u8) -> CutJob {
        CutJob {
            operations: vec![Operation {
                kind: OpKind::Cut,
                holder: 1,
                paths: vec![vec![
                    (5.0, 5.0),
                    (15.0, 5.0),
                    (15.0, 15.0),
                    (5.0, 15.0),
                    (5.0, 5.0),
                ]],
                settings: OpSettings {
                    force,
                    speed,
                    passes,
                    ..OpSettings::default()
                },
                ..Operation::default()
            }],
            order: CutOrder::None,
            ..CutJob::default()
        }
    }

    #[test]
    fn profile_loads_as_an_experimental_gcode_blade_machine() {
        assert!(registry_error().is_none());
        let caps = icraft();
        assert!(caps.encodable());
        assert_eq!(caps.vendor, "LOKLiK");
        assert!(caps.roll_feed);
        assert!(is_serial_gcode(caps));
        assert!(caps.force.as_ref().is_some_and(|r| r.contains(10)));
        assert!(caps.speed.as_ref().is_some_and(|r| r.contains(5)));
    }

    #[test]
    fn encode_raises_the_blade_travels_plunges_and_cuts_at_the_mapped_feed() {
        let program = dry_run(icraft(), &job(Some(25), Some(10), 1)).expect("dry run");
        let lines = program.transcript();
        let at = |needle: &str| {
            lines
                .iter()
                .position(|line| line == needle)
                .unwrap_or_else(|| panic!("missing `{needle}` in {lines:#?}"))
        };
        assert_eq!(lines.first().map(String::as_str), Some("G21"));
        assert!(lines.contains(&"G90".to_string()));
        // First point y=5 flips to Y10 (bottom edge 15 minus 5).
        let travel = at("G0 X5 Y10");
        let plunge = at("G1 Z-0.25 F300");
        let cut = at("G1 X15 Y10 F600");
        assert!(travel < plunge && plunge < cut, "{lines:#?}");
        // The blade is raised before the next travel and at the end.
        assert_eq!(lines.last().map(String::as_str), Some("M5"));
        assert!(lines.iter().filter(|l| l.as_str() == "G0 Z0").count() >= 3);
        // G0 never moves X/Y while the blade is down; G1 X/Y only cuts down.
        let mut blade_down = false;
        for line in &lines {
            if line.starts_with("G1 Z-") {
                assert!(!blade_down, "{lines:#?}");
                blade_down = true;
            } else if line == "G0 Z0" {
                blade_down = false;
            } else if line.starts_with("G0 X") || line.starts_with("G1 X") {
                assert_eq!(blade_down, line.starts_with("G1 X"), "{lines:#?}");
            }
        }
    }

    #[test]
    fn defaults_and_passes_are_visible_and_out_of_range_values_are_refused() {
        let defaults = dry_run(icraft(), &job(None, None, 1)).expect("defaults");
        let text = defaults.transcript().join("\n");
        assert!(text.contains("G1 Z-0.1 F300"), "{text}");
        assert!(text.contains("F300"), "{text}");
        let twice = dry_run(icraft(), &job(Some(10), Some(5), 2)).expect("two passes");
        assert_eq!(
            twice
                .transcript()
                .iter()
                .filter(|l| l.starts_with("G1 Z-"))
                .count(),
            2
        );
        assert!(dry_run(icraft(), &job(Some(101), Some(5), 1)).is_err());
        assert!(dry_run(icraft(), &job(Some(10), Some(51), 1)).is_err());
        assert!(dry_run(icraft(), &job(Some(0), Some(5), 1)).is_err());
    }

    #[test]
    fn send_streams_lines_and_waits_for_acknowledgements() {
        let program = dry_run(icraft(), &job(Some(25), Some(10), 1)).expect("dry run");
        let count = program.commands.len();
        let acks = vec![b"ok\n".as_slice(); count];
        let mut transport = MockTransport::with_replies(&acks);
        let report =
            send(&mut transport, &program, &mut craft_machine::NoHooks).expect("scripted send");
        let expected = program_stream(&program);
        assert_eq!(report.bytes, expected.len());
        assert_eq!(transport.written, expected);
        // The iCraft firmware ignores bare-LF lines, so every line must end CRLF.
        assert!(
            !transport
                .written
                .windows(2)
                .any(|pair| pair[1] == b'\n' && pair[0] != b'\r'),
            "{}",
            String::from_utf8_lossy(&transport.written)
        );
        assert_eq!(
            transport
                .written
                .windows(2)
                .filter(|pair| pair == b"\r\n")
                .count(),
            program.commands.len()
        );
    }

    #[test]
    fn program_bytes_use_crlf_only_for_the_icraft() {
        let program = dry_run(icraft(), &job(Some(25), Some(10), 1)).expect("dry run");
        let icraft_bytes = program_bytes(icraft(), &program);
        assert!(icraft_bytes.starts_with(b"G21\r\n"));
        assert!(
            !icraft_bytes
                .windows(2)
                .any(|pair| pair[1] == b'\n' && pair[0] != b'\r')
        );
        let other = registry().by_id("cameo-4").expect("shared profile exists");
        let other_program =
            craft_machine::dry_run(other, &job(Some(25), Some(10), 1)).expect("shared dry run");
        assert_eq!(
            program_bytes(other, &other_program),
            other_program.to_stream()
        );
    }

    #[test]
    fn a_rejected_line_raises_the_blade_and_stops_the_stream() {
        let program = dry_run(icraft(), &job(Some(25), Some(10), 1)).expect("dry run");
        let mut transport = MockTransport::with_replies(&[b"error:22\n"]);
        let error = send(&mut transport, &program, &mut craft_machine::NoHooks)
            .expect_err("refusal must stop");
        assert!(matches!(error, MachineError::Protocol(_)));
        let written = String::from_utf8_lossy(&transport.written);
        assert!(written.ends_with("G0 Z0\r\nM5\r\n"), "{written}");
        // Only the rejected G21 line went out before the retract.
        assert!(!written.contains("G0 X"), "{written}");
    }

    #[test]
    fn grbl_status_reports_readiness_and_faults() {
        for (reply, check) in [
            ("<Idle|MPos:0,0,0|FS:0,0>\r\n", MachineStatus::Ready),
            ("<Run|MPos:1,2,0>\r\n", MachineStatus::Busy),
            ("<Hold:0|MPos:0,0,0>\r\n", MachineStatus::Paused),
        ] {
            let mut transport = MockTransport::with_replies(&[reply.as_bytes()]);
            assert_eq!(grbl_status(&mut transport).expect("status"), check);
        }
        let mut alarm = MockTransport::with_replies(&[b"<Alarm|MPos:0,0,0>\n"]);
        assert!(matches!(
            grbl_status(&mut alarm).expect("status"),
            MachineStatus::Error(_)
        ));
    }
}
