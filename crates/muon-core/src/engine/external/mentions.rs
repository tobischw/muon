//! Finding @-mentions in a user message.

/// What `@agent` addresses: the thread's own agent.
pub const THREAD_AGENT: &str = "agent";

/// Who a message mentions.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Mentions {
    /// Indexes into the candidates, in the order first mentioned.
    pub external: Vec<usize>,
    /// `@agent` was mentioned too.
    pub thread_agent: bool,
}

/// Find `@<name>` for each candidate's names (case-insensitive for ASCII),
/// where the `@` starts a word (so `a@b.com` isn't a mention) and the name
/// ends one. The longest name wins when several match at one place.
pub fn parse(text: &str, candidates: &[Vec<&str>]) -> Mentions {
    let mut mentions = Mentions::default();
    for (at, _) in text.match_indices('@') {
        let starts_word = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '@')));
        if !starts_word {
            continue;
        }
        let rest = &text[at + 1..];
        let found = candidates
            .iter()
            .enumerate()
            .flat_map(|(i, names)| names.iter().map(move |name| (Some(i), *name)))
            .chain(std::iter::once((None, THREAD_AGENT)))
            .filter(|(_, name)| names_match(rest, name))
            .max_by_key(|(_, name)| name.len());
        match found {
            Some((Some(i), _)) if !mentions.external.contains(&i) => mentions.external.push(i),
            Some((None, _)) => mentions.thread_agent = true,
            _ => {}
        }
    }
    mentions
}

fn names_match(rest: &str, name: &str) -> bool {
    let Some(head) = rest.get(..name.len()).filter(|_| !name.is_empty()) else {
        return false;
    };
    head.eq_ignore_ascii_case(name)
        && rest[name.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidates() -> Vec<Vec<&'static str>> {
        vec![
            vec!["River", "river"],
            vec!["Mika", "mika"],
            vec!["Mika Lee", "mika-lee"],
        ]
    }

    #[test]
    fn finds_mentions_in_order() {
        let m = parse("@mika and @River, what do you think?", &candidates());
        assert_eq!(m.external, vec![1, 0]);
        assert!(!m.thread_agent);
    }

    #[test]
    fn ignores_emails_partial_words_and_repeats() {
        let m = parse("mail mika@river.com, @Rivers, @river @RIVER", &candidates());
        assert_eq!(m.external, vec![0]);
    }

    #[test]
    fn prefers_the_longest_name_and_sees_the_thread_agent() {
        let m = parse("@Mika Lee and @agent: go", &candidates());
        assert_eq!(m.external, vec![2]);
        assert!(m.thread_agent);
        assert_eq!(
            parse("no mentions here", &candidates()),
            Mentions::default()
        );
        assert_eq!(parse("@é @", &candidates()), Mentions::default());
    }
}
