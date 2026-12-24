// Scores are in tenths to preserve Pi's gap and word-boundary weights exactly.
/// Both inputs are lowercased by the caller once per query or catalog entry.
pub fn score_word(text: &str, word: &str) -> Option<i64> {
    if word.is_empty() {
        return Some(0);
    }
    fn score(text: &str, word: &str) -> Option<i64> {
        let mut chars = text.encode_utf16().enumerate();
        let mut previous = None;
        let mut boundary = true;
        let mut run = 0;
        let mut total = 0;
        for needle in word.encode_utf16() {
            let mut found = false;
            for (i, c) in chars.by_ref() {
                let at_boundary = boundary;
                boundary = char::from_u32(u32::from(c)).is_some_and(|ch| {
                    ch == '\u{feff}'
                        || ch != '\u{85}' && (ch.is_whitespace() || "-_./:".contains(ch))
                });
                if c != needle {
                    continue;
                }
                let i = i as i64;
                let last = previous.unwrap_or(-1);
                if i == last + 1 {
                    run += 1;
                    total -= run * 50;
                } else {
                    run = 0;
                    if last >= 0 {
                        total += (i - last - 1) * 20;
                    }
                }
                if at_boundary {
                    total -= 100;
                }
                total += i;
                previous = Some(i);
                found = true;
                break;
            }
            if !found {
                return None;
            }
        }
        Some(total - if text == word { 1000 } else { 0 })
    }
    score(text, word).or_else(|| {
        let first = word.as_bytes().first()?;
        let digits = first.is_ascii_digit();
        let split = word.bytes().position(|b| b.is_ascii_digit() != digits)?;
        let (left, right) = word.split_at(split);
        let (letters, numbers) = if digits { (right, left) } else { (left, right) };
        if !letters.bytes().all(|b| b.is_ascii_alphabetic())
            || !numbers.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        score(text, &format!("{right}{left}")).map(|s| s + 50)
    })
}

/// `query` as it was probably meant, when nothing in `texts` matches it as typed: hyphens
/// dropped, or one wrong or swapped letter fixed in a word of five letters or more. A query that
/// matches something comes back unchanged, so Pi's ranking never moves.
pub(crate) fn forgive<'a>(query: &str, texts: impl Iterator<Item = &'a str>) -> String {
    // A regex or a quoted phrase means exactly what it says.
    if query.trim_start().starts_with("re:") || query.contains('"') {
        return query.to_owned();
    }
    let words = tokens(query);
    let texts: Vec<String> = texts.map(str::to_lowercase).collect();
    if texts.iter().any(|text| score_tokens(text, &words).is_some()) {
        return query.to_owned();
    }
    let found = |word: &str| texts.iter().any(|text| score_word(text, word).is_some());
    let fix = |word: String| {
        let joined = word.replace('-', "");
        if found(&word) {
            return word;
        }
        if !joined.is_empty() && found(&joined) {
            return joined;
        }
        let typed: Vec<char> = joined.chars().collect();
        if typed.len() < 5 {
            return word;
        }
        texts
            .iter()
            .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
            .filter_map(|real| {
                let real: Vec<char> = real.chars().take(typed.len()).collect();
                if real.len() != typed.len() {
                    return None;
                }
                let wrong: Vec<usize> = (0..typed.len()).filter(|&i| typed[i] != real[i]).collect();
                let one_letter = wrong.len() == 1;
                let swapped = matches!(wrong[..], [a, b] if b == a + 1 && typed[a] == real[b] && typed[b] == real[a]);
                (one_letter || swapped).then(|| real.into_iter().collect::<String>())
            })
            .next()
            .unwrap_or(word)
    };
    words.into_iter().map(fix).collect::<Vec<_>>().join(" ")
}

