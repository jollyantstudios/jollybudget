use std::cell::Cell;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Spanish,
    French,
    German,
    Portuguese,
    EuropeanPortuguese,
    Italian,
    Catalan,
    Galician,
    Romanian,
    Dutch,
    Afrikaans,
    Danish,
    Norwegian,
    Swedish,
    Finnish,
    Estonian,
    Latvian,
    Lithuanian,
    Polish,
    Czech,
    Slovak,
    Slovenian,
    Croatian,
    Serbian,
    Hungarian,
    Bulgarian,
    Russian,
    Ukrainian,
    Greek,
    Turkish,
    Indonesian,
    Malay,
    Filipino,
    Vietnamese,
    Thai,
    Hindi,
    Bengali,
    Punjabi,
    Arabic,
    Persian,
    Urdu,
    Hebrew,
    Japanese,
    Korean,
    Mandarin,
    TraditionalChinese,
}

/// Every language, in the order the pickers list them, with its code and catalog.
macro_rules! languages {
    ($($name:ident $code:literal $catalog:expr;)*) => {
        impl Language {
            pub const AVAILABLE: &'static [Self] = &[$(Self::$name),*];

            pub fn code(self) -> &'static str {
                match self { $(Self::$name => $code),* }
            }

            pub fn from_code(code: &str) -> Self {
                match code {
                    $($code => Self::$name,)*
                    "no" => Self::Norwegian,
                    "iw" => Self::Hebrew,
                    "tl" => Self::Filipino,
                    _ => Self::English,
                }
            }
        }

        pub fn catalog(language: Language) -> &'static str {
            match language { $(Language::$name => $catalog),* }
        }
    };
}

languages! {
    English "en" "";
    Spanish "es" include_str!("es.tsv");
    French "fr" include_str!("fr.tsv");
    German "de" include_str!("de.tsv");
    Portuguese "pt" include_str!("pt.tsv");
    EuropeanPortuguese "pt-PT" include_str!("pt-PT.tsv");
    Italian "it" include_str!("it.tsv");
    Catalan "ca" include_str!("ca.tsv");
    Galician "gl" include_str!("gl.tsv");
    Romanian "ro" include_str!("ro.tsv");
    Dutch "nl" include_str!("nl.tsv");
    Afrikaans "af" include_str!("af.tsv");
    Danish "da" include_str!("da.tsv");
    Norwegian "nb" include_str!("nb.tsv");
    Swedish "sv" include_str!("sv.tsv");
    Finnish "fi" include_str!("fi.tsv");
    Estonian "et" include_str!("et.tsv");
    Latvian "lv" include_str!("lv.tsv");
    Lithuanian "lt" include_str!("lt.tsv");
    Polish "pl" include_str!("pl.tsv");
    Czech "cs" include_str!("cs.tsv");
    Slovak "sk" include_str!("sk.tsv");
    Slovenian "sl" include_str!("sl.tsv");
    Croatian "hr" include_str!("hr.tsv");
    Serbian "sr" include_str!("sr.tsv");
    Hungarian "hu" include_str!("hu.tsv");
    Bulgarian "bg" include_str!("bg.tsv");
    Russian "ru" include_str!("ru.tsv");
    Ukrainian "uk" include_str!("uk.tsv");
    Greek "el" include_str!("el.tsv");
    Turkish "tr" include_str!("tr.tsv");
    Indonesian "id" include_str!("id.tsv");
    Malay "ms" include_str!("ms.tsv");
    Filipino "fil" include_str!("fil.tsv");
    Vietnamese "vi" include_str!("vi.tsv");
    Thai "th" include_str!("th.tsv");
    Hindi "hi" include_str!("hi.tsv");
    Bengali "bn" include_str!("bn.tsv");
    Punjabi "pa" include_str!("pa.tsv");
    Arabic "ar" include_str!("ar.tsv");
    Persian "fa" include_str!("fa.tsv");
    Urdu "ur" include_str!("ur.tsv");
    Hebrew "he" include_str!("he.tsv");
    Japanese "ja" include_str!("ja.tsv");
    Korean "ko" include_str!("ko.tsv");
    Mandarin "zh" include_str!("zh.tsv");
    TraditionalChinese "zh-Hant" include_str!("zh-Hant.tsv");
}

thread_local! {
    static LANGUAGE: Cell<Language> = const { Cell::new(Language::English) };
}

pub fn system_language() -> Language {
    sys_locale::get_locales()
        .find_map(|locale| language_for(&locale))
        .unwrap_or(Language::English)
}

