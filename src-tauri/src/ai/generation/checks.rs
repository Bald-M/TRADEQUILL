//! Text checks shared by model previews: numbers by value, Chinese quantities, and
//! claim words that are asserted rather than negated or part of an ordinary word.

/// Ordinary words that merely contain a claim or ranking word.
pub(super) const HARMLESS: [&str; 11] = [
    "第一批",
    "第一档",
    "第一代",
    "第一款",
    "第一个",
    "第一次",
    "第一步",
    "第一时间",
    "第一期",
    "高价值",
    "最受欢迎",
];
/// A word preceded by one of these within a few characters says the thing is missing
/// or to be avoided, not that it is true: "未提供销量", "避免打低价战".
pub(super) const NEGATIONS: [&str; 7] = ["未", "没", "缺", "无", "不", "避免", "别"];
/// A Chinese numeral followed by a magnitude, ratio or ten, e.g. "三成", "两倍", "三十".
pub(super) const CHINESE_DIGITS: &str = "零一二两三四五六七八九十百千万半";
pub(super) const CHINESE_UNITS: &str = "成倍十万千百亿";
/// Ordinary words that contain such a pair: "半成品", "一成不变", "成本", "千万不要", "八成新".
pub(super) const NOT_QUANTITIES: [&str; 6] = ["成品", "成不", "成本", "成新", "千万不", "千万别"];

/// Full-width digits and separators are read as ASCII ones.
pub(super) fn ascii_digits(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '．' => '.',
            '，' => ',',
            _ => c,
        })
        .collect()
}

/// Numeric values written with digits, wherever they appear ("500mL", "1,000").
/// Digits attached to letters before them form a model name ("A100", "XR-500") and
/// are kept whole, so "100" cannot be borrowed from "A100".
/// A thousands separator is read as part of the number; any other comma ends it.
pub(super) fn numbers(text: &str) -> Vec<String> {
    let text = ascii_digits(text);
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        // Letters right before the digits (optionally joined by '-') name a model.
        let mut start = i;
        if start > 0
            && chars[start - 1] == '-'
            && start > 1
            && chars[start - 2].is_ascii_alphabetic()
        {
            start -= 1;
        }
        let mut prefix = String::new();
        let mut k = start;
        while k > 0 && chars[k - 1].is_ascii_alphabetic() {
            k -= 1;
        }
        if k < start {
            prefix = chars[k..start]
                .iter()
                .filter(|c| c.is_ascii_alphabetic())
                .map(|c| c.to_ascii_uppercase())
                .collect();
        }
        let mut value = String::new();
        while i < chars.len() {
            let c = chars[i];
            let next_digits = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if c.is_ascii_digit() {
                value.push(c);
            } else if c == ',' && next_digits == 3 {
                // "1,000" is one number; "500,重量" is not.
            } else if c == '.' && next_digits > 0 && !value.contains('.') {
                value.push('.');
            } else {
                break;
            }
            i += 1;
        }
        found.push(format!("{prefix}{}", normalize_number(&value)));
    }
    found
}

/// English month names and abbreviations, January first.
const MONTHS: [&[&str]; 12] = [
    &["january", "jan"],
    &["february", "feb"],
    &["march", "mar"],
    &["april", "apr"],
    &["may"],
    &["june", "jun"],
    &["july", "jul"],
    &["august", "aug"],
    &["september", "sept", "sep"],
    &["october", "oct"],
    &["november", "nov"],
    &["december", "dec"],
];

/// Month numbers whose English name appears as a whole word: "before March 15" gives 3.
pub(super) fn english_months(text: &str) -> Vec<u32> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .map(str::to_ascii_lowercase)
        .collect();
    (1..=12)
        .filter(|&m| {
            MONTHS[m as usize - 1]
                .iter()
                .any(|name| words.iter().any(|w| w == name))
        })
        .collect()
}

/// Drops the digits of "N月" when month N is in `months`, so a translated date
/// ("3月15日" for "March 15") is not read as the number 3. Other numbers stay.
pub(super) fn without_months(text: &str, months: &[u32]) -> String {
    let text = ascii_digits(text);
    let chars: Vec<char> = text.chars().collect();
    let mut kept = String::new();
    let mut i = 0;
    while i < chars.len() {
        let end = (i..chars.len())
            .find(|&k| !chars[k].is_ascii_digit())
            .unwrap_or(chars.len());
        if end == i {
            kept.push(chars[i]);
            i += 1;
            continue;
        }
        let digits: String = chars[i..end].iter().collect();
        let attached = i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '.');
        let month = !attached
            && chars.get(end) == Some(&'月')
            && digits.parse().is_ok_and(|m: u32| months.contains(&m));
        if !month {
            kept.push_str(&digits);
        }
        i = end;
    }
    kept
}

/// "3.20" and "3.2", "007" and "7" are the same value.
pub(super) fn normalize_number(value: &str) -> String {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

pub(super) fn chinese_quantities(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len().saturating_sub(1))
        .filter(|&i| CHINESE_DIGITS.contains(chars[i]) && CHINESE_UNITS.contains(chars[i + 1]))
        .filter(|&i| {
            let rest: String = chars[i + 1..].iter().take(3).collect();
            !NOT_QUANTITIES.iter().any(|w| rest.starts_with(w))
        })
        .map(|i| chars[i..i + 2].iter().collect())
        .collect()
}

/// Occurrences of `word` in `text` that are not part of a harmless word and not negated.
pub(super) fn asserts(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let harmless = HARMLESS.iter().filter(|h| h.contains(word)).any(|h| {
            let offset = h.find(word).expect("contains");
            at >= offset && text[at - offset..].starts_with(h)
        });
        let before: String = text[..at]
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        // Recognize only these complete final disclaimer clauses. Arbitrary outer
        // negations or trailing qualifications could reverse their meaning.
        let clause_prefix = text[..at]
            .rsplit(['。', '；', ';', '\n'])
            .next()
            .unwrap_or("")
            .trim();
        let suffix = text[at + word.len()..].trim();
        let price_disclaimer = word == "价格优势"
            && matches!(clause_prefix, "不支持宣传" | "现有材料不支持宣传")
            && matches!(suffix, "" | "。");
        !harmless && !price_disclaimer && !NEGATIONS.iter().any(|n| before.contains(n))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_months_are_whole_words() {
        assert_eq!(english_months("before March 15, or Sept 3rd"), [3, 9]);
        assert_eq!(english_months("end of APRIL; dec."), [4, 12]);
        // Parts of other words are not months.
        assert!(english_months("marketing, decent, octopus, junk").is_empty());
    }

    #[test]
    fn only_named_months_are_dropped() {
        assert_eq!(without_months("3月15日前, 共3件", &[3]), "月15日前, 共3件");
        assert_eq!(without_months("13月", &[3]), "13月");
        assert_eq!(without_months("A3月", &[3]), "A3月");
        assert_eq!(without_months("3个月", &[3]), "3个月");
        assert_eq!(without_months("4月", &[3]), "4月");
    }
}
