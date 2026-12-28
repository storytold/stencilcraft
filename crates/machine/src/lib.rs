//! StencilCraft's boundary with the shared cutter drivers.

pub use craft_machine::*;

/// Convert flattened document geometry into millimetre paths for the driver.
pub fn paths_from_polylines(polylines: &[stencilcraft_geom::Polyline]) -> Vec<Vec<(f64, f64)>> {
    craft_machine::paths_from_polylines(
        polylines.iter().map(|pl| (pl.points.as_slice(), pl.closed)),
    )
}

/// The `HOST:PORT` of a network device written `tcp://HOST:PORT` or `tcp:HOST:PORT`;
/// `None` for a device that is not on the network.
pub fn network_address(device: &str) -> Result<Option<&str>, MachineError> {
    let Some(rest) = device.trim().strip_prefix("tcp:") else {
        return Ok(None);
    };
    let address = rest
        .strip_prefix("//")
        .unwrap_or(rest)
        .trim_end_matches('/');
    let complete = address.rsplit_once(':').is_some_and(|(host, port)| {
        // A slash, or a colon outside an IPv6 address, is left over from another scheme, such
        // as `http://` or a doubled `tcp:`.
        let scheme_free = !host.contains('/')
            && (!host.contains(':')
                || (host.starts_with('[') && host.ends_with(']'))
                || host
                    .split('%')
                    .next()
                    .is_some_and(|ip| ip.parse::<std::net::Ipv6Addr>().is_ok()));
        !host.is_empty() && scheme_free && port.parse::<u16>().is_ok_and(|port| port != 0)
    });
    if !complete {
        return Err(MachineError::Config(format!(
            "`{device}`: expected tcp://HOST:PORT, for example tcp://192.168.1.20:9100"
        )));
    }
    Ok(Some(address))
}

/// `TransportSpec::parse`, which also takes the `tcp://HOST:PORT` spelling.
pub fn transport_spec(device: &str) -> Result<TransportSpec, MachineError> {
    match network_address(device)? {
        Some(address) => Ok(TransportSpec::Tcp(address.to_string())),
        None => TransportSpec::parse(device),
    }
}

/// Whether the app may send this machine's jobs over the network: the plotter languages,
/// which are streamed as they are. A Silhouette send is a firmware handshake with status
/// polls, not tried over TCP, and G-code takes laser power and mm/min, which the app's cutter
/// settings cannot express; the CLI's `cut --device` still reaches both.
pub fn network_capable(caps: &Capabilities) -> bool {
    caps.encodable()
        && matches!(
            caps.protocol,
            ProtocolId::Gpgl | ProtocolId::Hpgl | ProtocolId::Dmpl
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use stencilcraft_geom::Point;

    #[test]
    fn linux_access_script_uses_the_driver_catalog() {
        // The shell script runs from a checkout without Cargo or a built app.
        assert!(
            include_str!("../machines.toml")
                .lines()
                .eq(BUILTIN_MACHINES_TOML.lines()),
            "refresh machines.toml from the pinned craft-machine catalog"
        );
    }

    #[test]
    fn a_second_scheme_is_refused_and_ipv6_is_kept() {
        for device in [
            "tcp:tcp:192.168.1.20:9100",
            "tcp://http://192.168.1.20:9100",
        ] {
            assert!(network_address(device).is_err(), "{device}");
        }
        for device in ["tcp://[::1]:9100", "tcp:fe80::1%eth0:9100"] {
            assert!(matches!(network_address(device), Ok(Some(_))), "{device}");
        }
    }

    #[test]
    fn paths_close_closed_polylines() {
        let pl = Vec::from([stencilcraft_geom::Polyline {
            points: Vec::from([Point::new(0.0, 0.0), Point::new(5.0, 0.0)]),
            closed: true,
        }]);
        assert_eq!(
            paths_from_polylines(&pl),
            vec![vec![(0.0, 0.0), (5.0, 0.0), (0.0, 0.0)]]
        );
    }
}
