use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer, XmlVersion};
use uuid::Uuid;

const MAX_DOCX_ENTRIES: usize = 2_000;
const MAX_DOCX_UNPACKED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_XML_EVENTS: usize = 1_500_000;
const CONVERSION_TIMEOUT: Duration = Duration::from_secs(120);
const INVALID_DOCX: &str = "The Word file could not be read";

const A4_WIDTH_TWIPS: u32 = 11_906;
const A4_HEIGHT_TWIPS: u32 = 16_838;

#[derive(Clone, Copy)]
pub struct PageFrame {
    pub top_mm: f32,
    pub bottom_mm: f32,
    pub left_mm: f32,
    pub right_mm: f32,
}

pub fn mm_to_twips(mm: f32) -> u32 {
    (mm * 1440.0 / 25.4).round() as u32
}

fn attribute_value(event: &BytesStart<'_>, name: &str) -> Option<String> {
    event.attributes().flatten().find_map(|attribute| {
        if attribute.key.local_name().as_ref() != name {
            return None;
        }
        attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .ok()
            .map(|value| value.into_owned())
    })
}

fn with_attributes(
    event: &BytesStart<'_>,
    changes: &[(&str, &str, Option<String>)],
) -> BytesStart<'static> {
    let mut element = BytesStart::new(event.name().as_ref().to_string());
    let mut seen = Vec::new();
    for attribute in event.attributes().flatten() {
        let local = attribute.key.local_name();
        match changes.iter().find(|(name, _, _)| *name == local.as_ref()) {
            Some((name, qualified, value)) => {
                seen.push(*name);
                if let Some(value) = value {
                    element.push_attribute((*qualified, value.as_str()));
                }
            }
            None => {
                let value = attribute
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map(|value| value.into_owned())
                    .unwrap_or_default();
                element.push_attribute((attribute.key.as_ref(), value.as_str()));
            }
        }
    }
    for (name, qualified, value) in changes {
        if let (false, Some(value)) = (seen.contains(name), value) {
            element.push_attribute((*qualified, value.as_str()));
        }
    }
    element
}

fn letterhead_page_element(
    event: &BytesStart<'_>,
    frame: PageFrame,
) -> Option<BytesStart<'static>> {
    match event.local_name().as_ref() {
        "pgSz" => Some(with_attributes(
            event,
            &[
                ("w", "w:w", Some(A4_WIDTH_TWIPS.to_string())),
                ("h", "w:h", Some(A4_HEIGHT_TWIPS.to_string())),
                ("orient", "w:orient", None),
            ],
        )),
        "pgMar" => {
            let side = |name: &str, least_mm: f32| {
                let least = mm_to_twips(least_mm);
                attribute_value(event, name)
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(least)
                    .clamp(least, (A4_WIDTH_TWIPS / 3).max(least))
                    .to_string()
            };
            Some(with_attributes(
                event,
                &[
                    ("top", "w:top", Some(mm_to_twips(frame.top_mm).to_string())),
                    (
                        "bottom",
                        "w:bottom",
                        Some(mm_to_twips(frame.bottom_mm).to_string()),
                    ),
                    ("left", "w:left", Some(side("left", frame.left_mm))),
                    ("right", "w:right", Some(side("right", frame.right_mm))),
                    ("header", "w:header", Some("0".to_string())),
                    ("footer", "w:footer", Some("0".to_string())),
                    ("gutter", "w:gutter", Some("0".to_string())),
                ],
            ))
        }
        _ => None,
    }
}

