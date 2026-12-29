//! How laboratory results are arranged on paper: the same categories, names, units
//! and ways of writing as on the screens (`lab-categories.ts`, `lab-units.ts`,
//! `lab-format.ts`). `lab_presentation_cases.json` holds both sides to one answer.

use regex::Regex;
use std::sync::LazyLock;

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).expect("laboratory pattern")
}

/// Key, place in the list, German and Russian name.
const CATEGORIES: &[(&str, &str, &str)] = &[
    ("blood", "Blutbild", "Общий анализ крови"),
    (
        "diffRelative",
        "Differenzialblutbild relativ",
        "Лейкоформула, относительная",
    ),
    (
        "diffAbsolute",
        "Differenzialblutbild absolut",
        "Лейкоформула, абсолютная",
    ),
    ("clotting", "Gerinnung", "Свёртываемость"),
    (
        "electrolytes",
        "Elektrolyte und Spurenelemente",
        "Электролиты и микроэлементы",
    ),
    ("kidney", "Nierenwerte", "Почки"),
    ("diabetes", "Diabetologie", "Углеводный обмен"),
    ("lipids", "Lipide", "Липиды"),
    ("liver", "Leberwerte", "Печень"),
    ("protein", "Eiweiße", "Белки"),
    ("pancreas", "Pankreas", "Поджелудочная железа"),
    ("thyroid", "Schilddrüse", "Щитовидная железа"),
    ("iron", "Eisenstoffwechsel", "Обмен железа"),
    ("tumour", "Tumormarker", "Онкомаркеры"),
    ("hormones", "Hormone", "Гормоны"),
    ("inflammation", "Entzündungsparameter", "Маркеры воспаления"),
    ("vitamins", "Vitamine", "Витамины"),
    ("heart", "Herzparameter", "Сердце"),
    ("antibodies", "Antikörper", "Антитела"),
    ("allergy", "Allergie", "Аллергены"),
    ("infection", "Infektion", "Инфекции"),
    ("urine", "Urin", "Моча"),
];

static PANELS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        ("diffRelative", r"\bdiff(?:eren[tz]ial)?[\s.-]*blutbild\b.*\brel|дифференц.*относ|лейкоцитарн.*формул.*относ|\bdifferential\b.*\brelative\b"),
        ("diffAbsolute", r"\bdiff(?:eren[tz]ial)?[\s.-]*blutbild\b.*\babs|дифференц.*абсол|лейкоцитарн.*формул.*абсол|\bdifferential\b.*\babsolute\b"),
        ("blood", r"\bblutbild\b|\bh[aä]matologie\b|(?:общий|клинический)\s+анализ\s+крови|гематолог|\bblood\s*count\b|\bcbc\b|\bhematology\b|\bhemograma\b"),
        ("clotting", r"\bgerinnung|\bh[aä]mostase|коагулограмм|св[её]ртываем|гемостаз|\bcoagulation\b|\bcoagulaci[oó]n\b"),
        ("electrolytes", r"\belektrolyt|\bspurenelement|электролит|микроэлемент|\belectrolyte|\belectrolito"),
        ("chemistry", r"биохим|\bbiochem|\bklinische\s+chemie\b|^stoffwechsel$|\bbioqu[ií]mica\b"),
        ("kidney", r"\bniere|\bharntrakt\b|почк|почечн|\bkidney\b|\brenal\b"),
        ("diabetes", r"\bdiabet|\bglu[ck]ose|\bblutzucker|диабет|углеводн"),
        ("lipids", r"\blipid|\bfettstoffwechsel\b|\bfettwerte\b|липид|холестерин|\bl[ií]pido"),
        ("liver", r"\bleber|\bgalle\b|\benzyme\b|печен|печ[её]ноч|\bliver\b|\bhep[aá]tic"),
        ("pancreas", r"\bpan[kc]reas\b|\bp[aá]ncreas\b|панкреас|поджелудоч"),
        ("thyroid", r"\bschilddr[uü]se|щитовидн|\bthyroid\b|\btiroides\b"),
        ("iron", r"\beisen|желез|ферритин|\biron\b|\bhierro\b"),
        ("tumour", r"\btumou?r|онкомаркер|опухол"),
        ("hormones", r"\bhormon|гормон|эндокрин"),
        ("inflammation", r"\bentz[uü]ndung|воспален|\binflamm|\binflamac"),
        ("vitamins", r"\bvitamin|витамин"),
        ("heart", r"\bherz|\bkardio|\bcardiac|\bcard[ií]ac|сердц|кардиомаркер|кардиолог"),
        ("allergy", r"allerg|аллерг|\balergi"),
        ("antibodies", r"\b(?:auto)?antik[oö]rper|\bimmun|антител|иммунолог|\bantibod|\banticuerpo"),
        ("protein", r"\beiwei(?:ß|ss)|\bproteine?\b|белк"),
        ("infection", r"\binfekt|\bserolog|\bimpftiter|инфекц|серолог|\binfect|\binfecc"),
        ("urine", r"\burin|моч[аиуе]|\borina\b"),
    ]
    .into_iter()
    .map(|(key, text)| (key, pattern(text)))
    .collect()
});

