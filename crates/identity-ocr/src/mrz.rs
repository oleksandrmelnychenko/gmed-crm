use chrono::{Datelike, NaiveDate};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MrzFormat {
    #[serde(rename = "TD1")]
    Td1,
    #[serde(rename = "TD2")]
    Td2,
    #[serde(rename = "TD3")]
    Td3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MrzChecks {
    pub document_number: bool,
    pub birth_date: bool,
    pub valid_until: bool,
    pub composite: bool,
}

impl MrzChecks {
    pub fn all(&self) -> bool {
        self.document_number && self.birth_date && self.valid_until && self.composite
    }

    pub fn passed(&self) -> u8 {
        u8::from(self.document_number)
            + u8::from(self.birth_date)
            + u8::from(self.valid_until)
            + u8::from(self.composite)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MrzData {
    pub format: MrzFormat,
    pub document_type: Option<&'static str>,
    pub document_number: Option<String>,
    pub issuing_country: Option<String>,
    pub nationality: Option<String>,
    pub surname: Option<String>,
    pub given_names: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub sex: Option<&'static str>,
    pub valid_until: Option<NaiveDate>,
    pub checks: MrzChecks,
    pub names_truncated: bool,
    pub visual: crate::identity_visual::VisualData,
}

impl MrzData {
    pub fn quality_score(&self) -> u32 {
        let mut score = u32::from(self.checks.passed()) * 1000;
        if self.issuing_country.is_some() {
            score += 120;
        }
        if self.nationality.is_some() {
            score += 100;
        }
        if self.surname.is_some() {
            score += 120;
        }
        if self.given_names.is_some() {
            score += 120;
        }
        if self.document_type.is_some() {
            score += 40;
        }
        if self.sex.is_some() {
            score += 40;
        }
        if self.birth_date.is_some() {
            score += 40;
        }
        if self.valid_until.is_some() {
            score += 40;
        }
        if !self.names_truncated {
            score += 20;
        }
        if self.issuing_country.is_some() && self.issuing_country == self.nationality {
            score += 20;
        }
        score
    }

    pub fn is_complete_verified(&self) -> bool {
        self.checks.all()
            && self.issuing_country.is_some()
            && self.surname.is_some()
            && self.given_names.is_some()
    }

    pub fn merge_line1_from(&mut self, other: &Self) {
        if self.format != other.format
            || self.document_number != other.document_number
            || self.birth_date != other.birth_date
            || self.valid_until != other.valid_until
        {
            return;
        }
        if self.issuing_country.is_none() && other.issuing_country.is_some() {
            self.issuing_country = other.issuing_country.clone();
        }
        if self.document_type.is_none() && other.document_type.is_some() {
            self.document_type = other.document_type;
        }
        if self.surname.is_none() && other.surname.is_some() {
            self.surname = other.surname.clone();
        }
        if self.given_names.is_none() && other.given_names.is_some() {
            self.given_names = other.given_names.clone();
            self.names_truncated = other.names_truncated;
        }
    }
}

const WEIGHTS: [u32; 3] = [7, 3, 1];

fn char_value(ch: char) -> Option<u32> {
    match ch {
        '0'..='9' => Some(ch as u32 - '0' as u32),
        'A'..='Z' => Some(ch as u32 - 'A' as u32 + 10),
        '<' => Some(0),
        _ => None,
    }
}

pub fn check_digit(field: &str) -> Option<u32> {
    let mut sum = 0;
    for (index, ch) in field.chars().enumerate() {
        sum += char_value(ch)? * WEIGHTS[index % 3];
    }
    Some(sum % 10)
}

fn check_holds(field: &str, digit: char) -> bool {
    as_digit(digit)
        .to_digit(10)
        .is_some_and(|expected| check_digit(field) == Some(expected))
}

fn as_digit(ch: char) -> char {
    match ch {
        'O' | 'Q' | 'D' => '0',
        'I' | 'L' => '1',
        'Z' => '2',
        'S' => '5',
        'G' => '6',
        'B' => '8',
        other => other,
    }
}

fn as_letter(ch: char) -> char {
    match ch {
        '0' => 'O',
        '1' => 'I',
        '2' => 'Z',
        '5' => 'S',
        '6' => 'G',
        '8' => 'B',
        other => other,
    }
}

fn digits(field: &str) -> String {
    field.chars().map(as_digit).collect()
}

fn letters(field: &str) -> String {
    field.chars().map(as_letter).collect()
}

fn twin(ch: char) -> Option<char> {
    let other = as_digit(ch);
    if other != ch {
        return Some(other);
    }
    let other = as_letter(ch);
    (other != ch).then_some(other)
}

fn twin_candidates(ch: char) -> &'static [char] {
    match ch {
        '0' => &['O'],
        'O' | 'Q' | 'D' => &['0'],
        '1' => &['I'],
        'I' | 'L' => &['1'],
        '2' => &['Z'],
        'Z' => &['2'],
        '5' => &['S'],
        'S' => &['5'],
        '6' => &['G'],
        'G' => &['6'],
        '8' => &['B'],
        'B' => &['8'],
        _ => &[],
    }
}

fn repaired_number(number: &str, digit: char) -> Option<String> {
    if check_holds(number, digit) {
        return Some(number.to_string());
    }
    let chars: Vec<char> = number.chars().collect();
    let mut found: Option<String> = None;
    for (index, ch) in chars.iter().enumerate() {
        let Some(other) = twin(*ch) else { continue };
        let mut candidate = chars.clone();
        candidate[index] = other;
        let candidate: String = candidate.into_iter().collect();
        if check_holds(&candidate, digit) {
            if found.is_some() {
                return None;
            }
            found = Some(candidate);
        }
    }
    found
}

fn repaired_number_with_composite(
    number: &str,
    digit: char,
    composite_tail: &[&str],
    composite_digit: char,
) -> Option<String> {
    if let Some(single) = repaired_number(number, digit) {
        return Some(single);
    }
    let chars: Vec<char> = number.chars().collect();
    let number_digit_str = digits(&digit.to_string());
    let mut found: Option<String> = None;
    let check_both = |candidate: &str| -> bool {
        if !check_holds(candidate, digit) {
            return false;
        }
        let mut parts = Vec::with_capacity(composite_tail.len() + 2);
        parts.push(candidate);
        parts.push(number_digit_str.as_str());
        parts.extend_from_slice(composite_tail);
        composite_holds(&parts, composite_digit)
    };

    for i in 0..chars.len() {
        for &alt in twin_candidates(chars[i]) {
            let mut cand = chars.clone();
            cand[i] = alt;
            let s: String = cand.into_iter().collect();
            if check_both(&s) {
                if found.is_some() && found.as_deref() != Some(s.as_str()) {
                    return None;
                }
                found = Some(s);
            }
        }
    }
    if found.is_some() {
        return found;
    }

    for i in 0..chars.len() {
        let cands_i = twin_candidates(chars[i]);
        if cands_i.is_empty() {
            continue;
        }
        for j in (i + 1)..chars.len() {
            let cands_j = twin_candidates(chars[j]);
            if cands_j.is_empty() {
                continue;
            }
            for &ai in cands_i {
                for &aj in cands_j {
                    let mut cand = chars.clone();
                    cand[i] = ai;
                    cand[j] = aj;
                    let s: String = cand.into_iter().collect();
                    if check_both(&s) {
                        if found.is_some() && found.as_deref() != Some(s.as_str()) {
                            return None;
                        }
                        found = Some(s);
                    }
                }
            }
        }
    }
    found
}

fn date_parts(field: &str) -> Option<(i32, u32, u32)> {
    let field = digits(field);
    if field.len() != 6 || !field.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some((
        field[0..2].parse().ok()?,
        field[2..4].parse().ok()?,
        field[4..6].parse().ok()?,
    ))
}

fn birth_date(field: &str, today: NaiveDate) -> Option<NaiveDate> {
    let (year, month, day) = date_parts(field)?;
    let recent = NaiveDate::from_ymd_opt(2000 + year, month, day);
    match recent {
        Some(date) if date <= today => Some(date),
        _ => NaiveDate::from_ymd_opt(1900 + year, month, day),
    }
}

fn expiry_date(field: &str, today: NaiveDate) -> Option<NaiveDate> {
    let (year, month, day) = date_parts(field)?;
    let date = NaiveDate::from_ymd_opt(2000 + year, month, day)?;
    if date.year() > today.year() + 50 {
        return NaiveDate::from_ymd_opt(1900 + year, month, day);
    }
    Some(date)
}

fn sex(ch: char) -> Option<&'static str> {
    match ch {
        'F' => Some("female"),
        'M' => Some("male"),
        _ => None,
    }
}

fn document_type(code: &str) -> Option<&'static str> {
    let code = letters(code);
    let mut chars = code.chars();
    let first = chars.next()?;
    let second = chars.next().unwrap_or('<');
    match (first, second) {
        ('P', _) => Some("passport"),
        ('A', 'R' | 'S' | 'F') | ('I', 'R') | ('R', _) | ('C', 'R') => Some("residence_permit"),
        ('I' | 'A' | 'C', _) => Some("id_card"),
        _ => None,
    }
}

