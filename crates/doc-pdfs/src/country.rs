pub fn german_iso_country_name(code: &str) -> Option<&'static str> {
    match code {
        "AD" => Some("Andorra"),
        "AE" => Some("Vereinigte Arabische Emirate"),
        "AF" => Some("Afghanistan"),
        "AG" => Some("Antigua und Barbuda"),
        "AI" => Some("Anguilla"),
        "AL" => Some("Albanien"),
        "AM" => Some("Armenien"),
        "AO" => Some("Angola"),
        "AQ" => Some("Antarktis"),
        "AR" => Some("Argentinien"),
        "AS" => Some("Amerikanisch-Samoa"),
        "AT" => Some("Österreich"),
        "AU" => Some("Australien"),
        "AW" => Some("Aruba"),
        "AX" => Some("Ålandinseln"),
        "AZ" => Some("Aserbaidschan"),
        "BA" => Some("Bosnien und Herzegowina"),
        "BB" => Some("Barbados"),
        "BD" => Some("Bangladesch"),
        "BE" => Some("Belgien"),
        "BF" => Some("Burkina Faso"),
        "BG" => Some("Bulgarien"),
        "BH" => Some("Bahrain"),
        "BI" => Some("Burundi"),
        "BJ" => Some("Benin"),
        "BL" => Some("St. Barthélemy"),
        "BM" => Some("Bermuda"),
        "BN" => Some("Brunei Darussalam"),
        "BO" => Some("Bolivien"),
        "BQ" => Some("Karibische Niederlande"),
        "BR" => Some("Brasilien"),
        "BS" => Some("Bahamas"),
        "BT" => Some("Bhutan"),
        "BV" => Some("Bouvetinsel"),
        "BW" => Some("Botsuana"),
        "BY" => Some("Belarus"),
        "BZ" => Some("Belize"),
        "CA" => Some("Kanada"),
        "CC" => Some("Kokosinseln"),
        "CD" => Some("Kongo-Kinshasa"),
        "CF" => Some("Zentralafrikanische Republik"),
        "CG" => Some("Kongo-Brazzaville"),
        "CH" => Some("Schweiz"),
        "CI" => Some("Côte d’Ivoire"),
        "CK" => Some("Cookinseln"),
        "CL" => Some("Chile"),
        "CM" => Some("Kamerun"),
        "CN" => Some("China"),
        "CO" => Some("Kolumbien"),
        "CR" => Some("Costa Rica"),
        "CU" => Some("Kuba"),
        "CV" => Some("Cabo Verde"),
        "CW" => Some("Curaçao"),
        "CX" => Some("Weihnachtsinsel"),
        "CY" => Some("Zypern"),
        "CZ" => Some("Tschechien"),
        "DE" => Some("Deutschland"),
        "DJ" => Some("Dschibuti"),
        "DK" => Some("Dänemark"),
        "DM" => Some("Dominica"),
        "DO" => Some("Dominikanische Republik"),
        "DZ" => Some("Algerien"),
        "EC" => Some("Ecuador"),
        "EE" => Some("Estland"),
        "EG" => Some("Ägypten"),
        "EH" => Some("Westsahara"),
        "ER" => Some("Eritrea"),
        "ES" => Some("Spanien"),
        "ET" => Some("Äthiopien"),
        "FI" => Some("Finnland"),
        "FJ" => Some("Fidschi"),
        "FK" => Some("Falklandinseln"),
        "FM" => Some("Mikronesien"),
        "FO" => Some("Färöer"),
        "FR" => Some("Frankreich"),
        "GA" => Some("Gabun"),
        "GB" => Some("Vereinigtes Königreich"),
        "GD" => Some("Grenada"),
        "GE" => Some("Georgien"),
        "GF" => Some("Französisch-Guayana"),
        "GG" => Some("Guernsey"),
        "GH" => Some("Ghana"),
        "GI" => Some("Gibraltar"),
        "GL" => Some("Grönland"),
        "GM" => Some("Gambia"),
        "GN" => Some("Guinea"),
        "GP" => Some("Guadeloupe"),
        "GQ" => Some("Äquatorialguinea"),
        "GR" => Some("Griechenland"),
        "GS" => Some("Südgeorgien und die Südlichen Sandwichinseln"),
        "GT" => Some("Guatemala"),
        "GU" => Some("Guam"),
        "GW" => Some("Guinea-Bissau"),
        "GY" => Some("Guyana"),
        "HK" => Some("Sonderverwaltungsregion Hongkong"),
        "HM" => Some("Heard und McDonaldinseln"),
        "HN" => Some("Honduras"),
        "HR" => Some("Kroatien"),
        "HT" => Some("Haiti"),
        "HU" => Some("Ungarn"),
        "ID" => Some("Indonesien"),
        "IE" => Some("Irland"),
        "IL" => Some("Israel"),
        "IM" => Some("Isle of Man"),
        "IN" => Some("Indien"),
        "IO" => Some("Britisches Territorium im Indischen Ozean"),
        "IQ" => Some("Irak"),
        "IR" => Some("Iran"),
        "IS" => Some("Island"),
        "IT" => Some("Italien"),
        "JE" => Some("Jersey"),
        "JM" => Some("Jamaika"),
        "JO" => Some("Jordanien"),
        "JP" => Some("Japan"),
        "KE" => Some("Kenia"),
        "KG" => Some("Kirgisistan"),
        "KH" => Some("Kambodscha"),
        "KI" => Some("Kiribati"),
        "KM" => Some("Komoren"),
        "KN" => Some("St. Kitts und Nevis"),
        "KP" => Some("Nordkorea"),
        "KR" => Some("Südkorea"),
        "KW" => Some("Kuwait"),
        "KY" => Some("Kaimaninseln"),
        "KZ" => Some("Kasachstan"),
        "LA" => Some("Laos"),
        "LB" => Some("Libanon"),
        "LC" => Some("St. Lucia"),
        "LI" => Some("Liechtenstein"),
        "LK" => Some("Sri Lanka"),
        "LR" => Some("Liberia"),
        "LS" => Some("Lesotho"),
        "LT" => Some("Litauen"),
        "LU" => Some("Luxemburg"),
        "LV" => Some("Lettland"),
        "LY" => Some("Libyen"),
        "MA" => Some("Marokko"),
        "MC" => Some("Monaco"),
        "MD" => Some("Republik Moldau"),
        "ME" => Some("Montenegro"),
        "MF" => Some("St. Martin"),
        "MG" => Some("Madagaskar"),
        "MH" => Some("Marshallinseln"),
        "MK" => Some("Nordmazedonien"),
        "ML" => Some("Mali"),
        "MM" => Some("Myanmar"),
        "MN" => Some("Mongolei"),
        "MO" => Some("Sonderverwaltungsregion Macau"),
        "MP" => Some("Nördliche Marianen"),
        "MQ" => Some("Martinique"),
        "MR" => Some("Mauretanien"),
        "MS" => Some("Montserrat"),
        "MT" => Some("Malta"),
        "MU" => Some("Mauritius"),
        "MV" => Some("Malediven"),
        "MW" => Some("Malawi"),
        "MX" => Some("Mexiko"),
        "MY" => Some("Malaysia"),
        "MZ" => Some("Mosambik"),
        "NA" => Some("Namibia"),
        "NC" => Some("Neukaledonien"),
        "NE" => Some("Niger"),
        "NF" => Some("Norfolkinsel"),
        "NG" => Some("Nigeria"),
        "NI" => Some("Nicaragua"),
        "NL" => Some("Niederlande"),
        "NO" => Some("Norwegen"),
        "NP" => Some("Nepal"),
        "NR" => Some("Nauru"),
        "NU" => Some("Niue"),
        "NZ" => Some("Neuseeland"),
        "OM" => Some("Oman"),
        "PA" => Some("Panama"),
        "PE" => Some("Peru"),
        "PF" => Some("Französisch-Polynesien"),
        "PG" => Some("Papua-Neuguinea"),
        "PH" => Some("Philippinen"),
        "PK" => Some("Pakistan"),
        "PL" => Some("Polen"),
        "PM" => Some("St. Pierre und Miquelon"),
        "PN" => Some("Pitcairninseln"),
        "PR" => Some("Puerto Rico"),
        "PS" => Some("Palästinensische Autonomiegebiete"),
        "PT" => Some("Portugal"),
        "PW" => Some("Palau"),
        "PY" => Some("Paraguay"),
        "QA" => Some("Katar"),
        "RE" => Some("Réunion"),
        "RO" => Some("Rumänien"),
        "RS" => Some("Serbien"),
        "RU" => Some("Russland"),
        "RW" => Some("Ruanda"),
        "SA" => Some("Saudi-Arabien"),
        "SB" => Some("Salomonen"),
        "SC" => Some("Seychellen"),
        "SD" => Some("Sudan"),
        "SE" => Some("Schweden"),
        "SG" => Some("Singapur"),
        "SH" => Some("St. Helena"),
        "SI" => Some("Slowenien"),
        "SJ" => Some("Spitzbergen und Jan Mayen"),
        "SK" => Some("Slowakei"),
        "SL" => Some("Sierra Leone"),
        "SM" => Some("San Marino"),
        "SN" => Some("Senegal"),
        "SO" => Some("Somalia"),
        "SR" => Some("Suriname"),
        "SS" => Some("Südsudan"),
        "ST" => Some("São Tomé und Príncipe"),
        "SV" => Some("El Salvador"),
        "SX" => Some("Sint Maarten"),
        "SY" => Some("Syrien"),
        "SZ" => Some("Eswatini"),
        "TC" => Some("Turks- und Caicosinseln"),
        "TD" => Some("Tschad"),
        "TF" => Some("Französische Süd- und Antarktisgebiete"),
        "TG" => Some("Togo"),
        "TH" => Some("Thailand"),
        "TJ" => Some("Tadschikistan"),
        "TK" => Some("Tokelau"),
        "TL" => Some("Timor-Leste"),
        "TM" => Some("Turkmenistan"),
        "TN" => Some("Tunesien"),
        "TO" => Some("Tonga"),
        "TR" => Some("Türkei"),
        "TT" => Some("Trinidad und Tobago"),
        "TV" => Some("Tuvalu"),
        "TW" => Some("Taiwan"),
        "TZ" => Some("Tansania"),
        "UA" => Some("Ukraine"),
        "UG" => Some("Uganda"),
        "UM" => Some("Amerikanische Überseeinseln"),
        "US" => Some("Vereinigte Staaten"),
        "UY" => Some("Uruguay"),
        "UZ" => Some("Usbekistan"),
        "VA" => Some("Vatikanstadt"),
        "VC" => Some("St. Vincent und die Grenadinen"),
        "VE" => Some("Venezuela"),
        "VG" => Some("Britische Jungferninseln"),
        "VI" => Some("Amerikanische Jungferninseln"),
        "VN" => Some("Vietnam"),
        "VU" => Some("Vanuatu"),
        "WF" => Some("Wallis und Futuna"),
        "WS" => Some("Samoa"),
        "YE" => Some("Jemen"),
        "YT" => Some("Mayotte"),
        "ZA" => Some("Südafrika"),
        "ZM" => Some("Sambia"),
        "ZW" => Some("Simbabwe"),
        _ => None,
    }
}