static ANALYTES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        ("infection", r"\b(?:ebv|cmv|hiv|hcv|hbv|hbs|hbc|anti-?h[bc]|hepatitis|borreli|treponema|tpha|toxoplasm|chlamyd|r[oö]teln|masern|varizell|sars|covid|helicobacter)|гепатит|боррели"),
        ("thyroid", r"\btsh\b|\bf?t[34]\b|\bfree t[34]\b|thyr(?:$|[^o]|o(?:$|[^s]|s(?:$|[^i]|i(?:$|[^n]))))|\btpo\b|\btrak\b|\bmak\b|\btak\b|тирео|тироксин|трийодтиронин|\bттг\b"),
        ("allergy", r"\big\s?e\b|\bimmunglobulin e\b|\brast\b"),
        ("antibodies", r"antik[oö]rper|\bak\b|antibod|\bana\b|\banca\b|gliadin|transglutaminase|immuno?globulin|\big\s?[agm]\b|антител|иммуноглобулин"),
        ("diabetes", r"hba1c|hb a1c|glu[ck]ose|blutzucker|insulin|c-peptid|\bhoma\b|глюкоз|инсулин|гликирован"),
        ("lipids", r"cholest|\b(?:v?ldl|hdl)\b|lipoprot|triglycer|\blp\s?\(a\)|холестерин|триглицерид"),
        ("tumour", r"\b[fqt]?psa\b|\bcea\b|\bca\s?\d{2,3}|\bafp\b|\bnse\b|\bcyfra"),
        ("clotting", r"\bquick\b|prothrombin|\binr\b|\ba?ptt\b|thromboplastin|thrombinzeit|fibrinogen|d-dimer|antithrombin|протромбин|фибриноген|д-димер|\bачтв\b|\bмно\b"),
        ("heart", r"\bck\b|\bck-mb\b|creatin\w* ?kin[ae]se|kreatin\w* ?kinase|troponin|myoglobin|\b(?:nt-?pro)?-?bnp\b|homocyste?in|тропонин|миоглобин|гомоцистеин|креатинкиназ"),
        ("kidney", r"k?creatinin|kreatinin|\be?gfr\b|harnstoff|\burea\b|harns[aä]ure|uric acid|cystatin|креатинин|мочевин|мочевая кислота|\bскф\b"),
        ("liver", r"\b(?:got|gpt|asat|alat|ast|alt|ggt|alp|ap|che|ldh|gldh)\b|gamma-?gt\b|gamma-?glutamyl|alkal\w* (?:ph|f)os|aminotransfer|bilirubin|cholinesterase|lactat-?dehydro|билирубин|\b(?:алт|аст|ггт|лдг)\b|щелочная фосфатаза"),
        ("pancreas", r"lipase|amylase|elastase|липаза|амилаза"),
        ("iron", r"ferritin|transferr?in|\beisen\b|\biron\b|ферритин|трансферрин|железо"),
        ("vitamins", r"vitamin|\bb12\b|fols[aä]ure|folic|folat|biotin|holotrans|витамин|фолиев"),
        ("electrolytes", r"natrium|sodium|kalium|potassium|[ck]alcium|magnesium|chlorid|phosph[ao]t|\bzin[kc]\b|selen|kupfer|copper|\bjod\b|натрий|калий|кальций|магний|хлор|фосфор|цинк|селен|медь"),
        ("hormones", r"testost|\bshbg\b|\bfai\b|androgen|[oö]?estradiol|östradiol|\blh\b|luteini|\bfsh\b|prola[ck]tin|[ck]ortisol|\bdhea|progester|parathormon|\bpth\b|serotonin|melatonin|\bigf\b|тестостерон|эстрадиол|пролактин|кортизол|прогестерон|паратгормон"),
        ("inflammation", r"\bcrp\b|c-rea[ck]tive|interleukin|\bbsg\b|\besr\b|процитонин|интерлейкин|\bсрб\b|\bсоэ\b|с-реактивн"),
        ("blood", r"leu[ck]ozyt|leukocyt|erythroz|erythrocyt|h[aäe]{1,2}mo?globin|\bhb\b|\bhgb\b|h[aäe]{1,2}mat[ok]+[rc]*rit|corpuscular|\bmc(?:v|h|hc)\b|thrombozyt|platelet|red cell|\brdw|retikulo|reticulo|\bmpv\b|\bpdw\b|лейкоцит|эритроцит|гемоглобин|гематокрит|тромбоцит|ретикулоцит"),
        ("protein", r"eiwei(?:ß|ss)|total protein|albumin|globulin|общий белок|альбумин|глобулин"),
    ]
    .into_iter()
    .map(|(key, text)| (key, pattern(text)))
    .collect()
});

static DIFFERENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"granulozyt|neutro|lympho[cz]yt|monozyt|monocyt|eosino|baso|нейтрофил|лимфоцит|моноцит|эозинофил|базофил",
    )
});
static GENERIC_PANEL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:labor|sonstiges|sonstige|other|others|otros|другое|прочее|общее)$")
});
static URINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\burin|моч[аеи]\b|\bi\.?\s?u\.$"));
static RUSSIAN_SHORT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:алт|аст|ггт|лдг|ттг|ачтв|мно|срб|соэ|скф|пса|лпнп|лпвп)\b"));
static PROCALCITONIN: LazyLock<Regex> = LazyLock::new(|| pattern("procalcitonin|прокальцитонин"));

fn latin_short(short: &str) -> &'static str {
    match short.to_lowercase().as_str() {
        "алт" => "alt",
        "аст" => "ast",
        "ггт" => "ggt",
        "лдг" => "ldh",
        "ттг" => "tsh",
        "ачтв" => "aptt",
        "мно" => "inr",
        "срб" => "crp",
        "соэ" => "bsg",
        "скф" => "gfr",
        "пса" => "psa",
        "лпнп" => "ldl",
        _ => "hdl",
    }
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn first_match(list: &[(&'static str, Regex)], text: &str) -> Option<&'static str> {
    list.iter()
        .find(|(_, pattern)| pattern.is_match(text))
        .map(|(key, _)| *key)
}

fn analyte_category(name: &str, unit: &str) -> Option<&'static str> {
    let analyte =
        RUSSIAN_SHORT.replace_all(name, |found: &regex::Captures<'_>| latin_short(&found[0]));
    let share = unit.trim() == "%";
    if PROCALCITONIN.is_match(&analyte) {
        return Some(if share { "blood" } else { "inflammation" });
    }
    first_match(&ANALYTES, &analyte).or_else(|| {
        DIFFERENTIAL.is_match(&analyte).then_some(if share {
            "diffRelative"
        } else {
            "diffAbsolute"
        })
    })
}

/// The same name in %, as an amount and in urine is three different measurements.
pub(super) fn analyte_kind(name: &str, unit: &str, panel: &str) -> &'static str {
    let panel = collapsed(panel).to_lowercase();
    if URINE.is_match(name) || first_match(&PANELS, &panel) == Some("urine") {
        "urine"
    } else if unit.trim() == "%" {
        "share"
    } else {
        "amount"
    }
}

/// The category a result stands under and its place; `decided` is the choice of the office.
pub(super) struct Category {
    pub(super) order: usize,
    pub(super) label: String,
}

pub(super) fn category_key(
    name: &str,
    unit: &str,
    panel: &str,
    decided: Option<&str>,
) -> Option<String> {
    let text = collapsed(panel).to_lowercase();
    let named = !text.is_empty() && !GENERIC_PANEL.is_match(&text);
    let heading = named
        .then(|| first_match(&PANELS, &text))
        .flatten()
        .filter(|key| *key != "chemistry");
    decided
        .filter(|key| CATEGORIES.iter().any(|(known, ..)| known == key))
        .or_else(|| {
            if analyte_kind(name, unit, panel) == "urine" {
                Some("urine")
            } else {
                analyte_category(name, unit)
            }
        })
        .or(heading)
        .map(str::to_string)
}

pub(super) fn category(
    name: &str,
    unit: &str,
    panel: &str,
    decided: Option<&str>,
    russian: bool,
) -> Category {
    if let Some(key) = category_key(name, unit, panel, decided)
        && let Some(order) = CATEGORIES.iter().position(|(known, ..)| *known == key)
    {
        let (_, german, own) = CATEGORIES[order];
        return Category {
            order,
            label: if russian { own } else { german }.to_string(),
        };
    }
    let text = collapsed(panel);
    if text.is_empty() || GENERIC_PANEL.is_match(&text.to_lowercase()) {
        return Category {
            order: 200,
            label: if russian {
                "Без категории"
            } else {
                "Ohne Kategorie"
            }
            .to_string(),
        };
    }
    Category {
        order: 100,
        label: text,
    }
}

/// Blanks and signs do not make another name.
pub(super) fn loose_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|character| {
            !character.is_whitespace() && !".,;:()[]{}\"'`´_/\\*|=<>+√✓✔→–—-".contains(*character)
        })
        .collect()
}