fn title_case(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

fn words(part: &str) -> Option<String> {
    let text = part
        .split('<')
        .filter(|word| !word.is_empty())
        .map(title_case)
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

fn names(field: &str) -> (Option<String>, Option<String>, bool) {
    let truncated = !field.ends_with('<');
    let field = letters(field);
    let mut parts = field.split("<<");
    let surname = parts.next().unwrap_or("");
    let given = parts.next().unwrap_or("");
    (words(surname), words(given), truncated)
}

pub fn country_alpha2(field: &str) -> Option<String> {
    let code = letters(field.trim_end_matches('<'));
    let alpha2 = match code.as_str() {
        "D" => "DE",
        "GBD" | "GBN" | "GBO" | "GBP" | "GBS" => "GB",
        "RKS" | "UNK" => "XK",
        other => ISO_ALPHA3
            .iter()
            .find(|(alpha3, _)| *alpha3 == other)
            .map(|(_, alpha2)| *alpha2)?,
    };
    is_iso_country_code(alpha2).then(|| alpha2.to_string())
}

pub const ISO_3166_ALPHA_2_COUNTRY_CODES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ",
    "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS",
    "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN",
    "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE",
    "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM",
    "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM",
    "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC",
    "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK",
    "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG",
    "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW",
    "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO",
    "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

fn is_iso_country_code(value: &str) -> bool {
    let code = value.trim().to_ascii_uppercase();
    code.len() == 2 && ISO_3166_ALPHA_2_COUNTRY_CODES.contains(&code.as_str())
}

pub fn country_alpha3(alpha2: &str) -> Option<&'static str> {
    let alpha2 = alpha2.trim().to_ascii_uppercase();
    ISO_ALPHA3
        .iter()
        .find(|(_, two)| *two == alpha2)
        .map(|(three, _)| *three)
}

struct LowerLine<'a> {
    number: &'a str,
    number_digit: char,
    nationality: &'a str,
    birth: &'a str,
    birth_digit: char,
    sex: char,
    expiry: &'a str,
    expiry_digit: char,
}

fn lower_line(line: &str) -> LowerLine<'_> {
    let at = |index: usize| line[index..].chars().next().unwrap_or('<');
    LowerLine {
        number: &line[0..9],
        number_digit: at(9),
        nationality: &line[10..13],
        birth: &line[13..19],
        birth_digit: at(19),
        sex: at(20),
        expiry: &line[21..27],
        expiry_digit: at(27),
    }
}

struct Parts<'a> {
    format: MrzFormat,
    code: &'a str,
    issuing: &'a str,
    names: &'a str,
    number: String,
    number_holds: bool,
    nationality: &'a str,
    birth: &'a str,
    birth_digit: char,
    sex: char,
    expiry: &'a str,
    expiry_digit: char,
    composite: bool,
}

fn build(parts: Parts<'_>, today: NaiveDate) -> MrzData {
    let (surname, given_names, names_truncated) = names(parts.names);
    let number = parts.number.trim_end_matches('<').replace('<', " ");
    let checks = MrzChecks {
        document_number: parts.number_holds,
        birth_date: check_holds(&digits(parts.birth), parts.birth_digit),
        valid_until: check_holds(&digits(parts.expiry), parts.expiry_digit),
        composite: parts.composite,
    };
    MrzData {
        format: parts.format,
        document_type: document_type(parts.code),
        document_number: (!number.trim().is_empty()).then(|| number.trim().to_string()),
        issuing_country: country_alpha2(parts.issuing),
        nationality: country_alpha2(parts.nationality),
        surname,
        given_names,
        birth_date: birth_date(parts.birth, today),
        sex: sex(as_letter(parts.sex)),
        valid_until: expiry_date(parts.expiry, today),
        checks,
        names_truncated,
        visual: Default::default(),
    }
}

fn number_of(number: &str, digit: char) -> (String, bool) {
    match repaired_number(number, digit) {
        Some(repaired) => (repaired, true),
        None => (number.to_string(), false),
    }
}

fn composite_holds(parts: &[&str], digit: char) -> bool {
    check_holds(&parts.concat(), digit)
}

fn normalize_td3_upper(upper: &str) -> String {
    if upper.len() != 44 || !upper.starts_with('P') {
        return upper.to_string();
    }
    if upper.as_bytes()[2] == b'D'
        && upper.as_bytes()[3] == b'<'
        && upper.as_bytes()[4] != b'<'
        && country_alpha2(&upper[2..5]).is_none()
    {
        let mut fixed = String::with_capacity(44);
        fixed.push_str(&upper[0..4]);
        fixed.push('<');
        fixed.push_str(&upper[4..43]);
        return fixed;
    }
    if upper.as_bytes()[1] != b'<'
        && country_alpha2(&upper[2..5]).is_none()
        && country_alpha2(&upper[1..4]).is_some()
    {
        let mut fixed = String::with_capacity(44);
        fixed.push_str("P<");
        fixed.push_str(&upper[1..43]);
        return fixed;
    }
    upper.to_string()
}

fn td3_optional_candidates(raw: &str) -> Vec<String> {
    let opt_check = raw[14..].chars().next().unwrap_or('<');
    let opt_cd = if opt_check == '<' {
        '<'
    } else {
        as_digit(opt_check)
    };
    let mut raw_norm = String::with_capacity(15);
    raw_norm.push_str(&raw[0..14]);
    raw_norm.push(opt_cd);

    let mut cands = Vec::with_capacity(5);
    cands.push(raw_norm);

    let digit_body = digits(&raw[0..14]);
    let mut digit_norm = String::with_capacity(15);
    digit_norm.push_str(&digit_body);
    digit_norm.push(opt_cd);
    if !cands.contains(&digit_norm) {
        cands.push(digit_norm);
    }

    let first13_digits = raw[0..13]
        .chars()
        .filter(|&c| as_digit(c).is_ascii_digit())
        .count();
    if first13_digits >= 10 {
        let mut unzr = String::with_capacity(15);
        unzr.push_str(&digits(&raw[0..13]));
        unzr.push('<');
        unzr.push(opt_cd);
        if !cands.contains(&unzr) {
            cands.push(unzr);
        }
    }

    let first10_digits = raw[0..10]
        .chars()
        .filter(|&c| as_digit(c).is_ascii_digit())
        .count();
    if first10_digits >= 8 && raw[10..14].chars().filter(|&c| c == '<').count() >= 2 {
        let mut ipn = String::with_capacity(15);
        ipn.push_str(&digits(&raw[0..10]));
        ipn.push_str("<<<<");
        ipn.push(opt_cd);
        if !cands.contains(&ipn) {
            cands.push(ipn);
        }
    }

    if raw[0..14].chars().filter(|&c| c == '<').count() >= 11 {
        let clean_opt = "<<<<<<<<<<<<<<<".to_string();
        if !cands.contains(&clean_opt) {
            cands.push(clean_opt);
        }
    }

    cands.sort_by_key(|cand| {
        let cd = cand.as_bytes()[14] as char;
        let holds = cd == '<' || check_holds(&cand[0..14], cd);
        !holds
    });
    cands
}

fn td3_optional_valid(cand: &str) -> bool {
    let cd = cand.as_bytes()[14] as char;
    cd == '<' || check_holds(&cand[0..14], cd)
}

