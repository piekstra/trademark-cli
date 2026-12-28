//! How close two names are: words, spelling and sound.
//!
//! The index finds candidates; this decides their order. Scores are 0 to 100 and are an aid to
//! reading a list, not a legal measure of confusion.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

const FILLER: [&str; 6] = ["the", "a", "an", "of", "and", "for"];

/// Lowercase words without accents or punctuation; `&` reads as "and".
pub fn words(name: &str) -> Vec<String> {
    let folded: String = name
        .replace('&', " and ")
        .nfd()
        .filter(|c| !is_combining_mark(*c) && !matches!(c, '\'' | '\u{2019}'))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    folded.split_whitespace().map(str::to_string).collect()
}

/// [`words`] without "the", "of" and the like, unless nothing else is left.
pub fn content_words(name: &str) -> Vec<String> {
    let all = words(name);
    let kept: Vec<String> = all
        .iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() {
        all
    } else {
        kept
    }
}

/// A rough stem: enough to join "teapots" with "teapot" and "leaping" with "leaps".
pub fn stem(word: &str) -> String {
    let n = word.chars().count();
    for (suffix, min) in [
        ("ing", 6),
        ("ies", 5),
        ("es", 5),
        ("ed", 5),
        ("s", 4),
        ("e", 4),
    ] {
        if n >= min && word.ends_with(suffix) && !word.ends_with("ss") {
            let cut = &word[..word.len() - suffix.len()];
            return if suffix == "ies" {
                format!("{cut}y")
            } else {
                cut.to_string()
            };
        }
    }
    word.to_string()
}

/// Optimal string alignment distance: insert, delete, replace, swap neighbours.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

fn spelling(a: &str, b: &str) -> f64 {
    let longest = a.chars().count().max(b.chars().count());
    if longest == 0 {
        return 0.0;
    }
    1.0 - distance(a, b) as f64 / longest as f64
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// How a word sounds in English: its consonants, and its vowel groups by main sound.
fn sound(word: &str) -> (String, String) {
    let mut s = word.to_string();
    for (from, to) in [
        ("kn", "n"),
        ("gn", "n"),
        ("wr", "r"),
        ("ps", "s"),
        ("wh", "w"),
        ("x", "s"),
    ] {
        if let Some(rest) = s.strip_prefix(from) {
            s = format!("{to}{rest}");
            break;
        }
    }
    for (from, to) in [
        ("tch", "C"),
        ("sch", "sk"),
        ("ch", "C"),
        ("sh", "S"),
        ("ph", "f"),
        ("ght", "t"),
        ("igh", "i"),
        ("dge", "je"),
        ("ck", "k"),
        ("qu", "kw"),
        ("th", "T"),
        ("x", "ks"),
    ] {
        s = s.replace(from, to);
    }
    let c: Vec<char> = s.chars().collect();
    let (mut consonants, mut vowels) = (String::new(), String::new());
    let mut i = 0;
    while i < c.len() {
        if is_vowel(c[i]) && !(c[i] == 'y' && i == 0) {
            let start = i;
            while i < c.len() && is_vowel(c[i]) {
                i += 1;
            }
            let group: String = c[start..i].iter().collect();
            let silent = group == "e" && i == c.len() && !vowels.is_empty();
            if !silent {
                if start == 0 {
                    consonants.push('A');
                }
                vowels.push(match group.as_str() {
                    "ai" | "ay" | "ei" | "ey" => 'a',
                    "ea" | "ee" | "ie" => 'e',
                    "oa" | "oe" => 'o',
                    "oo" | "ue" | "ou" | "ui" => 'u',
                    "y" if i == c.len() => 'e',
                    "y" => 'i',
                    g => g.chars().next().unwrap_or('a'),
                });
                // "crayon": a "y" between vowels starts another syllable.
                if let Some((_, next)) = group.split_once('y') {
                    if group.len() > 2 && !next.is_empty() && !group.starts_with('y') {
                        vowels.push_str(&next[..1]);
                    }
                }
            }
            continue;
        }
        let soft = c.get(i + 1).is_some_and(|n| matches!(n, 'e' | 'i' | 'y'));
        let k = match c[i] {
            'c' if soft => 's',
            'c' | 'q' => 'k',
            'z' => 's',
            'v' => 'f',
            'w' | 'h' if i > 0 => {
                i += 1;
                continue;
            }
            other => other,
        };
        // A doubled letter is one sound; the same letter after a vowel is another.
        let doubled = i > 0 && !is_vowel(c[i - 1]) && consonants.ends_with(k);
        if !doubled {
            consonants.push(k);
        }
        i += 1;
    }
    (consonants, vowels)
}

/// Why two words count as alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alike {
    Same,
    Synonym,
    Sound,
    Spelling,
}