/// One unit whatever way it is written.
pub(super) fn unit_key(unit: &str) -> String {
    let mut key: String = unit
        .to_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace() && !".,×^*".contains(*character))
        .map(|character| match character {
            'μ' => 'µ',
            '¹' => '1',
            '²' => '2',
            '³' => '3',
            '⁶' => '6',
            '⁹' => '9',
            other => other,
        })
        .collect();
    for (cyrillic, latin) in [
        ("мкмоль", "µmol"),
        ("ммоль", "mmol"),
        ("мкг", "µg"),
        ("мкл", "µl"),
        ("мм", "mm"),
        ("мг", "mg"),
        ("нг", "ng"),
        ("мл", "ml"),
        ("дл", "dl"),
        ("ед", "u"),
        ("г", "g"),
        ("л", "l"),
        ("ч", "h"),
    ] {
        key = key.replace(cyrillic, latin);
    }
    // Scans read the litre as a capital I, a one or a bar: "U/I" is "U/l".
    if let Some(head) = ["/i", "/1", "/|"]
        .iter()
        .find_map(|end| key.strip_suffix(end))
    {
        key = format!("{head}/l");
    }
    if let Some(rest) = key.strip_prefix("tsnd/") {
        key = format!("tsd/{rest}");
    }
    if let Some(rest) = key.strip_prefix('u')
        && ["g", "mol", "l", "ui", "iu"]
            .iter()
            .any(|next| rest.starts_with(next))
    {
        key = format!("µ{rest}");
    }
    key = key.replace("ui/", "iu/");
    if let Some(head) = key.strip_suffix("/ul") {
        key = format!("{head}/µl");
    }
    let same: &[&[&str]] = &[
        &["109/l", "tsd/µl", "103/µl", "k/µl", "/nl", "1/nl"],
        &["1012/l", "mio/µl", "106/µl", "/pl", "1/pl"],
        &["µg/l", "ng/ml"],
        &["ng/l", "pg/ml"],
        &["mg/l", "µg/ml"],
        &["g/l", "mg/ml"],
        &["nmol/l", "pmol/ml"],
        &["µmol/l", "nmol/ml"],
        &["miu/l", "µiu/ml", "mu/l", "µu/ml"],
        &["u/l", "iu/l", "miu/ml", "mu/ml"],
        &["pg", "pg/ery"],
        &["mmol/mol", "mmol/molhb"],
    ];
    same.iter()
        .find(|names| names.contains(&key.as_str()))
        .map_or(key, |names| names[0].to_string())
}