fn td3(upper: &str, lower: &str, today: NaiveDate) -> Option<MrzData> {
    if !upper.starts_with('P') {
        return None;
    }
    let upper = normalize_td3_upper(upper);
    let line = lower_line(lower);
    let composite_digit = lower[43..].chars().next()?;
    let birth_block = digits(&lower[13..20]);
    let expiry_block = digits(&lower[21..28]);
    let opt_candidates = td3_optional_candidates(&lower[28..43]);
    let primary_opt = opt_candidates[0].as_str();

    let mut issuing = &upper[2..5];
    let mut nationality = line.nationality;
    if matches!(issuing, "0<<" | "O<<") && country_alpha2(nationality).as_deref() == Some("DE") {
        issuing = "D<<";
    }
    if matches!(nationality, "0<<" | "O<<") && country_alpha2(issuing).as_deref() == Some("DE") {
        nationality = "D<<";
    }
    let issued_by_ua = country_alpha2(issuing).as_deref() == Some("UA");

    let num_check = digits(&lower[9..10]);
    let composite_matches_any = |candidate_number: &str| -> bool {
        opt_candidates.iter().enumerate().any(|(idx, opt)| {
            let opt_ok = idx == 0 || opt == "<<<<<<<<<<<<<<<" || td3_optional_valid(opt);
            opt_ok
                && composite_holds(
                    &[
                        candidate_number,
                        &num_check,
                        &birth_block,
                        &expiry_block,
                        opt,
                    ],
                    composite_digit,
                )
        })
    };

    let (mut number, mut number_holds) = (line.number.to_string(), false);

    if issued_by_ua && line.number.len() == 9 {
        let ua_norm = format!(
            "{}{}<",
            letters(&line.number[0..2]),
            digits(&line.number[2..8])
        );
        if check_holds(&ua_norm, line.number_digit) && composite_matches_any(&ua_norm) {
            number = ua_norm;
            number_holds = true;
        }
    }

    if !number_holds {
        match repaired_number_with_composite(
            line.number,
            line.number_digit,
            &[&birth_block, &expiry_block, primary_opt],
            composite_digit,
        ) {
            Some(repaired) => {
                number = repaired;
                number_holds = true;
            }
            None => {
                number = line.number.to_string();
                number_holds = false;
            }
        }
    }

    if !number_holds && line.number.len() == 9 && !line.number.ends_with('<') {
        let with_filler = format!("{}<", &line.number[..8]);
        if let Some(repaired) = repaired_number_with_composite(
            &with_filler,
            line.number_digit,
            &[&birth_block, &expiry_block, primary_opt],
            composite_digit,
        ) && (composite_matches_any(&repaired) || issued_by_ua)
        {
            number = repaired;
            number_holds = true;
        }
    }

    if number_holds && issued_by_ua && number.len() == 9 {
        let b = number.as_bytes();
        if b[0].is_ascii_uppercase()
            && b[1].is_ascii_uppercase()
            && b[2..8].iter().all(u8::is_ascii_digit)
            && matches!(b[8], b'A' | b'K' | b'U')
        {
            let stripped = format!("{}<", &number[..8]);
            if check_holds(&stripped, line.number_digit) {
                number = stripped;
            }
        }
    }

    let mut composite = composite_holds(
        &[
            &number,
            &num_check,
            &birth_block,
            &expiry_block,
            primary_opt,
        ],
        composite_digit,
    );
    if !composite && number_holds {
        composite = composite_matches_any(&number);
    }

    Some(build(
        Parts {
            format: MrzFormat::Td3,
            code: &upper[0..2],
            issuing,
            names: &upper[5..44],
            number,
            number_holds,
            nationality,
            birth: line.birth,
            birth_digit: line.birth_digit,
            sex: line.sex,
            expiry: line.expiry,
            expiry_digit: line.expiry_digit,
            composite,
        },
        today,
    ))
}

fn td2(upper: &str, lower: &str, today: NaiveDate) -> Option<MrzData> {
    if !matches!(
        as_letter(upper.chars().next()?),
        'I' | 'A' | 'C' | 'P' | 'R'
    ) {
        return None;
    }
    let line = lower_line(lower);
    let composite_digit = lower[35..].chars().next()?;
    let birth_block = digits(&lower[13..20]);
    let expiry_block = digits(&lower[21..28]);
    let opt_block = &lower[28..35];
    let (number, number_holds) = match repaired_number_with_composite(
        line.number,
        line.number_digit,
        &[&birth_block, &expiry_block, opt_block],
        composite_digit,
    ) {
        Some(repaired) => (repaired, true),
        None => (line.number.to_string(), false),
    };
    let num_check = digits(&lower[9..10]);
    let mut composite = composite_holds(
        &[&number, &num_check, &birth_block, &expiry_block, opt_block],
        composite_digit,
    );
    if !composite && number_holds && opt_block.chars().filter(|&c| c == '<').count() >= 5 {
        composite = composite_holds(
            &[&number, &num_check, &birth_block, &expiry_block, "<<<<<<<"],
            composite_digit,
        );
    }
    Some(build(
        Parts {
            format: MrzFormat::Td2,
            code: &upper[0..2],
            issuing: &upper[2..5],
            names: &upper[5..36],
            number,
            number_holds,
            nationality: line.nationality,
            birth: line.birth,
            birth_digit: line.birth_digit,
            sex: line.sex,
            expiry: line.expiry,
            expiry_digit: line.expiry_digit,
            composite,
        },
        today,
    ))
}

fn td1_opt1_candidates(optional: &str) -> Vec<String> {
    let mut cands = Vec::with_capacity(4);
    cands.push(optional.to_string());

    let digit_opt = digits(optional);
    if !cands.contains(&digit_opt) {
        cands.push(digit_opt);
    }

    let first13_digits = optional[0..13]
        .chars()
        .filter(|&c| as_digit(c).is_ascii_digit())
        .count();
    if first13_digits >= 10 {
        let unzr = format!("{}<<", digits(&optional[0..13]));
        if !cands.contains(&unzr) {
            cands.push(unzr);
        }
    }

    if optional.chars().filter(|&c| c == '<').count() >= 12 {
        let clean = "<<<<<<<<<<<<<<<".to_string();
        if !cands.contains(&clean) {
            cands.push(clean);
        }
    }
    cands
}

fn td1(first: &str, second: &str, third: &str, today: NaiveDate) -> Option<MrzData> {
    if !matches!(as_letter(first.chars().next()?), 'I' | 'A' | 'C' | 'R') {
        return None;
    }
    let first_owned;
    let first = if first.len() == 30
        && (first.starts_with("IDD<") || first.starts_with("1DD<"))
        && !first.starts_with("IDD<<")
        && !first.starts_with("1DD<<")
        && !check_holds(&first[5..14], first.as_bytes()[14] as char)
    {
        let mut shifted = String::with_capacity(30);
        shifted.push_str("IDD<<");
        shifted.push_str(&first[4..29]);
        if check_holds(&shifted[5..14], shifted.as_bytes()[14] as char) {
            first_owned = shifted;
            first_owned.as_str()
        } else {
            first
        }
    } else {
        first
    };

    let at = |line: &str, index: usize| line[index..].chars().next().unwrap_or('<');
    let optional = &first[15..30];
    let composite_digit = at(second, 29);
    let second_birth = digits(&second[0..7]);
    let second_expiry = digits(&second[8..15]);
    let second_opt = &second[18..29];
    let issued_by_ua = country_alpha2(&first[2..5]).as_deref() == Some("UA");

    let opt1_candidates = td1_opt1_candidates(optional);
    let clean_opt2 = if second_opt.chars().filter(|&c| c == '<').count() >= 9 {
        "<<<<<<<<<<<"
    } else {
        second_opt
    };

    let first_check = digits(&first[14..15]);
    let td1_composite_any = |printed: &str| -> bool {
        opt1_candidates.iter().any(|opt1| {
            composite_holds(
                &[
                    printed,
                    &first_check,
                    opt1,
                    &second_birth,
                    &second_expiry,
                    second_opt,
                ],
                composite_digit,
            ) || (clean_opt2 != second_opt
                && composite_holds(
                    &[
                        printed,
                        &first_check,
                        opt1,
                        &second_birth,
                        &second_expiry,
                        clean_opt2,
                    ],
                    composite_digit,
                ))
        })
    };

    let (number, number_holds) = if at(first, 14) == '<' && !optional.starts_with('<') {
        let rest: String = optional.chars().take_while(|ch| *ch != '<').collect();
        if rest.is_empty() {
            number_of(&first[5..14], at(first, 14))
        } else {
            let (body, digit) = rest.split_at(rest.len() - 1);
            let long = format!("{}{}", &first[5..14], body);
            let digit = digit.chars().next().unwrap_or('<');
            let holds = check_holds(&long, digit);
            (long, holds)
        }
    } else if issued_by_ua {
        let digit_num = digits(&first[5..14]);
        if check_holds(&digit_num, at(first, 14)) && td1_composite_any(&digit_num) {
            (digit_num, true)
        } else {
            match repaired_number_with_composite(
                &first[5..14],
                at(first, 14),
                &[optional, &second_birth, &second_expiry, second_opt],
                composite_digit,
            ) {
                Some(repaired) => (repaired, true),
                None => (first[5..14].to_string(), false),
            }
        }
    } else {
        match repaired_number_with_composite(
            &first[5..14],
            at(first, 14),
            &[optional, &second_birth, &second_expiry, second_opt],
            composite_digit,
        ) {
            Some(repaired) => (repaired, true),
            None => (first[5..14].to_string(), false),
        }
    };

    let printed_number = if number.len() == 9 {
        number.as_str()
    } else {
        &first[5..14]
    };
    let mut composite = composite_holds(
        &[
            printed_number,
            &first_check,
            optional,
            &second_birth,
            &second_expiry,
            second_opt,
        ],
        composite_digit,
    );
    if !composite && number_holds {
        composite = td1_composite_any(printed_number);
    }
    Some(build(
        Parts {
            format: MrzFormat::Td1,
            code: &first[0..2],
            issuing: &first[2..5],
            names: third,
            number,
            number_holds,
            nationality: &second[15..18],
            birth: &second[0..6],
            birth_digit: at(second, 6),
            sex: at(second, 7),
            expiry: &second[8..14],
            expiry_digit: at(second, 14),
            composite,
        },
        today,
    ))
}

