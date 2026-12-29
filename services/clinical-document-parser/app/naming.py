from __future__ import annotations

from dataclasses import dataclass
from datetime import date, datetime
import re
import unicodedata
from zoneinfo import ZoneInfo

_APP_TIME_ZONE = ZoneInfo("Europe/Berlin")


@dataclass(frozen=True)
class DocumentNameSuggestion:
    auto_name: str
    specialty_code: str
    document_type: str
    document_date: date | None
    source_person: str | None
    source_institution: str | None
    category: str
    is_medical: bool
    # The type the text names; None when only the file name could be offered.
    recognized_type: str | None = None


_SPECIALTY_RULES: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("KARDCH", ("kardiochir", "herzchir", "cardiac surgery", "cardiothoracic")),
    ("DERMCH", ("dermatochir", "dermatologische chirurgie", "skin surgery")),
    ("GYNCH", ("gynakologische chirurgie", "gynaekologische chirurgie", "gyn surgery")),
    ("AUGCH", ("ophthalmochir", "augenchir", "ophthalmic surgery")),
    ("NEURCH", ("neurochir", "neurosurg")),
    ("UROCH", ("urochir", "urologische chirurgie", "urologic surgery")),
    ("ENDOCH", ("endokrine chirurgie", "endokrinologische chirurgie", "endocrine surgery")),
    ("PLASTCHIR", ("plastische chirurgie", "plastic surgery", "plastisch-rekonstruktiv")),
    ("VASK", ("gefasschir", "angiolog", "vascular surgery")),
    ("UNFAL", ("unfallchir", "traumatolog", "trauma surgery")),
    ("MKG", ("mund-kiefer-gesicht", "kieferchir", "maxillofacial")),
    ("KFO", ("kieferorthop", "orthodont")),
    ("HISTO/PATHO", ("histolog", "patholog", "biopsie", "biopsy")),
    ("PHYSIO/REHA", ("physiotherap", "rehabilitation", "rehaklinik", "reha ")),
    ("PNEUMO/RESP", ("pneumolog", "pulmonolog", "lungenarzt", "respiratory", "bronchoskop")),
    ("GASTRO", ("gastroenterolog", "gastroskop", "koloskop", "colonoscop", "magen-darm")),
    ("ONKO", ("onkolog", "oncolog", "tumorzentrum", "chemotherap")),
    ("KARDIO", ("kardiolog", "cardiolog", "herzzentrum", "echokardi", "koronar")),
    ("DERMA", ("dermatolog", "hautarzt", "hautklinik")),
    ("RAD", ("radiolog", "radiology", "magnetresonan", "kernspintom", "pet-ct", "rontgen")),
    (
        "LAB",
        (
            "laborbefund",
            "laborergebnis",
            "laborbericht",
            "labormedizin",
            "lab results",
            "lab report",
            "laboratory report",
            "laboratory results",
            "laboratorium",
            "лабораторный анализ",
            "лабораторний аналіз",
            "лабораторное исследование",
            "лабораторне дослідження",
            "анализ крови",
            "аналіз крові",
        ),
    ),
    ("NEURO", ("neurolog", "neurology", "epilep", "multiple sklerose")),
    ("CHIR", ("chirurg", "surgery", "operationsbericht", "op-bericht")),
    ("GYN", ("gynakolog", "gynaekolog", "frauenarzt", "geburtshilfe")),
    ("AUGE", ("ophthalmolog", "augenarzt", "augenklinik")),
    ("HÄMAT", ("hamatolog", "haematolog", "hematolog")),
    ("URO", ("urolog", "prostata", "harnblase")),
    ("SCHLAF", ("schlaflabor", "schlafmedizin", "polysomnograph")),
    ("ENDO", ("endokrinolog", "schilddruse", "diabetolog")),
    ("ORTHOL", ("orthopad", "orthopaed", "orthopedic")),
    ("DENT", ("zahnarzt", "zahnmedizin", "dental")),
    ("PÄD", ("kinderheil", "padiatr", "paediatr", "pediatric")),
    ("HNO", ("hals-nasen-ohren", "hno-klinik", "otorhinolaryng", "ent clinic")),
    ("INFEKT", ("infektiolog", "infectious disease")),
    ("ANA", ("anasthesi", "anaesthes", "anesthes")),
    ("NEPHRO", ("nephrolog", "nierenzentrum", "dialyse")),
    ("PSYCH", ("psychiatr", "psychotherap", "mental health")),
    ("PROKTO", ("proktolog", "coloproctolog")),
    ("RHEUM", ("rheumatolog", "rheumatic")),
    ("GER", ("geriatr", "geriatric")),
    ("ALLMED", ("allgemeinmedizin", "hausarzt", "general practice", "family medicine")),
)

