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

#[cfg(test)]
mod tests {
    use super::*;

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
