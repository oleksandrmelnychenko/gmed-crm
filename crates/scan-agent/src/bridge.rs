//! Local scan bridge (`gmed-scan serve`): lets the GMED web console start a
//! scan on this computer and receive the PDF directly.
//!
//! A browser page cannot talk to an eSCL scanner itself (plain HTTP on the
//! LAN, no CORS), so the agent listens on `127.0.0.1` only and runs the same
//! scan pipeline as the station: eSCL job, all feeder pages into one PDF.
//! The page uploads the PDF with the user's own GMED session; the bridge
//! never signs in and never sees a GMED token.
//!
//! Any web page the user opens can send requests to a loopback port, so
//! every request is checked before anything happens:
//!
//! - `Host` must be `127.0.0.1:<port>` or `localhost:<port>` (a DNS
//!   rebinding page sends its own host name);
//! - `Origin`, when present, must be a GMED console origin (see
//!   [`OriginPolicy`]); requests from other origins get 403 and no CORS
//!   headers, so the browser hides even the error from that page;
//! - state-changing requests (`POST`) must carry an allowed `Origin` and a
//!   JSON content type, which browsers only send after a CORS preflight;
//! - heads and bodies are small and bounded, sockets have timeouts.
//!
//! The HTTP/1.1 handling is a deliberately small hand-written server (one
//! request per connection, `Connection: close`): the bridge needs a handful
//! of fixed routes, exact header/body limits and socket timeouts, and no
//! extra dependency for the Windows `+crt-static` build.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chrono::Local;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::choice::{self, Answering};
use crate::config::Paths;
use crate::discovery::FoundScanner;
use crate::escl::{AdfEmpty, ColorMode, Paper, ScanRequest, Scanner, Source};
use crate::pdf;

pub const DEFAULT_PORT: u16 = 47913;
/// Exit code of `serve` when the port is taken.
pub const PORT_IN_USE_EXIT_CODE: u8 = 3;

/// The GMED consoles (production and DEV).
pub const DEFAULT_ORIGINS: [&str; 2] = [
    "https://console.gmed-health.com",
    "https://console-dev.gmed-health.com",
];

const MAX_HEAD_BYTES: usize = 16 * 1024;
pub const MAX_BODY_BYTES: usize = 16 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_CONNECTIONS: usize = 16;
/// How long a Bonjour search for scanners listens.
const DISCOVERY_TIME: Duration = Duration::from_secs(4);
/// The background check of the scanner, and how old a result may get
/// before a status request asks for a fresh one.
const PROBE_INTERVAL: Duration = Duration::from_secs(60);
const STALE_AFTER: Duration = Duration::from_secs(15);
const MIN_DPI: u32 = 75;
const MAX_DPI: u32 = 1200;
const LOG_ROTATE_BYTES: u64 = 1024 * 1024;

pub type Discover = Arc<dyn Fn(Duration) -> Result<Vec<FoundScanner>> + Send + Sync>;

// ---------------------------------------------------------------------------
// Origins and hosts

/// Which web pages may use the bridge: exact origins (the GMED consoles, the
/// remembered GMED server, `--allow-origin`) plus loopback development
/// servers on any port (`http(s)://localhost`, `*.localhost`, `127.0.0.1`).
#[derive(Clone, Debug)]
pub struct OriginPolicy {
    exact: BTreeSet<String>,
}

/// `value` as a serialized origin (`scheme://host[:port]`), when it is an
/// http(s) URL without credentials. Paths are dropped.
pub fn origin_of(value: &str) -> Option<String> {
    let url = Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host().is_none()
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

/// `localhost`, `*.localhost` (browsers resolve both to loopback themselves)
/// or `127.0.0.1`. The URL parser turns every numeric IPv4 spelling into the
/// dotted form, so no other text can pass as `127.0.0.1`.
fn is_loopback_host(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1"
    })
}

impl OriginPolicy {
    /// `configured` comes from `--allow-origin` / `GMED_SCAN_BRIDGE_ORIGINS`
    /// and must be valid; `remembered` (the GMED server from the config or
    /// the build) is added when it is a valid origin.
    pub fn new<'a>(
        configured: &[String],
        remembered: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self> {
        let mut exact: BTreeSet<String> = DEFAULT_ORIGINS.iter().map(|o| o.to_string()).collect();
        for value in configured {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match origin_of(value) {
                Some(origin) => {
                    exact.insert(origin);
                }
                None => bail!("--allow-origin {value:?} is not an http(s) origin"),
            }
        }
        exact.extend(remembered.into_iter().filter_map(origin_of));
        Ok(Self { exact })
    }

    /// Browsers send the origin already serialized (lower case, default
    /// port omitted, no path); anything else is refused rather than
    /// normalized, so `https://console.gmed-health.com.evil.tld`,
    /// `https://console.gmed-health.com@evil.tld` or `null` never match.
    pub fn allows(&self, origin: &str) -> bool {
        let Ok(url) = Url::parse(origin) else {
            return false;
        };
        if origin_of(origin).as_deref() != Some(origin) {
            return false;
        }
        self.exact.contains(origin) || is_loopback_host(&url)
    }

    pub fn describe(&self) -> String {
        let mut list: Vec<&str> = self.exact.iter().map(String::as_str).collect();
        list.push("http(s)://localhost:*, *.localhost:*, 127.0.0.1:*");
        list.join(", ")
    }
}

