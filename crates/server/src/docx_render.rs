use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

pub(crate) use gmed_doc_engine::docx_render::{
    ConvertError, PageFrame, converter_available, docx_to_pdf, prepare_docx,
};

const INVALID_PDF: &str = "The converted document could not be read";
const LETTERHEAD_XOBJECT: &str = "GmedLetterhead";

pub(crate) fn pdf_page_count(pdf: &[u8]) -> Result<usize, &'static str> {
    let document = Document::load_mem(pdf).map_err(|_| INVALID_PDF)?;
    match document.get_pages().len() {
        0 => Err(INVALID_PDF),
        pages => Ok(pages),
    }
}

fn inherited_page_attribute(document: &Document, page_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut node = document.get_dictionary(page_id).ok()?;
    for _ in 0..32 {
        if let Ok(value) = node.get(key) {
            return Some(value.clone());
        }
        let parent = node.get(b"Parent").and_then(Object::as_reference).ok()?;
        node = document.get_dictionary(parent).ok()?;
    }
    None
}

pub(crate) fn stamp_letterhead(content: &[u8], letterhead: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut document = Document::load_mem(content).map_err(|_| INVALID_PDF)?;
    let mut head = Document::load_mem(letterhead).map_err(|_| INVALID_PDF)?;
    if document.is_encrypted() || head.is_encrypted() {
        return Err(INVALID_PDF);
    }
    let first_free = document
        .objects
        .keys()
        .map(|id| id.0)
        .max()
        .unwrap_or(0)
        .max(document.max_id)
        + 1;
    head.renumber_objects_with(first_free);

    let mut forms = Vec::new();
    for page_id in head.get_pages().values() {
        let mut form = Dictionary::new();
        form.set("Type", Object::Name(b"XObject".to_vec()));
        form.set("Subtype", Object::Name(b"Form".to_vec()));
        form.set(
            "BBox",
            inherited_page_attribute(&head, *page_id, b"MediaBox").ok_or(INVALID_PDF)?,
        );
        form.set(
            "Resources",
            inherited_page_attribute(&head, *page_id, b"Resources")
                .unwrap_or_else(|| Object::Dictionary(Dictionary::new())),
        );
        forms.push(Stream::new(form, head.get_page_content(*page_id)));
    }
    if forms.is_empty() {
        return Err(INVALID_PDF);
    }

    let mut max_id = first_free;
    for (id, object) in std::mem::take(&mut head.objects) {
        let node_type = object
            .as_dict()
            .ok()
            .and_then(|dict| dict.get(b"Type").ok())
            .and_then(|value| value.as_name().ok());
        if matches!(
            node_type,
            Some(b"Catalog") | Some(b"Pages") | Some(b"Page") | Some(b"Outlines")
        ) {
            continue;
        }
        max_id = max_id.max(id.0);
        document.objects.insert(id, object);
    }
    document.max_id = document.max_id.max(max_id);
    let form_ids: Vec<ObjectId> = forms
        .into_iter()
        .map(|form| document.add_object(form))
        .collect();

    let pages: Vec<ObjectId> = document.get_pages().values().copied().collect();
    if pages.is_empty() {
        return Err(INVALID_PDF);
    }
    for (index, page_id) in pages.iter().enumerate() {
        let form_id = form_ids[index.min(form_ids.len() - 1)];
        let own_resources = document
            .get_dictionary(*page_id)
            .map_err(|_| INVALID_PDF)?
            .has(b"Resources");
        if !own_resources
            && let Some(resources) = inherited_page_attribute(&document, *page_id, b"Resources")
        {
            let resources = match resources {
                Object::Reference(id) => document.get_object(id).map_err(|_| INVALID_PDF)?.clone(),
                other => other,
            };
            document
                .get_dictionary_mut(*page_id)
                .map_err(|_| INVALID_PDF)?
                .set("Resources", resources);
        }
        document
            .add_xobject(*page_id, LETTERHEAD_XOBJECT, form_id)
            .map_err(|_| INVALID_PDF)?;

        let existing = match document
            .get_dictionary(*page_id)
            .map_err(|_| INVALID_PDF)?
            .get(b"Contents")
        {
            Ok(Object::Reference(id)) => match document.get_object(*id) {
                Ok(Object::Array(items)) => items.clone(),
                _ => vec![Object::Reference(*id)],
            },
            Ok(Object::Array(items)) => items.clone(),
            _ => Vec::new(),
        };
        let open = document.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
        let close = document.add_object(Stream::new(
            Dictionary::new(),
            format!("\nQ\nq /{LETTERHEAD_XOBJECT} Do Q\n").into_bytes(),
        ));
        let mut contents = Vec::with_capacity(existing.len() + 2);
        contents.push(Object::Reference(open));
        contents.extend(existing);
        contents.push(Object::Reference(close));
        document
            .get_dictionary_mut(*page_id)
            .map_err(|_| INVALID_PDF)?
            .set("Contents", contents);
    }

    let mut bytes = Vec::new();
    document.save_to(&mut bytes).map_err(|_| INVALID_PDF)?;
    Ok(bytes)
}