_CATEGORY_SPECIALTY_CODES: dict[str, str] = {
    "medical_gastro": "GASTRO",
    "medical_onko": "ONKO",
    "medical_kardio": "KARDIO",
    "medical_kardch": "KARDCH",
    "medical_derma": "DERMA",
    "medical_dermch": "DERMCH",
    "medical_radiology": "RAD",
    "medical_lab": "LAB",
    "medical_patho_histo": "HISTO/PATHO",
    "medical_neuro": "NEURO",
    "medical_neurch": "NEURCH",
    "medical_chir": "CHIR",
    "medical_gyn": "GYN",
    "medical_gynch": "GYNCH",
    "medical_auge": "AUGE",
    "medical_augch": "AUGCH",
    "medical_hamat": "HÄMAT",
    "medical_uro": "URO",
    "medical_uroch": "UROCH",
    "medical_schlaf": "SCHLAF",
    "medical_endo": "ENDO",
    "medical_endoch": "ENDOCH",
    "medical_vask": "VASK",
    "medical_orthol": "ORTHOL",
    "medical_unfal": "UNFAL",
    "medical_mkg": "MKG",
    "medical_dent": "DENT",
    "medical_kfo": "KFO",
    "medical_plastchir": "PLASTCHIR",
    "medical_pad": "PÄD",
    "medical_physio_reha": "PHYSIO/REHA",
    "medical_hno": "HNO",
    "medical_infekt": "INFEKT",
    "medical_ana": "ANA",
    "medical_nephro": "NEPHRO",
    "medical_psych": "PSYCH",
    "medical_pneumo_resp": "PNEUMO/RESP",
    "medical_prokto": "PROKTO",
    "medical_rheum": "RHEUM",
    "medical_ger": "GER",
    "medical_allmed": "ALLMED",
}

_DOCUMENT_TYPE_RULES: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("Entlassungsbrief", ("entlassungsbrief", "entlassbericht", "discharge letter", "discharge summary")),
    ("Arztbrief", ("arztbrief", "arztlicher brief", "medical letter", "doctor's letter")),
    ("Histologischer Befund", ("histologischer befund", "histology report")),
    ("Pathologischer Befund", ("pathologischer befund", "pathology report")),
    (
        "Laborbefund",
        (
            "laborbefund",
            "laborergebnis",
            "laborbericht",
            "laborwerte",
            "lab report",
            "lab results",
            "laboratory report",
            "laboratory results",
            "blutbild",
            "лабораторный анализ",
            "лабораторний аналіз",
            "анализ крови",
            "аналіз крові",
        ),
    ),
    ("Radiologischer Befund", ("radiologischer befund", "mrt-befund", "mrt befund", "ct-befund", "ct befund", "radiology report")),
    ("OP-Bericht", ("operationsbericht", "op-bericht", "operative report")),
    ("Befundbericht", ("befundbericht", "diagnostic report")),
    ("Befund", ("befund", "untersuchungsergebnis", "findings")),
    ("Gutachten", ("gutachten", "expert opinion")),
    ("Verordnung", ("verordnung", "prescription")),
    ("Überweisung", ("uberweisung", "referral")),
    ("Rechnung", ("rechnung", "invoice")),
    ("Kostenvoranschlag", ("kostenvoranschlag", "cost estimate")),
    ("Zahlungsbeleg", ("zahlungsbeleg", "payment proof", "uberweisungsbeleg")),
    ("Versicherungsunterlage", ("versicherung", "insurance document", "versicherungsnachweis")),
    ("Korrespondenz", ("korrespondenz", "correspondence")),
)