/// The language for an operating system's locale name, such as "pt_PT.UTF-8" or "zh-Hant-TW".
fn language_for(locale: &str) -> Option<Language> {
    let tag = locale.split(['.', '@']).next()?.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_']);
    let language = match parts.next()? {
        "iw" => "he",
        "no" => "nb",
        "tl" => "fil",
        other => other,
    };
    let subtag = parts.next();
    let code = match (language, subtag) {
        ("zh", Some("hant" | "tw" | "hk" | "mo")) => "zh-Hant",
        // Portuguese outside Brazil follows the European spelling.
        ("pt", Some("pt" | "ao" | "mz" | "cv" | "gw" | "st" | "tl")) => "pt-PT",
        // Punjabi in Pakistan uses a script we have no translation for.
        ("pa", Some("arab" | "pk")) => return None,
        _ => language,
    };
    Language::AVAILABLE
        .iter()
        .copied()
        .find(|language| language.code() == code)
}

pub use ob_app::package::system_regional_locale;

pub fn language() -> Language {
    LANGUAGE.get()
}

pub fn set_language(language: Language) {
    LANGUAGE.set(language);
}

type Catalog = std::collections::HashMap<&'static str, &'static str>;

/// Each language's phrases, read once.
fn phrases(language: Language) -> &'static Catalog {
    static CATALOGS: [std::sync::OnceLock<Catalog>; Language::AVAILABLE.len()] =
        [const { std::sync::OnceLock::new() }; Language::AVAILABLE.len()];
    CATALOGS[language as usize].get_or_init(|| {
        catalog(language)
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect()
    })
}

/// A phrase in the current language, ready to draw.
pub fn tr(english: &str) -> &str {
    let current = language();
    if !current.is_rtl() {
        return raw(english);
    }
    type Shaped = std::collections::HashMap<&'static str, String>;
    static SHAPED: [std::sync::OnceLock<Shaped>; Language::AVAILABLE.len()] =
        [const { std::sync::OnceLock::new() }; Language::AVAILABLE.len()];
    SHAPED[current as usize]
        .get_or_init(|| {
            phrases(current)
                .iter()
                .map(|(key, value)| (*key, shape_rtl(value)))
                .collect()
        })
        .get(english)
        .map_or(english, String::as_str)
}

/// A phrase in the current language as it is written, for text the operating system draws
/// (menus and file dialogs) or that is saved to a file.
pub fn plain(english: &str) -> &str {
    raw(english)
}

fn raw(key: &str) -> &str {
    phrases(language()).get(key).copied().unwrap_or(key)
}

/// The starter template uses fixed entity IDs. Check the original name as well
/// so a category renamed by the user keeps the name they chose.
pub fn category_name<'a>(id: &str, name: &'a str) -> &'a str {
    if language() == Language::English
        || !include_str!("../../../localization/standard-categories.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .any(|(key, original)| key == id && original == name)
    {
        return name;
    }
    let key = format!("category.{id}");
    catalog(language())
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(source, value)| (source == key).then_some(value))
        .unwrap_or(name)
}

pub fn message(template: &str, values: &[&str]) -> String {
    if !rtl() {
        return interpolate(template, values);
    }
    // Isolated, an amount or a name keeps its own order: "£10.00", not "10.00£".
    let isolated: Vec<String> = values
        .iter()
        .map(|value| format!("\u{2068}{value}\u{2069}"))
        .collect();
    let isolated: Vec<&str> = isolated.iter().map(String::as_str).collect();
    shape_rtl(&interpolate(template, &isolated))
}

pub fn interpolate(template: &str, values: &[&str]) -> String {
    let mut out = String::new();
    let translated = raw(template);
    for (index, part) in translated.split('{').enumerate() {
        if index != 0 {
            if let Some((index, tail)) = part.split_once('}') {
                if let Some(value) = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| values.get(index))
                {
                    out.push_str(value);
                    out.push_str(tail);
                    continue;
                }
            }
            out.push('{');
        }
        out.push_str(part);
    }
    out
}

pub fn month_name(month: ob_model::Month, short: bool) -> &'static str {
    const LONG: [&str; 12] = [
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
    ];
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const SHORT_KEYS: [&str; 12] = [
        "month.Jan",
        "month.Feb",
        "month.Mar",
        "month.Apr",
        "month.May.short",
        "month.Jun",
        "month.Jul",
        "month.Aug",
        "month.Sep",
        "month.Oct",
        "month.Nov",
        "month.Dec",
    ];
    let i = usize::from(month.month - 1);
    let name = if short { SHORT[i] } else { LONG[i] };
    let key = if short {
        SHORT_KEYS[i].into()
    } else {
        format!("month.{name}")
    };
    catalog(language())
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find_map(|(source, translated)| (source == key).then_some(translated))
        .unwrap_or(name)
}