fn clean(line: &str) -> String {
    line.chars()
        .filter_map(|ch| match ch {
            '«' | '‹' | '›' | '»' | '(' | ')' | '[' | ']' | '{' | '}' => Some('<'),
            ch if ch.is_ascii_alphanumeric() => Some(ch.to_ascii_uppercase()),
            '<' => Some('<'),
            _ => None,
        })
        .collect()
}

fn fit(line: &str, width: usize) -> Option<String> {
    let length = line.len();
    if length == width {
        return Some(line.to_string());
    }
    if length.abs_diff(width) > 3 {
        return None;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut best: Option<(usize, usize)> = None;
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '<' {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && chars[index] == '<' {
            index += 1;
        }
        let run = index - start;
        if run >= 2 && best.is_none_or(|(_, longest)| run >= longest) {
            best = Some((start, run));
        }
    }
    match best {
        Some((start, run)) if length < width || run > length - width => {
            let target = run + width - length;
            let mut fitted: String = chars[..start].iter().collect();
            fitted.extend(std::iter::repeat_n('<', target));
            fitted.extend(chars[start + run..].iter());
            Some(fitted)
        }
        None if length < width => {
            let mut fitted = line.to_string();
            fitted.extend(std::iter::repeat_n('<', width - length));
            Some(fitted)
        }
        _ => None,
    }
}

fn extract_upper_candidates(line: &str, width: usize, allowed_first: &[char]) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(exact) = fit(line, width) {
        results.push(exact);
    }
    let bytes = line.as_bytes();
    let max_shift = bytes.len().min(7);
    for shift in 0..max_shift {
        let rest = &line[shift..];
        let Some(first) = rest.chars().next() else {
            break;
        };
        if !allowed_first.contains(&first) || rest.len() < 12 {
            continue;
        }
        let looks_like_upper = rest.contains("<<")
            || (rest.len() >= 5 && country_alpha2(&rest[2..5]).is_some())
            || (rest.len() >= 4 && country_alpha2(&rest[1..4]).is_some());
        if !looks_like_upper {
            continue;
        }
        if rest.len() == width {
            results.push(rest.to_string());
        } else if rest.len() < width {
            let mut padded = String::with_capacity(width);
            padded.push_str(rest);
            padded.extend(std::iter::repeat_n('<', width - rest.len()));
            results.push(padded);
        } else if let Some(fitted) = fit(rest, width) {
            results.push(fitted);
        } else {
            results.push(rest[..width].to_string());
        }
    }
    results.sort();
    results.dedup();
    results
}

fn extract_anchored_lower(line: &str, width: usize, today: NaiveDate) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(exact) = fit(line, width) {
        results.push(exact);
    }
    if line.len() < 26 {
        return results;
    }
    let tail_width = width - 28;
    for birth_pos in 11..=line.len() - 15 {
        let birth = &line[birth_pos..birth_pos + 6];
        let birth_cd = line.as_bytes()[birth_pos + 6] as char;
        let sex_ch = as_letter(line.as_bytes()[birth_pos + 7] as char);
        let expiry = &line[birth_pos + 8..birth_pos + 14];
        let expiry_cd = line.as_bytes()[birth_pos + 14] as char;
        if !matches!(sex_ch, 'F' | 'M' | '<') {
            continue;
        }
        if birth_date(birth, today).is_none() || expiry_date(expiry, today).is_none() {
            continue;
        }
        if !check_holds(&digits(birth), birth_cd) && !check_holds(&digits(expiry), expiry_cd) {
            continue;
        }

        let nat_start = birth_pos - 3;
        let prefix = &line[..nat_start];
        let mid = &line[nat_start..birth_pos + 15];
        let tail = &line[birth_pos + 15..];

        let mut prefixes: Vec<String> = Vec::with_capacity(3);
        let mut p10_verified = false;
        if prefix.len() >= 10 {
            let p10 = &prefix[prefix.len() - 10..];
            p10_verified = check_holds(&p10[..9], p10.as_bytes()[9] as char);
            prefixes.push(p10.to_string());
        }
        if !p10_verified && prefix.len() >= 9 {
            let p9 = &prefix[prefix.len() - 9..];
            prefixes.push(format!("{}<{}", &p9[..8], &p9[8..9]));
        }
        if !p10_verified && prefix.len() == 8 {
            prefixes.push(format!("{}<<{}", &prefix[..7], &prefix[7..8]));
        }

        let mut tails: Vec<String> = Vec::with_capacity(4);
        if tail.len() == tail_width {
            tails.push(tail.to_string());
        } else if tail.len() < tail_width {
            if width == 44 && tail.len() == 15 {
                tails.push(format!("{}<{}", &tail[..13], &tail[13..15]));
            }
            if width == 44 && tail.len() == 14 {
                tails.push(format!("{}<<{}", &tail[..12], &tail[12..14]));
            }
            if !tail.is_empty() && as_digit(tail.chars().last().unwrap_or('<')).is_ascii_digit() {
                let comp = tail.chars().last().unwrap();
                let opt = &tail[..tail.len() - 1];
                let mut padded = String::with_capacity(tail_width);
                padded.push_str(opt);
                let fill = tail_width.saturating_sub(padded.len() + 1);
                padded.extend(std::iter::repeat_n('<', fill));
                padded.push(comp);
                if padded.len() == tail_width {
                    tails.push(padded);
                }
            }
            let mut plain = String::with_capacity(tail_width);
            plain.push_str(tail);
            plain.extend(std::iter::repeat_n('<', tail_width - tail.len()));
            tails.push(plain);
        } else {
            tails.push(tail[..tail_width].to_string());
            if tail.len() <= tail_width + 6 {
                let extra = tail.len() - tail_width;
                if let Some(pos) = tail.find(&"<".repeat(extra + 2)) {
                    let mut shrunk = String::with_capacity(tail_width);
                    shrunk.push_str(&tail[..pos]);
                    shrunk.push_str(&tail[pos + extra..]);
                    if shrunk.len() == tail_width {
                        tails.push(shrunk);
                    }
                }
            }
        }

        let push_unique = |vec: &mut Vec<String>, item: String| {
            if !vec.contains(&item) {
                vec.push(item);
            }
        };
        for p in &prefixes {
            for t in &tails {
                let mut full = String::with_capacity(width);
                full.push_str(p);
                full.push_str(mid);
                full.push_str(t);
                if full.len() == width {
                    push_unique(&mut results, full);
                }
            }
            if tail.len() > tail_width {
                let candidate_raw = format!("{p}{mid}{tail}");
                if let Some(fitted) = fit(&candidate_raw, width) {
                    push_unique(&mut results, fitted);
                }
            }
        }
    }
    results
}