#[derive(Default)]
struct UsedUnits {
    names: std::collections::BTreeMap<String, String>,
    low: Option<f64>,
    high: Option<f64>,
}

/// The units the results of one patient carry, per analyte.
#[derive(Default)]
pub(super) struct UnitsInUse(std::collections::HashMap<String, UsedUnits>);

impl UnitsInUse {
    pub(super) fn note(&mut self, name: &str, unit: &str, value: Option<f64>) {
        if unit.trim().is_empty() {
            return;
        }
        let used = self.0.entry(loose_key(name)).or_default();
        used.names
            .entry(unit_key(unit))
            .or_insert_with(|| unit.trim().to_string());
        if let Some(value) = value {
            used.low = Some(used.low.map_or(value, |low| low.min(value)));
            used.high = Some(used.high.map_or(value, |high| high.max(value)));
        }
    }

    /// The unit of a value stored without one: only where a single unit is possible and
    /// the number fits. 114 without a unit is no 114 mmol/l beside 3,29.
    pub(super) fn unit_of(&self, name: &str, value: Option<f64>) -> Option<String> {
        let used = self.0.get(&loose_key(name))?;
        if used.names.len() != 1 {
            return None;
        }
        if let Some(value) = value
            && !(value >= used.low? / 2.0 && value <= used.high? * 2.0)
        {
            return None;
        }
        used.names.values().next().cloned()
    }
}

/// Grams per litre or moles per litre.
fn unit_size(unit: &str) -> Option<(bool, f64)> {
    let key = unit_key(unit);
    let (above, below) = key.split_once('/')?;
    let factor = |prefix: &str| {
        Some(match prefix {
            "" => 1.0,
            "d" => 1e-1,
            "c" => 1e-2,
            "m" => 1e-3,
            "µ" => 1e-6,
            "n" => 1e-9,
            "p" => 1e-12,
            "f" => 1e-15,
            _ => return None,
        })
    };
    let below = factor(below.strip_suffix('l')?)?;
    if let Some(prefix) = above.strip_suffix("mol") {
        return Some((false, factor(prefix)? / below));
    }
    Some((true, factor(above.strip_suffix('g')?)? / below))
}