pub fn month_year_raw(month: ob_model::Month, short: bool) -> String {
    let year = if short {
        format!("'{:02}", month.year % 100)
    } else {
        month.year.to_string()
    };
    let key = if short {
        "Short month year"
    } else {
        "Month year"
    };
    let template = if language() == Language::English {
        "{0} {1}"
    } else {
        key
    };
    interpolate(template, &[month_name(month, short), &year])
}

pub fn month_year(month: ob_model::Month, short: bool) -> String {
    ui_text(&month_year_raw(month, short))
}

pub fn month_range(from: ob_model::Month, to: ob_model::Month) -> String {
    message(
        "{0} to {1}",
        &[&month_year_raw(from, false), &month_year_raw(to, false)],
    )
}

impl Language {
    fn name_in(self, current: Self) -> &'static str {
        include_str!("../../../localization/language-names.tsv")
            .lines()
            .filter_map(|line| {
                let (target, rest) = line.split_once('\t')?;
                let (display, name) = rest.split_once('\t')?;
                (target == self.code() && display == current.code()).then_some(name)
            })
            .next()
            .unwrap_or(self.code())
    }

    /// "Русский (Russian)", as written.
    pub fn picker_label_plain(self, current: Self) -> String {
        format!("{} ({})", self.name_in(self), self.name_in(current))
    }

    /// The same, ready to draw.
    pub fn picker_label(self, current: Self) -> String {
        let caption = self.picker_label_plain(current);
        if current.is_rtl() || self.is_rtl() {
            visual_order(&caption, current.is_rtl())
        } else {
            caption
        }
    }
}

impl Language {
    fn is_rtl(self) -> bool {
        matches!(
            self,
            Self::Arabic | Self::Urdu | Self::Hebrew | Self::Persian
        )
    }
}

pub fn rtl() -> bool {
    language().is_rtl()
}

