use std::time::Duration;

use anyhow::{Result, bail};

use crate::config::Paths;
use crate::discovery::FoundScanner;
use crate::escl::{Capabilities, Scanner};

pub struct Answering {
    pub url: String,
    pub caps: Capabilities,
    pub failures: Vec<String>,
}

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