/// Grams per mole; the names are those `lab_analyte_name` gives and their usual forms.
fn molar_mass(name: &str) -> Option<f64> {
    static MASSES: LazyLock<Vec<(Regex, f64)>> = LazyLock::new(|| {
        [
            (r"^(?:glu[ck]ose|blutzucker|глюкоза)\b", 180.16),
            (
                r"^(?:gesamtcholesterin|cholesterin\b.*|(?:total )?cholesterol|общий холестерин|(?:non-)?[hl]dl-cholesterin|[hl]dl|лпнп|лпвп)$",
                386.65,
            ),
            (r"^(?:triglyceride|triglycerides|триглицериды)$", 885.4),
            (r"^(?:kreatinin(?: \(s\))?|creatinine|креатинин)$", 113.12),
            (r"^(?:harnstoff|urea|мочевина)$", 60.06),
            (r"^(?:harnsäure|uric acid|мочевая кислота)$", 168.11),
            (r"^(?:bilirubin(?: total|,? gesamt)?|билирубин общий)$", 584.66),
            (r"^(?:calcium|kalzium|кальций)$", 40.078),
            (r"^(?:magnesium|магний)$", 24.305),
            (r"^(?:eisen|(?:serum )?iron|железо)$", 55.845),
            (r"^(?:zink|zinc|цинк)$", 65.38),
            (r"^(?:phosphat(?:,? anorganisch)?|phosphate|фосфаты)$", 30.974),
            (r"^(?:homocystein|homocysteine|гомоцистеин)$", 135.18),
            (r"^(?:vitamin b12|витамин b12)$", 1355.4),
            (r"^(?:25-oh-vitamin d|vitamin d(?: \(25-oh\))?|витамин d(?: \(25-oh\))?)$", 400.64),
            (r"^(?:folsäure|folic acid|фолиевая кислота)$", 441.4),
            (r"^(?:testosteron(?:,? gesamt)?|testosterone)$", 288.42),
            (r"^(?:cortisol|кортизол)$", 362.46),
            (r"^(?:[öo]?estradiol|эстрадиол)$", 272.38),
            (r"^(?:ft3|free t3|freies t3|свободный t3)$", 650.97),
            (r"^(?:ft4|free t4|freies t4|свободный t4)$", 776.87),
        ]
        .into_iter()
        .map(|(text, mass)| (pattern(text), mass))
        .collect()
    });
    let name = collapsed(name);
    MASSES
        .iter()
        .find(|(pattern, _)| pattern.is_match(&name))
        .map(|(_, mass)| *mass)
}

/// A value in another unit; `None`: the two units measure different things.
pub(super) fn converted(name: &str, value: f64, from: &str, to: &str) -> Option<f64> {
    if from.trim().is_empty() {
        return None;
    }
    let (source, target) = (unit_key(from), unit_key(to));
    if source == target {
        return Some(value);
    }
    if loose_key(name).starts_with("hba1c") {
        return match (source.as_str(), target.as_str()) {
            ("%", "mmol/mol") => Some((value - 2.152) / 0.09148),
            ("mmol/mol", "%") => Some(value * 0.09148 + 2.152),
            _ => None,
        };
    }
    // Litres of cells in a litre of blood, or the same share in percent.
    static HEMATOCRIT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:h(?:ä|ae|a|e)mato[kc]rit|гематокрит|hct|hkt)(?:$|[^a-zа-яё])")
    });
    if HEMATOCRIT.is_match(name.trim()) {
        return match (source.as_str(), target.as_str()) {
            ("l/l", "%") => Some(value * 100.0),
            ("%", "l/l") => Some(value / 100.0),
            _ => None,
        };
    }
    let ((mass_from, a), (mass_to, b)) = (unit_size(from)?, unit_size(to)?);
    if mass_from == mass_to {
        return Some(value * a / b);
    }
    let mass = molar_mass(name)?;
    Some(if mass_from {
        value * a / mass / b
    } else {
        value * a * mass / b
    })
}

/// Three significant digits: a converted value is no more exact than the printed one.
pub(super) fn rounded(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let digits = 2 - value.abs().log10().floor() as i32;
    let scale = 10f64.powi(digits);
    let result = (value * scale).round() / scale;
    // Dividing by a power below one leaves tails like 0.30000000000000004.
    format!("{:.*}", digits.max(0) as usize, result)
        .parse()
        .unwrap_or(result)
}

/// One way of writing a norm: "<= 5.7", "< 5,7" and "65 - 100" as "≤5,7", "<5,7" and "65–100".
pub(super) fn reference_text(text: &str) -> String {
    static DECIMAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d+(?:[.,]\d+)*").expect("number"));
    static RANGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d)\s*[-–—]\s*(\d)").expect("range"));
    static LIMIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([<>≤≥])\s+(\d)").expect("limit"));
    let text = DECIMAL.replace_all(text.trim(), |found: &regex::Captures<'_>| {
        let number = &found[0];
        let parts: Vec<&str> = number.split(['.', ',']).collect();
        // Three decimals may be thousands: such a number stays as it is printed.
        if parts.len() == 2 && parts[1].len() != 3 {
            format!("{},{}", parts[0], parts[1])
        } else {
            number.to_string()
        }
    });
    let text = text.replace("<=", "≤").replace(">=", "≥");
    let text = text.replace("< =", "≤").replace("> =", "≥");
    let text = RANGE.replace_all(&text, "$1–$2");
    LIMIT.replace_all(&text, "$1$2").into_owned()
}