pub fn is_iso_country_code(code: &str) -> bool {
    german_iso_country_name(code).is_some()
}

pub fn german_document_country(value: &str) -> String {
    let value = value.trim();
    let normalized = value.to_ascii_uppercase();
    if let Some(german) = german_iso_country_name(&normalized) {
        return german.to_string();
    }
    let german = match normalized.as_str() {
        "DE" | "DEU" | "GERMANY" | "DEUTSCHLAND" => "Deutschland",
        "UA" | "UKR" | "UKRAINE" => "Ukraine",
        "AT" | "AUT" | "AUSTRIA" => "Österreich",
        "CH" | "CHE" | "SWITZERLAND" => "Schweiz",
        "PL" | "POL" | "POLAND" => "Polen",
        "CZ" | "CZE" | "CZECH REPUBLIC" | "CZECHIA" => "Tschechien",
        "DK" | "DNK" | "DENMARK" => "Dänemark",
        "LV" | "LVA" | "LATVIA" => "Lettland",
        "GR" | "GRC" | "GREECE" => "Griechenland",
        "TR" | "TUR" | "TURKEY" => "Türkei",
        "AE" | "ARE" | "UAE" | "UNITED ARAB EMIRATES" => "Vereinigte Arabische Emirate",
        "SA" | "SAU" | "SAUDI ARABIA" => "Saudi-Arabien",
        "EG" | "EGY" | "EGYPT" => "Ägypten",
        "NG" | "NGA" | "NIGERIA" => "Nigeria",
        "GH" | "GHA" | "GHANA" => "Ghana",
        "BR" | "BRA" | "BRAZIL" => "Brasilien",
        "CN" | "CHN" | "CHINA" => "China",
        "RU" | "RUS" | "RUSSIA" => "Russland",
        "PK" | "PAK" | "PAKISTAN" => "Pakistan",
        "GB" | "GBR" | "UK" | "UNITED KINGDOM" => "Vereinigtes Königreich",
        "US" | "USA" | "UNITED STATES" | "UNITED STATES OF AMERICA" => "Vereinigte Staaten",
        _ => value,
    };
    german.to_string()
}