/// Letters and digits only, so `deep-seek`, `Deep Seek` and `deep.seek` are all `deepseek`.
pub(crate) fn squeeze(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether `typed` is `name`, or its start, with one wrong letter. Both are [`squeeze`]d.
/// Only names of five letters or more, where one letter cannot turn a name into another.
pub(crate) fn one_letter_off(name: &str, typed: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let typed: Vec<char> = typed.chars().collect();
    if typed.len() < 5 || name.len() < 5 || name.len() + 1 < typed.len() {
        return false;
    }
    // The start of a longer name, still being typed.
    if name.len() >= typed.len() && typed.iter().zip(&name).filter(|(a, b)| a != b).count() <= 1 {
        return true;
    }
    // The whole name: one typed letter is wrong, and one may be missing too (`antropik`).
    name.len() <= typed.len() + 1
        && (0..typed.len()).any(|skip| {
            let mut rest = name.iter();
            typed.iter().enumerate().filter(|&(i, _)| i != skip).all(|(_, c)| rest.any(|n| n == c))
        })
}

/// How a list row answers to a mistyped name: `Some(false)` when only hyphens, dots or spaces
/// differ, `Some(true)` when a letter does too. The row's name is its first column; text after
/// a tab holds the other names it is found by.
pub(crate) fn name_match(label: &str, query: &str) -> Option<bool> {
    let typed = squeeze(query);
    if typed.is_empty() || query.trim_start().starts_with("re:") || query.contains('"') {
        return None;
    }
    let (shown, hidden) = label.split_once('\t').unwrap_or((label, ""));
    let name = shown.split("  ").next().unwrap_or_default();
    let names: Vec<String> = std::iter::once(name)
        .chain(name.split_whitespace())
        .chain(hidden.split_whitespace().filter(|word| !word.contains("://")))
        .map(squeeze)
        .collect();
    if names.iter().any(|name| name.contains(&typed)) {
        return Some(false);
    }
    // An address is not a misspelt name.
    (!query.contains([':', '/']) && names.iter().any(|name| one_letter_off(name, &typed))).then_some(true)
}

/// Split Pi's fuzzy-filter query into lowercased tokens.
///
/// Pi trims with `String.prototype.trim` and splits on `[\s/]+`, so both halves
/// of a provider/model query are matched independently. Use [`score_tokens`]
/// with already-lowercased text to reproduce `fuzzyFilter`'s filtering.
pub fn tokens(query: &str) -> Vec<String> {
    query
        .trim_matches(typo::ecmascript_whitespace)
        .split(|c: char| typo::ecmascript_whitespace(c) || c == '/')
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Sum one Pi fuzzy score per lowercased token; `None` if any token misses.
/// `text` must already be lowercased, matching [`score_word`]'s contract.
pub fn score_tokens(text: &str, tokens: &[String]) -> Option<i64> {
    tokens.iter().try_fold(0i64, |score, token| {
        score_word(text, token).map(|word_score| score + word_score)
    })
}

/// Retain matching items in score order. Equal scores preserve source order.
pub(crate) fn fuzzy_filter<T>(
    items: impl IntoIterator<Item = T>,
    query: &str,
    get_text: impl Fn(&T) -> String,
) -> Vec<T> {
    let tokens = tokens(query);
    if tokens.is_empty() {
        return items.into_iter().collect();
    }
    let mut scored = Vec::new();
    for item in items {
        if let Some(score) = score_tokens(&get_text(&item).to_lowercase(), &tokens) {
            scored.push((score, item));
        }
    }
    scored.sort_by_key(|(score, _)| *score);
    scored.into_iter().map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgives_one_slip_only_when_nothing_matches() {
        let texts = ["claude-sonnet", "mistral large", "openai gpt"];
        let meant = |query: &str| forgive(query, texts.into_iter());
        assert_eq!(meant("cluade"), "claude");
        assert_eq!(meant("mistrel"), "mistral");
        assert_eq!(meant("open-ai"), "openai");
        assert_eq!(meant("sonnet"), "sonnet");
        assert_eq!(meant("gtp"), "gtp");
        assert_eq!(meant("re:cluade"), "re:cluade");
    }

    fn fuzzy_match(query: &str, text: &str) -> (bool, Option<i64>) {
        let query = query.to_lowercase();
        let text = text.to_lowercase();
        match score_word(&text, &query) {
            Some(score) => (true, Some(score)),
            None => (false, None),
        }
    }

    // Match and ordering cases from Pi v1.0.0, packages/tui/test/fuzzy.test.ts.
    #[test]
    fn upstream_matching_and_ranking_cases() {
        assert_eq!(score_word("anything", ""), Some(0));
        assert_eq!(score_word("short", "longquery"), None);
        assert!(score_word("test", "test").unwrap() < 0);
        assert!(score_word("axbxc", "abc").is_some());
        assert_eq!(score_word("cba", "abc"), None);
        assert!(score_word("foobar", "foo").unwrap() < score_word("f_o_o_bar", "foo").unwrap());
        assert!(score_word("foo-bar", "fb").unwrap() < score_word("afbx", "fb").unwrap());
        assert!(score_word("gpt-5.2-codex", "codex52").is_some());
    }

    // One test per pinned title below. The adapter folds inputs like
    // fuzzyFilter and drives the production tokens() + score_tokens() path.
    #[test]
    fn upstream_match_empty_query_matches_everything_with_score_0() {
        let title = "empty query matches everything with score 0";
        let (matches, score) = fuzzy_match("", "anything");
        assert!(matches, "{title}");
        assert_eq!(score, Some(0), "{title}");
    }

    #[test]
    fn upstream_match_query_longer_than_text_does_not_match() {
        let title = "query longer than text does not match";
        let (matches, score) = fuzzy_match("longquery", "short");
        assert!(!matches, "{title}");
        assert_eq!(score, None, "{title}");
    }

    #[test]
    fn upstream_match_exact_match_has_good_score() {
        let title = "exact match has good score";
        let (matches, score) = fuzzy_match("test", "test");
        assert!(matches, "{title}");
        assert!(score.unwrap() < 0, "{title}");
    }

    #[test]
    fn upstream_match_characters_must_appear_in_order() {
        let title = "characters must appear in order";
        assert!(fuzzy_match("abc", "aXbXc").0, "{title}: in order");
        assert!(!fuzzy_match("abc", "cba").0, "{title}: out of order");
    }

    #[test]
    fn upstream_match_case_insensitive_matching() {
        let title = "case insensitive matching";
        let upper_query = fuzzy_match("ABC", "abc");
        let upper_text = fuzzy_match("abc", "ABC");
        assert!(upper_query.0, "{title}: ABC against abc");
        assert!(upper_text.0, "{title}: abc against ABC");
        assert_eq!(upper_query.1, upper_text.1, "{title}: symmetric folding");
    }

    #[test]
    fn upstream_match_consecutive_matches_score_better_than_scattered_matches() {
        let title = "consecutive matches score better than scattered matches";
        let consecutive = fuzzy_match("foo", "foobar");
        let scattered = fuzzy_match("foo", "f_o_o_bar");
        assert!(consecutive.0, "{title}: consecutive matches");
        assert!(scattered.0, "{title}: scattered matches");
        assert!(consecutive.1 < scattered.1, "{title}");
    }

    #[test]
    fn upstream_match_word_boundary_matches_score_better() {
        let title = "word boundary matches score better";
        let at_boundary = fuzzy_match("fb", "foo-bar");
        let not_at_boundary = fuzzy_match("fb", "afbx");
        assert!(at_boundary.0, "{title}: boundary matches");
        assert!(not_at_boundary.0, "{title}: interior matches");
        assert!(at_boundary.1 < not_at_boundary.1, "{title}");
    }

    #[test]
    fn upstream_match_matches_swapped_alpha_numeric_tokens() {
        let title = "matches swapped alpha numeric tokens";
        assert!(fuzzy_match("codex52", "gpt-5.2-codex").0, "{title}");
    }

    #[test]
    fn upstream_filter_empty_query_returns_all_items_unchanged() {
        let title = "empty query returns all items unchanged";
        let items = ["apple", "banana", "cherry"];
        assert_eq!(
            fuzzy_filter(items.iter().cloned(), "", |item| (*item).into()),
            items,
            "{title}"
        );
    }

    #[test]
    fn upstream_filter_filters_out_non_matching_items() {
        let title = "filters out non-matching items";
        let items = ["apple", "banana", "cherry"];
        let result = fuzzy_filter(items.iter().cloned(), "an", |item| (*item).into());
        assert_eq!(result, ["banana"], "{title}");
    }

    #[test]
    fn upstream_filter_sorts_results_by_match_quality() {
        let title = "sorts results by match quality";
        let items = ["a_p_p", "app", "application"];
        let result = fuzzy_filter(items.iter().cloned(), "app", |item| (*item).into());
        assert_eq!(result, ["app", "application", "a_p_p"], "{title}");
    }

    #[test]
    fn upstream_filter_prioritizes_exact_matches_over_longer_prefix_matches() {
        let title = "prioritizes exact matches over longer prefix matches";
        let items = ["clone", "cl"];
        let result = fuzzy_filter(items.iter().cloned(), "cl", |item| (*item).into());
        assert_eq!(result, ["cl", "clone"], "{title}");
    }

    #[test]
    fn upstream_filter_works_with_custom_get_text_function() {
        let title = "works with custom getText function";
        #[derive(Clone)]
        struct Item {
            name: &'static str,
            _id: u8,
        }
        let items = [
            Item {
                name: "foo",
                _id: 1,
            },
            Item {
                name: "bar",
                _id: 2,
            },
            Item {
                name: "foobar",
                _id: 3,
            },
        ];
        let result = fuzzy_filter(items.iter().cloned(), "foo", |item| item.name.into());
        assert_eq!(
            result.iter().map(|item| item.name).collect::<Vec<_>>(),
            ["foo", "foobar"],
            "{title}"
        );
    }

    #[test]
    fn upstream_filter_matches_slash_separated_provider_model_queries_against_reordered_text() {
        let title = "matches slash-separated provider/model queries against reordered text";
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Model {
            id: &'static str,
            provider: &'static str,
        }
        let item = Model {
            id: "gpt-5.5",
            provider: "openai-codex",
        };
        let result = fuzzy_filter([item.clone()], "openai-codex/gpt-5.5", |model| {
            format!("{} {}", model.id, model.provider)
        });
        assert_eq!(result, [item], "{title}");
    }

    #[test]
    fn upstream_match_scores_match_pinned_tenths() {
        let cases = [
            ("", "anything", Some(0)),
            ("longquery", "short", None),
            ("test", "test", Some(-1594)),
            ("abc", "aXbXc", Some(-104)),
            ("abc", "cba", None),
            ("ABC", "abc", Some(-1397)),
            ("abc", "ABC", Some(-1397)),
            ("foo", "foobar", Some(-397)),
            ("foo", "f_o_o_bar", Some(-304)),
            ("fb", "foo-bar", Some(-186)),
            ("fb", "afbx", Some(-47)),
            ("codex52", "gpt-5.2-codex", Some(-650)),
        ];
        for (query, text, expected) in cases {
            assert_eq!(
                fuzzy_match(query, text).1,
                expected,
                "score for {query:?} against {text:?}"
            );
        }
    }

    #[test]
    fn upstream_filter_scores_match_pinned_tenths() {
        let cases = [
            ("an", "banana", Some(-47)),
            ("app", "app", Some(-1397)),
            ("app", "application", Some(-397)),
            ("app", "a_p_p", Some(-304)),
            ("cl", "cl", Some(-1249)),
            ("cl", "clone", Some(-249)),
            ("foo", "foo", Some(-1397)),
            ("foo", "foobar", Some(-397)),
            ("openai-codex/gpt-5.5", "gpt-5.5 openai-codex", Some(-5017)),
        ];
        for (query, text, expected) in cases {
            let tokens = tokens(query);
            assert_eq!(
                score_tokens(&text.to_lowercase(), &tokens),
                expected,
                "filter score for {query:?} against {text:?}"
            );
        }
    }

    #[test]
    fn tokens_fold_and_split_whitespace_and_slashes_like_pi() {
        assert_eq!(tokens(""), Vec::<String>::new());
        assert_eq!(tokens(" / \t "), Vec::<String>::new());
        assert_eq!(tokens(" / FiXtUrE / beta123 /"), ["fixture", "beta123"]);
        assert_eq!(tokens("beta123 / FIXTURE"), ["beta123", "fixture"]);
        // ECMAScript trim includes FEFF but not NEL; score_word uses the same rule.
        assert_eq!(tokens("\u{feff}ABC\u{feff}"), ["abc"]);
        assert_eq!(tokens("a\u{85}b"), ["a\u{85}b"]);
    }

    #[test]
    fn scores_positions_and_consecutive_matches_in_utf16_units() {
        // In Pi the surrogate pair occupies two match positions, followed by the slash.
        assert_eq!(score_word("😀/a", "a"), Some(-97));
        assert_eq!(score_word("😀", "😀"), Some(-1249));
        assert_eq!(score_word("", ""), Some(0));
        assert_eq!(score_word("a\u{feff}x", "x"), Some(-98));
        assert_eq!(score_word("a\u{85}x", "x"), Some(2));
    }
}

#[cfg(test)]
mod name_match_tests {
    use super::name_match;

    #[test]
    fn punctuation_and_one_wrong_letter_still_find_a_provider() {
        let deepseek = "DeepSeek   API key\tdeepseek DeepSeek ";
        let mistral = "Mistral   API key\tmistral Mistral ";
        let anthropic = "Anthropic / Claude   account or key\tanthropic Anthropic claude";
        let google = "Google / Gemini   API key\tgoogle Google gemini";
        assert_eq!(name_match(deepseek, "deep-seek"), Some(false));
        assert_eq!(name_match(deepseek, "deep seek"), Some(false));
        assert_eq!(name_match(deepseek, "Deep.Seek"), Some(false));
        assert_eq!(name_match(mistral, "mistrel"), Some(true));
        assert_eq!(name_match(anthropic, "antropik"), Some(true));
        assert_eq!(name_match(google, "gemeni"), Some(true));
        assert_eq!(name_match("xAI   API key\txai", "x.ai"), Some(false));
        // Short names and unrelated words stay unmatched.
        assert_eq!(name_match("Groq   API key\tgroq", "grok"), None);
        assert_eq!(name_match(mistral, "zzzzzz"), None);
        assert_eq!(name_match(mistral, "mixtrel"), None);
        assert_eq!(name_match(mistral, "http://mistrel"), None);
    }
}
