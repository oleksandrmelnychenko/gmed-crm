//! The station's default scanner: probe candidate addresses, remember the
//! one that answers and find it again through Bonjour when its address
//! changed. Shared by the terminal station and the local bridge; prints
//! nothing.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::config::Paths;
use crate::discovery::FoundScanner;
use crate::escl::{Capabilities, Scanner};

/// A scanner that answered, with what it reported about itself.
pub struct Answering {
    pub url: String,
    pub caps: Capabilities,
    /// Candidates tried before it (usually the scanner's HTTPS address when
    /// its TLS does not work with this client).
    pub failures: Vec<String>,
}

/// Save the first address that really answers as the default scanner:
/// HTTPS when the scanner's TLS works with this client, otherwise its plain
/// HTTP service. `id` is the Bonjour identity (`None` for a typed address).
pub fn save_first_answering(
    paths: &Paths,
    candidates: &[String],
    id: Option<&str>,
) -> Result<Answering> {
    let mut failures = Vec::new();
    for candidate in candidates {
        let probe = Scanner::new(candidate)
            .and_then(|scanner| scanner.capabilities().map(|caps| (scanner, caps)));
        match probe {
            Ok((scanner, caps)) => {
                let url = scanner.base().to_string();
                let mut config = paths.load_config()?;
                config.scanner = Some(url.clone());
                config.scanner_id = id.map(str::to_string);
                paths.save_config(&config)?;
                return Ok(Answering {
                    url,
                    caps,
                    failures,
                });
            }
            Err(error) => failures.push(format!("{candidate}: {error:#}")),
        }
    }
    bail!("the scanner does not answer: {}", failures.join("; "))
}

/// The saved scanner at `target`, or at its new address when it moved (a new
/// DHCP lease) and `discover` still finds it under the same identity; the
/// new address is saved. `on_search` runs before the network search.
pub fn reachable_scanner(
    paths: &Paths,
    target: &str,
    discover: impl FnOnce(Duration) -> Result<Vec<FoundScanner>>,
    on_search: impl FnOnce(),
) -> Result<Answering> {
    let error = match Scanner::new(target).and_then(|scanner| {
        scanner
            .capabilities()
            .map(|caps| (scanner.base().to_string(), caps))
    }) {
        Ok((url, caps)) => {
            return Ok(Answering {
                url,
                caps,
                failures: Vec::new(),
            });
        }
        Err(error) => error,
    };
    let Some(id) = paths.load_config()?.scanner_id else {
        return Err(error);
    };
    on_search();
    let found = discover(Duration::from_secs(5)).unwrap_or_default();
    let Some(scanner) = found.iter().find(|scanner| scanner.id == id) else {
        return Err(error.context("the scanner was not found on the network either"));
    };
    save_first_answering(paths, &scanner.urls, Some(&scanner.id))
}
