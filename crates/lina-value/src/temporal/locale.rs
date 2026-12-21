//! Locale data for date, time and number patterns.
//!
//! The tables here hold the names and symbols for the languages Lina
//! supports, matching the JDK's CLDR locale data: English, German, French,
//! Spanish, Italian, Portuguese, Dutch, Japanese and Russian. A tag for
//! another language, or one that is not well-formed (`de_DE`), is an
//! error rather than some other language's data. Regions select number
//! symbols, the currency and the week rules.

/// Names a pattern can print, indexed from January and from Monday.
#[derive(Debug)]
pub struct Names {
    pub months: [&'static str; 12],
    pub months_short: [&'static str; 12],
    pub months_narrow: [&'static str; 12],
    pub standalone_months: [&'static str; 12],
    pub standalone_months_short: [&'static str; 12],
    pub days: [&'static str; 7],
    pub days_short: [&'static str; 7],
    pub days_narrow: [&'static str; 7],
    pub standalone_days_short: [&'static str; 7],
    pub am_pm: [&'static str; 2],
    /// Before and after Christ.
    pub eras_short: [&'static str; 2],
    pub eras_full: [&'static str; 2],
    pub eras_narrow: [&'static str; 2],
    pub quarters_short: [&'static str; 4],
    pub quarters_full: [&'static str; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    En,
    De,
    Fr,
    Es,
    It,
    Pt,
    Nl,
    Ja,
    Ru,
}

/// A resolved locale: its names, its language and its region.
#[derive(Clone, Copy, Debug)]
pub struct Locale {
    pub names: &'static Names,
    language: Language,
    region: Option<[u8; 2]>,
}

/// Number formatting symbols.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberSymbols {
    pub grouping: char,
    pub decimal: char,
    /// The decimal separator in currency patterns.
    pub monetary_decimal: char,
}

/// The languages with locale data, for error messages.
const SUPPORTED: &str =
    "`en`, `de`, `fr`, `es`, `it`, `pt`, `nl`, `ja` and `ru`, with an optional region (`de-CH`)";

impl Default for Locale {
    /// `en-US`, the locale of the reference recordings.
    fn default() -> Locale {
        Locale {
            names: &EN,
            language: Language::En,
            region: Some(*b"US"),
        }
    }
}

impl Locale {
    /// The locale for a BCP 47 tag such as `de`, `de-CH` or `pt-BR`; `None`
    /// is the default locale. A tag that is not well-formed (`de_DE`) or
    /// names a language without locale data (`pl`) is an error that says so.
    pub fn from_tag(tag: Option<&str>) -> Result<Locale, String> {
        let Some(tag) = tag else {
            return Ok(Locale::default());
        };
        let mut parts = tag.split('-');
        let language = parts.next().unwrap_or_default();
        let region_tag = parts.clone().next();
        let well_formed = (2..=3).contains(&language.len())
            && language.bytes().all(|byte| byte.is_ascii_alphabetic())
            && parts.all(|subtag| {
                (1..=8).contains(&subtag.len()) && subtag.bytes().all(|b| b.is_ascii_alphanumeric())
            });
        if !well_formed {
            return Err(match tag.replace('_', "-") {
                fixed if fixed != tag && Locale::from_tag(Some(&fixed)).is_ok() => {
                    format!("`{tag}` is not a language tag: write `{fixed}`")
                }
                _ => format!("`{tag}` is not a language tag such as `de` or `de-CH`"),
            });
        }
        let mut code = [0; 3];
        let language_bytes = &mut code[..language.len()];
        language_bytes.copy_from_slice(language.as_bytes());
        language_bytes.make_ascii_lowercase();
        let language = match &*language_bytes {
            b"en" => Language::En,
            b"de" => Language::De,
            b"fr" => Language::Fr,
            b"es" => Language::Es,
            b"it" => Language::It,
            b"pt" => Language::Pt,
            b"nl" => Language::Nl,
            b"ja" => Language::Ja,
            b"ru" => Language::Ru,
            _ => {
                return Err(format!(
                    "Lina has no locale data for `{tag}`: the languages are {SUPPORTED}"
                ));
            }
        };
        let names = match language {
            Language::En => &EN,
            Language::De => &DE,
            Language::Fr => &FR,
            Language::Es => &ES,
            Language::It => &IT,
            Language::Pt => &PT,
            Language::Nl => &NL,
            Language::Ja => &JA,
            Language::Ru => &RU,
        };
        // The region is a second subtag of two letters (`de-CH`).
        let region = region_tag.and_then(|subtag| {
            let bytes = subtag.as_bytes();
            (bytes.len() == 2 && bytes.iter().all(u8::is_ascii_alphabetic))
                .then(|| [bytes[0].to_ascii_uppercase(), bytes[1].to_ascii_uppercase()])
        });
        Ok(Locale {
            names,
            language,
            region,
        })
    }

    fn region_is(&self, regions: &[&[u8; 2]]) -> bool {
        self.region
            .is_some_and(|region| regions.iter().any(|candidate| **candidate == region))
    }

    pub fn number_symbols(&self) -> NumberSymbols {
        const NBSP: char = '\u{a0}';
        const NNBSP: char = '\u{202f}';
        let (grouping, decimal) = match self.language {
            Language::De if self.region_is(&[b"CH", b"LI"]) => ('\u{2019}', '.'),
            Language::De if self.region_is(&[b"AT"]) => (NBSP, ','),
            Language::Es if self.region_is(&[b"MX", b"US"]) => (',', '.'),
            Language::Pt if self.region_is(&[b"PT"]) => (NBSP, ','),
            Language::De | Language::Es | Language::It | Language::Pt | Language::Nl => ('.', ','),
            Language::Fr => (NNBSP, ','),
            Language::Ru => (NBSP, ','),
            _ => (',', '.'),
        };
        let monetary_decimal = if self.language == Language::Fr && self.region_is(&[b"CH"]) {
            '.'
        } else {
            decimal
        };
        NumberSymbols {
            grouping,
            decimal,
            monetary_decimal,
        }
    }

    /// The currency symbol and ISO code of the region, or `¤` and `XXX`.
    pub fn currency(&self) -> (&'static str, &'static str) {
        let Some(region) = self.region else {
            return ("\u{a4}", "XXX");
        };
        match &region {
            b"US" => ("$", "USD"),
            b"CA" => ("$", "CAD"),
            b"AU" => ("$", "AUD"),
            b"MX" => ("$", "MXN"),
            b"GB" => ("\u{a3}", "GBP"),
            b"CH" | b"LI" => ("CHF", "CHF"),
            b"BR" => ("R$", "BRL"),
            b"JP" => ("\u{ffe5}", "JPY"),
            b"CN" => ("\u{a5}", "CNY"),
            b"IN" => ("\u{20b9}", "INR"),
            b"RU" => ("\u{20bd}", "RUB"),
            b"DE" | b"AT" | b"FR" | b"ES" | b"IT" | b"NL" | b"BE" | b"PT" | b"IE" | b"FI"
            | b"LU" | b"GR" | b"SK" | b"SI" | b"EE" | b"LV" | b"LT" | b"MT" | b"CY" | b"HR" => {
                ("\u{20ac}", "EUR")
            }
            _ => ("\u{a4}", "XXX"),
        }
    }

    /// True when weeks start on Sunday (no region, the Americas, Japan).
    pub fn week_starts_sunday(&self) -> bool {
        match self.region {
            None => true,
            Some(_) => self.region_is(&[b"US", b"CA", b"MX", b"BR", b"JP", b"IN", b"PT"]),
        }
    }

    /// The minimal number of days of the first week of a year.
    pub fn minimal_days_in_first_week(&self) -> u8 {
        match self.region {
            None => 1,
            Some(_) if self.region_is(&[b"PT"]) => 4,
            Some(_) if self.week_starts_sunday() || self.region_is(&[b"AU", b"CN"]) => 1,
            Some(_) => 4,
        }
    }

    /// The prefix of localized offsets (`GMT+2`); French uses `UTC`.
    pub fn gmt_prefix(&self) -> &'static str {
        if self.language == Language::Fr {
            "UTC"
        } else {
            "GMT"
        }
    }

    /// The name of a zone at a moment: short (`CEST`) or full (`Central
    /// European Summer Time`). `None` for zones without data.
    pub fn zone_name(&self, zone: &str, daylight: bool, full: bool) -> Option<&'static str> {
        let metazone = match zone {
            "Europe/Berlin" | "Europe/Paris" | "Europe/Vienna" | "Europe/Madrid"
            | "Europe/Rome" | "Europe/Amsterdam" | "Europe/Brussels" | "Europe/Zurich"
            | "Europe/Oslo" | "Europe/Stockholm" | "Europe/Copenhagen" | "Europe/Warsaw"
            | "Europe/Prague" | "Europe/Budapest" | "Europe/Luxembourg" | "Europe/Belgrade"
            | "CET" => 0,
            "America/New_York" | "America/Detroit" | "America/Toronto" | "EST5EDT" => 1,
            "Asia/Tokyo" => 2,
            "UTC" | "Etc/UTC" => 3,
            _ => return None,
        };
        let index = metazone * 2 + usize::from(daylight);
        let names: &[&'static str; 8] = match (self.language, full) {
            (Language::De, false) => &["MEZ", "MESZ", "EST", "EST", "JST", "JST", "UTC", "UTC"],
            (Language::Fr | Language::Es, false) => {
                &["CET", "CEST", "EST", "EST", "JST", "JST", "UTC", "UTC"]
            }
            (_, false) => &["CET", "CEST", "EST", "EDT", "JST", "JST", "UTC", "UTC"],
            (Language::De, true) => &[
                "Mitteleurop\u{e4}ische Normalzeit",
                "Mitteleurop\u{e4}ische Sommerzeit",
                "Nordamerikanische Ostk\u{fc}sten-Normalzeit",
                "Nordamerikanische Ostk\u{fc}sten-Sommerzeit",
                "Japanische Normalzeit",
                "Japanische Normalzeit",
                "Koordinierte Weltzeit",
                "Koordinierte Weltzeit",
            ],
            (Language::Fr, true) => &[
                "heure normale d\u{2019}Europe centrale",
                "heure d\u{2019}\u{e9}t\u{e9} d\u{2019}Europe centrale",
                "heure normale de l\u{2019}Est nord-am\u{e9}ricain",
                "heure d\u{2019}\u{e9}t\u{e9} de l\u{2019}Est nord-am\u{e9}ricain",
                "heure normale du Japon",
                "heure normale du Japon",
                "temps universel coordonn\u{e9}",
                "temps universel coordonn\u{e9}",
            ],
            (Language::Es, true) => &[
                "hora est\u{e1}ndar de Europa central",
                "hora de verano de Europa central",
                "hora est\u{e1}ndar oriental",
                "hora de verano oriental",
                "hora est\u{e1}ndar de Jap\u{f3}n",
                "hora est\u{e1}ndar de Jap\u{f3}n",
                "tiempo universal coordinado",
                "tiempo universal coordinado",
            ],
            (_, true) => &[
                "Central European Standard Time",
                "Central European Summer Time",
                "Eastern Standard Time",
                "Eastern Daylight Time",
                "Japan Standard Time",
                "Japan Standard Time",
                "Coordinated Universal Time",
                "Coordinated Universal Time",
            ],
        };
        names.get(index).copied()
    }

    /// The generic (non-daylight) name of a zone: `CET` or `Central European Time`.
    pub fn generic_zone_name(&self, zone: &str, full: bool) -> Option<&'static str> {
        let central = matches!(
            zone,
            "Europe/Berlin" | "Europe/Paris" | "Europe/Vienna" | "Europe/Madrid" | "Europe/Rome"
        );
        let eastern = matches!(zone, "America/New_York" | "America/Toronto");
        match (self.language, full) {
            (Language::De, false) if central => Some("MEZ"),
            (Language::De, true) if central => Some("Mitteleurop\u{e4}ische Zeit"),
            (Language::Fr, true) if central => Some("heure d\u{2019}Europe centrale"),
            (Language::Es, true) if central => Some("hora de Europa central"),
            (_, false) if central => Some("CET"),
            (_, true) if central => Some("Central European Time"),
            (Language::En, false) if eastern => Some("ET"),
            (_, false) if eastern => Some("EST"),
            (_, true) if eastern => Some("Eastern Time"),
            _ => None,
        }
    }
}

static EN: Names = Names {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    months_narrow: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    standalone_months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    days: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    days_short: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    days_narrow: ["M", "T", "W", "T", "F", "S", "S"],
    standalone_days_short: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    am_pm: ["AM", "PM"],
    eras_short: ["BC", "AD"],
    eras_full: ["Before Christ", "Anno Domini"],
    eras_narrow: ["B", "A"],
    quarters_short: ["Q1", "Q2", "Q3", "Q4"],
    quarters_full: ["1st quarter", "2nd quarter", "3rd quarter", "4th quarter"],
};

static DE: Names = Names {
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    months_short: [
        "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
        "Dez.",
    ],
    months_narrow: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    standalone_months_short: [
        "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ],
    days: [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ],
    days_short: ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."],
    days_narrow: ["M", "D", "M", "D", "F", "S", "S"],
    standalone_days_short: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    am_pm: ["AM", "PM"],
    eras_short: ["v. Chr.", "n. Chr."],
    eras_full: ["v. Chr.", "n. Chr."],
    eras_narrow: ["v. Chr.", "n. Chr."],
    quarters_short: ["Q1", "Q2", "Q3", "Q4"],
    quarters_full: ["1. Quartal", "2. Quartal", "3. Quartal", "4. Quartal"],
};

static FR: Names = Names {
    months: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    months_short: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    months_narrow: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ],
    standalone_months_short: [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ],
    days: [
        "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
    ],
    days_short: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
    days_narrow: ["L", "M", "M", "J", "V", "S", "D"],
    standalone_days_short: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
    am_pm: ["AM", "PM"],
    eras_short: ["av. J.-C.", "ap. J.-C."],
    eras_full: ["avant Jésus-Christ", "après Jésus-Christ"],
    eras_narrow: ["av. J.-C.", "ap. J.-C."],
    quarters_short: ["T1", "T2", "T3", "T4"],
    quarters_full: [
        "1er trimestre",
        "2e trimestre",
        "3e trimestre",
        "4e trimestre",
    ],
};

static ES: Names = Names {
    months: [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
    months_short: [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ],
    months_narrow: ["E", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ],
    standalone_months_short: [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ],
    days: [
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
        "domingo",
    ],
    days_short: ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
    days_narrow: ["L", "M", "X", "J", "V", "S", "D"],
    standalone_days_short: ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
    am_pm: ["a.\u{a0}m.", "p.\u{a0}m."],
    eras_short: ["a. C.", "d. C."],
    eras_full: ["antes de Cristo", "después de Cristo"],
    eras_narrow: ["a. C.", "d. C."],
    quarters_short: ["T1", "T2", "T3", "T4"],
    quarters_full: [
        "1.er trimestre",
        "2.º trimestre",
        "3.er trimestre",
        "4.º trimestre",
    ],
};

static IT: Names = Names {
    months: [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
    months_short: [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ],
    months_narrow: ["G", "F", "M", "A", "M", "G", "L", "A", "S", "O", "N", "D"],
    standalone_months: [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ],
    standalone_months_short: [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ],
    days: [
        "lunedì",
        "martedì",
        "mercoledì",
        "giovedì",
        "venerdì",
        "sabato",
        "domenica",
    ],
    days_short: ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
    days_narrow: ["L", "M", "M", "G", "V", "S", "D"],
    standalone_days_short: ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
    am_pm: ["AM", "PM"],
    eras_short: ["a.C.", "d.C."],
    eras_full: ["avanti Cristo", "dopo Cristo"],
    eras_narrow: ["aC", "dC"],
    quarters_short: ["T1", "T2", "T3", "T4"],
    quarters_full: [
        "1º trimestre",
        "2º trimestre",
        "3º trimestre",
        "4º trimestre",
    ],
};

static PT: Names = Names {
    months: [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ],
    months_short: [
        "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
        "dez.",
    ],
    months_narrow: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ],
    standalone_months_short: [
        "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
        "dez.",
    ],
    days: [
        "segunda-feira",
        "terça-feira",
        "quarta-feira",
        "quinta-feira",
        "sexta-feira",
        "sábado",
        "domingo",
    ],
    days_short: ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
    days_narrow: ["S", "T", "Q", "Q", "S", "S", "D"],
    standalone_days_short: ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
    am_pm: ["AM", "PM"],
    eras_short: ["a.C.", "d.C."],
    eras_full: ["antes de Cristo", "depois de Cristo"],
    eras_narrow: ["a.C.", "d.C."],
    quarters_short: ["T1", "T2", "T3", "T4"],
    quarters_full: [
        "1º trimestre",
        "2º trimestre",
        "3º trimestre",
        "4º trimestre",
    ],
};

static NL: Names = Names {
    months: [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    months_short: [
        "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    months_narrow: ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    standalone_months: [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    standalone_months_short: [
        "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    days: [
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
        "zondag",
    ],
    days_short: ["ma", "di", "wo", "do", "vr", "za", "zo"],
    days_narrow: ["M", "D", "W", "D", "V", "Z", "Z"],
    standalone_days_short: ["ma", "di", "wo", "do", "vr", "za", "zo"],
    am_pm: ["a.m.", "p.m."],
    eras_short: ["v.Chr.", "n.Chr."],
    eras_full: ["voor Christus", "na Christus"],
    eras_narrow: ["v.C.", "n.C."],
    quarters_short: ["K1", "K2", "K3", "K4"],
    quarters_full: ["1e kwartaal", "2e kwartaal", "3e kwartaal", "4e kwartaal"],
};

static JA: Names = Names {
    months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    months_narrow: [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ],
    standalone_months: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    standalone_months_short: [
        "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
    ],
    days: [
        "月曜日",
        "火曜日",
        "水曜日",
        "木曜日",
        "金曜日",
        "土曜日",
        "日曜日",
    ],
    days_short: ["月", "火", "水", "木", "金", "土", "日"],
    days_narrow: ["月", "火", "水", "木", "金", "土", "日"],
    standalone_days_short: ["月", "火", "水", "木", "金", "土", "日"],
    am_pm: ["午前", "午後"],
    eras_short: ["紀元前", "西暦"],
    eras_full: ["紀元前", "西暦"],
    eras_narrow: ["BC", "AD"],
    quarters_short: ["Q1", "Q2", "Q3", "Q4"],
    quarters_full: ["第1四半期", "第2四半期", "第3四半期", "第4四半期"],
};

static RU: Names = Names {
    months: [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ],
    months_short: [
        "янв.",
        "февр.",
        "мар.",
        "апр.",
        "мая",
        "июн.",
        "июл.",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ],
    months_narrow: ["Я", "Ф", "М", "А", "М", "И", "И", "А", "С", "О", "Н", "Д"],
    standalone_months: [
        "январь",
        "февраль",
        "март",
        "апрель",
        "май",
        "июнь",
        "июль",
        "август",
        "сентябрь",
        "октябрь",
        "ноябрь",
        "декабрь",
    ],
    standalone_months_short: [
        "янв.",
        "февр.",
        "март",
        "апр.",
        "май",
        "июнь",
        "июль",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ],
    days: [
        "понедельник",
        "вторник",
        "среда",
        "четверг",
        "пятница",
        "суббота",
        "воскресенье",
    ],
    days_short: ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
    days_narrow: ["П", "В", "С", "Ч", "П", "С", "В"],
    standalone_days_short: ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
    am_pm: ["AM", "PM"],
    eras_short: ["до н. э.", "н. э."],
    eras_full: ["до Рождества Христова", "от Рождества Христова"],
    eras_narrow: ["до н.э.", "н.э."],
    quarters_short: ["1-й кв.", "2-й кв.", "3-й кв.", "4-й кв."],
    quarters_full: ["1-й квартал", "2-й квартал", "3-й квартал", "4-й квартал"],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_tags() {
        let tag = |tag: &str| Locale::from_tag(Some(tag)).unwrap();
        assert_eq!(tag("de").names.months[2], "M\u{e4}rz");
        assert_eq!(Locale::from_tag(None).unwrap().names.months[2], "March");
        assert_eq!(tag("de-CH").number_symbols().grouping, '\u{2019}');
        assert_eq!(tag("en-US").currency().0, "$");
        assert!(!tag("de-DE").week_starts_sunday());
        assert_eq!(tag("de-DE").minimal_days_in_first_week(), 4);
        assert!(tag("de").week_starts_sunday());
    }

    #[test]
    fn refuses_tags_without_data() {
        let error = |tag: &str| Locale::from_tag(Some(tag)).unwrap_err();
        assert_eq!(
            error("de_DE"),
            "`de_DE` is not a language tag: write `de-DE`"
        );
        assert_eq!(
            error("german"),
            "`german` is not a language tag such as `de` or `de-CH`"
        );
        assert!(error("pl").starts_with("Lina has no locale data for `pl`"));
        assert!(error("xx").starts_with("Lina has no locale data for `xx`"));
        assert!(Locale::from_tag(Some("")).is_err());
    }
}