/// DNS rebinding protection: only the loopback names this server is
/// reached under, with its own port.
pub fn host_allowed(host: &str, port: u16) -> bool {
    let host = host.trim().to_ascii_lowercase();
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

// ---------------------------------------------------------------------------
// HTTP

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Self {
        Self {
            method: method.to_string(),
            path: path.to_string(),
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
                .collect(),
            body: body.to_vec(),
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn header_count(&self, name: &str) -> usize {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .count()
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    fn new(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    fn json(status: u16, value: &serde_json::Value) -> Self {
        let mut response = Self::new(status)
            .header("Content-Type", "application/json")
            .header("Cache-Control", "no-store");
        response.body = serde_json::to_vec(value).unwrap_or_default();
        response
    }

    fn error(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self::json(status, &json!({ "error": code, "message": message.into() }))
    }

    pub fn get_header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn write_to(&self, stream: &mut impl Write) -> io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nConnection: close\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n",
            self.status,
            reason(self.status),
            self.body.len()
        );
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn find_head_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Read one request: at most [`MAX_HEAD_BYTES`] of request line and
/// headers and [`MAX_BODY_BYTES`] of body (`Content-Length` only).
pub fn read_request(stream: &mut impl Read) -> Result<Request, Response> {
    let malformed = || Response::error(400, "bad_request", "malformed HTTP request");
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(end) = find_head_end(&buffer) {
            break end;
        }
        if buffer.len() > MAX_HEAD_BYTES {
            return Err(Response::error(
                431,
                "headers_too_large",
                "request headers are too large",
            ));
        }
        let read = stream.read(&mut chunk).map_err(|_| malformed())?;
        if read == 0 {
            return Err(malformed());
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    if head_end > MAX_HEAD_BYTES {
        return Err(Response::error(
            431,
            "headers_too_large",
            "request headers are too large",
        ));
    }
    let head = std::str::from_utf8(&buffer[..head_end]).map_err(|_| malformed())?;
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version), None) = (
        request_line.next(),
        request_line.next(),
        request_line.next(),
        request_line.next(),
    ) else {
        return Err(malformed());
    };
    if !version.starts_with("HTTP/1.") || method.is_empty() || !target.starts_with('/') {
        return Err(malformed());
    }
    let mut headers = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(malformed());
        };
        let name = name.trim();
        if name.is_empty() || name.contains(' ') {
            return Err(malformed());
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    let path = target
        .split(['?', '#'])
        .next()
        .unwrap_or(target)
        .to_string();
    let mut request = Request {
        method: method.to_string(),
        path,
        headers,
        body: Vec::new(),
    };
    if request.header("transfer-encoding").is_some() {
        return Err(Response::error(
            400,
            "bad_request",
            "chunked request bodies are not supported",
        ));
    }
    let length = match request.header("content-length") {
        None => 0,
        Some(value) => value.parse::<usize>().map_err(|_| malformed())?,
    };
    if length > MAX_BODY_BYTES {
        return Err(Response::error(
            413,
            "body_too_large",
            "request body is too large",
        ));
    }
    let mut body = buffer[head_end + 4..].to_vec();
    if body.len() > length {
        body.truncate(length);
    }
    let missing = length - body.len();
    if missing > 0 {
        let mut rest = vec![0; missing];
        stream.read_exact(&mut rest).map_err(|_| malformed())?;
        body.extend_from_slice(&rest);
    }
    request.body = body;
    Ok(request)
}

// ---------------------------------------------------------------------------
// Scan options

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceOption {
    #[default]
    Adf,
    Flatbed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorOption {
    /// The station default.
    #[default]
    Color,
    Grayscale,
    Bw,
}

/// `POST /v1/scan` body; every field is optional and defaults to the
/// station's settings (feeder, one side, color, 300 dpi, A4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ScanOptions {
    pub source: SourceOption,
    pub duplex: bool,
    pub color: ColorOption,
    pub resolution: u32,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            source: SourceOption::Adf,
            duplex: false,
            color: ColorOption::Color,
            resolution: 300,
        }
    }
}

impl ScanOptions {
    pub fn parse(body: &[u8]) -> Result<Self, String> {
        let options: Self = if body.iter().all(u8::is_ascii_whitespace) {
            Self::default()
        } else {
            serde_json::from_slice(body)
                .map_err(|error| format!("invalid scan options: {error}"))?
        };
        if !(MIN_DPI..=MAX_DPI).contains(&options.resolution) {
            return Err(format!(
                "resolution must be between {MIN_DPI} and {MAX_DPI} dpi"
            ));
        }
        if options.duplex && options.source == SourceOption::Flatbed {
            return Err("duplex is only possible from the document feeder".into());
        }
        Ok(options)
    }

    pub fn request(&self) -> ScanRequest {
        ScanRequest {
            source: match self.source {
                SourceOption::Adf => Source::Adf,
                SourceOption::Flatbed => Source::Flatbed,
            },
            duplex: self.duplex,
            color: match self.color {
                ColorOption::Color => ColorMode::Color,
                ColorOption::Grayscale => ColorMode::Gray,
                ColorOption::Bw => ColorMode::Bw,
            },
            dpi: self.resolution,
            paper: Paper::A4,
        }
    }
}

// ---------------------------------------------------------------------------
// The bridge

/// What `/v1/status` reports about the scanner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScannerInfo {
    pub name: String,
    pub uuid: Option<String>,
    pub reachable: bool,
}

#[derive(Default)]
struct ScannerState {
    known: Option<ScannerInfo>,
    checked: Option<Instant>,
}

/// A failed request with a stable error code for the page.
#[derive(Debug)]
struct Failure {
    status: u16,
    code: &'static str,
    message: String,
}

impl Failure {
    fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    fn response(&self) -> Response {
        Response::error(self.status, self.code, self.message.clone())
    }
}

fn internal(error: anyhow::Error) -> Failure {
    Failure::new(500, "internal", format!("{error:#}"))
}

fn unreachable(error: anyhow::Error) -> Failure {
    Failure::new(502, "scanner_unreachable", format!("{error:#}"))
}