fn word_match(a: &str, b: &str, synonyms: &[(String, Vec<String>)]) -> Option<(f64, Alike)> {
    if a == b {
        return Some((1.0, Alike::Same));
    }
    if stem(a) == stem(b) {
        return Some((0.95, Alike::Same));
    }
    let mut best: Option<(f64, Alike)> = None;
    let mut offer = |score: f64, why: Alike| {
        if score >= 0.6 && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, why));
        }
    };
    let (ca, va) = sound(a);
    let (cb, vb) = sound(b);
    // One consonant is no sound to compare.
    if ca == cb && ca.len() > 1 {
        offer(0.6 + 0.35 * spelling(&va, &vb), Alike::Sound);
    }
    let near = spelling(a, b);
    if near >= 0.7 {
        offer(near * 0.95, Alike::Spelling);
    }
    let given = synonyms
        .iter()
        .any(|(word, list)| stem(word) == stem(a) && list.iter().any(|s| stem(s) == stem(b)));
    if given {
        offer(0.85, Alike::Synonym);
    }
    best
}

/// How a mark compares with the name asked about.
#[derive(Debug, Clone, PartialEq)]
pub struct Closeness {
    pub score: u32,
    pub why: &'static str,
}

/// Compare a mark with one name.
pub fn compare(name: &str, mark: &str, synonyms: &[(String, Vec<String>)]) -> Closeness {
    let (a, b) = (content_words(name), content_words(mark));
    if a.is_empty() || b.is_empty() {
        return Closeness {
            score: 0,
            why: "no words",
        };
    }
    if a == b {
        return Closeness {
            score: 100,
            why: "identical",
        };
    }
    let (joined_a, joined_b) = (a.concat(), b.concat());
    if joined_a == joined_b {
        return Closeness {
            score: 98,
            why: "identical but for spacing",
        };
    }
    let mut used = vec![false; b.len()];
    let (mut sum, mut matched, mut reasons) = (0.0, 0usize, Vec::new());
    for word in &a {
        let found = b
            .iter()
            .enumerate()
            .filter(|(i, _)| !used[*i])
            .filter_map(|(i, other)| word_match(word, other, synonyms).map(|m| (i, m)))
            .max_by(|x, y| x.1 .0.total_cmp(&y.1 .0));
        if let Some((i, (score, why))) = found {
            used[i] = true;
            sum += score;
            matched += 1;
            reasons.push(why);
        }
    }
    let mut score = 100.0 * (0.6 * sum / a.len() as f64 + 0.4 * sum / b.len() as f64);
    let in_order = b.windows(a.len()).any(|w| w == a.as_slice());
    let mut why = if matched == 0 {
        "little in common"
    } else if matched < a.len() {
        "shares part of the name"
    } else {
        match reasons.iter().max() {
            Some(Alike::Spelling) => "spelled alike",
            Some(Alike::Sound) => "sounds alike",
            Some(Alike::Synonym) => "same meaning (synonym given)",
            _ if in_order => "contains the whole phrase",
            _ => "has every word",
        }
    };
    if in_order {
        score = score.max(85.0);
    }
    let run_together = spelling(&joined_a, &joined_b);
    if run_together >= 0.8 && 95.0 * run_together > score {
        score = 95.0 * run_together;
        why = "spelled alike";
    }
    Closeness {
        score: score.round().clamp(0.0, 97.0) as u32,
        why,
    }
}

/// The mark without the words its owner disclaimed: "Books" in a publisher's mark carries little.
/// `None` when nothing is disclaimed, or nothing would be left.
pub fn without_disclaimed(mark: &str, disclaimer: &str) -> Option<String> {
    let quoted: Vec<&str> = disclaimer.split('"').skip(1).step_by(2).collect();
    let text = if quoted.is_empty() {
        disclaimer.to_string()
    } else {
        quoted.join(" ")
    };
    let gone = words(&text);
    let all = words(mark);
    let kept: Vec<String> = all.iter().filter(|w| !gone.contains(w)).cloned().collect();
    let left = kept.iter().any(|w| !FILLER.contains(&w.as_str()));
    (left && kept.len() < all.len()).then(|| kept.join(" "))
}

