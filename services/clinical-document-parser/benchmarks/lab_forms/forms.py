"""Synthetic laboratory forms with their truth, for measuring the reader.

No clinic, patient or real document stands behind them. Every form draws its own
layout: order of the columns, dates, ways of writing norms and marks, rules or none,
and the state of the paper. Forms whose number divides by three are held out: only
their total is reported, so that nobody tunes the reader to them.

    python -m benchmarks.lab_forms.forms OUT_DIR --fonts DIR
"""

from __future__ import annotations

import argparse
import json
import random
from dataclasses import asdict, dataclass, field
from pathlib import Path

FORMS = 48
# Units as English and Russian sheets print them.
UNITS = {
    1: {"Tsd/µl": "10^9/L", "Mio/µl": "10^12/L", "U/l": "U/L", "mmol/l": "mmol/L"},
    2: {"Tsd/µl": "10^9/л", "Mio/µl": "10^12/л", "g/dl": "г/дл", "mmol/l": "ммоль/л", "mg/dl": "мг/дл", "U/l": "Ед/л", "fl": "фл", "pg": "пг", "ng/ml": "нг/мл", "mg/l": "мг/л", "ml/min": "мл/мин"},
}

# German, English and Russian name, unit, low, high, decimals, panel.
ANALYTES = [
    ("Leukozyten", "Leukocytes", "Лейкоциты", "Tsd/µl", 3.9, 9.8, 1, 0),
    ("Erythrozyten", "Erythrocytes", "Эритроциты", "Mio/µl", 4.54, 5.77, 2, 0),
    ("Hämoglobin", "Haemoglobin", "Гемоглобин", "g/dl", 13.5, 17.5, 1, 0),
    ("Hämatokrit", "Haematocrit", "Гематокрит", "%", 40, 51, 1, 0),
    ("MCV", "MCV", "MCV", "fl", 80, 96, 1, 0),
    ("MCH", "MCH", "MCH", "pg", 27, 33, 1, 0),
    ("MCHC", "MCHC", "MCHC", "g/dl", 32, 36, 1, 0),
    ("Thrombozyten", "Platelets", "Тромбоциты", "Tsd/µl", 150, 400, 0, 0),
    ("Neutrophile", "Neutrophils", "Нейтрофилы", "%", 40, 75, 1, 0),
    ("Lymphozyten", "Lymphocytes", "Лимфоциты", "%", 20, 44, 1, 0),
    ("Monozyten", "Monocytes", "Моноциты", "%", 4, 12, 1, 0),
    ("Natrium", "Sodium", "Натрий", "mmol/l", 135, 145, 0, 1),
    ("Kalium", "Potassium", "Калий", "mmol/l", 3.5, 5.1, 1, 1),
    ("Calcium", "Calcium", "Кальций", "mmol/l", 2.15, 2.55, 2, 1),
    ("Magnesium", "Magnesium", "Магний", "mmol/l", 0.7, 1.05, 2, 1),
    ("Kreatinin", "Creatinine", "Креатинин", "mg/dl", None, 1.2, 2, 1),
    ("Harnstoff", "Urea", "Мочевина", "mg/dl", 17, 43, 0, 1),
    ("Harnsäure", "Uric acid", "Мочевая кислота", "mg/dl", 3.4, 7.0, 1, 1),
    ("GFR (CKD-EPI)", "eGFR (CKD-EPI)", "СКФ (CKD-EPI)", "ml/min", 90, None, 0, 1),
    ("GOT (ASAT)", "AST", "АСТ", "U/l", None, 50, 0, 2),
    ("GPT (ALAT)", "ALT", "АЛТ", "U/l", None, 50, 0, 2),
    ("gamma-GT", "Gamma-GT", "ГГТ", "U/l", None, 60, 0, 2),
    ("Alkalische Phosphatase", "Alkaline phosphatase", "Щелочная фосфатаза", "U/l", 40, 130, 0, 2),
    ("Bilirubin gesamt", "Total bilirubin", "Билирубин общий", "mg/dl", None, 1.2, 1, 2),
    ("Glukose (nüchtern)", "Fasting glucose", "Глюкоза", "mg/dl", 70, 99, 0, 3),
    ("HbA1c", "HbA1c", "HbA1c", "%", None, 5.7, 1, 3),
    ("Cholesterin, gesamt", "Total cholesterol", "Общий холестерин", "mg/dl", None, 200, 0, 3),
    ("HDL-Cholesterin", "HDL cholesterol", "ЛПВП", "mg/dl", 40, None, 0, 3),
    ("LDL-Cholesterin", "LDL cholesterol", "ЛПНП", "mg/dl", None, 116, 0, 3),
    ("Triglyceride", "Triglycerides", "Триглицериды", "mg/dl", None, 150, 0, 3),
    ("TSH basal", "TSH", "ТТГ", "mU/l", 0.27, 4.2, 2, 4),
    ("Freies T3", "Free T3", "Свободный T3", "pg/ml", 2.0, 4.4, 2, 4),
    ("Freies T4", "Free T4", "Свободный T4", "ng/dl", 0.93, 1.71, 2, 4),
    ("Ferritin", "Ferritin", "Ферритин", "ng/ml", 30, 400, 0, 4),
    ("Eisen", "Iron", "Железо", "µg/dl", 59, 158, 0, 4),
    ("Vitamin B12", "Vitamin B12", "Витамин B12", "pg/ml", 197, 771, 0, 4),
    ("25-OH-Vitamin D", "Vitamin D (25-OH)", "Витамин D (25-OH)", "ng/ml", 30, 100, 1, 4),
    ("CRP", "C-reactive protein", "С-реактивный белок", "mg/l", None, 5, 1, 4),
]
PANELS = [
    ("Blutbild", "Blood count", "Общий анализ крови"),
    ("Elektrolyte und Niere", "Electrolytes and kidney", "Электролиты и почки"),
    ("Leber", "Liver", "Печень"),
    ("Stoffwechsel", "Metabolism", "Обмен веществ"),
    ("Weitere Werte", "Other tests", "Прочее"),
]
HEADS = {
    "name": (["Untersuchung", "Analyse", "Parameter", "Bezeichnung"], ["Test", "Analyte", "Parameter"], ["Показатель", "Исследование"]),
    "result": (["Ergebnis", "Messwert", "Wert", "Resultat"], ["Result", "Value"], ["Результат", "Значение"]),
    "unit": (["Einheit", "Dimension", "Maßeinheit"], ["Units", "Unit"], ["Ед. изм.", "Единицы"]),
    "reference": (["Referenzbereich", "Normwert", "Normbereich", "Sollwert"], ["Reference range", "Normal range"], ["Норма", "Референсные значения"]),
    "flag": (["", "Bew.", "Hinweis"], ["", "Flag"], ["", "Откл."]),
}
ORDERS = [
    ("name", "result", "unit", "reference"),
    ("name", "result", "flag", "unit", "reference"),
    ("name", "reference", "unit", "result"),
    ("name", "unit", "result", "reference"),
    ("name", "unit", "reference", "result"),
    ("name", "reference", "result", "unit"),
    ("flag", "name", "result", "unit", "reference"),
    ("name", "flag", "result", "unit", "reference"),
]