pub fn german_country_names(value: Option<&str>) -> Option<String> {
    let names = value
        .unwrap_or_default()
        .split([',', ';', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(german_document_country)
        .collect::<Vec<_>>();
    (!names.is_empty()).then(|| names.join(", "))
}

pub fn resolve_country_abbreviation(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = trimmed.to_lowercase();
    if let Some(code) = match normalized.as_str() {
        "de" | "deu" | "germany" | "deutschland" => Some("DE"),
        "at" | "aut" | "austria" | "oesterreich" | "osterreich" | "österreich" => Some("AT"),
        "ch" | "che" | "switzerland" | "schweiz" | "suisse" => Some("CH"),
        "ua" | "ukr" | "ukraine" | "ukraina" => Some("UA"),
        "pl" | "pol" | "poland" | "polska" => Some("PL"),
        "tr" | "tur" | "turkey" | "turkiye" | "tuerkei" | "türkei" => Some("TR"),
        "fr" | "fra" | "france" => Some("FR"),
        "it" | "ita" | "italy" | "italia" => Some("IT"),
        "es" | "esp" | "spain" | "espana" | "españa" => Some("ES"),
        "nl" | "nld" | "netherlands" | "niederlande" => Some("NL"),
        "be" | "bel" | "belgium" | "belgien" => Some("BE"),
        "cz" | "cze" | "czechia" | "czech republic" | "tschechien" => Some("CZ"),
        "gb" | "gbr" | "uk" | "united kingdom" | "great britain" => Some("GB"),
        "us" | "usa" | "united states" | "united states of america" => Some("US"),
        _ => None,
    } {
        return Some(code.to_string());
    }

    let words = trimmed
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    if words.len() > 1 {
        let initials = words
            .iter()
            .filter_map(|word| word.chars().next())
            .take(3)
            .collect::<String>()
            .to_uppercase();
        if !initials.is_empty() {
            return Some(initials);
        }
    }

    let compact = trimmed
        .chars()
        .filter(|ch| ch.is_alphabetic())
        .take(3)
        .collect::<String>()
        .to_uppercase();
    if compact.is_empty() {
        None
    } else {
        Some(compact)
    }
}

pub fn country_code(country: Option<&str>, residence_country: Option<&str>) -> Option<String> {
    country
        .and_then(resolve_country_abbreviation)
        .or_else(|| residence_country.and_then(resolve_country_abbreviation))
}
