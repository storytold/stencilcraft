//! A read-only identification and readiness probe; no job or motion commands.

use craft_plotter::gpgl::silhouette::{VERSION_QUERY, parse_version};

use super::AsyncTransport;
use crate::{DeviceRegistry, DeviceStatus, ESC_STATUS, MachineError, parse_status};

pub(super) const MODEL: &str = "cameo-4";

/// A confirmed firmware response and readiness state, not an authorization to send a job.
#[derive(Debug, PartialEq, Eq)]
pub struct Cameo4Probe {
    pub firmware: String,
    pub status: DeviceStatus,
}

pub(super) async fn probe(
    transport: &mut impl AsyncTransport,
) -> Result<Cameo4Probe, MachineError> {
    transport.write(VERSION_QUERY).await?;
    let firmware = parse_version(&transport.read().await?);
    if !DeviceRegistry::builtin()
        .by_firmware(&firmware)
        .is_some_and(|caps| caps.id == MODEL)
    {
        return Err(MachineError::Protocol(
            "firmware did not identify a Cameo 4".into(),
        ));
    }
    transport.write(ESC_STATUS.as_bytes()).await?;
    let status = parse_status(&transport.read().await?);
    if matches!(status, DeviceStatus::Unknown(_)) {
        return Err(MachineError::Protocol(
            "unknown Cameo 4 readiness reply".into(),
        ));
    }
    Ok(Cameo4Probe { firmware, status })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockTransport;
    use std::{
        future::Future,
        task::{Context, Waker},
    };

    #[test]
    fn read_only_probe_sends_status_only_after_confirming_cameo_4() {
        let mut transport = MockTransport::with_replies(&[b"CAMEO 4 V1.20\x03", b"0\x03"]);
        let result = {
            let mut future = std::pin::pin!(probe(&mut transport));
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
        };
        assert_eq!(
            result,
            std::task::Poll::Ready(Ok(Cameo4Probe {
                firmware: "CAMEO 4 V1.20".into(),
                status: DeviceStatus::Ready
            }))
        );
        assert_eq!(
            transport.written,
            [VERSION_QUERY, ESC_STATUS.as_bytes()].concat()
        );
        let mut other_model = MockTransport::with_replies(&[b"CAMEO 4 PLUS V1.20\x03", b"0\x03"]);
        {
            let mut future = std::pin::pin!(probe(&mut other_model));
            assert!(matches!(
                future
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop())),
                std::task::Poll::Ready(Err(_))
            ));
        }
        assert_eq!(other_model.written, VERSION_QUERY);
    }
}