_GENERIC_ARTS = {
    "",
    "report",
    "document",
    "uploaded document",
    "uploaded_document",
    "patient upload",
    "patient_upload",
    "patient medical upload",
    "patient_medical_upload",
    "patient correspondence upload",
    "patient_correspondence_upload",
    "patient analysis upload",
    "patient_analysis_upload",
    "patient conclusion upload",
    "patient_conclusion_upload",
}

_INSTITUTION_MARKERS = (
    "klinikum",
    "klinik",
    "krankenhaus",
    "hospital",
    "universitat",
    "university",
    "medizinisches zentrum",
    "medical center",
    "mvz",
    "arztpraxis",
    "gemeinschaftspraxis",
    "labor ",
    "laboratorium",
    "institut fur",
)

_DATE_PATTERN = re.compile(r"(?<![\d.])(\d{1,2})\s?[./-]\s?(\d{1,2})\s?[./-]\s?(\d{4}|\d{2})(?![\d])(?!\.\d)")
_ISO_DATE_PATTERN = re.compile(r"(?<!\d)(\d{4})-(\d{1,2})-(\d{1,2})(?!\d)")
_MONTHS: dict[str, int] = {
    name: month
    for month, names in enumerate(
        (
            "januar jan january янв января січня",
            "februar feb february фев февраля лютого",
            "marz mar maerz march мар марта березня",
            "april apr апр апреля квітня",
            "mai may мая травня",
            "juni jun june июн июня червня",
            "juli jul july июл июля липня",
            "august aug авг августа серпня",
            "september sep sept сен сентября вересня",
            "oktober okt october oct окт октября жовтня",
            "november nov ноя ноября листопада",
            "dezember dez december dec дек декабря грудня",
        ),
        start=1,
    )
    for name in names.split()
}
_NAMED_DATE_PATTERN = re.compile(r"(?<!\d)(\d{1,2})\.?\s+([^\W\d_]{3,9})\.?,?\s+(\d{4})(?!\d)")
_ENGLISH_DATE_PATTERN = re.compile(r"\b([^\W\d_]{3,9})\.?\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+(\d{4})(?!\d)")

# Markers are matched against text without diacritics, in lower case.
_BIRTH_LABEL = re.compile(
    r"geburtsdat\w*|geburtstag|geboren(?:\s+am)?|\bgeb\b\.?(?:\s*-?\s*dat\w*\.?)?|date of birth|birth\s*date|\bdob\b"
    r"|дата рождения|дата народження|\bд\.?\s?р\b\.?|г\.\s?р\.|\*(?=\s*\d)"
)
_OTHER_LABEL = re.compile(
    r"gultig bis|gultigkeit|valid until|expir|ablaufdatum|falligkeit|fallig|zahlbar bis|nachster termin"
    r"|wiedervorstellung|(?:aus)?druck(?:datum|\s+(?:vom|am))|(?:aus)?gedruckt am|printed(?: on)?|дата печати|действител|срок действия"
)
# From the date a document was issued on down to the day of the examination.
_DATE_LABELS: tuple[re.Pattern[str], ...] = (
    re.compile(
        r"befunddatum|berichtsdatum|erstelldatum|erstellt am|ausgangsdatum|ausgang am|briefdatum|dokumentdatum"
        r"|ausstellungsdatum|ausgestellt am|rechnungsdatum|datum des befundes|report date|date of report|reported(?: on)?"
        r"|issued on|date of issue|(?:befund|bericht|brief|gutachten|rechnung|schreiben|verordnung)\s+vom"
        r"|дата заключения|дата выдачи|дата документа|дата висновку|дата видачі"
    ),
    re.compile(r"(?<![\w-])(?:datum|date|дата)\b(?!\s+(?:der|des|of|забора|взятия|рожд|народж))"),
    re.compile(
        r"eingangsdatum|eingang(?:\s+am)?\b|probeneingang|probenentnahme|entnahme\w*|abnahme\w*|untersuchungsdatum"
        r"|untersuchung(?:\w*)?\s+(?:vom|am)|collected|received|sample date|дата забора|дата взятия|дата обследования"
        r"|\bvom\b|\bam\b"
    ),
)
_PLACE_AND_DATE = re.compile(r"[^\W\d_][^\d:]{1,48}(?:,|\bden\b|\bam\b)\s*(?:den\s+|the\s+)?$")
_HEADER_LINES = 45