/// Sort a scan error into the codes the page understands.
fn classify_scan_error(error: anyhow::Error) -> Failure {
    if error.downcast_ref::<AdfEmpty>().is_some() {
        return Failure::new(422, "adf_empty", error.to_string());
    }
    let connection_lost = error.chain().any(|cause| {
        cause
            .downcast_ref::<reqwest::Error>()
            .is_some_and(|error| error.is_connect() || error.is_timeout())
    });
    if connection_lost {
        return unreachable(error);
    }
    Failure::new(502, "scan_failed", format!("{error:#}"))
}

pub struct Options {
    pub port: u16,
    pub origins: OriginPolicy,
    pub paths: Paths,
    pub discover: Discover,
    /// Check the scanner in the background so `/v1/status` answers at once.
    pub monitor: bool,
}

pub struct Shared {
    paths: Paths,
    origins: OriginPolicy,
    port: u16,
    discover: Discover,
    busy: AtomicBool,
    connections: AtomicUsize,
    state: Mutex<ScannerState>,
    wake: Condvar,
    log: Log,
}

/// Holds the one-scan-at-a-time flag; released when dropped.
struct BusyGuard<'a>(&'a AtomicBool);

impl<'a> BusyGuard<'a> {
    fn acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string())
}

impl Shared {
    pub fn new(options: Options, port: u16) -> Self {
        let log = Log::open(&options.paths);
        Self {
            paths: options.paths,
            origins: options.origins,
            port,
            discover: options.discover,
            busy: AtomicBool::new(false),
            connections: AtomicUsize::new(0),
            state: Mutex::new(ScannerState::default()),
            wake: Condvar::new(),
            log,
        }
    }