/// A Lucene pattern for words that could sound like this one. Wide on purpose: [`compare`] sorts
/// out what it finds.
pub fn sound_pattern(word: &str) -> String {
    let c: Vec<char> = word.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if is_vowel(c[i]) {
            let start = i;
            while i < c.len() && is_vowel(c[i]) {
                i += 1;
            }
            let last_e = i == c.len() && start + 1 == i && c[start] == 'e' && start > 1;
            out.push_str(if last_e {
                "[aeiouy]?"
            } else {
                "[aeiouyw]{1,3}"
            });
            continue;
        }
        let pair: String = c[i..c.len().min(i + 2)].iter().collect();
        let (piece, used) = match pair.as_str() {
            "ck" => ("(c|k|ck|q|cc|kk)".to_string(), 2),
            "ph" => ("(f|ff|ph|v)".to_string(), 2),
            "kn" if i == 0 => ("(n|kn|gn)".to_string(), 2),
            "wr" if i == 0 => ("(r|wr|rh)".to_string(), 2),
            "sh" | "ch" => ("(sh|ch|sch|tch)".to_string(), 2),
            _ => (
                match c[i] {
                    'c' | 'k' | 'q' => "(c|k|ck|q|cc|kk|ch|s)".to_string(),
                    's' | 'z' => "(s|z|ss|zz|c)".to_string(),
                    'f' | 'v' => "(f|v|ff|ph)".to_string(),
                    'j' => "(j|g|dg)".to_string(),
                    'g' => "(g|gg|gh|j)".to_string(),
                    'x' => "(x|ks|cks|cs)".to_string(),
                    'w' => "(w|wh)".to_string(),
                    'h' => "h?".to_string(),
                    other if other.is_ascii_digit() => other.to_string(),
                    other => format!("{other}{{1,2}}"),
                },
                1,
            ),
        };
        out.push_str(&piece);
        i += used;
        while used == 1 && i < c.len() && c[i] == c[i - 1] && !is_vowel(c[i]) {
            i += 1;
        }
    }
    // Any word may gain a silent "e" or a plural.
    if !out.ends_with("[aeiouy]?") {
        out.push_str("e?");
    }
    out.push_str("s?");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(a: &str, b: &str) -> u32 {
        compare(a, b, &[]).score
    }

    #[test]
    fn words_drop_case_accents_and_punctuation() {
        assert_eq!(words("Théière & Co's"), ["theiere", "and", "cos"]);
        assert_eq!(content_words("The Purple Teapot"), ["purple", "teapot"]);
        assert_eq!(content_words("The Of"), ["the", "of"]);
    }

    #[test]
    fn identical_ignores_filler_and_case() {
        assert_eq!(
            compare("Purple Teapot", "THE PURPLE TEAPOT", &[]).why,
            "identical"
        );
        assert_eq!(score("Purple Teapot", "PURPLETEAPOT"), 98);
    }

    #[test]
    fn respellings_sound_alike() {
        for (a, b) in [
            ("Purple Teapot", "PURPEL TEEPOT"),
            ("Quick Knight", "KWIK NITE"),
            ("Phantom Fox", "FANTOM FOX"),
            ("Bright Crane", "BRITE KRAYNE"),
        ] {
            assert!(score(a, b) >= 80, "{a} / {b}: {}", score(a, b));
        }
    }

    #[test]
    fn closer_names_score_higher() {
        let name = "Purple Teapot";
        let order = [
            "PURPLE TEAPOT",
            "PURPLE TEAPOTS",
            "PURPLE TEAPOT PRESS",
            "PURPLE KETTLE",
            "GREEN WINDOW",
        ];
        let scores: Vec<u32> = order.iter().map(|m| score(name, m)).collect();
        assert!(scores.windows(2).all(|w| w[0] > w[1]), "{scores:?}");
        assert_eq!(scores[4], 0);
    }

    #[test]
    fn a_synonym_counts_only_when_given() {
        let given = [("teapot".to_string(), vec!["kettle".to_string()])];
        assert!(compare("Purple Teapot", "PURPLE KETTLE", &given).score > 85);
        assert!(score("Purple Teapot", "PURPLE KETTLE") <= 50);
    }

    #[test]
    fn a_shared_consonant_frame_with_other_vowels_is_only_similar() {
        let near = score("Bright Crane", "BRIGHT KRAYNE");
        let far = score("Bright Crane", "BRIGHT CROWN");
        assert!(near > far + 10, "{near} {far}");
    }

    #[test]
    fn another_syllable_is_another_sound() {
        assert!(score("Bright Crane", "BRIGHT CRAYON") < score("Bright Crane", "BRIGHT CRAIN"));
    }

    #[test]
    fn disclaimed_words_are_left_out() {
        let of = |m: &str, d: &str| without_disclaimed(m, d);
        assert_eq!(of("TEAPOT BOOKS", "\"BOOKS\"").as_deref(), Some("teapot"));
        assert_eq!(of("TEAPOT BOOKS", "BOOKS").as_deref(), Some("teapot"));
        assert_eq!(of("THE BOOKS", "\"BOOKS\""), None);
        assert_eq!(of("TEAPOT", ""), None);
    }

    #[test]
    fn patterns_are_plain_ascii_and_cover_silent_letters() {
        assert!(sound_pattern("knight").starts_with("(n|kn|gn)"));
        assert!(sound_pattern("teapot").contains("t{1,2}[aeiouyw]{1,3}p{1,2}"));
        assert!(!sound_pattern("a.b*c").contains(['.', '*']));
    }
}