def suggest_document_name(
    *,
    extracted_text: str,
    original_filename: str | None,
    art: str | None,
    category: str | None,
    is_medical: bool,
    patient_name: str | None,
) -> DocumentNameSuggestion:
    filename_stem = _filename_stem(original_filename)
    evidence = "\n".join(part for part in (filename_stem, category or "", art or "", extracted_text[:30_000]) if part)
    normalized_evidence = _normalize_lookup(evidence)
    specialty_code = _CATEGORY_SPECIALTY_CODES.get((category or "").strip().casefold(), "")
    if not specialty_code:
        specialty_code = _find_specialty_code(normalized_evidence)
    document_type = _find_document_type(normalized_evidence, art, filename_stem)
    detected_date = find_document_date(extracted_text)
    source_person = _find_source_person(extracted_text)
    source_institution = _find_source_institution(extracted_text)
    medical = is_medical or bool(specialty_code) or _looks_medical(normalized_evidence)
    code = specialty_code or _category_code(category, art, medical)
    patient = _clean_part(patient_name) or "Patient"
    type_and_date = document_type
    if detected_date is not None:
        type_and_date = f"{type_and_date} vom {detected_date:%d.%m.%Y}"
    source = _compact_party(source_person, source_institution)
    parts = [code, type_and_date, source, patient]
    auto_name = "-".join(part for part in (_clean_part(value) for value in parts) if part)
    if len(auto_name) > 255:
        auto_name = auto_name[:252].rstrip(" ,-_") + "..."
    category_value = _specialty_category(specialty_code) if specialty_code else (category or ("medical" if medical else "other"))
    return DocumentNameSuggestion(
        auto_name=auto_name,
        specialty_code=code,
        document_type=document_type,
        document_date=detected_date,
        source_person=source_person,
        source_institution=source_institution,
        category=category_value,
        is_medical=medical,
        recognized_type=_recognized_document_type(normalized_evidence),
    )


def _normalize_lookup(value: str) -> str:
    decomposed = unicodedata.normalize("NFKD", value)
    without_marks = "".join(char for char in decomposed if not unicodedata.combining(char))
    return re.sub(r"\s+", " ", without_marks.casefold()).strip()


def _find_specialty_code(evidence: str) -> str:
    for code, keywords in _SPECIALTY_RULES:
        if any(keyword in evidence for keyword in keywords):
            return code
    if re.search(r"\b(mrt|mri|ct|pet|rontgen)\b", evidence):
        return "RAD"
    if (
        re.search(
            r"\b(labor|lab|laborwerte|blutbild|blutwerte|blutanalyse|synlab|amedes|ladr|bioscientia)\b",
            evidence,
        )
        or "klinische chemie" in evidence
        or ("referenzbereich" in evidence and "einheit" in evidence)
        or ("normwert" in evidence and "testbezeichnung" in evidence)
        or "лаборатор" in evidence
    ):
        return "LAB"
    return ""


def _recognized_document_type(evidence: str) -> str | None:
    for label, keywords in _DOCUMENT_TYPE_RULES:
        if any(keyword in evidence for keyword in keywords):
            return label
    return None


def _find_document_type(evidence: str, art: str | None, filename_stem: str) -> str:
    recognized = _recognized_document_type(evidence)
    if recognized is not None:
        return recognized
    cleaned_art = _humanize_art(art)
    if _normalize_lookup(cleaned_art) not in _GENERIC_ARTS:
        return cleaned_art
    cleaned_stem = _clean_part(filename_stem)
    if cleaned_stem and not re.fullmatch(r"(?:scan|img|document|dok|file)[-_ ]?\d*", _normalize_lookup(cleaned_stem)):
        return cleaned_stem[:80]
    return "Dokument"