fn fill_paragraph(
    events: Vec<Event<'static>>,
    fill: &dyn Fn(&str) -> String,
) -> Vec<Event<'static>> {
    let mut segments: Vec<(usize, usize, String)> = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Start(element) if element.local_name().as_ref() == "t" => {
                open = Some((index, String::new()));
            }
            Event::End(element) if element.local_name().as_ref() == "t" => {
                if let Some((start, text)) = open.take() {
                    segments.push((start, index, text));
                }
            }
            Event::Text(text) => {
                if let Some((_, buffer)) = open.as_mut() {
                    buffer.push_str(&text.xml10_content());
                }
            }
            Event::CData(data) => {
                if let Some((_, buffer)) = open.as_mut() {
                    buffer.push_str(data);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, buffer)) = open.as_mut() {
                    if reference.is_char_ref() {
                        if let Ok(Some(character)) = reference.resolve_char_ref() {
                            buffer.push(character);
                        }
                    } else if let Some(resolved) = quick_xml::escape::resolve_xml_entity(reference)
                    {
                        buffer.push_str(resolved);
                    }
                }
            }
            _ => {}
        }
    }
    let full: String = segments.iter().map(|(_, _, text)| text.as_str()).collect();
    if !full.contains("{{") {
        return events;
    }
    let filled_full = fill(&full);
    let mut filled: Vec<String> = segments.iter().map(|(_, _, text)| fill(text)).collect();
    if filled.concat() != filled_full {
        filled = vec![String::new(); segments.len()];
        filled[0] = filled_full;
    }

    let mut out = Vec::with_capacity(events.len());
    let mut segment = 0usize;
    for (index, event) in events.into_iter().enumerate() {
        let Some((start, end, _)) = segments.get(segment) else {
            out.push(event);
            continue;
        };
        if index == *start {
            if let Event::Start(element) = &event {
                out.push(Event::Start(with_attributes(
                    element,
                    &[("space", "xml:space", Some("preserve".to_string()))],
                )));
            }
            out.push(Event::Text(BytesText::new(&filled[segment]).into_owned()));
        } else if index == *end {
            out.push(event);
            segment += 1;
        } else if index < *start {
            out.push(event);
        }
    }
    out
}

fn is_dangerous_field_instruction(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    [
        "INCLUDETEXT",
        "INCLUDEPICTURE",
        "DDEAUTO",
        "DDE ",
        "DDE\t",
        "IMPORT ",
        "DATABASE ",
        "LINK ",
        "EMBED ",
        "RD ",
    ]
    .iter()
    .any(|keyword| upper.contains(keyword))
}

fn is_stripped_document_element(element: &BytesStart<'_>) -> bool {
    match element.local_name().as_ref() {
        "headerReference" | "footerReference" | "titlePg" | "altChunk" | "control" | "object"
        | "OLEObject" => true,
        "fldSimple" => attribute_value(element, "instr")
            .is_some_and(|instr| is_dangerous_field_instruction(&instr)),
        _ => false,
    }
}