fn extract_anchored_td1_second(line: &str, today: NaiveDate) -> Vec<String> {
    let mut results = Vec::new();
    if let Some(exact) = fit(line, 30) {
        results.push(exact);
    }
    if line.len() < 18 {
        return results;
    }
    for offset in 0..=line.len() - 18 {
        let slice = &line[offset..];
        let birth = &slice[0..6];
        let birth_cd = slice.as_bytes()[6] as char;
        let sex_ch = as_letter(slice.as_bytes()[7] as char);
        let expiry = &slice[8..14];
        let expiry_cd = slice.as_bytes()[14] as char;
        if !matches!(sex_ch, 'F' | 'M' | '<') {
            continue;
        }
        if birth_date(birth, today).is_none() || expiry_date(expiry, today).is_none() {
            continue;
        }
        if !check_holds(&digits(birth), birth_cd) && !check_holds(&digits(expiry), expiry_cd) {
            continue;
        }
        if slice.len() == 30 {
            results.push(slice.to_string());
        } else if slice.len() < 30 {
            let tail = &slice[18..];
            if !tail.is_empty() && as_digit(tail.chars().last().unwrap_or('<')).is_ascii_digit() {
                let comp = tail.chars().last().unwrap();
                let mut padded = String::with_capacity(30);
                padded.push_str(&slice[..18]);
                padded.push_str(&tail[..tail.len() - 1]);
                let fill = 30usize.saturating_sub(padded.len() + 1);
                padded.extend(std::iter::repeat_n('<', fill));
                padded.push(comp);
                if padded.len() == 30 {
                    results.push(padded);
                }
            }
            let mut plain = String::with_capacity(30);
            plain.push_str(slice);
            plain.extend(std::iter::repeat_n('<', 30 - slice.len()));
            results.push(plain);
        } else {
            if let Some(fitted) = fit(slice, 30) {
                results.push(fitted);
            }
            results.push(slice[..30].to_string());
        }
    }
    results.sort();
    results.dedup();
    results
}

fn pad_or_trim(line: &str, width: usize) -> Option<String> {
    if line.len() < 8 {
        return None;
    }
    if line.len() == width {
        return Some(line.to_string());
    }
    if let Some(fitted) = fit(line, width) {
        return Some(fitted);
    }
    if line.len() < width {
        let mut padded = String::with_capacity(width);
        padded.push_str(line);
        padded.extend(std::iter::repeat_n('<', width - line.len()));
        Some(padded)
    } else {
        Some(line[..width].to_string())
    }
}

pub fn read(text: &str, today: NaiveDate) -> Option<MrzData> {
    let raw_lines: Vec<String> = text
        .lines()
        .map(clean)
        .filter(|line| line.len() >= 8)
        .collect();

    let mut lines: Vec<String> = Vec::with_capacity(raw_lines.len() * 2);
    for (idx, line) in raw_lines.iter().enumerate() {
        lines.push(line.clone());
        if let Some(next) = raw_lines.get(idx + 1)
            && line.len() < 40
            && next.len() < 40
            && (26..=54).contains(&(line.len() + next.len()))
        {
            lines.push(format!("{line}{next}"));
        }
    }

    let mut best: Option<MrzData> = None;
    let offer = |best: &mut Option<MrzData>, candidate: Option<MrzData>| {
        if let Some(candidate) = candidate
            && candidate.checks.passed() > 0
            && best
                .as_ref()
                .is_none_or(|current| candidate.quality_score() > current.quality_score())
        {
            *best = Some(candidate);
        }
    };

    for index in 0..lines.len() {
        let pair = |width: usize| {
            let upper = fit(&lines[index], width)?;
            let lower = fit(lines.get(index + 1)?, width)?;
            Some((upper, lower))
        };
        if let Some((upper, lower)) = pair(44) {
            offer(&mut best, td3(&upper, &lower, today));
        }
        if let Some((upper, lower)) = pair(36) {
            offer(&mut best, td2(&upper, &lower, today));
        }
        if let (Some(first), Some(second), Some(third)) = (
            fit(&lines[index], 30),
            lines.get(index + 1).and_then(|line| fit(line, 30)),
            lines.get(index + 2).and_then(|line| fit(line, 30)),
        ) {
            offer(&mut best, td1(&first, &second, &third, today));
        }
    }

    if best.as_ref().is_some_and(MrzData::is_complete_verified) {
        return best;
    }

    for (index, line) in lines.iter().enumerate() {
        let td3_lowers = extract_anchored_lower(line, 44, today);
        if !td3_lowers.is_empty() {
            let start = index.saturating_sub(4);
            let end = (index + 3).min(lines.len());
            for (upper_idx, upper_line) in lines.iter().enumerate().take(end).skip(start) {
                if upper_idx == index {
                    continue;
                }
                let uppers = extract_upper_candidates(upper_line, 44, &['P']);
                for upper in &uppers {
                    for lower in &td3_lowers {
                        offer(&mut best, td3(upper, lower, today));
                    }
                }
            }
        }

        let td2_lowers = extract_anchored_lower(line, 36, today);
        if !td2_lowers.is_empty() {
            let start = index.saturating_sub(3);
            let end = (index + 2).min(lines.len());
            for (upper_idx, upper_line) in lines.iter().enumerate().take(end).skip(start) {
                if upper_idx == index {
                    continue;
                }
                let uppers =
                    extract_upper_candidates(upper_line, 36, &['I', '1', 'A', 'C', 'P', 'R']);
                for upper in &uppers {
                    for lower in &td2_lowers {
                        offer(&mut best, td2(upper, lower, today));
                    }
                }
            }
        }

        let td1_seconds = extract_anchored_td1_second(line, today);
        if !td1_seconds.is_empty() {
            let up_start = index.saturating_sub(3);
            let down_end = (index + 4).min(lines.len());
            for first_line in &lines[up_start..index] {
                let firsts = extract_upper_candidates(first_line, 30, &['I', '1', 'A', 'C', 'R']);
                if firsts.is_empty() {
                    continue;
                }
                for third_line in lines.iter().take(down_end).skip(index + 1) {
                    let Some(third) = pad_or_trim(third_line, 30) else {
                        continue;
                    };
                    if !third.contains("<<") {
                        continue;
                    }
                    for first in &firsts {
                        for second in &td1_seconds {
                            offer(&mut best, td1(first, second, &third, today));
                        }
                    }
                }
            }
        }
    }

    best
}