def find_document_date(text: str) -> date | None:
    """The day the document was issued; ``None`` rather than a doubtful guess.

    A labelled date wins over the date next to the place, that one over the day of
    the examination. Without any of them the newest date of the letterhead counts:
    the older ones there belong to the patient or to earlier visits.
    """
    lines = _dated_lines(text)
    for index, labels in enumerate(_DATE_LABELS):
        for number, (line, _) in enumerate(lines):
            found = _labelled_date(lines, number, labels, take_newest=index == 2)
            if found is not None:
                return found
            if index == 1:
                found = _place_date(line)
                if found is not None:
                    return found
    header = [
        value
        for line, usable in lines[:_HEADER_LINES]
        if usable
        for _, value in _dates_in(line)
        if value.year >= 1990
    ]
    return max(header, default=None)


def labelled_dates(text: str, labels: re.Pattern[str]) -> set[date]:
    """The different dates that stand behind one kind of label."""
    lines = _dated_lines(text)
    found = (
        _labelled_date(lines, number, labels, take_newest=False) for number in range(len(lines))
    )
    return {value for value in found if value is not None}


def _dated_lines(text: str) -> list[tuple[str, bool]]:
    """Lookup lines without birth dates; the flag says whether an unlabelled date may count."""
    result: list[tuple[str, bool]] = []
    birth_dates: set[date] = set()
    pending_birth = 0
    for raw in text.splitlines()[:200]:
        line = _normalize_lookup(_clean_part(raw))
        if not line:
            continue
        label = _BIRTH_LABEL.search(line)
        if label or pending_birth:
            start = label.end() if label else 0
            following = [(span, value) for span, value in _dates_in(line) if span[0] >= start]
            if following and (not label or following[0][0][0] - start <= 40):
                span, value = following[0]
                birth_dates.add(value)
                line = f"{line[: span[0]]} {line[span[1] :]}"
                pending_birth = 0
            else:
                # The value of a label may stand on one of the next lines.
                pending_birth = 2 if label else pending_birth - 1
        result.append((line, _OTHER_LABEL.search(line) is None))
    cleaned: list[tuple[str, bool]] = []
    for line, usable in result:
        for span, value in reversed(_dates_in(line)):
            if value in birth_dates:
                line = f"{line[: span[0]]} {line[span[1] :]}"
        cleaned.append((line, usable))
    return cleaned


def _labelled_date(
    lines: list[tuple[str, bool]], number: int, labels: re.Pattern[str], *, take_newest: bool
) -> date | None:
    line, _ = lines[number]
    for match in labels.finditer(line):
        if _OTHER_LABEL.search(line[: match.end()]):
            # «Ausdruck vom» is the day of printing.
            continue
        rest = line[match.end() :]
        other = _OTHER_LABEL.search(rest)
        if other:
            rest = rest[: other.start()]
        dates = _dates_in(rest)
        if dates and dates[0][0][0] <= 40:
            return max(value for _, value in dates) if take_newest else dates[0][1]
        # A label column followed by its value column.
        if match.group(0) not in {"am", "vom"} and not rest.strip(" :.-"):
            for following, usable in lines[number + 1 : number + 4]:
                values = _dates_in(following)
                if values and usable:
                    return values[0][1]
    return None


def _place_date(line: str) -> date | None:
    dates = _dates_in(line)
    if len(dates) != 1:
        return None
    (start, end), value = dates[0]
    if line[end:].strip(" .,") or not _PLACE_AND_DATE.search(line[:start]):
        return None
    return value


def _dates_in(line: str) -> list[tuple[tuple[int, int], date]]:
    """Every plausible date of a line with its position, in reading order."""
    found: list[tuple[tuple[int, int], date]] = []

    def add(match: re.Match[str], year: int, month: int | None, day: int) -> None:
        value = _safe_date(year, month, day) if month else None
        if value is not None:
            found.append((match.span(), value))

    for match in _ISO_DATE_PATTERN.finditer(line):
        add(match, int(match.group(1)), int(match.group(2)), int(match.group(3)))
    for match in _DATE_PATTERN.finditer(line):
        year = int(match.group(3))
        if year < 100:
            year += 2000 if year < 70 else 1900
        add(match, year, int(match.group(2)), int(match.group(1)))
    for match in _NAMED_DATE_PATTERN.finditer(line):
        add(match, int(match.group(3)), _MONTHS.get(match.group(2)), int(match.group(1)))
    for match in _ENGLISH_DATE_PATTERN.finditer(line):
        add(match, int(match.group(3)), _MONTHS.get(match.group(1)), int(match.group(2)))
    return sorted(found)