/// "80.0-96.0" and "80 - 96" are one norm.
pub(super) fn reference_key(text: &str) -> String {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d+[.,]\d+").expect("decimal number"));
    NUMBER
        .replace_all(&reference_text(text), |found: &regex::Captures<'_>| {
            found[0]
                .replace(',', ".")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        })
        .into_owned()
}

/// A result with a decimal comma; its digits stay as they are printed.
pub(super) fn result_text(text: &str, numeric: Option<f64>) -> String {
    static RESULT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^((?:[<>]=?|[≤≥])?)\s*(\d+)[.,](\d+)$").expect("result"));
    let text = text.trim();
    let Some(found) = RESULT.captures(text) else {
        return text.to_string();
    };
    let decimal: Option<f64> = format!("{}.{}", &found[2], &found[3]).parse().ok();
    let is_decimal = match numeric {
        Some(value) => decimal == Some(value),
        None => found[3].len() != 3,
    };
    if is_decimal {
        format!("{}{},{}", &found[1], &found[2], &found[3])
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Cases {
        categories: Vec<(String, String, String, Option<String>)>,
        units: Vec<(String, String)>,
        conversions: Vec<(String, f64, String, String, Option<f64>)>,
        references: Vec<(String, String)>,
        names: Vec<(String, String)>,
    }

    #[test]
    fn the_paper_arranges_results_like_the_screen() {
        let cases: Cases =
            serde_json::from_str(include_str!("lab_presentation_cases.json")).unwrap();
        for (name, unit, panel, expected) in &cases.categories {
            assert_eq!(
                &category_key(name, unit, panel, None),
                expected,
                "{name} | {unit} | {panel}"
            );
        }
        for (unit, expected) in &cases.units {
            assert_eq!(&unit_key(unit), expected, "{unit}");
        }
        for (name, value, from, to, expected) in &cases.conversions {
            assert_eq!(
                converted(name, *value, from, to).map(rounded),
                *expected,
                "{name} {value} {from} -> {to}"
            );
        }
        for (text, expected) in &cases.references {
            assert_eq!(&reference_text(text), expected, "{text}");
        }
        for (name, expected) in &cases.names {
            assert_eq!(&loose_key(name), expected, "{name}");
        }
    }

    #[test]
    fn a_value_without_a_unit_joins_only_where_it_fits() {
        let mut units = UnitsInUse::default();
        units.note("Non-HDL-Cholesterin", "mmol/L", Some(3.29));
        units.note("Non-HDL-Cholesterin", "mmol/l", Some(2.88));
        assert_eq!(units.unit_of("Non-HDL-Cholesterin", Some(114.0)), None);
        assert_eq!(
            units.unit_of("Non HDL Cholesterin", Some(3.1)).as_deref(),
            Some("mmol/L")
        );
        units.note("Non-HDL-Cholesterin", "mg/dl", Some(120.0));
        assert_eq!(units.unit_of("Non-HDL-Cholesterin", Some(3.1)), None);
    }

    #[test]
    fn a_norm_is_the_same_whatever_the_blanks_and_zeros() {
        for text in ["80 - 96", "80-96", "80.0-96.0", "80,0 – 96"] {
            assert_eq!(reference_key(text), "80–96", "{text}");
        }
        assert_eq!(reference_key("<= 14.8"), reference_key("<=14,8"));
        assert_ne!(reference_key("< 14.8"), reference_key("<= 14.8"));
        assert_eq!(reference_key("100-200"), "100–200");
        assert_eq!(result_text("1.379", Some(1379.0)), "1.379");
        assert_eq!(result_text("1.410", Some(1.41)), "1,410");
        assert_eq!(result_text("<0.05", Some(0.05)), "<0,05");
    }
}