@dataclass
class Row:
    analyte: str
    result: str
    unit: str
    reference: str
    date: str
    number: float
    flag: str


@dataclass
class Form:
    number: int
    held_out: bool
    traits: dict[str, object]
    file: str = ""
    rows: list[Row] = field(default_factory=list)


def _number(value: float, decimals: int, comma: bool) -> str:
    text = f"{value:.{decimals}f}"
    return text.replace(".", ",") if comma else text


def _reference(low: float | None, high: float | None, decimals: int, comma: bool, style: int) -> str:
    one, two = (None if limit is None else _number(limit, decimals, comma) for limit in (low, high))
    if one and two:
        return [f"{one} - {two}", f"{one}-{two}", f"{one} – {two}", f"({one} - {two})"][style % 4]
    if two:
        return [f"< {two}", f"<{two}", f"<= {two}", f"bis {two}"][style % 4]
    return [f"> {one}", f">{one}", f">= {one}", f"ab {one}"][style % 4] if one else ""


def draw_form(number: int, fonts: Path, out: Path, spoken: int | None = None) -> Form:
    from PIL import Image, ImageDraw, ImageFilter, ImageFont

    rng = random.Random(7000 + number)
    language = rng.choice([0, 0, 0, 0, 1, 2])
    language = language if spoken is None else spoken
    comma = language != 1 and rng.random() < 0.7
    days = rng.choice([1, 1, 1, 1, 2, 3, 4])
    order = rng.choice(ORDERS if days == 1 else [("name", "reference", "unit", "result"), ("name", "unit", "reference", "result"), ("name", "result", "unit", "reference")])
    unit_place = rng.choice(["column", "column", "column", "with_result", "with_reference"]) if days == 1 else rng.choice(["column", "column", "with_reference"])
    marks = rng.choice(["none", "none", "suffix", "column", "arrow", "bold"])
    rules = rng.choice(["none", "none", "lines", "grid", "zebra"])
    family = rng.choice(["arial", "calibri", "times", "verdana", "cour", "segoeui", "tahoma"])
    align = rng.choice(["left", "left", "right", "center"])
    head = rng.random() < 0.85
    wrapped = rng.random() < 0.3
    count = rng.randint(10, 26)
    style = rng.randint(0, 3)
    dpi = rng.choice([150, 170, 200, 200, 240])
    scale = dpi / 200
    skew = rng.choice([0, 0, 0, 0.4, -0.6, 1.1, -1.4])
    blur = rng.choice([0, 0, 0.5, 0.8, 1.1])
    pen = rng.random() < 0.3
    spread = rng.choice([1.0, 1.0, 0.8, 0.65])
    size = rng.choice([22, 24, 26, 28])
    day_words = [("Entnahmedatum", "Collected on", "Дата взятия"), ("Probeneingang", "Date received", "Дата поступления")][rng.randint(0, 1)]
    first = rng.randint(1, 27)
    dates = [f"20{23 + index // 2}-{(rng.randint(1, 6) + index * 3) % 12 + 1:02d}-{first:02d}" for index in range(days)]
    dates.sort(reverse=rng.random() < 0.4)

    width, height = round(1654 * scale), round(2339 * scale)
    page = Image.new("L", (width, height), 255)
    pen_draw = ImageDraw.Draw(page)
    names = {"arial": ("arial.ttf", "arialbd.ttf"), "calibri": ("calibri.ttf", "calibrib.ttf"), "times": ("times.ttf", "timesbd.ttf"), "verdana": ("verdana.ttf", "verdanab.ttf"), "cour": ("cour.ttf", "courbd.ttf"), "segoeui": ("segoeui.ttf", "segoeuib.ttf"), "tahoma": ("tahoma.ttf", "tahomabd.ttf")}[family]
    regular, bold = (ImageFont.truetype(str(fonts / name), round(size * scale)) for name in names)
    shade = rng.choice([0, 0, 40, 70])

    def put(x: float, y: float, text: str, font=None, anchor: str = "la") -> None:
        font = font or regular
        pen_draw.text((x * scale, y * scale), text, fill=shade, font=font, anchor=anchor)

    put(110, 90, ["Labor Musterstadt GmbH", "Sample Laboratory Ltd", "Лаборатория Образец"][language], bold)
    put(110, 130, "Musterweg 12, 12345 Musterstadt   Tel. 030 1234567")
    put(110, 200, ["Patient: Muster, Alex   geb. 01.02.1980", "Patient: Sample, Alex   DOB 01/02/1980", "Пациент: Образец Алекс   01.02.1980"][language])
    printed = ["{2}.{1}.{0}".format(*day.split("-")) for day in dates]
    if days == 1:
        put(110, 240, f"{day_words[language]}: {printed[0]}")
    put(110, 280, ["Befund-Nr. 4711-0815   Seite 1 von 1", "Report no. 4711-0815   Page 1 of 1", "Заказ № 4711-0815   Стр. 1"][language])

    columns = [column for column in order if not (column == "unit" and unit_place != "column") and not (column == "flag" and marks != "column")]
    weights = {"name": 5.2, "result": 2.0, "unit": 1.8, "reference": 2.8, "flag": 0.8}
    slots: list[tuple[str, int, float]] = []
    for column in columns:
        slots += [(column, index, 1.9) for index in range(days)] if column == "result" and days > 1 else [(column, 0, weights[column])]
    chosen = sorted(rng.sample(range(len(ANALYTES)), count), key=lambda index: ANALYTES[index][7])
    # Every second foreign form keeps the German way of writing.
    own_units = UNITS.get(language, {}) if number % 2 == 0 else {}

    def widest(column: str) -> float:
        """What the column needs: print never runs into the next column."""
        texts = [title for title in HEADS[column][language]]
        for index in chosen:
            low, high, decimals = ANALYTES[index][4:7]
            unit = own_units.get(ANALYTES[index][3], ANALYTES[index][3])
            norm = _reference(low, high, decimals, comma, style)
            texts.append({
                "name": ANALYTES[index][language], "unit": unit, "reference": f"{norm} {unit}" if unit_place == "with_reference" else norm,
                "result": _number((high or low or 1) * 1.6, decimals, comma) + (f" {unit}" if unit_place == "with_result" else "") + " +", "flag": "H",
            }[column])
        if column == "result" and days > 1:
            texts.append(printed[0])
        return max(bold.getlength(text) for text in texts) / scale + 30

    left = 110.0
    while True:
        needed = [widest(slot[0]) for slot in slots]
        if sum(needed) <= 1430 or size <= 14:
            break
        size -= 1
        regular, bold = (ImageFont.truetype(str(fonts / name), round(size * scale)) for name in names)
    usable = max(1430.0 * spread, sum(needed))
    spare = usable - sum(needed)
    total = sum(slot[2] for slot in slots)
    edges = [left]
    for slot, need in zip(slots, needed, strict=True):
        edges.append(edges[-1] + need + spare * slot[2] / total)

    y = 350.0
    step = size * rng.choice([1.5, 1.7, 2.0])

    def cell(index: int, text: str, top: float, font=None) -> None:
        font = font or regular
        column = slots[index][0]
        if column == "result" and align != "left":
            put(edges[index + 1] - 26 if align == "right" else (edges[index] + edges[index + 1]) / 2 - 10, top, text, font, "ra" if align == "right" else "ma")
        else:
            put(edges[index] + 6, top, text, font)

    if head or days > 1:
        for index, (column, day, _) in enumerate(slots):
            title = printed[day] if column == "result" and days > 1 else rng.choice(HEADS[column][language])
            if title and (head or column == "result"):
                cell(index, title, y, bold)
        y += step * 1.3
        if rules in {"lines", "grid"}:
            pen_draw.line((left * scale, (y - 8) * scale, edges[-1] * scale, (y - 8) * scale), fill=0, width=2)
    form = Form(number, number % 3 == 0, {
        "language": ["de", "en", "ru"][language], "order": "-".join(columns), "days": days, "unit": unit_place, "marks": marks, "rules": rules,
        "font": family, "align": align, "head": head, "wrapped": wrapped, "dpi": dpi, "skew": skew, "blur": blur, "pen": pen, "spread": spread,
    })
    panel = -1
    body_top = y - 8
    for position, analyte_index in enumerate(chosen):
        analyte = ANALYTES[analyte_index]
        name, unit, low, high, decimals = analyte[language], own_units.get(analyte[3], analyte[3]), analyte[4], analyte[5], analyte[6]
        if analyte[7] != panel and rng.random() < 0.85:
            panel = analyte[7]
            put(left + 6, y, PANELS[panel][language], bold)
            y += step
        reference = _reference(low, high, decimals, comma, style if language != 1 or style < 3 else 0)
        if language == 2:
            reference = reference.replace("bis", "до").replace("ab", "от")
        shown_name = name
        tail = None
        if wrapped and rng.random() < 0.25:
            tail = ["(photometrisch)", "(photometric)", "(фотометрия)"][language]
        if rules == "zebra" and position % 2:
            pen_draw.rectangle((left * scale, (y - 6) * scale, edges[-1] * scale, (y + step - 8) * scale), fill=232)
        values = []
        for day in range(days):
            if days > 1 and rng.random() < 0.25 and (values or day < days - 1):
                values.append(None)
                continue
            base_low = low if low is not None else (high or 1) * 0.4
            base_high = high if high is not None else (low or 1) * 1.5
            number_value = round(rng.uniform(base_low * 0.75, base_high * 1.2), decimals)
            flag = "H" if high is not None and number_value > high else "L" if low is not None and number_value < low else ""
            values.append((number_value, flag))
        for index, (column, day, _) in enumerate(slots):
            if column == "name":
                cell(index, shown_name, y)
                if tail:
                    put(edges[index] + 6, y + step * 0.75, tail)
            elif column == "unit":
                cell(index, unit, y)
            elif column == "reference":
                cell(index, f"{reference} {unit}" if unit_place == "with_reference" else reference, y)
            elif column == "flag":
                flag = values[0][1] if values[0] else ""
                cell(index, {"H": rng.choice(["+", "H", "↑" if family != "cour" else "+"]), "L": "-", "": ""}[flag], y)
            elif values[day] is not None:
                number_value, flag = values[day]
                text = _number(number_value, decimals, comma)
                if unit_place == "with_result":
                    text = f"{text} {unit}"
                if flag and marks == "suffix":
                    text += " +" if flag == "H" else " -"
                elif flag and marks == "arrow" and family != "cour":
                    text += " ↑" if flag == "H" else " ↓"
                cell(index, text, y, bold if flag and marks == "bold" else regular)
                form.rows.append(Row(name, _number(number_value, decimals, comma), unit, reference.strip("()"), dates[day], number_value, flag))
        if pen and rng.random() < 0.3:
            x0, y0 = (left - 45) * scale, (y + 12) * scale
            pen_draw.line((x0, y0, x0 + 10 * scale, y0 + 12 * scale, x0 + 32 * scale, y0 - 14 * scale), fill=30, width=3)
        y += step * (1.75 if tail else 1)
        if rules in {"lines", "grid"}:
            pen_draw.line((left * scale, (y - 7) * scale, edges[-1] * scale, (y - 7) * scale), fill=120, width=1)
        if y > 2120:
            break
    if rules == "grid":
        for edge in edges:
            pen_draw.line((edge * scale, body_top * scale, edge * scale, (y - 7) * scale), fill=120, width=1)
    put(110, y + 40, ["Dieser Befund wurde elektronisch erstellt und ist ohne Unterschrift gültig.", "This report was created electronically and is valid without signature.", "Документ создан электронно и действителен без подписи."][language])
    put(110, y + 80, ["Bei Werten außerhalb des Bereichs bitte Rücksprache in 14 Tagen.", "Please repeat values out of range within 14 days.", "При отклонениях повторить через 14 дней."][language])

    if skew:
        page = page.rotate(skew, resample=Image.Resampling.BICUBIC, fillcolor=255)
    if blur:
        page = page.filter(ImageFilter.GaussianBlur(blur * scale))
    form.file = f"form-{number:02d}.png"
    if blur or skew:
        noise = Image.effect_noise(page.size, 18)
        page = Image.blend(page, noise, 0.06)
    page.save(out / form.file)
    return form


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--fonts", type=Path, required=True)
    parser.add_argument("--russian", action="store_true", help="a series of 24 Russian forms instead")
    arguments = parser.parse_args()
    arguments.out.mkdir(parents=True, exist_ok=True)
    forms = (
        [draw_form(number, arguments.fonts, arguments.out, spoken=2) for number in range(101, 125)]
        if arguments.russian else [draw_form(number, arguments.fonts, arguments.out) for number in range(1, FORMS + 1)]
    )
    (arguments.out / "truth.json").write_text(json.dumps([asdict(form) for form in forms], ensure_ascii=False, indent=1), encoding="utf-8")
    print(len(forms), "forms", sum(len(form.rows) for form in forms), "values")


if __name__ == "__main__":
    main()
