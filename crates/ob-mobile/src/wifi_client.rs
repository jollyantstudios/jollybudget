use std::{io::Read, net::SocketAddrV4, path::PathBuf, time::Duration};

use anyhow::{bail, Context, Result};
use ob_format::DeviceIdentity;
use serde_json::Value;

const MAX_QUEUE: usize = 4 * 1024 * 1024;

pub fn send_to_phone(
    address: SocketAddrV4,
    passcode: &str,
    package: PathBuf,
    device: DeviceIdentity,
) -> Result<()> {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let agent: ureq::Agent = config.into();
    // Keep the wire path compatible with existing mobile installations.
    let base = format!("http://{address}/open-budget");
    let auth = format!("Bearer {passcode}");
    let mut queue = agent
        .get(&format!("{base}/queue"))
        .header("Authorization", &auth)
        .call()
        .context("Could not read the phone’s queue. Check the IP address and passcode.")?;
    if !queue.status().is_success() {
        bail!("The phone declined the queue request.");
    }
    let mut bytes = Vec::new();
    queue
        .body_mut()
        .as_reader()
        .take((MAX_QUEUE + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_QUEUE {
        bail!("The phone’s queue is too large.");
    }
    let request: Value = serde_json::from_slice(&bytes)?;
    if request["version"] != 1 {
        bail!("Unsupported Wi-Fi pairing version.");
    }
    let snapshot = crate::install_wifi_entries(&package, device, &request)?;
    let bytes = serde_json::to_vec(&snapshot)?;
    if bytes.len() > 64 * 1024 * 1024 {
        bail!("The desktop snapshot exceeds 64 MB.");
    }
    let response = agent
        .post(&format!("{base}/snapshot"))
        .header("Authorization", &auth)
        .content_type("application/json")
        .send(bytes)
        .context("The phone did not confirm the snapshot. Start a new pairing to retry.")?;
    if !response.status().is_success() {
        bail!("The phone did not confirm the snapshot.");
    }
    Ok(())
}