const ISO_ALPHA3: &[(&str, &str)] = &[
    ("ABW", "AW"),
    ("AFG", "AF"),
    ("AGO", "AO"),
    ("AIA", "AI"),
    ("ALA", "AX"),
    ("ALB", "AL"),
    ("AND", "AD"),
    ("ARE", "AE"),
    ("ARG", "AR"),
    ("ARM", "AM"),
    ("ASM", "AS"),
    ("ATA", "AQ"),
    ("ATF", "TF"),
    ("ATG", "AG"),
    ("AUS", "AU"),
    ("AUT", "AT"),
    ("AZE", "AZ"),
    ("BDI", "BI"),
    ("BEL", "BE"),
    ("BEN", "BJ"),
    ("BES", "BQ"),
    ("BFA", "BF"),
    ("BGD", "BD"),
    ("BGR", "BG"),
    ("BHR", "BH"),
    ("BHS", "BS"),
    ("BIH", "BA"),
    ("BLM", "BL"),
    ("BLR", "BY"),
    ("BLZ", "BZ"),
    ("BMU", "BM"),
    ("BOL", "BO"),
    ("BRA", "BR"),
    ("BRB", "BB"),
    ("BRN", "BN"),
    ("BTN", "BT"),
    ("BVT", "BV"),
    ("BWA", "BW"),
    ("CAF", "CF"),
    ("CAN", "CA"),
    ("CCK", "CC"),
    ("CHE", "CH"),
    ("CHL", "CL"),
    ("CHN", "CN"),
    ("CIV", "CI"),
    ("CMR", "CM"),
    ("COD", "CD"),
    ("COG", "CG"),
    ("COK", "CK"),
    ("COL", "CO"),
    ("COM", "KM"),
    ("CPV", "CV"),
    ("CRI", "CR"),
    ("CUB", "CU"),
    ("CUW", "CW"),
    ("CXR", "CX"),
    ("CYM", "KY"),
    ("CYP", "CY"),
    ("CZE", "CZ"),
    ("DEU", "DE"),
    ("DJI", "DJ"),
    ("DMA", "DM"),
    ("DNK", "DK"),
    ("DOM", "DO"),
    ("DZA", "DZ"),
    ("ECU", "EC"),
    ("EGY", "EG"),
    ("ERI", "ER"),
    ("ESH", "EH"),
    ("ESP", "ES"),
    ("EST", "EE"),
    ("ETH", "ET"),
    ("FIN", "FI"),
    ("FJI", "FJ"),
    ("FLK", "FK"),
    ("FRA", "FR"),
    ("FRO", "FO"),
    ("FSM", "FM"),
    ("GAB", "GA"),
    ("GBR", "GB"),
    ("GEO", "GE"),
    ("GGY", "GG"),
    ("GHA", "GH"),
    ("GIB", "GI"),
    ("GIN", "GN"),
    ("GLP", "GP"),
    ("GMB", "GM"),
    ("GNB", "GW"),
    ("GNQ", "GQ"),
    ("GRC", "GR"),
    ("GRD", "GD"),
    ("GRL", "GL"),
    ("GTM", "GT"),
    ("GUF", "GF"),
    ("GUM", "GU"),
    ("GUY", "GY"),
    ("HKG", "HK"),
    ("HMD", "HM"),
    ("HND", "HN"),
    ("HRV", "HR"),
    ("HTI", "HT"),
    ("HUN", "HU"),
    ("IDN", "ID"),
    ("IMN", "IM"),
    ("IND", "IN"),
    ("IOT", "IO"),
    ("IRL", "IE"),
    ("IRN", "IR"),
    ("IRQ", "IQ"),
    ("ISL", "IS"),
    ("ISR", "IL"),
    ("ITA", "IT"),
    ("JAM", "JM"),
    ("JEY", "JE"),
    ("JOR", "JO"),
    ("JPN", "JP"),
    ("KAZ", "KZ"),
    ("KEN", "KE"),
    ("KGZ", "KG"),
    ("KHM", "KH"),
    ("KIR", "KI"),
    ("KNA", "KN"),
    ("KOR", "KR"),
    ("KWT", "KW"),
    ("LAO", "LA"),
    ("LBN", "LB"),
    ("LBR", "LR"),
    ("LBY", "LY"),
    ("LCA", "LC"),
    ("LIE", "LI"),
    ("LKA", "LK"),
    ("LSO", "LS"),
    ("LTU", "LT"),
    ("LUX", "LU"),
    ("LVA", "LV"),
    ("MAC", "MO"),
    ("MAF", "MF"),
    ("MAR", "MA"),
    ("MCO", "MC"),
    ("MDA", "MD"),
    ("MDG", "MG"),
    ("MDV", "MV"),
    ("MEX", "MX"),
    ("MHL", "MH"),
    ("MKD", "MK"),
    ("MLI", "ML"),
    ("MLT", "MT"),
    ("MMR", "MM"),
    ("MNE", "ME"),
    ("MNG", "MN"),
    ("MNP", "MP"),
    ("MOZ", "MZ"),
    ("MRT", "MR"),
    ("MSR", "MS"),
    ("MTQ", "MQ"),
    ("MUS", "MU"),
    ("MWI", "MW"),
    ("MYS", "MY"),
    ("MYT", "YT"),
    ("NAM", "NA"),
    ("NCL", "NC"),
    ("NER", "NE"),
    ("NFK", "NF"),
    ("NGA", "NG"),
    ("NIC", "NI"),
    ("NIU", "NU"),
    ("NLD", "NL"),
    ("NOR", "NO"),
    ("NPL", "NP"),
    ("NRU", "NR"),
    ("NZL", "NZ"),
    ("OMN", "OM"),
    ("PAK", "PK"),
    ("PAN", "PA"),
    ("PCN", "PN"),
    ("PER", "PE"),
    ("PHL", "PH"),
    ("PLW", "PW"),
    ("PNG", "PG"),
    ("POL", "PL"),
    ("PRI", "PR"),
    ("PRK", "KP"),
    ("PRT", "PT"),
    ("PRY", "PY"),
    ("PSE", "PS"),
    ("PYF", "PF"),
    ("QAT", "QA"),
    ("REU", "RE"),
    ("ROU", "RO"),
    ("RUS", "RU"),
    ("RWA", "RW"),
    ("SAU", "SA"),
    ("SDN", "SD"),
    ("SEN", "SN"),
    ("SGP", "SG"),
    ("SGS", "GS"),
    ("SHN", "SH"),
    ("SJM", "SJ"),
    ("SLB", "SB"),
    ("SLE", "SL"),
    ("SLV", "SV"),
    ("SMR", "SM"),
    ("SOM", "SO"),
    ("SPM", "PM"),
    ("SRB", "RS"),
    ("SSD", "SS"),
    ("STP", "ST"),
    ("SUR", "SR"),
    ("SVK", "SK"),
    ("SVN", "SI"),
    ("SWE", "SE"),
    ("SWZ", "SZ"),
    ("SXM", "SX"),
    ("SYC", "SC"),
    ("SYR", "SY"),
    ("TCA", "TC"),
    ("TCD", "TD"),
    ("TGO", "TG"),
    ("THA", "TH"),
    ("TJK", "TJ"),
    ("TKL", "TK"),
    ("TKM", "TM"),
    ("TLS", "TL"),
    ("TON", "TO"),
    ("TTO", "TT"),
    ("TUN", "TN"),
    ("TUR", "TR"),
    ("TUV", "TV"),
    ("TWN", "TW"),
    ("TZA", "TZ"),
    ("UGA", "UG"),
    ("UKR", "UA"),
    ("UMI", "UM"),
    ("URY", "UY"),
    ("USA", "US"),
    ("UZB", "UZ"),
    ("VAT", "VA"),
    ("VCT", "VC"),
    ("VEN", "VE"),
    ("VGB", "VG"),
    ("VIR", "VI"),
    ("VNM", "VN"),
    ("VUT", "VU"),
    ("WLF", "WF"),
    ("WSM", "WS"),
    ("YEM", "YE"),
    ("ZAF", "ZA"),
    ("ZMB", "ZM"),
    ("ZWE", "ZW"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 10).unwrap()
    }

    fn date(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(year, month, day)
    }

    fn with_digit(field: &str) -> String {
        format!("{field}{}", check_digit(field).unwrap())
    }

    fn passport(
        state: &str,
        names: &str,
        number: &str,
        birth: &str,
        sex: char,
        expiry: &str,
    ) -> String {
        let upper = format!("{:<<44}", format!("P<{state}{names}"));
        let number = with_digit(&format!("{number:<<9}"));
        let birth = with_digit(birth);
        let expiry = with_digit(expiry);
        let personal = format!("{:<<14}", "");
        let personal = format!("{personal}{}", check_digit(&personal).unwrap());
        let body = format!("{number}{state}{birth}{sex}{expiry}{personal}");
        let composite = check_digit(&format!("{number}{birth}{expiry}{personal}")).unwrap();
        format!("{upper}\n{body}{composite}")
    }

    const ICAO_TD3: &str = "P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<\nL898902C36UTO7408122F1204159ZE184226B<<<<<10";
    const ICAO_TD1: &str = "I<UTOD231458907<<<<<<<<<<<<<<<\n7408122F1204159UTO<<<<<<<<<<<6\nERIKSSON<<ANNA<MARIA<<<<<<<<<<";
    const ICAO_TD2: &str =
        "I<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<\nD231458907UTO7408122F1204159<<<<<<<6";

    #[test]
    fn check_digit_follows_the_icao_example() {
        assert_eq!(check_digit("520727"), Some(3));
        assert_eq!(check_digit("AB2134<<<"), Some(5));
        assert_eq!(check_digit("L898902C3"), Some(6));
    }

    #[test]
    fn reads_the_icao_passport_specimen() {
        let data = read(ICAO_TD3, today()).unwrap();
        assert_eq!(data.format, MrzFormat::Td3);
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_type, Some("passport"));
        assert_eq!(data.document_number.as_deref(), Some("L898902C3"));
        assert_eq!(data.surname.as_deref(), Some("Eriksson"));
        assert_eq!(data.given_names.as_deref(), Some("Anna Maria"));
        assert_eq!(data.birth_date, date(1974, 8, 12));
        assert_eq!(data.valid_until, date(2012, 4, 15));
        assert_eq!(data.sex, Some("female"));
        assert_eq!(data.issuing_country, None);
        assert_eq!(data.nationality, None);
        assert!(!data.names_truncated);
    }

    #[test]
    fn reads_the_icao_card_specimens() {
        let td1 = read(ICAO_TD1, today()).unwrap();
        assert_eq!(td1.format, MrzFormat::Td1);
        assert!(td1.checks.all(), "{:?}", td1.checks);
        assert_eq!(td1.document_type, Some("id_card"));
        assert_eq!(td1.document_number.as_deref(), Some("D23145890"));
        assert_eq!(td1.surname.as_deref(), Some("Eriksson"));
        assert_eq!(td1.birth_date, date(1974, 8, 12));
        assert_eq!(td1.valid_until, date(2012, 4, 15));

        let td2 = read(ICAO_TD2, today()).unwrap();
        assert_eq!(td2.format, MrzFormat::Td2);
        assert!(td2.checks.all(), "{:?}", td2.checks);
        assert_eq!(td2.document_number.as_deref(), Some("D23145890"));
        assert_eq!(td2.given_names.as_deref(), Some("Anna Maria"));
    }

    #[test]
    fn reads_countries_as_alpha2_codes() {
        let zone = passport(
            "UKR",
            "MUSTERENKO<<OLENA",
            "FA123456",
            "900215",
            'F',
            "310214",
        );
        let data = read(&zone, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.issuing_country.as_deref(), Some("UA"));
        assert_eq!(data.nationality.as_deref(), Some("UA"));
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));
        assert_eq!(data.birth_date, date(1990, 2, 15));
        assert_eq!(data.valid_until, date(2031, 2, 14));

        let zone = passport(
            "D<<",
            "MUSTERMANN<<ERIKA",
            "C01X00T47",
            "640812",
            'F',
            "270228",
        );
        let data = read(&zone, today()).unwrap();
        assert!(data.checks.all());
        assert_eq!(data.issuing_country.as_deref(), Some("DE"));
        assert_eq!(data.nationality.as_deref(), Some("DE"));
    }

    #[test]
    fn a_child_born_this_century_is_not_a_hundred_years_old() {
        let zone = passport(
            "UKR",
            "MUSTERENKO<<MARKO",
            "FB765432",
            "190503",
            'M',
            "290502",
        );
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.birth_date, date(2019, 5, 3));
        assert_eq!(data.sex, Some("male"));
    }

    #[test]
    fn finds_the_zone_in_noisy_text_with_spaces() {
        let spaced: String = ICAO_TD3.chars().flat_map(|ch| [ch, ' ']).collect();
        let text = format!("UTOPIA\nPASSPORT / PASSEPORT\nEriksson\n12 AUG/AOUT 74\n{spaced}\n");
        let data = read(&text, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("L898902C3"));
    }

    #[test]
    fn a_misread_digit_fails_its_check_and_is_reported() {
        let zone = ICAO_TD3.replace("1204159", "1304159");
        let data = read(&zone, today()).unwrap();
        assert!(!data.checks.valid_until);
        assert!(!data.checks.composite);
        assert!(data.checks.document_number);
        assert!(data.checks.birth_date);
        assert!(!data.checks.all());
    }

    #[test]
    fn letters_read_for_digits_in_dates_are_set_right() {
        let zone = ICAO_TD3.replace("7408122F1204159", "74O8I22FI2O4I59");
        let data = read(&zone, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.birth_date, date(1974, 8, 12));
        assert_eq!(data.valid_until, date(2012, 4, 15));
    }

    #[test]
    fn one_ambiguous_character_of_the_number_is_repaired_by_its_check_digit() {
        let zone = ICAO_TD3.replace("L898902C3", "L8989O2C3");
        let data = read(&zone, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("L898902C3"));
    }

    #[test]
    fn a_miscounted_filler_run_is_fitted_to_the_width() {
        let zone = "P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<\nL898902C36UTO7408122F1204159ZE184226B<<<<<<10";
        let data = read(zone, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.given_names.as_deref(), Some("Anna Maria"));
    }

    #[test]
    fn filler_read_as_letters_does_not_become_a_name() {
        let zone = ICAO_TD3.replace(
            "ANNA<MARIA<<<<<<<<<<<<<<<<<<<",
            "ANNA<MARIA<<<<K<<<<<L<<<<<<<<",
        );
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.given_names.as_deref(), Some("Anna Maria"));
        let zone = ICAO_TD3.replace(
            "ANNA<MARIA<<<<<<<<<<<<<<<<<<<",
            "ANNA<MARIA<<<<<<<<<<<<<<<<SS5",
        );
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.surname.as_deref(), Some("Eriksson"));
        assert_eq!(data.given_names.as_deref(), Some("Anna Maria"));
        let zone = passport("DEU", "BECK<<LUCK", "C01X00T47", "640812", 'M', "270228");
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.surname.as_deref(), Some("Beck"));
        assert_eq!(data.given_names.as_deref(), Some("Luck"));
    }

    #[test]
    fn a_name_that_fills_the_field_is_marked_as_cut() {
        let zone = passport(
            "UKR",
            "MUSTERENKO<MUSTERMANNIVSKA<<OLEKSANDRAS",
            "FA123456",
            "900215",
            'F',
            "310214",
        );
        let data = read(&zone, today()).unwrap();
        assert!(data.names_truncated);
        assert_eq!(data.surname.as_deref(), Some("Musterenko Mustermannivska"));
    }

    #[test]
    fn a_long_card_number_continues_in_the_optional_data() {
        let number = "D23145890734";
        let digit = check_digit(number).unwrap();
        let first = format!(
            "{:<<30}",
            format!("IDBEL{}<{}{digit}", &number[..9], &number[9..])
        );
        let birth = with_digit("740812");
        let expiry = with_digit("301231");
        let second_body = format!("{birth}F{expiry}BEL{:<<11}", "");
        let composite = check_digit(&format!(
            "{}{}{}{}",
            &first[5..],
            birth,
            expiry,
            &second_body[18..]
        ))
        .unwrap();
        let zone = format!("{first}\n{second_body}{composite}\n{:<<30}", "MUSTER<<ANNA");
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.format, MrzFormat::Td1);
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some(number));
        assert_eq!(data.issuing_country.as_deref(), Some("BE"));
    }

    #[test]
    fn residence_permits_and_cards_are_told_apart() {
        assert_eq!(document_type("P<"), Some("passport"));
        assert_eq!(document_type("PD"), Some("passport"));
        assert_eq!(document_type("ID"), Some("id_card"));
        assert_eq!(document_type("I<"), Some("id_card"));
        assert_eq!(document_type("AR"), Some("residence_permit"));
        assert_eq!(document_type("V<"), None);
    }

    #[test]
    fn reads_what_the_ocr_of_this_server_gives() {
        let text = "15APR2012
P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<SS5
L898902C36UT07 408122F1204 159ZE184226B<<<<< 10
";
        let data = read(text, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("L898902C3"));
        assert_eq!(data.given_names.as_deref(), Some("Anna Maria"));

        let text = "I<UT0D231458904<<<<<<<<<<<<<<<
7408122F1204159UT0<<<<<<<<<<<6
ERIKSSON<<ANNA<MARIA<<<<<<<<<<";
        let data = read(text, today()).unwrap();
        assert_eq!(data.format, MrzFormat::Td1);
        assert!(!data.checks.document_number);
        assert!(data.checks.birth_date && data.checks.valid_until);
        assert!(!data.checks.all());

        let text = "OTSE9CCVSTAZOSTVOCTACZL8OVLOLNIEDTO68681
SPSSSSSS5SSS555555SVLYVWEVNNVSSNOSSMIYSOLNS";
        assert_eq!(read(text, today()), None);
    }

    #[test]
    fn text_without_a_zone_reads_nothing() {
        assert_eq!(read("", today()), None);
        assert_eq!(
            read(
                "Bundesrepublik Deutschland\nReisepass\nMustermann, Erika",
                today()
            ),
            None
        );
        assert_eq!(
            read(
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                today()
            ),
            None
        );
    }

    #[test]
    fn recovers_german_reisepass_with_dropped_chevron_glare_truncation_and_noise() {
        let valid = passport(
            "D<<",
            "MUSTERMANN<<ERIKA",
            "C01X00T47",
            "640812",
            'F',
            "270228",
        );
        let lower = valid.lines().nth(1).unwrap();
        let noisy_lower = format!("1{}X", lower.replacen("<<<<<<<<", "<<<K<<<<", 1));
        let text = format!(
            "REISEPASS\n|IP<D<MUSTERMANN<<ERIKA<<<\nHOLOGRAM NOISE 123456\n{noisy_lower}\n"
        );
        let data = read(&text, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.issuing_country.as_deref(), Some("DE"));
        assert_eq!(data.nationality.as_deref(), Some("DE"));
        assert_eq!(data.surname.as_deref(), Some("Mustermann"));
        assert_eq!(data.given_names.as_deref(), Some("Erika"));
        assert_eq!(data.document_number.as_deref(), Some("C01X00T47"));
    }

    #[test]
    fn recovers_two_ambiguous_chars_in_number_when_both_check_digits_confirm() {
        let valid = passport(
            "D<<",
            "MUSTERMANN<<ERIKA",
            "C01X00T47",
            "640812",
            'F',
            "270228",
        );
        let damaged = valid.replace("C01X00T47", "C01XOOT47");
        let data = read(&damaged, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("C01X00T47"));
    }

    #[test]
    fn recovers_split_mrz_line_and_brackets_misread_as_chevrons() {
        let valid = passport(
            "UKR",
            "MUSTERENKO<<OLENA",
            "FA123456",
            "900215",
            'F',
            "310214",
        );
        let mut lines = valid.lines();
        let upper = lines.next().unwrap().replace("<<", "((");
        let lower = lines.next().unwrap();
        let (left, right) = lower.split_at(20);
        let text = format!("{upper}\n{left}\n{right}\n");
        let data = read(&text, today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.surname.as_deref(), Some("Musterenko"));
        assert_eq!(data.given_names.as_deref(), Some("Olena"));
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));
    }

    #[test]
    fn recovers_german_personalausweis_td1_with_dropped_chevron() {
        let number = "T22000129";
        let num_cd = check_digit(number).unwrap();
        let first_good = format!("{:<<30}", format!("IDD<<{number}{num_cd}"));
        let birth = with_digit("640812");
        let expiry = with_digit("270228");
        let second_body = format!("{birth}F{expiry}D<<{:<<11}", "");
        let comp = check_digit(&format!(
            "{}{}{}{}",
            &first_good[5..],
            birth,
            expiry,
            &second_body[18..]
        ))
        .unwrap();
        let first_damaged = format!("{:<<30}", format!("IDD<{number}{num_cd}"));
        let zone = format!(
            "{first_damaged}\n{second_body}{comp}\n{:<<30}",
            "MUSTERMANN<<ERIKA"
        );
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.format, MrzFormat::Td1);
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.issuing_country.as_deref(), Some("DE"));
        assert_eq!(data.document_number.as_deref(), Some(number));
    }

    fn ua_biometric_passport(
        names: &str,
        number8: &str,
        birth: &str,
        sex: char,
        expiry: &str,
        unzr13: &str,
    ) -> (String, String) {
        let upper = format!("{:<<44}", format!("P<UKR{names}"));
        let num_field = format!("{number8}<");
        let num_block = with_digit(&num_field);
        let birth_block = with_digit(birth);
        let expiry_block = with_digit(expiry);
        let opt_field = format!("{unzr13}<");
        let opt_block = with_digit(&opt_field);
        let body = format!("{num_block}UKR{birth_block}{sex}{expiry_block}{opt_block}");
        let comp = check_digit(&format!(
            "{num_block}{birth_block}{expiry_block}{opt_block}"
        ))
        .unwrap();
        (upper, format!("{body}{comp}"))
    }

    #[test]
    fn recovers_ukrainian_biometric_passport_dropped_chevrons_and_unzr_ocr_errors() {
        let (upper, lower) = ua_biometric_passport(
            "MUSTERENKO<<OLENA",
            "FA123456",
            "900215",
            'F',
            "300615",
            "1990021501234",
        );

        let upper_dropped = format!("PUKR{}", &upper[5..]);
        let lower_dropped_8 = format!("{}{}", &lower[..8], &lower[9..]);
        let data = read(&format!("{upper_dropped}\n{lower_dropped_8}"), today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.issuing_country.as_deref(), Some("UA"));
        assert_eq!(data.nationality.as_deref(), Some("UA"));
        assert_eq!(data.surname.as_deref(), Some("Musterenko"));
        assert_eq!(data.given_names.as_deref(), Some("Olena"));
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));

        let lower_dropped_41 = format!("{}{}", &lower[..41], &lower[42..]);
        let data = read(&format!("{upper}\n{lower_dropped_41}"), today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));

        let lower_k = format!("{}K{}", &lower[..8], &lower[9..]);
        let data = read(&format!("{upper}\n{lower_k}"), today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));

        let lower_mangled = format!("FAI234S6C{}I99OO2I5O1234C{}", &lower[9..28], &lower[42..44]);
        let data = read(&format!("{upper}\n{lower_mangled}"), today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_number.as_deref(), Some("FA123456"));

        let de_num = "C01X00T4K";
        let de_num_block = with_digit(de_num);
        let de_birth = with_digit("900215");
        let de_exp = with_digit("300615");
        let de_opt = "<<<<<<<<<<<<<<0";
        let de_comp = check_digit(&format!("{de_num_block}{de_birth}{de_exp}{de_opt}")).unwrap();
        let de_upper = format!("{:<<44}", "P<D<<MUSTERENKO<<OLENA");
        let de_lower = format!("{de_num_block}UKR{de_birth}F{de_exp}{de_opt}{de_comp}");
        let data = read(&format!("{de_upper}\n{de_lower}"), today()).unwrap();
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.issuing_country.as_deref(), Some("DE"));
        assert_eq!(data.nationality.as_deref(), Some("UA"));
        assert_eq!(data.document_number.as_deref(), Some(de_num));
    }

    #[test]
    fn recovers_ukrainian_id_card_td1_with_unzr_and_digit_letter_confusions() {
        let number = "001234567";
        let num_cd = check_digit(number).unwrap();
        let unzr = "1990021501234";
        let first_good = format!("IDUKR{number}{num_cd}{unzr}<<");
        assert_eq!(first_good.len(), 30);
        let birth = with_digit("900215");
        let expiry = with_digit("300615");
        let second_body = format!("{birth}F{expiry}UKR<<<<<<<<<<<");
        assert_eq!(second_body.len(), 29);
        let comp = check_digit(&format!(
            "{}{}{}{}",
            &first_good[5..],
            birth,
            expiry,
            &second_body[18..]
        ))
        .unwrap();
        let second = format!("{second_body}{comp}");
        let third = format!("{:<<30}", "MUSTERENKO<<OLENA");

        let first_damaged = format!("1DUKROOI234S67{num_cd}I99OO2I5O1234KC");
        let zone = format!("{first_damaged}\n{second}\n{third}");
        let data = read(&zone, today()).unwrap();
        assert_eq!(data.format, MrzFormat::Td1);
        assert!(data.checks.all(), "{:?}", data.checks);
        assert_eq!(data.document_type, Some("id_card"));
        assert_eq!(data.issuing_country.as_deref(), Some("UA"));
        assert_eq!(data.nationality.as_deref(), Some("UA"));
        assert_eq!(data.document_number.as_deref(), Some("001234567"));
        assert_eq!(data.surname.as_deref(), Some("Musterenko"));
        assert_eq!(data.given_names.as_deref(), Some("Olena"));
    }
}