def _safe_date(year: int, month: int, day: int) -> date | None:
    try:
        value = date(year, month, day)
    except ValueError:
        return None
    if value.year < 1900 or value > datetime.now(_APP_TIME_ZONE).date():
        return None
    return value


def _find_source_person(text: str) -> str | None:
    title_pattern = re.compile(
        r"\b(?:prof\.?|dr\.?|pd\s+dr\.?)\s+(?:med\.?\s+)?[^\r\n|]{2,80}",
        re.IGNORECASE,
    )
    for raw_line in text.splitlines()[:140]:
        line = _clean_part(raw_line)
        if not line or len(line) > 140 or _looks_like_patient_line(line):
            continue
        match = title_pattern.search(line)
        if match:
            candidate = re.split(r"\s{2,}|\||;", match.group(0))[0]
            return _clean_part(candidate.rstrip(","))[:100] or None
    return None


def _find_source_institution(text: str) -> str | None:
    for raw_line in text.splitlines()[:140]:
        line = _clean_part(raw_line)
        normalized = _normalize_lookup(line)
        if not line or len(line) > 140 or _looks_like_patient_line(line):
            continue
        if any(marker in normalized for marker in _INSTITUTION_MARKERS):
            return line[:120]
    return None


def _looks_like_patient_line(line: str) -> bool:
    normalized = _normalize_lookup(line)
    return any(marker in normalized for marker in ("patient:", "patientin:", "name des patient", "geburtsdatum"))


def _looks_medical(evidence: str) -> bool:
    return any(
        marker in evidence
        for marker in (
            "arztbrief",
            "befund",
            "diagnose",
            "anamnes",
            "therapie",
            "medikation",
            "klinikum",
            "laborbericht",
            "laborwerte",
            "labormedizin",
            "blutbild",
            "blutwerte",
            "referenzbereich",
            "normwert",
            "лаборатор",
            "анализ крови",
            "аналіз крові",
            "диагноз",
            "діагноз",
        )
    )


def _category_code(category: str | None, art: str | None, medical: bool) -> str:
    evidence = _normalize_lookup(" ".join(filter(None, (category, art))))
    if medical:
        return "MED"
    if any(marker in evidence for marker in ("invoice", "rechnung", "finance", "payment", "kosten")):
        return "FIN"
    if any(marker in evidence for marker in ("passport", "reisepass", "identity", "personal")):
        return "PERS"
    if any(marker in evidence for marker in ("amt", "official", "authority", "visa")):
        return "AMT"
    if any(marker in evidence for marker in ("insurance", "versicherung")):
        return "VERS"
    if any(marker in evidence for marker in ("contract", "vertrag", "auftrag")):
        return "VERTRAG"
    if any(marker in evidence for marker in ("translation", "ubersetzung")):
        return "UEB"
    if any(marker in evidence for marker in ("admin", "portal", "correspondence", "korrespondenz")):
        return "ADMIN"
    return "DOK"


def _specialty_category(code: str) -> str:
    for category, specialty_code in _CATEGORY_SPECIALTY_CODES.items():
        if specialty_code == code:
            return category
    normalized = re.sub(r"[^a-z0-9]+", "_", _normalize_lookup(code)).strip("_")
    return f"medical_{normalized}"


def _humanize_art(value: str | None) -> str:
    cleaned = _clean_part((value or "").replace("_", " "))
    if not cleaned:
        return "Dokument"
    return cleaned[0].upper() + cleaned[1:]


def _filename_stem(filename: str | None) -> str:
    value = (filename or "").replace("\\", "/").rsplit("/", 1)[-1]
    return value.rsplit(".", 1)[0] if "." in value else value


def _compact_party(*parts: str | None) -> str:
    values: list[str] = []
    seen: set[str] = set()
    for part in parts:
        cleaned = _clean_part(part)
        key = _normalize_lookup(cleaned)
        if cleaned and key not in seen:
            values.append(cleaned)
            seen.add(key)
    return ", ".join(values)


def _clean_part(value: str | None) -> str:
    return re.sub(r"\s+", " ", value or "").strip(" ,-_")