fn rewrite_document_xml(
    xml: &str,
    frame: PageFrame,
    fill: Option<&dyn Fn(&str) -> String>,
) -> Result<Vec<u8>, &'static str> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut paragraph: Option<(usize, Vec<Event<'static>>)> = None;
    let mut skip_depth = 0usize;
    let mut instr_text_depth = 0usize;
    let mut events = 0usize;
    loop {
        events += 1;
        if events > MAX_XML_EVENTS {
            return Err("The Word file is too large");
        }
        let raw_event = reader.read_event().map_err(|_| INVALID_DOCX)?;
        if skip_depth > 0 {
            match raw_event {
                Event::Eof => return Err(INVALID_DOCX),
                Event::Start(_) => skip_depth += 1,
                Event::End(_) => skip_depth -= 1,
                _ => {}
            }
            continue;
        }
        let event = match raw_event {
            Event::Eof => break,
            Event::DocType(_) => return Err(INVALID_DOCX),
            Event::Empty(element) if is_stripped_document_element(&element) => {
                continue;
            }
            Event::Start(element) if is_stripped_document_element(&element) => {
                skip_depth = 1;
                continue;
            }
            Event::Start(element) if element.local_name().as_ref() == "instrText" => {
                instr_text_depth += 1;
                Event::Start(element)
            }
            Event::End(element) if element.local_name().as_ref() == "instrText" => {
                instr_text_depth = instr_text_depth.saturating_sub(1);
                Event::End(element)
            }
            Event::Text(text) if instr_text_depth > 0 => {
                if is_dangerous_field_instruction(&text.xml10_content()) {
                    return Err(INVALID_DOCX);
                }
                Event::Text(text)
            }
            Event::CData(data) if instr_text_depth > 0 => {
                if is_dangerous_field_instruction(&data) {
                    return Err(INVALID_DOCX);
                }
                Event::CData(data)
            }
            Event::Empty(element) => match letterhead_page_element(&element, frame) {
                Some(replaced) => Event::Empty(replaced),
                None => Event::Empty(element),
            },
            Event::Start(element) => match letterhead_page_element(&element, frame) {
                Some(replaced) => Event::Start(replaced),
                None => Event::Start(element),
            },
            other => other,
        };

        let opens_paragraph =
            matches!(&event, Event::Start(element) if element.local_name().as_ref() == "p");
        let closes_paragraph =
            matches!(&event, Event::End(element) if element.local_name().as_ref() == "p");
        match (paragraph.as_mut(), fill) {
            (Some((depth, buffered)), Some(fill)) => {
                if opens_paragraph {
                    *depth += 1;
                } else if closes_paragraph {
                    *depth -= 1;
                }
                buffered.push(event.into_owned());
                if *depth == 0 {
                    let (_, buffered) = paragraph.take().unwrap_or_default();
                    for event in fill_paragraph(buffered, fill) {
                        writer.write_event(event).map_err(|_| INVALID_DOCX)?;
                    }
                }
            }
            (None, Some(_)) if opens_paragraph => {
                paragraph = Some((1, vec![event.into_owned()]));
            }
            _ => writer.write_event(event).map_err(|_| INVALID_DOCX)?,
        }
    }
    if paragraph.is_some() || skip_depth > 0 {
        return Err(INVALID_DOCX);
    }
    Ok(writer.into_inner())
}

fn is_blocked_relationship(element: &BytesStart<'_>) -> bool {
    if element.local_name().as_ref() != "Relationship" {
        return false;
    }
    let target = attribute_value(element, "Target").unwrap_or_default();
    let trimmed_target = target.trim();
    let lower_target = trimmed_target.to_ascii_lowercase();
    let is_external_mode = attribute_value(element, "TargetMode")
        .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("External"));
    let looks_external_target = lower_target.starts_with("http://")
        || lower_target.starts_with("https://")
        || lower_target.starts_with("file:")
        || lower_target.starts_with("ftp://")
        || lower_target.starts_with("smb:")
        || lower_target.starts_with("ldap:")
        || lower_target.starts_with("gopher:")
        || lower_target.starts_with("data:")
        || lower_target.starts_with("javascript:")
        || trimmed_target.starts_with("\\\\")
        || trimmed_target.starts_with("//");
    if !is_external_mode && !looks_external_target {
        return false;
    }
    let is_safe_hyperlink = attribute_value(element, "Type")
        .is_some_and(|kind| kind.trim().ends_with("/hyperlink"))
        && (lower_target.starts_with("https://")
            || lower_target.starts_with("http://")
            || lower_target.starts_with("mailto:")
            || trimmed_target.starts_with('#'));
    !is_safe_hyperlink
}