pub fn ui_text(text: &str) -> String {
    if text.chars().any(|c| matches!(c, '\u{0590}'..='\u{08ff}')) {
        shape_rtl(text)
    } else {
        text.into()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ArabicPlural {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

fn arabic_plural(count: usize) -> ArabicPlural {
    match count {
        0 => ArabicPlural::Zero,
        1 => ArabicPlural::One,
        2 => ArabicPlural::Two,
        n => match n % 100 {
            3..=10 => ArabicPlural::Few,
            11..=99 => ArabicPlural::Many,
            _ => ArabicPlural::Other,
        },
    }
}

pub fn transaction_count(count: usize, approval: bool) -> String {
    match language() {
        Language::Arabic => {
            use ArabicPlural::*;
            let digits: String = count
                .to_string()
                .chars()
                .map(|c| char::from_u32('٠' as u32 + c.to_digit(10).unwrap()).unwrap())
                .collect();
            let text = if approval {
                match arabic_plural(count) {
                    Zero => "لا معاملات بانتظار الموافقة".into(),
                    One => "معاملة واحدة بانتظار الموافقة".into(),
                    Two => "معاملتان بانتظار الموافقة".into(),
                    Few => format!("{digits} معاملات بانتظار الموافقة"),
                    Many => format!("{digits} معاملةً بانتظار الموافقة"),
                    Other => format!("{digits} معاملة بانتظار الموافقة"),
                }
            } else {
                match arabic_plural(count) {
                    Zero => "تعديل المعاملات".into(),
                    One => "تعديل معاملة واحدة".into(),
                    Two => "تعديل معاملتين".into(),
                    Few => format!("تعديل {digits} معاملات"),
                    Many => format!("تعديل {digits} معاملةً"),
                    Other => format!("تعديل {digits} معاملة"),
                }
            };
            shape_rtl(&text)
        }
        Language::Urdu => {
            let text = if approval {
                format!("{count} لین دین منظوری کے منتظر")
            } else if count == 0 {
                "لین دین میں ترمیم کریں".into()
            } else {
                format!("{count} لین دین میں ترمیم کریں")
            };
            shape_rtl(&text)
        }
        Language::Spanish if approval => match count {
            1 => "1 transacción pendiente de aprobación".into(),
            _ => format!("{count} transacciones pendientes de aprobación"),
        },
        Language::Spanish => match count {
            0 => "Editar transacciones".into(),
            1 => "Editar (1) transacción".into(),
            _ => format!("Editar ({count}) transacciones"),
        },
        Language::French if approval => match count {
            0 => "Aucune opération à approuver".into(),
            1 => "1 opération à approuver".into(),
            _ => format!("{count} opérations à approuver"),
        },
        Language::French => match count {
            0 => "Modifier les opérations".into(),
            1 => "Modifier 1 opération".into(),
            _ => format!("Modifier {count} opérations"),
        },
        Language::German if approval => match count {
            1 => "1 Buchung wartet auf Genehmigung".into(),
            _ => format!("{count} Buchungen warten auf Genehmigung"),
        },
        Language::German => match count {
            0 => "Buchungen bearbeiten".into(),
            1 => "1 Buchung bearbeiten".into(),
            _ => format!("{count} Buchungen bearbeiten"),
        },
        Language::Portuguese if approval => match count {
            1 => "1 transação aguarda aprovação".into(),
            _ => format!("{count} transações aguardam aprovação"),
        },
        Language::Portuguese => match count {
            0 => "Editar transações".into(),
            1 => "Editar 1 transação".into(),
            _ => format!("Editar {count} transações"),
        },
        Language::TraditionalChinese if approval => format!("{count} 筆交易待核准"),
        Language::TraditionalChinese => match count {
            0 => "編輯交易".into(),
            _ => format!("編輯 {count} 筆交易"),
        },
        Language::Mandarin if approval => format!("{count} 笔交易待批准"),
        Language::Mandarin => match count {
            0 => "编辑交易".into(),
            _ => format!("编辑 {count} 笔交易"),
        },
        Language::Indonesian if approval => format!("{count} transaksi perlu disetujui"),
        Language::Indonesian => match count {
            0 => "Edit transaksi".into(),
            _ => format!("Edit {count} transaksi"),
        },
        Language::Polish => {
            if approval {
                let noun = match (count, count % 100, count % 10) {
                    (1, _, _) => "transakcja",
                    (_, 12..=14, _) => "transakcji",
                    (_, _, 2..=4) => "transakcje",
                    _ => "transakcji",
                };
                format!("Oczekuje na zatwierdzenie: {count} {noun}")
            } else if count == 0 {
                "Edytuj transakcje".into()
            } else {
                format!("Edytuj transakcje ({count})")
            }
        }
        Language::Ukrainian => {
            let noun = match (count % 100, count % 10) {
                (n, _) if (11..=14).contains(&n) => "операцій",
                (_, 1) => "операція",
                (_, 2..=4) => "операції",
                _ => "операцій",
            };
            if approval {
                format!("Очікують підтвердження: {count} {noun}")
            } else if count == 0 {
                "Редагувати операції".into()
            } else {
                format!("Редагувати операції ({count})")
            }
        }
        Language::Russian => {
            let form = match (count % 10, count % 100) {
                (1, n) if n != 11 => 0,
                (2..=4, n) if !(12..=14).contains(&n) => 1,
                _ => 2,
            };
            if approval {
                let noun = ["операция", "операции", "операций"][form];
                format!("Ожидают одобрения: {count} {noun}")
            } else if count == 0 {
                "Редактировать операции".into()
            } else {
                let noun = ["операцию", "операции", "операций"][form];
                format!("Редактировать {count} {noun}")
            }
        }
        Language::Japanese if approval => format!("承認待ちの取引：{count}件"),
        Language::Japanese => match count {
            0 => "取引を編集".into(),
            _ => format!("{count}件の取引を編集"),
        },
        Language::Turkish if approval => format!("{count} işlem onay bekliyor"),
        Language::Turkish => match count {
            0 => "İşlemleri düzenle".into(),
            _ => format!("{count} işlemi düzenle"),
        },
        Language::Korean if approval => format!("승인 대기 거래 {count}건"),
        Language::Korean => match count {
            0 => "거래 편집".into(),
            _ => format!("거래 {count}건 편집"),
        },
        Language::Vietnamese if approval => format!("{count} giao dịch đang chờ duyệt"),
        Language::Vietnamese => match count {
            0 => "Chỉnh sửa giao dịch".into(),
            _ => format!("Chỉnh sửa {count} giao dịch"),
        },
        Language::Hebrew => {
            let text = match (approval, count) {
                (true, 1) => "עסקה אחת ממתינה לאישור".to_owned(),
                (true, _) => format!("{count} עסקאות ממתינות לאישור"),
                (false, 0) => "עריכת עסקאות".to_owned(),
                (false, 1) => "עריכת עסקה אחת".to_owned(),
                (false, _) => format!("עריכת {count} עסקאות"),
            };
            ui_text(&text)
        }
        Language::Czech | Language::Croatian | Language::Serbian | Language::Bulgarian => {
            let form = match language() {
                Language::Czech => match count {
                    1 => 0,
                    2..=4 => 1,
                    _ => 2,
                },
                Language::Bulgarian => usize::from(count != 1),
                _ => match (count % 10, count % 100) {
                    (1, n) if n != 11 => 0,
                    (2..=4, n) if !(12..=14).contains(&n) => 1,
                    _ => 2,
                },
            };
            let (approval_label, edit_verb, approval_nouns, edit_nouns) = match language() {
                Language::Czech => (
                    "Čeká na schválení",
                    "Upravit",
                    ["transakce", "transakce", "transakcí"],
                    ["transakci", "transakce", "transakcí"],
                ),
                Language::Croatian => (
                    "Čeka odobrenje",
                    "Uredi",
                    ["transakcija", "transakcije", "transakcija"],
                    ["transakciju", "transakcije", "transakcija"],
                ),
                Language::Serbian => (
                    "Чека одобрење",
                    "Уреди",
                    ["трансакција", "трансакције", "трансакција"],
                    ["трансакцију", "трансакције", "трансакција"],
                ),
                _ => (
                    "Чакат одобрение",
                    "Редактиране на",
                    ["операция", "операции", "операции"],
                    ["операция", "операции", "операции"],
                ),
            };
            if approval {
                format!("{approval_label}: {count} {}", approval_nouns[form])
            } else if count == 0 {
                tr("Edit Transactions").to_owned()
            } else {
                format!("{edit_verb} {count} {}", edit_nouns[form])
            }
        }
        Language::English if approval => match count {
            1 => "1 Transaction needs to be approved".into(),
            _ => format!("{count} Transactions need to be approved"),
        },
        Language::English => match count {
            0 => "Edit Transactions".into(),
            1 => "Edit (1) Transaction".into(),
            _ => format!("Edit ({count}) Transactions"),
        },
        _ => {
            let label = if approval {
                "Needs approval"
            } else {
                "Edit Transactions"
            };
            if count == 0 && !approval {
                tr(label).to_owned()
            } else {
                ui_text(&format!("{} ({count})", raw(label)))
            }
        }
    }
}

// egui joins Arabic letters and turns each right-to-left word around, but places the words of a
// line in the order it is given them. Read-only labels are handed over with their words already in
// visual order. Editable values stay as typed.
fn shape_rtl(text: &str) -> String {
    let shaped = visual_order(text, true);
    if shaped != text {
        remember_spoken(&shaped, &text.replace(is_direction_mark, ""));
    }
    shaped
}

/// Text shaped for display, mapped back to what it says. Where the platform shapes text for
/// drawing (visual order, Arabic presentation forms), a screen reader needs the original words.
static SPOKEN: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
    std::sync::Mutex::new(None);

/// Room for every label in a catalog (shaped once, first) plus the names shown on screen. Past
/// it, new text is not remembered, so the catalog labels are never dropped.
const SPOKEN_LIMIT: usize = 8192;

fn remember_spoken(shown: &str, words: &str) {
    let Ok(mut spoken) = SPOKEN.lock() else {
        return;
    };
    let map = spoken.get_or_insert_with(Default::default);
    if map.len() < SPOKEN_LIMIT {
        map.insert(shown.to_owned(), words.to_owned());
    }
}

/// The words behind text shaped for display, or None when it was drawn as written.
pub fn spoken(shown: &str) -> Option<String> {
    SPOKEN.lock().ok()?.as_ref()?.get(shown).cloned()
}

/// Puts a line's words in the order they are drawn from left to right. Each right-to-left word
/// keeps its letters in reading order, because the text engine reverses those while it shapes them.
fn visual_order(text: &str, rtl: bool) -> String {
    use unicode_bidi::{BidiInfo, Level};
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    let info = BidiInfo::new(text, Some(base));
    let mut out = String::with_capacity(text.len());
    for paragraph in &info.paragraphs {
        let body = text[paragraph.range.clone()].trim_end_matches(['\n', '\r']);
        let line = paragraph.range.start..paragraph.range.start + body.len();
        let (levels, runs) = info.visual_runs(paragraph, line.clone());
        for run in runs {
            if levels[run.start].is_ltr() {
                out.push_str(&text[run]);
                continue;
            }
            // Split into right-to-left words and the characters between them.
            let mut pieces: Vec<&str> = Vec::new();
            let mut start = run.start;
            let mut in_word = None;
            for (offset, c) in text[run.clone()].char_indices() {
                let at = run.start + offset;
                let word = is_rtl_char(c);
                if in_word.is_some_and(|before| before != word || !word) {
                    pieces.push(&text[start..at]);
                    start = at;
                }
                in_word = Some(word);
            }
            pieces.push(&text[start..run.end]);
            for piece in pieces.into_iter().rev() {
                match piece {
                    "(" => out.push(')'),
                    ")" => out.push('('),
                    "[" => out.push(']'),
                    "]" => out.push('['),
                    "«" => out.push('»'),
                    "»" => out.push('«'),
                    "‹" => out.push('›'),
                    "›" => out.push('‹'),
                    "<" => out.push('>'),
                    ">" => out.push('<'),
                    _ => out.push_str(piece),
                }
            }
        }
        out.push_str(&text[line.end..paragraph.range.end]);
    }
    // The marks have done their work, and some fonts would draw a box for them.
    out.retain(|c| !is_direction_mark(c));
    out
}

/// Hebrew and Arabic letters, marks and punctuation, and the joiners inside Persian and Urdu
/// words. Arabic digits are not: numbers read from left to right.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{2066}'..='\u{2069}')
}

pub fn is_rtl_char(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{200c}' | '\u{200d}')
        && !matches!(c, '\u{0660}'..='\u{066c}' | '\u{06f0}'..='\u{06f9}')
}

#[cfg(test)]
mod tests {
    #[test]
    fn shaped_text_is_spoken_as_written() {
        // "שלום" drawn right to left becomes "םולש"; a screen reader should still hear "שלום".
        super::remember_spoken("םולש", "שלום");
        assert_eq!(super::spoken("םולש").as_deref(), Some("שלום"));
        assert_eq!(super::spoken("Budget"), None);
    }

    #[test]
    fn new_catalogs_cover_existing_keys_and_preserve_placeholders() {
        let baseline = [Language::Russian];
        for language in Language::AVAILABLE
            .iter()
            .copied()
            .filter(|language| *language != Language::English)
        {
            let mut translations = std::collections::HashMap::new();
            for (key, value) in catalog(language)
                .lines()
                .map(|line| line.split_once('\t').expect("catalog row"))
            {
                assert!(!value.is_empty(), "{}: {key}", language.code());
                assert!(
                    translations.insert(key, value).is_none(),
                    "{}: {key}",
                    language.code()
                );
                for placeholder in ["{0}", "{1}"] {
                    assert_eq!(
                        value.contains(placeholder),
                        key.contains(placeholder)
                            || matches!(key, "Month year" | "Short month year"),
                        "{}: {key}: {placeholder}",
                        language.code()
                    );
                }
            }
            for source in baseline {
                for (key, _) in catalog(source)
                    .lines()
                    .map(|line| line.split_once('\t').unwrap())
                {
                    assert!(translations.contains_key(key), "{}: {key}", language.code());
                }
            }
        }
    }

    #[test]
    fn new_language_names_follow_the_active_language() {
        assert_eq!(
            Language::Japanese.picker_label(Language::English),
            "日本語 (Japanese)"
        );
        assert_eq!(
            Language::Turkish.picker_label(Language::Japanese),
            "Türkçe (トルコ語)"
        );
        assert_eq!(
            Language::Vietnamese.picker_label(Language::Korean),
            "Tiếng Việt (베트남어)"
        );
        assert_eq!(
            Language::Korean.picker_label(Language::Turkish),
            "한국어 (Korece)"
        );
    }

    #[test]
    fn french_localizes_dynamic_labels() {
        set_language(Language::French);
        assert_eq!(tr("Latest 3 Months"), "Trois derniers mois");
        assert_eq!(category_name("A16", "Groceries"), "Courses alimentaires");
        assert_eq!(transaction_count(2, true), "2 opérations à approuver");
        assert_eq!(Language::from_code("fr").code(), "fr");
        set_language(Language::English);
    }

    #[test]
    fn hebrew_uses_rtl_and_keeps_the_digit_order() {
        assert!(Language::from_code("iw") == Language::Hebrew);
        set_language(Language::Hebrew);
        assert!(rtl());
        assert_eq!(Language::Hebrew.name_in(Language::Hebrew), "עברית");
        assert_eq!(tr("Language"), ui_text("שפה"));
        assert!(transaction_count(128, true).contains("128"));
        set_language(Language::English);
    }

    #[test]
    fn slavic_transaction_labels_use_the_correct_count_forms() {
        for (locale, one, few, many) in [
            (
                Language::Czech,
                "1 transakci",
                "2 transakce",
                "12 transakcí",
            ),
            (
                Language::Croatian,
                "1 transakciju",
                "2 transakcije",
                "12 transakcija",
            ),
            (
                Language::Serbian,
                "1 трансакцију",
                "2 трансакције",
                "12 трансакција",
            ),
            (
                Language::Bulgarian,
                "1 операция",
                "2 операции",
                "12 операции",
            ),
        ] {
            set_language(locale);
            assert!(transaction_count(1, false).ends_with(one));
            assert!(transaction_count(2, false).ends_with(few));
            assert!(transaction_count(12, true).ends_with(many));
        }
        set_language(Language::English);
    }

    #[test]
    fn ukrainian_uses_localized_labels_and_count_forms() {
        let ukrainian = Language::from_code("uk");
        assert_eq!(ukrainian.code(), "uk");
        assert_eq!(
            ukrainian.picker_label(Language::English),
            "Українська (Ukrainian)"
        );
        set_language(ukrainian);
        assert_eq!(tr("Language"), "Мова");
        assert_eq!(category_name("A16", "Groceries"), "Продукти");
        assert!(transaction_count(1, true).ends_with("1 операція"));
        assert!(transaction_count(22, true).ends_with("22 операції"));
        assert!(transaction_count(14, true).ends_with("14 операцій"));
        set_language(Language::English);
    }

    #[test]
    fn polish_uses_localized_labels_and_count_forms() {
        let polish = Language::from_code("pl");
        assert_eq!(polish.code(), "pl");
        assert_eq!(polish.picker_label(Language::English), "Polski (Polish)");
        set_language(polish);
        assert_eq!(tr("Language"), "Język");
        assert_eq!(category_name("A16", "Groceries"), "Artykuły spożywcze");
        assert!(transaction_count(1, true).ends_with("1 transakcja"));
        assert!(transaction_count(22, true).ends_with("22 transakcje"));
        assert!(transaction_count(14, true).ends_with("14 transakcji"));
        set_language(Language::English);
    }

    #[test]
    fn language_picker_uses_native_name_and_current_language() {
        assert_eq!(Language::Arabic.name_in(Language::English), "Arabic");
        assert_eq!(Language::Arabic.name_in(Language::Arabic), "العربية");
        assert_eq!(
            Language::Spanish.picker_label(Language::English),
            "Español (Spanish)"
        );
        assert_eq!(
            Language::French.picker_label(Language::Spanish),
            "Français (Francés)"
        );
        assert_eq!(
            Language::English.picker_label(Language::French),
            "English (Anglais)"
        );
    }

    #[test]
    fn urdu_enables_rtl_and_shapes_count_labels() {
        set_language(Language::from_code("ur"));
        assert!(rtl());
        assert_eq!(raw("Budget"), "بجٹ");
        assert_eq!(shape_rtl("بجٹ کھولیں"), "کھولیں بجٹ");
        assert!(transaction_count(12, true).contains("12"));
        assert!(
            Language::Urdu
                .picker_label(Language::English)
                .ends_with("(Urdu)")
        );
        set_language(Language::English);
    }

    #[test]
    fn russian_uses_three_transaction_count_forms() {
        set_language(Language::Russian);
        assert_eq!(transaction_count(1, false), "Редактировать 1 операцию");
        assert_eq!(
            transaction_count(22, true),
            "Ожидают одобрения: 22 операции"
        );
        assert_eq!(
            transaction_count(14, true),
            "Ожидают одобрения: 14 операций"
        );
        set_language(Language::English);
    }

    #[test]
    fn starter_categories_use_identity_and_original_name() {
        set_language(Language::Spanish);
        assert_eq!(
            category_name("A15", "Everyday Expenses"),
            "Gastos cotidianos"
        );
        assert_eq!(category_name("A16", "Groceries"), "Supermercado");
        assert_eq!(category_name("A16", "Mercado semanal"), "Mercado semanal");
        assert_eq!(category_name("custom", "Groceries"), "Groceries");
        assert_eq!(tr("Checking"), "Cuenta corriente");
        set_language(Language::Arabic);
        assert_eq!(category_name("A16", "Groceries"), "البقالة");
        set_language(Language::English);
        assert_eq!(category_name("A16", "Groceries"), "Groceries");
    }

    #[test]
    fn language_switch_updates_months_and_presets_without_translating_names() {
        let may = ob_model::Month::new(2026, 5).unwrap();
        let june = may.next();
        let preset = ob_app::Timeframe::LatestThreeMonths.label();
        set_language(Language::Spanish);
        assert_eq!(month_year(may, false), "mayo de 2026");
        assert_eq!(month_range(may, june), "mayo de 2026 a junio de 2026");
        assert_eq!(tr(preset), "Últimos 3 meses");
        assert_eq!(ui_text("Spending By Category"), "Spending By Category");
        assert_eq!(message("Search {0}", &["夏 {0}"]), "Buscar en 夏 {0}");

        set_language(Language::Arabic);
        assert_eq!(month_name(may, false), "مايو");
        assert_ne!(tr(preset), preset);
        assert_eq!(ui_text("夏"), "夏");

        set_language(Language::English);
        assert_eq!(month_year(may, false), "May 2026");
        assert_eq!(tr(preset), preset);
    }

    #[test]
    fn new_languages_localize_the_budget_summary_and_open_message() {
        let november = ob_model::Month::new(2026, 11).unwrap();
        for locale in [
            Language::Ukrainian,
            Language::Polish,
            Language::Hebrew,
            Language::Bulgarian,
            Language::Serbian,
            Language::Swedish,
            Language::Norwegian,
            Language::Danish,
            Language::Greek,
            Language::Hungarian,
            Language::Czech,
            Language::Finnish,
            Language::Croatian,
        ] {
            set_language(locale);
            let month = month_name(november, true);
            assert_ne!(month, "Nov", "{}", locale.code());
            assert_ne!(month_name(november, false), "November", "{}", locale.code());
            for key in ["Not Budgeted in {0}", "Overspent in {0}", "Opened {0}."] {
                assert_ne!(raw(key), key, "{}: {key}", locale.code());
                assert!(interpolate(key, &[month]).contains(month));
            }
        }
        set_language(Language::English);
    }

    use super::*;

    #[test]
    fn arabic_cardinal_categories() {
        use ArabicPlural::*;
        for (number, expected) in [
            (0, Zero),
            (1, One),
            (2, Two),
            (3, Few),
            (10, Few),
            (11, Many),
            (99, Many),
            (100, Other),
            (102, Other),
            (103, Few),
            (111, Many),
        ] {
            assert_eq!(arabic_plural(number), expected);
        }
    }

    #[test]
    fn arabic_shaping_keeps_digit_order() {
        // Words run right to left, digits stay as typed, and letters keep their logical order
        // because egui joins and mirrors them itself.
        assert_eq!(shape_rtl("١٢ معاملة"), "معاملة ١٢");
        assert_eq!(shape_rtl("رصيد (نقد) 10"), "10 (نقد) رصيد");
        set_language(Language::Arabic);
        assert_eq!(
            message("Could not read {0}.", &["£10.00"]),
            ".£10.00 قراءة تعذّرت"
        );
        set_language(Language::English);
        assert_eq!(shape_rtl("مزامنة Google Drive الآن"), "الآن Google Drive مزامنة");
    }

    /// The text of every string literal that follows `call` in the desktop sources.
    fn literals_after(call: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for file in std::fs::read_dir(sources).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|kind| kind != "rs") || path.ends_with("locale.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (at, _) in text.match_indices(call) {
                if text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(literal) = text[at + call.len()..].trim_start().strip_prefix('"') else {
                    continue;
                };
                let (mut value, mut escaped) = (String::new(), false);
                for c in literal.chars() {
                    match (escaped, c) {
                        (true, 'n') => value.push('\n'),
                        (true, _) => value.push(c),
                        (false, '"') => break,
                        (false, '\\') => {}
                        (false, _) => value.push(c),
                    }
                    escaped = !escaped && c == '\\';
                }
                found.push((path.file_name().unwrap().to_string_lossy().into_owned(), value));
            }
        }
        found
    }

    #[test]
    fn every_phrase_the_app_shows_is_translated() {
        let known = phrases(Language::Russian);
        let mut missing = Vec::new();
        let mut seen = 0;
        for call in ["tr(", "plain(", "message(", "interpolate(", "menu(", "entry(", "shortcut("] {
            for (file, phrase) in literals_after(call) {
                seen += 1;
                let name = phrase.as_str();
                if name.chars().any(char::is_alphabetic) && !known.contains_key(name)
                    && !known.contains_key(name.trim()) {
                    missing.push(format!("{file}: {name}"));
                }
            }
        }
        assert!(seen > 300, "found only {seen} phrases");
        assert!(missing.is_empty(), "not in the catalogs: {missing:#?}");
    }

    #[test]
    fn system_locales_find_their_language() {
        for (code, language) in [
            ("pt_BR", Language::Portuguese),
            ("pt", Language::Portuguese),
            ("pt-PT", Language::EuropeanPortuguese),
            ("pt_AO", Language::EuropeanPortuguese),
            ("tl-PH", Language::Filipino),
            ("fil", Language::Filipino),
            ("zh-TW", Language::TraditionalChinese),
            ("nb_NO.UTF-8", Language::Norwegian),
        ] {
            assert_eq!(language_for(code).unwrap().code(), language.code(), "{code}");
        }
        assert!(language_for("pa-PK").is_none());
        assert!(language_for("xx").is_none());
    }
}
