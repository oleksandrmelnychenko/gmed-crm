use axum::Router;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::document_template_imports::*;

#[derive(Clone, Copy)]
struct ServerDocumentTemplateImportDeps;

impl DocumentTemplateImportDeps for ServerDocumentTemplateImportDeps {
    fn page_frame(&self) -> gmed_doc_engine::docx_render::PageFrame {
        super::documents::AGENCY_TEMPLATE_PAGE_FRAME
    }

    fn docx_xml_to_text(&self, xml: &str) -> Result<String, &'static str> {
        docx_xml_to_text(xml)
    }

    fn preview_pdf(
        &self,
        state: &AppState,
        title: &str,
        text: &str,
        docx: Option<&[u8]>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, axum::response::Response>> + Send {
        super::documents::agency_template_preview_pdf(state, title, text, docx)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerDocumentTemplateImportDeps)
}

#[derive(Default)]
struct DocxParagraph {
    text: String,
    align: Option<TemplateLineKind>,
    heading_style: bool,
    runs: Vec<(bool, Option<u32>)>,
}

impl DocxParagraph {
    fn marked_lines(&self) -> String {
        let all_bold = !self.runs.is_empty() && self.runs.iter().all(|(bold, _)| *bold);
        let size = self.runs.iter().filter_map(|(_, size)| *size).max();
        let heading = self.heading_style || (all_bold && size.is_some_and(|size| size >= 28));
        let prefix = if heading {
            HEADING_MARK
        } else {
            match self.align {
                Some(TemplateLineKind::Center) => CENTER_MARK,
                Some(TemplateLineKind::Right) => RIGHT_MARK,
                _ => "",
            }
        };
        self.text
            .split('\n')
            .map(|line| {
                let line = line.trim();
                if line.is_empty() {
                    String::new()
                } else if all_bold && !heading {
                    format!("{prefix}{BOLD_MARK}{line}{BOLD_MARK}")
                } else {
                    format!("{prefix}{line}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn docx_attribute(event: &BytesStart<'_>, name: &str) -> Option<String> {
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

fn docx_toggle_on(event: &BytesStart<'_>) -> bool {
    !matches!(
        docx_attribute(event, "val").as_deref(),
        Some("0" | "false" | "off")
    )
}

#[derive(Default)]
struct DocxRun {
    open: bool,
    bold: bool,
    size: Option<u32>,
    has_text: bool,
}

fn docx_property(
    event: &BytesStart<'_>,
    paragraph: &mut DocxParagraph,
    in_paragraph_properties: bool,
    run: &mut DocxRun,
) {
    match event.local_name().as_ref() {
        "jc" if in_paragraph_properties => {
            paragraph.align = match docx_attribute(event, "val").as_deref() {
                Some("center") => Some(TemplateLineKind::Center),
                Some("right" | "end") => Some(TemplateLineKind::Right),
                _ => None,
            };
        }
        "pStyle" if in_paragraph_properties => {
            let style = docx_attribute(event, "val")
                .unwrap_or_default()
                .to_ascii_lowercase();
            paragraph.heading_style = style == "title" || style.starts_with("heading");
        }
        "b" if run.open && !in_paragraph_properties => run.bold = docx_toggle_on(event),
        "sz" if run.open && !in_paragraph_properties => {
            run.size = docx_attribute(event, "val").and_then(|value| value.parse().ok());
        }
        _ => {}
    }
}

fn docx_xml_to_text(xml: &str) -> Result<String, &'static str> {
    const INVALID: &str = "The Word file could not be read";
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut out = String::new();
    let mut paragraph = DocxParagraph::default();
    let mut run = DocxRun::default();
    let mut in_text = false;
    let mut in_paragraph_properties = false;
    let mut events = 0usize;
    loop {
        events += 1;
        if events > MAX_DOCX_XML_EVENTS {
            return Err("The Word file is too large");
        }
        match reader.read_event() {
            Ok(Event::Start(event)) => {
                match event.local_name().as_ref() {
                    "p" => paragraph = DocxParagraph::default(),
                    "pPr" => in_paragraph_properties = true,
                    "r" => {
                        run = DocxRun {
                            open: true,
                            ..DocxRun::default()
                        }
                    }
                    "t" => in_text = true,
                    _ => {}
                }
                docx_property(&event, &mut paragraph, in_paragraph_properties, &mut run);
            }
            Ok(Event::Empty(event)) => {
                match event.local_name().as_ref() {
                    "tab" => paragraph.text.push(' '),
                    "br" | "cr" => paragraph.text.push('\n'),
                    "p" => out.push('\n'),
                    _ => {}
                }
                docx_property(&event, &mut paragraph, in_paragraph_properties, &mut run);
            }
            Ok(Event::End(event)) => match event.local_name().as_ref() {
                "t" => in_text = false,
                "pPr" => in_paragraph_properties = false,
                "r" => {
                    if run.has_text {
                        paragraph.runs.push((run.bold, run.size));
                    }
                    run = DocxRun::default();
                }
                "p" => {
                    out.push_str(&paragraph.marked_lines());
                    out.push('\n');
                    paragraph = DocxParagraph::default();
                }
                _ => {}
            },
            Ok(Event::Text(text)) => {
                if in_text {
                    let text = text.xml10_content();
                    run.has_text |= !text.trim().is_empty();
                    paragraph.text.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if in_text {
                    run.has_text = true;
                    if reference.is_char_ref() {
                        if let Ok(Some(character)) = reference.resolve_char_ref() {
                            paragraph.text.push(character);
                        }
                    } else {
                        paragraph
                            .text
                            .push_str(resolve_xml_entity(&reference).ok_or(INVALID)?);
                    }
                }
            }
            Ok(Event::DocType(_)) => return Err(INVALID),
            Ok(Event::CData(_)) | Ok(Event::Decl(_)) | Ok(Event::Comment(_)) | Ok(Event::PI(_)) => {
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(INVALID),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn docx_with(document_xml: &str) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        archive.start_file("[Content_Types].xml", options).unwrap();
        archive.write_all(b"<Types/>").unwrap();
        archive.start_file("word/document.xml", options).unwrap();
        archive.write_all(document_xml.as_bytes()).unwrap();
        archive.finish().unwrap().into_inner()
    }

    const SAMPLE_DOCUMENT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Bescheinigung</w:t></w:r></w:p>
    <w:p/>
    <w:p>
      <w:r><w:t xml:space="preserve">Hiermit bestätigen wir, dass {{patient_</w:t></w:r>
      <w:r><w:rPr><w:b/></w:rPr><w:t>name}}</w:t></w:r>
      <w:r><w:t xml:space="preserve">, geboren am {{ birth_date }}, M&amp;M </w:t></w:r>
      <w:r><w:tab/><w:t>betreut wird.</w:t></w:r>
    </w:p>
    <w:p><w:r><w:t>Zeile 1</w:t><w:br/><w:t>Zeile 2</w:t></w:r></w:p>
    <w:p><w:r><w:instrText>PAGE</w:instrText></w:r></w:p>
  </w:body>
</w:document>"#;

    #[test]
    fn docx_text_keeps_paragraphs_and_joins_split_runs() {
        let text = template_text_from_file_with_xml_parser(
            Some("Bescheinigung.docx"),
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            &docx_with(SAMPLE_DOCUMENT_XML),
            docx_xml_to_text,
        )
        .unwrap();
        assert_eq!(
            text,
            "Bescheinigung\n\nHiermit bestätigen wir, dass {{patient_name}}, geboren am \
             {{ birth_date }}, M&M  betreut wird.\nZeile 1\nZeile 2"
        );
        let check = check_variables(&text);
        assert_eq!(check.used, vec!["patient_name", "birth_date"]);
        assert!(check.is_clean());
    }

    #[test]
    fn docx_keeps_heading_bold_and_alignment_as_line_marks() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:jc w:val="center"/><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:pPr>
      <w:r><w:rPr><w:b/><w:bCs/><w:sz w:val="36"/></w:rPr><w:t>Lorem</w:t></w:r>
      <w:r><w:rPr><w:b/><w:sz w:val="36"/></w:rPr><w:t xml:space="preserve"> ipsum</w:t></w:r>
    </w:p>
    <w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:t>Date: 00.00.0000</w:t></w:r></w:p>
    <w:p><w:pPr><w:rPr><w:b/></w:rPr></w:pPr></w:p>
    <w:p><w:r><w:t>Plain text</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>All bold</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t>Bold switched off</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Half</w:t></w:r><w:r><w:t xml:space="preserve"> bold</w:t></w:r></w:p>
    <w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Centred bold</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Styled heading</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let text = template_text_from_file_with_xml_parser(
            Some("sample.docx"),
            None,
            &docx_with(xml),
            docx_xml_to_text,
        )
        .unwrap();
        assert_eq!(
            text,
            "# Lorem ipsum\n>> Date: 00.00.0000\n\nPlain text\n**All bold**\nBold switched off\n\
             Half bold\n>< **Centred bold**\n# Styled heading"
        );
        assert!(template_text_starts_with_heading(&text));
        assert!(!template_text_starts_with_heading("Text\n# Later heading"));
    }
}