fn strip_external_relationships(xml: &str) -> Result<Vec<u8>, &'static str> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut skip_depth = 0usize;
    let mut events = 0usize;
    loop {
        events += 1;
        if events > MAX_XML_EVENTS {
            return Err("The Word file is too large");
        }
        let raw_event = reader.read_event().map_err(|_| INVALID_DOCX)?;
        if skip_depth > 0 {
            match raw_event {
                Event::Eof => return Err(INVALID_DOCX),
                Event::Start(_) => skip_depth += 1,
                Event::End(_) => skip_depth -= 1,
                _ => {}
            }
            continue;
        }
        match raw_event {
            Event::Eof => break,
            Event::DocType(_) => return Err(INVALID_DOCX),
            Event::Empty(element) if is_blocked_relationship(&element) => {}
            Event::Start(element) if is_blocked_relationship(&element) => {
                skip_depth = 1;
            }
            event => writer.write_event(event).map_err(|_| INVALID_DOCX)?,
        }
    }
    if skip_depth > 0 {
        return Err(INVALID_DOCX);
    }
    Ok(writer.into_inner())
}

fn sanitize_auxiliary_xml(xml: &str) -> Result<Vec<u8>, &'static str> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut skip_depth = 0usize;
    let mut events = 0usize;
    loop {
        events += 1;
        if events > MAX_XML_EVENTS {
            return Err("The Word file is too large");
        }
        let raw_event = reader.read_event().map_err(|_| INVALID_DOCX)?;
        if skip_depth > 0 {
            match raw_event {
                Event::Eof => return Err(INVALID_DOCX),
                Event::Start(_) => skip_depth += 1,
                Event::End(_) => skip_depth -= 1,
                _ => {}
            }
            continue;
        }
        match raw_event {
            Event::Eof => break,
            Event::DocType(_) => return Err(INVALID_DOCX),
            Event::Empty(element)
                if matches!(
                    element.local_name().as_ref(),
                    "attachedTemplate" | "altChunk" | "control" | "OLEObject"
                ) => {}
            Event::Start(element)
                if matches!(
                    element.local_name().as_ref(),
                    "attachedTemplate" | "altChunk" | "control" | "OLEObject"
                ) =>
            {
                skip_depth = 1;
            }
            event => writer.write_event(event).map_err(|_| INVALID_DOCX)?,
        }
    }
    if skip_depth > 0 {
        return Err(INVALID_DOCX);
    }
    Ok(writer.into_inner())
}

fn is_disallowed_docx_part(lower_name: &str) -> bool {
    lower_name.ends_with("vbaproject.bin")
        || lower_name.ends_with("vbadata.xml")
        || lower_name.ends_with(".bin")
        || lower_name.starts_with("word/embeddings/")
        || lower_name.starts_with("word/activex/")
        || lower_name.starts_with("customxml/")
}

pub fn prepare_docx(
    docx: &[u8],
    frame: PageFrame,
    fill: Option<&dyn Fn(&str) -> String>,
) -> Result<Vec<u8>, &'static str> {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).map_err(|_| INVALID_DOCX)?;
    if archive.len() > MAX_DOCX_ENTRIES {
        return Err("The Word file is too large");
    }
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut unpacked = 0u64;
    let mut has_document = false;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| INVALID_DOCX)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().map_err(|_| INVALID_DOCX)?.to_string();
        if name.starts_with('/') || name.contains("..") || name.contains('\\') {
            return Err(INVALID_DOCX);
        }
        let mut data = Vec::new();
        (&mut file)
            .take(MAX_DOCX_UNPACKED_BYTES - unpacked + 1)
            .read_to_end(&mut data)
            .map_err(|_| INVALID_DOCX)?;
        unpacked += data.len() as u64;
        if unpacked > MAX_DOCX_UNPACKED_BYTES {
            return Err("The Word file is too large");
        }
        let lower = name.to_ascii_lowercase();
        if is_disallowed_docx_part(&lower) {
            continue;
        }
        let data = if name == "word/document.xml" {
            has_document = true;
            let xml = std::str::from_utf8(&data).map_err(|_| INVALID_DOCX)?;
            rewrite_document_xml(xml, frame, fill)?
        } else if lower.ends_with(".rels") {
            let xml = std::str::from_utf8(&data).map_err(|_| INVALID_DOCX)?;
            strip_external_relationships(xml)?
        } else if lower.ends_with(".xml") {
            let xml = std::str::from_utf8(&data).map_err(|_| INVALID_DOCX)?;
            sanitize_auxiliary_xml(xml)?
        } else {
            data
        };
        out.start_file(name, options).map_err(|_| INVALID_DOCX)?;
        out.write_all(&data).map_err(|_| INVALID_DOCX)?;
    }
    if !has_document {
        return Err("The file is not a Word document (.docx)");
    }
    Ok(out.finish().map_err(|_| INVALID_DOCX)?.into_inner())
}