    fn remember(&self, known: Option<ScannerInfo>) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.known = known;
        state.checked = Some(Instant::now());
    }

    fn info(&self, answering: &Answering, reachable: bool) -> ScannerInfo {
        let uuid = self
            .paths
            .load_config()
            .ok()
            .and_then(|config| config.scanner_id);
        ScannerInfo {
            name: answering
                .caps
                .make_and_model
                .clone()
                .unwrap_or_else(|| host_of(&answering.url)),
            uuid,
            reachable,
        }
    }

    /// The saved scanner, found again by its identity when it moved; with
    /// none saved, the only scanner on the network (then saved).
    fn resolve_scanner(&self) -> Result<Answering, Failure> {
        let config = self.paths.load_config().map_err(internal)?;
        if let Some(target) = config.scanner {
            let discover = self.discover.clone();
            return choice::reachable_scanner(
                &self.paths,
                &target,
                move |timeout| discover(timeout),
                || {},
            )
            .map_err(unreachable);
        }
        let found = match (self.discover)(DISCOVERY_TIME) {
            Ok(found) => found,
            Err(error) => {
                self.log
                    .line(&format!("scanner discovery failed: {error:#}"));
                Vec::new()
            }
        };
        match found.as_slice() {
            [] => Err(Failure::new(
                503,
                "no_scanner",
                "no scanner was found on the network",
            )),
            [only] => choice::save_first_answering(&self.paths, &only.urls, Some(&only.id))
                .map_err(unreachable),
            several => Err(Failure::new(
                503,
                "scanner_not_chosen",
                format!(
                    "{} scanners were found; choose one with `gmed-scan scanners --save <N>`",
                    several.len()
                ),
            )),
        }
    }

    /// Check the scanner and remember the result for `/v1/status`.
    fn probe(&self) {
        let known = match self.resolve_scanner() {
            Ok(answering) => Some(self.info(&answering, true)),
            Err(failure) if failure.code == "scanner_unreachable" => self.saved_scanner(false),
            Err(_) => None,
        };
        self.remember(known);
    }

    /// The saved scanner as far as the config knows it.
    fn saved_scanner(&self, reachable: bool) -> Option<ScannerInfo> {
        let config = self.paths.load_config().ok()?;
        let url = config.scanner?;
        Some(ScannerInfo {
            name: host_of(&url),
            uuid: config.scanner_id,
            reachable,
        })
    }

    /// The last known scanner state; asks the background check for a fresh
    /// one when it is old. Never blocks on the network.
    fn scanner_snapshot(&self) -> Option<ScannerInfo> {
        let (known, checked) = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if state
                .checked
                .is_none_or(|checked| checked.elapsed() > STALE_AFTER)
            {
                self.wake.notify_all();
            }
            (state.known.clone(), state.checked.is_some())
        };
        match (known, checked) {
            (Some(known), _) => Some(known),
            (None, true) => None,
            // Not checked yet: what the config says.
            (None, false) => self.saved_scanner(false),
        }
    }

    fn monitor(self: Arc<Self>) {
        loop {
            if !self.busy.load(Ordering::SeqCst) {
                self.probe();
            }
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let _ = self.wake.wait_timeout(state, PROBE_INTERVAL);
        }
    }

    fn status(&self) -> Response {
        Response::json(
            200,
            &json!({
                "version": env!("CARGO_PKG_VERSION"),
                "scanner": self.scanner_snapshot(),
                "busy": self.busy.load(Ordering::SeqCst),
            }),
        )
    }

    fn scanners(&self) -> Response {
        match (self.discover)(DISCOVERY_TIME) {
            Ok(found) => Response::json(
                200,
                &json!({
                    "scanners": found
                        .iter()
                        .map(|scanner| json!({
                            "uuid": scanner.id,
                            "name": scanner.name,
                            "model": scanner.model,
                            "urls": scanner.urls,
                        }))
                        .collect::<Vec<_>>(),
                }),
            ),
            Err(error) => Response::error(502, "discovery_failed", format!("{error:#}")),
        }
    }

    fn choose_scanner(&self, request: &Request) -> Response {
        #[derive(Deserialize)]
        struct Choice {
            uuid: String,
        }
        let choice: Choice = match serde_json::from_slice(&request.body) {
            Ok(choice) => choice,
            Err(error) => {
                return Response::error(400, "bad_request", format!("invalid choice: {error}"));
            }
        };
        let found = match (self.discover)(DISCOVERY_TIME) {
            Ok(found) => found,
            Err(error) => return Response::error(502, "discovery_failed", format!("{error:#}")),
        };
        let Some(scanner) = found
            .iter()
            .find(|scanner| scanner.id.eq_ignore_ascii_case(choice.uuid.trim()))
        else {
            return Failure::new(
                404,
                "no_scanner",
                "this scanner was not found on the network",
            )
            .response();
        };
        match choice::save_first_answering(&self.paths, &scanner.urls, Some(&scanner.id)) {
            Ok(answering) => {
                let info = self.info(&answering, true);
                self.remember(Some(info.clone()));
                Response::json(200, &json!({ "scanner": info }))
            }
            Err(error) => unreachable(error).response(),
        }
    }

    fn scan(&self, request: &Request) -> Response {
        let options = match ScanOptions::parse(&request.body) {
            Ok(options) => options,
            Err(message) => return Response::error(400, "bad_request", message),
        };
        let Some(_busy) = BusyGuard::acquire(&self.busy) else {
            return Response::error(409, "busy", "the scanner is busy with another scan");
        };
        match self.run_scan(&options) {
            Ok((pdf, pages)) => {
                let file_name = format!("scan-{}.pdf", Local::now().format("%Y%m%d-%H%M%S"));
                self.log.line(&format!(
                    "scan finished: {pages} page(s), {} bytes",
                    pdf.len()
                ));
                let mut response = Response::new(200)
                    .header("Content-Type", "application/pdf")
                    .header(
                        "Content-Disposition",
                        format!("attachment; filename=\"{file_name}\""),
                    )
                    .header("Cache-Control", "no-store");
                response.body = pdf;
                response
            }
            Err(failure) => {
                self.log.line(&format!(
                    "scan failed: {} {}",
                    failure.code, failure.message
                ));
                failure.response()
            }
        }
    }

    fn run_scan(&self, options: &ScanOptions) -> Result<(Vec<u8>, usize), Failure> {
        let answering = match self.resolve_scanner() {
            Ok(answering) => answering,
            Err(failure) => {
                if failure.code == "scanner_unreachable" {
                    self.remember(self.saved_scanner(false));
                }
                return Err(failure);
            }
        };
        self.remember(Some(self.info(&answering, true)));
        let request = options.request();
        answering
            .caps
            .validate(&request)
            .map_err(|error| Failure::new(422, "unsupported", format!("{error:#}")))?;
        let scanner = Scanner::new(&answering.url).map_err(unreachable)?;
        let pages = scanner
            .scan_pages(&answering.caps, &request, |_| {})
            .map_err(classify_scan_error)?;
        // One PDF, whatever its size: the page shows a file above GMED's
        // upload limit as an error in its list.
        let pdf = pdf::jpeg_pages_to_pdf(&pages, request.dpi)
            .map_err(|error| Failure::new(502, "scan_failed", format!("{error:#}")))?;
        Ok((pdf, pages.len()))
    }

    fn route(&self, request: &Request) -> Response {
        let known = ["/v1/status", "/v1/scanners", "/v1/scanner", "/v1/scan"];
        let post_json = || {
            request.header("content-type").is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json"))
            })
        };
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/status") => self.status(),
            ("GET", "/v1/scanners") => self.scanners(),
            ("POST", "/v1/scanner" | "/v1/scan") if !post_json() => Response::error(
                415,
                "unsupported_media_type",
                "send the request as application/json",
            ),
            ("POST", "/v1/scanner") => self.choose_scanner(request),
            ("POST", "/v1/scan") => self.scan(request),
            (_, path) if known.contains(&path) => {
                Response::error(405, "method_not_allowed", "method not allowed")
            }
            _ => Response::error(404, "not_found", "not found"),
        }
    }

    /// Check the request's host and origin, answer CORS preflights and
    /// route the rest.
    pub fn handle(&self, request: &Request) -> Response {
        if request.header_count("host") != 1
            || !request
                .header("host")
                .is_some_and(|host| host_allowed(host, self.port))
        {
            return Response::error(403, "forbidden_host", "unexpected Host header");
        }
        let origin = match request.header("origin") {
            _ if request.header_count("origin") > 1 => {
                return Response::error(403, "forbidden_origin", "several Origin headers");
            }
            Some(origin) if self.origins.allows(origin) => Some(origin.to_string()),
            Some(_) => {
                return Response::error(
                    403,
                    "forbidden_origin",
                    "this web page may not use the scanner",
                );
            }
            None => None,
        };
        if request.method == "OPTIONS" {
            let Some(origin) = origin else {
                return Response::error(403, "origin_required", "preflight without Origin");
            };
            let mut response = Response::new(204)
                .header("Access-Control-Allow-Origin", origin)
                .header("Vary", "Origin")
                .header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
                .header("Access-Control-Allow-Headers", "Content-Type")
                .header("Access-Control-Max-Age", "600");
            // Chrome Private Network Access: a public page reaching a
            // loopback server asks for permission in the preflight.
            if request
                .header("access-control-request-private-network")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
            {
                response = response.header("Access-Control-Allow-Private-Network", "true");
            }
            return response;
        }
        // Without an Origin (curl, monitoring) only the status may be read:
        // browsers also omit it on no-cors GETs such as <img src>, and
        // anything else (a Bonjour search, a scan) must not be triggerable
        // by an arbitrary page.
        if origin.is_none() && !(request.method == "GET" && request.path == "/v1/status") {
            return Response::error(
                403,
                "origin_required",
                "this request needs an allowed Origin",
            );
        }
        let response = self.route(request);
        match origin {
            Some(origin) => response
                .header("Access-Control-Allow-Origin", origin)
                .header("Vary", "Origin")
                .header("Access-Control-Expose-Headers", "Content-Disposition"),
            None => response.header("Vary", "Origin"),
        }
    }

    fn serve_connection(&self, mut stream: TcpStream) {
        let started = Instant::now();
        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        let (response, summary) = match read_request(&mut stream) {
            Ok(request) => {
                let summary = format!(
                    "{} {} origin={}",
                    request.method,
                    request.path,
                    request.header("origin").unwrap_or("-")
                );
                (self.handle(&request), summary)
            }
            Err(response) => (response, "unreadable request".to_string()),
        };
        let written = response.write_to(&mut stream);
        // Close gently: a refused request may still have unread bytes, and
        // closing over them would reset the connection before the client
        // read the answer.
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = io::copy(&mut (&stream).take(64 * 1024), &mut io::sink());
        self.log.line(&format!(
            "{summary} -> {} in {} ms{}",
            response.status,
            started.elapsed().as_millis(),
            match written {
                Ok(()) => String::new(),
                Err(error) => format!(" (reply not delivered: {error})"),
            }
        ));
    }
}