#[derive(Debug)]
pub enum ConvertError {
    Unavailable,
    Failed(String),
}

fn soffice_binary() -> String {
    std::env::var("GMED_SOFFICE_BIN")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "soffice".to_string())
}

fn conversion_root() -> PathBuf {
    std::env::temp_dir().join("gmed-docx")
}

static CONVERSION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn converter_available() -> bool {
    crate::subprocess::sanitized_tokio_command(soffice_binary())
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .is_ok_and(|status| status.success())
}

struct TempDirGuard(Option<PathBuf>);

impl TempDirGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

fn create_private_dir_all(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

pub async fn docx_to_pdf(docx: &[u8]) -> Result<Vec<u8>, ConvertError> {
    let _guard = tokio::time::timeout(CONVERSION_TIMEOUT, CONVERSION.lock())
        .await
        .map_err(|_| ConvertError::Failed("conversion queue timed out".to_string()))?;
    let root = conversion_root();
    let work = root.join(Uuid::new_v4().to_string());
    let profile = work.join("profile");
    let out_dir = work.join("out");
    let input = work.join("document.docx");
    let failed =
        |context: &str, error: std::io::Error| ConvertError::Failed(format!("{context}: {error}"));
    let mut cleanup = TempDirGuard(Some(work.clone()));

    let docx_bytes = docx.to_vec();
    let result: Result<Vec<u8>, ConvertError> = async {
        let out_dir_for_setup = out_dir.clone();
        let profile_for_setup = profile.clone();
        let input_for_setup = input.clone();
        tokio::task::spawn_blocking(move || -> Result<(), (&'static str, std::io::Error)> {
            create_private_dir_all(&root).map_err(|error| ("prepare conversion root", error))?;
            create_private_dir_all(&out_dir_for_setup)
                .map_err(|error| ("prepare conversion directory", error))?;
            create_private_dir_all(&profile_for_setup)
                .map_err(|error| ("prepare conversion profile", error))?;
            write_private_file(&input_for_setup, &docx_bytes)
                .map_err(|error| ("write conversion input", error))?;
            Ok(())
        })
        .await
        .map_err(|error| ConvertError::Failed(format!("prepare conversion task: {error}")))?
        .map_err(|(context, error)| failed(context, error))?;

        let mut command = crate::subprocess::sanitized_tokio_command(soffice_binary());
        command
            .args([
                "--headless",
                "--norestore",
                "--nolockcheck",
                "--nodefault",
                "--nofirststartwizard",
            ])
            .arg(format!(
                "-env:UserInstallation=file://{}",
                profile.display()
            ))
            .args(["--convert-to", "pdf", "--outdir"])
            .arg(&out_dir)
            .arg(&input)
            .env("HOME", &work)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let output = match tokio::time::timeout(CONVERSION_TIMEOUT, command.output()).await {
            Err(_) => Err(ConvertError::Failed("conversion timed out".to_string())),
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(ConvertError::Unavailable)
            }
            Ok(Err(error)) => Err(failed("start LibreOffice", error)),
            Ok(Ok(output)) => Ok(output),
        }?;
        match tokio::fs::read(out_dir.join("document.pdf")).await {
            Ok(pdf) if pdf.starts_with(b"%PDF-") => Ok(pdf),
            _ => Err(ConvertError::Failed(format!(
                "LibreOffice produced no PDF (exit {:?}): {}",
                output.status.code(),
                String::from_utf8_lossy(&output.stderr)
                    .chars()
                    .take(400)
                    .collect::<String>()
            ))),
        }
    }
    .await;

    cleanup.disarm();
    let _ = tokio::fs::remove_dir_all(&work).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docx_with(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in parts {
            archive.start_file(*name, options).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn part(docx: &[u8], name: &str) -> Option<String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
        let mut file = archive.by_name(name).ok()?;
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        Some(text)
    }

    const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Sehr geehrte Frau {{patient_last_name}},</w:t></w:r></w:p>
    <w:p><w:r><w:t xml:space="preserve">geboren am {{birth_</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>date}} &amp; mehr</w:t></w:r></w:p>
    <w:p><w:r><w:t>Ohne Variable</w:t></w:r></w:p>
    <w:sectPr>
      <w:headerReference w:type="default" r:id="rId7"/>
      <w:footerReference w:type="default" r:id="rId8"/>
      <w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>
      <w:pgMar w:top="720" w:right="200" w:bottom="720" w:left="1700" w:header="708" w:footer="708" w:gutter="0"/>
      <w:titlePg/>
    </w:sectPr>
  </w:body>
</w:document>"#;

    const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="https://example.invalid/track.png" TargetMode="External"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.invalid/" TargetMode="External"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="file:///C:/x.dotm" TargetMode="External"/>
</Relationships>"#;

    const FRAME: PageFrame = PageFrame {
        top_mm: 36.5,
        bottom_mm: 34.0,
        left_mm: 25.0,
        right_mm: 20.0,
    };

    fn fill(text: &str) -> String {
        text.replace("{{patient_last_name}}", "Muster & Söhne <GmbH>")
            .replace("{{birth_date}}", "07.03.1990")
    }

    #[test]
    fn docx_gets_the_letterhead_page_and_loses_its_own_header_and_footer() {
        let docx = docx_with(&[
            ("[Content_Types].xml", "<Types/>"),
            ("word/document.xml", DOCUMENT),
            ("word/_rels/document.xml.rels", RELS),
            ("word/vbaProject.bin", "macro"),
            ("word/media/image1.png", "png"),
        ]);
        let prepared = prepare_docx(&docx, FRAME, None).unwrap();
        let document = part(&prepared, "word/document.xml").unwrap();
        assert!(!document.contains("headerReference"));
        assert!(!document.contains("footerReference"));
        assert!(!document.contains("titlePg"));
        assert!(
            document.contains(r#"<w:pgSz w:w="11906" w:h="16838"/>"#),
            "{document}"
        );
        assert!(
            document.contains(
                r#"<w:pgMar w:top="2069" w:right="1134" w:bottom="1928" w:left="1700" w:header="0" w:footer="0" w:gutter="0"/>"#
            ),
            "{document}"
        );
        assert!(document.contains("{{patient_last_name}}"));

        let rels = part(&prepared, "word/_rels/document.xml.rels").unwrap();
        assert!(rels.contains("rId1") && rels.contains("rId3"));
        assert!(!rels.contains("rId2") && !rels.contains("rId4"), "{rels}");
        assert!(part(&prepared, "word/vbaProject.bin").is_none());
        assert_eq!(
            part(&prepared, "word/media/image1.png").as_deref(),
            Some("png")
        );
    }

    #[test]
    fn variables_are_filled_even_when_word_split_them_over_runs() {
        let docx = docx_with(&[("word/document.xml", DOCUMENT)]);
        let prepared = prepare_docx(&docx, FRAME, Some(&fill)).unwrap();
        let document = part(&prepared, "word/document.xml").unwrap();
        assert!(
            document.contains(
                r#"<w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Sehr geehrte Frau Muster &amp; Söhne &lt;GmbH&gt;,</w:t>"#
            ),
            "{document}"
        );
        assert!(
            document.contains(
                r#"<w:t xml:space="preserve">geboren am 07.03.1990 &amp; mehr</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve"></w:t>"#
            ),
            "{document}"
        );
        assert!(document.contains("<w:t>Ohne Variable</w:t>"));
        assert!(!document.contains("{{"));
    }

    #[test]
    fn broken_or_foreign_archives_are_refused() {
        assert!(prepare_docx(b"not a zip", FRAME, None).is_err());
        let other = docx_with(&[("other.txt", "x")]);
        assert_eq!(
            prepare_docx(&other, FRAME, None).unwrap_err(),
            "The file is not a Word document (.docx)"
        );
        let unsafe_name = docx_with(&[("../word/document.xml", DOCUMENT)]);
        assert!(prepare_docx(&unsafe_name, FRAME, None).is_err());
    }

    #[test]
    fn twips_follow_millimetres() {
        assert_eq!(mm_to_twips(25.4), 1440);
        assert_eq!(mm_to_twips(36.5), 2069);
    }

    #[test]
    fn strips_non_empty_external_relationships_and_active_parts() {
        let non_empty_rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="https://attacker.invalid/ssrf.png" TargetMode="External"></Relationship>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="file:///etc/passwd" TargetMode="External"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.invalid/" TargetMode="External"></Relationship>
</Relationships>"#;
        let doc_with_elements = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:r><w:t>OK</w:t></w:r></w:p>
    <w:altChunk r:id="rId9"/>
    <w:sectPr><w:headerReference w:type="default" r:id="rId7"></w:headerReference></w:sectPr>
  </w:body>
</w:document>"#;
        let docx = docx_with(&[
            ("word/document.xml", doc_with_elements),
            ("word/_rels/document.xml.rels", non_empty_rels),
            ("word/embeddings/oleObject1.bin", "ole"),
            ("word/activeX/activeX1.xml", "<ax/>"),
            ("customXml/item1.xml", "<custom/>"),
            (
                "word/settings.xml",
                r#"<?xml version="1.0"?><w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:attachedTemplate r:id="rId4"/></w:settings>"#,
            ),
        ]);
        let prepared = prepare_docx(&docx, FRAME, None).unwrap();
        let rels = part(&prepared, "word/_rels/document.xml.rels").unwrap();
        assert!(rels.contains("rId1") && rels.contains("rId4"), "{rels}");
        assert!(!rels.contains("rId2") && !rels.contains("rId3"), "{rels}");
        let doc = part(&prepared, "word/document.xml").unwrap();
        assert!(
            !doc.contains("headerReference") && !doc.contains("altChunk"),
            "{doc}"
        );
        let settings = part(&prepared, "word/settings.xml").unwrap();
        assert!(!settings.contains("attachedTemplate"), "{settings}");
        assert!(part(&prepared, "word/embeddings/oleObject1.bin").is_none());
        assert!(part(&prepared, "word/activeX/activeX1.xml").is_none());
        assert!(part(&prepared, "customXml/item1.xml").is_none());
    }

    #[test]
    fn rejects_doctype_in_auxiliary_xml_and_includetext_fields() {
        let with_xxe = docx_with(&[
            ("word/document.xml", DOCUMENT),
            (
                "word/styles.xml",
                r#"<?xml version="1.0"?><!DOCTYPE foo [<!ENTITY x SYSTEM "file:///etc/passwd">]><w:styles/>"#,
            ),
        ]);
        assert!(prepare_docx(&with_xxe, FRAME, None).is_err());

        let with_includetext = docx_with(&[(
            "word/document.xml",
            r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:instrText> INCLUDETEXT "/etc/passwd" </w:instrText></w:r></w:p></w:body></w:document>"#,
        )]);
        assert!(prepare_docx(&with_includetext, FRAME, None).is_err());
    }
}