/// The address is taken: usually another bridge of this user.
#[derive(Debug)]
pub struct PortInUse(pub u16);

impl std::fmt::Display for PortInUse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "127.0.0.1:{} is already in use (is GMED Scan already running?)",
            self.0
        )
    }
}

impl std::error::Error for PortInUse {}

pub struct Bridge {
    listener: TcpListener,
    shared: Arc<Shared>,
    monitor: bool,
}

struct ConnectionSlot<'a>(&'a AtomicUsize);

impl Drop for ConnectionSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Bridge {
    /// Bind `127.0.0.1:<port>` (never another interface); port 0 picks a
    /// free one.
    pub fn bind(options: Options) -> Result<Self> {
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)) {
            Ok(listener) => listener,
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                return Err(PortInUse(options.port).into());
            }
            Err(error) => {
                return Err(error).with_context(|| format!("listen on 127.0.0.1:{}", options.port));
            }
        };
        let port = listener.local_addr()?.port();
        let monitor = options.monitor;
        let shared = Arc::new(Shared::new(options, port));
        Ok(Self {
            listener,
            shared,
            monitor,
        })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    /// Serve until the process ends.
    pub fn run(self) -> Result<()> {
        self.shared.log.line(&format!(
            "GMED Scan bridge {} listening on http://127.0.0.1:{}; allowed origins: {}",
            env!("CARGO_PKG_VERSION"),
            self.shared.port,
            self.shared.origins.describe()
        ));
        if self.monitor {
            let shared = self.shared.clone();
            thread::Builder::new()
                .name("scanner-monitor".into())
                .spawn(move || shared.monitor())
                .context("start the scanner check")?;
        }
        for stream in self.listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let shared = self.shared.clone();
            if shared.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                shared.connections.fetch_sub(1, Ordering::SeqCst);
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = Response::error(503, "overloaded", "too many requests at once")
                    .write_to(&mut stream);
                continue;
            }
            let spawned = thread::Builder::new()
                .name("bridge-request".into())
                .spawn(move || {
                    let _slot = ConnectionSlot(&shared.connections);
                    shared.serve_connection(stream);
                });
            if spawned.is_err() {
                self.shared.connections.fetch_sub(1, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Log

/// `bridge.log` in the gmed-scan folder (and stderr): requests, scan
/// results, errors. Method, path, origin and status only, never content.
struct Log {
    file: Option<Mutex<File>>,
}

impl Log {
    fn open(paths: &Paths) -> Self {
        let path = paths.dir().join("bridge.log");
        let file = fs::create_dir_all(paths.dir()).ok().and_then(|()| {
            if fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_ROTATE_BYTES) {
                let _ = fs::rename(&path, paths.dir().join("bridge.log.1"));
            }
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok()
        });
        Self {
            file: file.map(Mutex::new),
        }
    }

    fn line(&self, text: &str) {
        let line = format!("[{}] {text}", Local::now().format("%Y-%m-%d %H:%M:%S"));
        eprintln!("{line}");
        if let Some(file) = &self.file {
            let mut file = file.lock().unwrap_or_else(|poison| poison.into_inner());
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::escl::tests::EPSON_CAPS;
    use crate::pdf::tests::fake_jpeg;
    use crate::test_support::{MockReply, MockServer, temp_dir};
    use std::sync::mpsc;

    const CONSOLE: &str = "https://console.gmed-health.com";
    const STATUS_LOADED: &str = "<scan:ScannerStatus xmlns:scan=\"s\" xmlns:pwg=\"p\"><pwg:State>Idle</pwg:State><scan:AdfState>ScannerAdfLoaded</scan:AdfState></scan:ScannerStatus>";

    fn policy() -> OriginPolicy {
        OriginPolicy::new(
            &["https://clinic.example.test".to_string()],
            ["https://gmed.example.de/some/path"],
        )
        .unwrap()
    }

    fn no_discovery() -> Discover {
        Arc::new(|_| Ok(Vec::new()))
    }

    fn shared_with(config: Config, discover: Discover) -> Shared {
        let paths = Paths::at(temp_dir("bridge"));
        paths.save_config(&config).unwrap();
        Shared::new(
            Options {
                port: 0,
                origins: policy(),
                paths,
                discover,
                monitor: false,
            },
            DEFAULT_PORT,
        )
    }

    fn scanner_config(url: &str) -> Config {
        Config {
            server: None,
            scanner: Some(url.to_string()),
            scanner_id: None,
        }
    }

    fn host() -> String {
        format!("127.0.0.1:{DEFAULT_PORT}")
    }

    fn post_scan(body: &str) -> Request {
        let host = host();
        Request::new(
            "POST",
            "/v1/scan",
            &[
                ("Host", host.as_str()),
                ("Origin", CONSOLE),
                ("Content-Type", "application/json"),
            ],
            body.as_bytes(),
        )
    }

    fn json_body(response: &Response) -> serde_json::Value {
        serde_json::from_slice(&response.body).unwrap()
    }

    #[test]
    fn allows_only_the_gmed_consoles_and_loopback_development_origins() {
        let policy = policy();
        for allowed in [
            "https://console.gmed-health.com",
            "https://console-dev.gmed-health.com",
            "https://clinic.example.test",
            "https://gmed.example.de",
            "http://localhost:5173",
            "http://localhost",
            "http://agent-3.localhost:4185",
            "https://qa.localhost:8445",
            "http://127.0.0.1:4177",
        ] {
            assert!(policy.allows(allowed), "{allowed} should be allowed");
        }
        for refused in [
            "https://console.gmed-health.com.evil.tld",
            "https://console.gmed-health.com@evil.tld",
            "https://evil.tld/https://console.gmed-health.com",
            "http://console.gmed-health.com",
            "https://console.gmed-health.com:8443",
            "https://console.gmed-health.com/",
            "https://CONSOLE.gmed-health.com",
            "https://xconsole.gmed-health.com",
            "http://localhost.evil.tld:5173",
            "http://127.0.0.1.evil.tld",
            "http://127.0.0.2:4177",
            "http://[::1]:4177",
            "http://evil-localhost:8080",
            "http://localhost.:5173",
            "null",
            "file://",
            "",
        ] {
            assert!(!policy.allows(refused), "{refused} should be refused");
        }
        assert!(OriginPolicy::new(&["not an origin".to_string()], []).is_err());
        assert!(OriginPolicy::new(&["ftp://files.example".to_string()], []).is_err());
    }

    #[test]
    fn accepts_only_loopback_host_headers_with_the_own_port() {
        assert!(host_allowed("127.0.0.1:47913", 47913));
        assert!(host_allowed("localhost:47913", 47913));
        assert!(host_allowed("LOCALHOST:47913", 47913));
        assert!(!host_allowed("127.0.0.1", 47913));
        assert!(!host_allowed("127.0.0.1:47914", 47913));
        assert!(!host_allowed("evil.tld:47913", 47913));
        assert!(!host_allowed("rebind.evil.tld:47913", 47913));
        assert!(!host_allowed("[::1]:47913", 47913));

        let shared = shared_with(Config::default(), no_discovery());
        for headers in [
            vec![("Host", "evil.tld:47913"), ("Origin", CONSOLE)],
            vec![("Origin", CONSOLE)],
            vec![
                ("Host", "127.0.0.1:47913"),
                ("Host", "evil.tld:47913"),
                ("Origin", CONSOLE),
            ],
        ] {
            let response = shared.handle(&Request::new("GET", "/v1/status", &headers, b""));
            assert_eq!(response.status, 403);
            assert_eq!(json_body(&response)["error"], "forbidden_host");
            assert!(response.get_header("Access-Control-Allow-Origin").is_none());
        }
    }

    #[test]
    fn answers_preflights_for_allowed_origins_with_private_network_access() {
        let shared = shared_with(Config::default(), no_discovery());
        let host = host();
        let preflight = |origin: &str, private_network: bool| {
            let mut headers = vec![
                ("Host", host.as_str()),
                ("Origin", origin),
                ("Access-Control-Request-Method", "POST"),
                ("Access-Control-Request-Headers", "content-type"),
            ];
            if private_network {
                headers.push(("Access-Control-Request-Private-Network", "true"));
            }
            shared.handle(&Request::new("OPTIONS", "/v1/scan", &headers, b""))
        };
        let response = preflight(CONSOLE, true);
        assert_eq!(response.status, 204);
        assert_eq!(
            response.get_header("Access-Control-Allow-Origin"),
            Some(CONSOLE)
        );
        assert_eq!(response.get_header("Vary"), Some("Origin"));
        assert_eq!(
            response.get_header("Access-Control-Allow-Methods"),
            Some("GET, POST, OPTIONS")
        );
        assert_eq!(
            response.get_header("Access-Control-Allow-Headers"),
            Some("Content-Type")
        );
        assert_eq!(response.get_header("Access-Control-Max-Age"), Some("600"));
        assert_eq!(
            response.get_header("Access-Control-Allow-Private-Network"),
            Some("true")
        );

        let without_pna = preflight(CONSOLE, false);
        assert_eq!(without_pna.status, 204);
        assert!(
            without_pna
                .get_header("Access-Control-Allow-Private-Network")
                .is_none()
        );

        let refused = preflight("https://evil.tld", true);
        assert_eq!(refused.status, 403);
        assert!(
            refused
                .headers
                .iter()
                .all(|(name, _)| !name.starts_with("Access-Control"))
        );
    }

    #[test]
    fn refuses_other_origins_and_changes_without_an_origin() {
        let shared = shared_with(Config::default(), no_discovery());
        let host = host();
        let evil = shared.handle(&Request::new(
            "GET",
            "/v1/status",
            &[("Host", host.as_str()), ("Origin", "https://evil.tld")],
            b"",
        ));
        assert_eq!(evil.status, 403);
        assert_eq!(json_body(&evil)["error"], "forbidden_origin");
        assert!(evil.get_header("Access-Control-Allow-Origin").is_none());

        // curl and other non-browser clients may read the status...
        let status = shared.handle(&Request::new(
            "GET",
            "/v1/status",
            &[("Host", host.as_str())],
            b"",
        ));
        assert_eq!(status.status, 200);
        let body = json_body(&status);
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(body["scanner"], serde_json::Value::Null);
        assert_eq!(body["busy"], false);
        assert!(status.get_header("Access-Control-Allow-Origin").is_none());

        // ...but never start a scan.
        let scan = shared.handle(&Request::new(
            "POST",
            "/v1/scan",
            &[
                ("Host", host.as_str()),
                ("Content-Type", "application/json"),
            ],
            b"{}",
        ));
        assert_eq!(scan.status, 403);
        assert_eq!(json_body(&scan)["error"], "origin_required");

        // Nor a network search (an <img src> sends no Origin either).
        let search = shared.handle(&Request::new(
            "GET",
            "/v1/scanners",
            &[("Host", host.as_str())],
            b"",
        ));
        assert_eq!(search.status, 403);
        assert_eq!(json_body(&search)["error"], "origin_required");

        // A form post (no preflight) is refused before anything happens.
        let form = shared.handle(&Request::new(
            "POST",
            "/v1/scan",
            &[
                ("Host", host.as_str()),
                ("Origin", CONSOLE),
                ("Content-Type", "text/plain"),
            ],
            b"{}",
        ));
        assert_eq!(form.status, 415);
        assert_eq!(
            form.get_header("Access-Control-Allow-Origin"),
            Some(CONSOLE)
        );
    }

    #[test]
    fn parses_scan_options_with_station_defaults() {
        assert_eq!(ScanOptions::parse(b"").unwrap(), ScanOptions::default());
        assert_eq!(ScanOptions::parse(b"{}").unwrap(), ScanOptions::default());
        let defaults = ScanOptions::default().request();
        assert_eq!(defaults.source, Source::Adf);
        assert!(!defaults.duplex);
        assert_eq!(defaults.color, ColorMode::Color);
        assert_eq!(defaults.dpi, 300);
        assert_eq!(defaults.paper, Paper::A4);
        let options = ScanOptions::parse(
            br#"{"source":"flatbed","color":"grayscale","resolution":200,"future":1}"#,
        )
        .unwrap();
        let request = options.request();
        assert_eq!(request.source, Source::Flatbed);
        assert_eq!(request.color, ColorMode::Gray);
        assert_eq!(request.dpi, 200);
        let bw = ScanOptions::parse(br#"{"duplex":true,"color":"bw"}"#).unwrap();
        assert!(bw.request().duplex);
        assert_eq!(bw.request().color, ColorMode::Bw);
        for invalid in [
            &br#"{"source":"glass"}"#[..],
            br#"{"color":"sepia"}"#,
            br#"{"resolution":5000}"#,
            br#"{"source":"flatbed","duplex":true}"#,
            b"[1,2]",
            b"not json",
        ] {
            assert!(ScanOptions::parse(invalid).is_err());
        }
        let shared = shared_with(Config::default(), no_discovery());
        let response = shared.handle(&post_scan(r#"{"source":"glass"}"#));
        assert_eq!(response.status, 400);
        assert_eq!(json_body(&response)["error"], "bad_request");
    }

    #[test]
    fn reports_stable_codes_for_missing_and_unreachable_scanners() {
        let shared = shared_with(Config::default(), no_discovery());
        let response = shared.handle(&post_scan("{}"));
        assert_eq!(response.status, 503);
        assert_eq!(json_body(&response)["error"], "no_scanner");
        assert_eq!(
            response.get_header("Access-Control-Allow-Origin"),
            Some(CONSOLE)
        );

        // Nothing listens on port 1.
        let shared = shared_with(scanner_config("http://127.0.0.1:1/eSCL/"), no_discovery());
        let response = shared.handle(&post_scan("{}"));
        assert_eq!(response.status, 502);
        assert_eq!(json_body(&response)["error"], "scanner_unreachable");
        let status = json_body(&shared.status());
        assert_eq!(status["scanner"]["name"], "127.0.0.1");
        assert_eq!(status["scanner"]["reachable"], false);
    }

    #[test]
    fn reports_an_empty_feeder() {
        let scanner = MockServer::start(|request| match request.path.as_str() {
            "/eSCL/ScannerStatus" => {
                MockReply::xml(&STATUS_LOADED.replace("ScannerAdfLoaded", "ScannerAdfEmpty"))
            }
            "/eSCL/ScanJobs" => MockReply::status(500),
            _ => MockReply::xml(EPSON_CAPS),
        });
        let shared = shared_with(scanner_config(&scanner.url()), no_discovery());
        let response = shared.handle(&post_scan("{}"));
        assert_eq!(response.status, 422);
        assert_eq!(json_body(&response)["error"], "adf_empty");
        // The flatbed has no Black and White mode on this scanner.
        let response = shared.handle(&post_scan(r#"{"source":"flatbed","color":"bw"}"#));
        assert_eq!(response.status, 422);
        assert_eq!(json_body(&response)["error"], "unsupported");
    }

    #[test]
    fn finds_the_only_scanner_when_none_is_saved() {
        let scanner = MockServer::start(|_| MockReply::xml(EPSON_CAPS));
        let url = scanner.url();
        let discover: Discover = Arc::new(move |_| {
            Ok(vec![FoundScanner {
                id: "4a3f-epson".into(),
                name: "EPSON DS-790WN".into(),
                model: Some("DS-790WN".into()),
                urls: vec![url.clone()],
            }])
        });
        let shared = shared_with(Config::default(), discover);
        shared.probe();
        let status = json_body(&shared.status());
        assert_eq!(status["scanner"]["name"], "EPSON DS-790WN");
        assert_eq!(status["scanner"]["uuid"], "4a3f-epson");
        assert_eq!(status["scanner"]["reachable"], true);
        let config = shared.paths.load_config().unwrap();
        assert_eq!(config.scanner_id.as_deref(), Some("4a3f-epson"));
    }

    fn send(port: u16, request: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let end = find_head_end(&raw).unwrap();
        let head = String::from_utf8(raw[..end].to_vec()).unwrap();
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let headers = lines
            .map(|line| {
                let (name, value) = line.split_once(':').unwrap();
                (name.trim().to_ascii_lowercase(), value.trim().to_string())
            })
            .collect();
        (status, headers, raw[end + 4..].to_vec())
    }

    fn post(port: u16, body: &str) -> String {
        format!(
            "POST /v1/scan HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {CONSOLE}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn scans_over_http_one_at_a_time_and_returns_the_pdf() {
        let (release, released) = mpsc::channel::<()>();
        let released = Mutex::new(released);
        let scanner = MockServer::start(move |request| {
            match (request.method.as_str(), request.path.as_str()) {
                ("GET", "/eSCL/ScannerCapabilities") => MockReply::xml(EPSON_CAPS),
                ("GET", "/eSCL/ScannerStatus") => MockReply::xml(STATUS_LOADED),
                ("POST", "/eSCL/ScanJobs") => {
                    MockReply::status(201).header("Location", "/eSCL/ScanJobs/1")
                }
                ("GET", "/eSCL/ScanJobs/1/NextDocument") if request.seen < 2 => {
                    if request.seen == 0 {
                        // Hold the first page until the test has tried a
                        // second scan.
                        let _ = released.lock().unwrap().recv();
                    }
                    MockReply::bytes("image/jpeg", fake_jpeg(2480, 3508, 3))
                }
                _ => MockReply::status(404),
            }
        });
        let paths = Paths::at(temp_dir("bridge-http"));
        paths.save_config(&scanner_config(&scanner.url())).unwrap();
        let bridge = Bridge::bind(Options {
            port: 0,
            origins: policy(),
            paths: paths.clone(),
            discover: no_discovery(),
            monitor: false,
        })
        .unwrap();
        let port = bridge.port();
        thread::spawn(move || bridge.run());

        let first = thread::spawn(move || send(port, &post(port, r#"{"duplex":true}"#)));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !scanner
            .requests()
            .iter()
            .any(|request| request.path.ends_with("/NextDocument"))
        {
            assert!(Instant::now() < deadline, "the first scan never started");
            thread::sleep(Duration::from_millis(20));
        }

        let (status, headers, body) = send(port, &post(port, "{}"));
        assert_eq!(status, 409);
        assert_eq!(
            header(&headers, "access-control-allow-origin"),
            Some(CONSOLE)
        );
        let error: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(error["error"], "busy");

        let (status, _, body) = send(
            port,
            &format!("GET /v1/status HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"),
        );
        assert_eq!(status, 200);
        let state: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(state["busy"], true);
        assert_eq!(state["scanner"]["name"], "EPSON DS-790WN");

        release.send(()).unwrap();
        let (status, headers, pdf) = first.join().unwrap();
        assert_eq!(status, 200);
        assert_eq!(header(&headers, "content-type"), Some("application/pdf"));
        let disposition = header(&headers, "content-disposition").unwrap();
        assert!(
            disposition.starts_with("attachment; filename=\"scan-")
                && disposition.ends_with(".pdf\"")
                && disposition.len() == "attachment; filename=\"scan-YYYYMMDD-HHMMSS.pdf\"".len(),
            "{disposition}"
        );
        assert_eq!(
            header(&headers, "access-control-allow-origin"),
            Some(CONSOLE)
        );
        assert_eq!(
            header(&headers, "access-control-expose-headers"),
            Some("Content-Disposition")
        );
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        assert_eq!(document.get_pages().len(), 2);
        let job = scanner
            .requests()
            .into_iter()
            .find(|request| request.path == "/eSCL/ScanJobs")
            .unwrap();
        assert!(String::from_utf8_lossy(&job.body).contains("<scan:Duplex>true</scan:Duplex>"));

        // The scanner is free again.
        let (status, _, body) = send(
            port,
            &format!(
                "GET /v1/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {CONSOLE}\r\n\r\n"
            ),
        );
        assert_eq!(status, 200);
        let state: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(state["busy"], false);
        let log = fs::read_to_string(paths.dir().join("bridge.log")).unwrap();
        assert!(log.contains("POST /v1/scan origin=https://console.gmed-health.com -> 409"));
    }

    #[test]
    fn limits_request_size() {
        let paths = Paths::at(temp_dir("bridge-limits"));
        let bridge = Bridge::bind(Options {
            port: 0,
            origins: policy(),
            paths,
            discover: no_discovery(),
            monitor: false,
        })
        .unwrap();
        let port = bridge.port();
        thread::spawn(move || bridge.run());

        let big = format!(
            "POST /v1/scan HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {CONSOLE}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY_BYTES + 1
        );
        let (status, _, _) = send(port, &big);
        assert_eq!(status, 413);

        let long_header = format!(
            "GET /v1/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {}\r\n\r\n",
            "a".repeat(MAX_HEAD_BYTES + 10)
        );
        let (status, _, _) = send(port, &long_header);
        assert_eq!(status, 431);

        let (status, _, _) = send(port, "GARBAGE\r\n\r\n");
        assert_eq!(status, 400);

        let (status, _, _) = send(
            port,
            &format!(
                "GET /v1/nothing HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {CONSOLE}\r\n\r\n"
            ),
        );
        assert_eq!(status, 404);
    }

    #[test]
    fn port_in_use_is_reported() {
        let first = Bridge::bind(Options {
            port: 0,
            origins: policy(),
            paths: Paths::at(temp_dir("bridge-port")),
            discover: no_discovery(),
            monitor: false,
        })
        .unwrap();
        let error = Bridge::bind(Options {
            port: first.port(),
            origins: policy(),
            paths: Paths::at(temp_dir("bridge-port-2")),
            discover: no_discovery(),
            monitor: false,
        })
        .err()
        .unwrap();
        assert!(error.downcast_ref::<PortInUse>().is_some());
    }
}
