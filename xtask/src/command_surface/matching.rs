// Shared interactive and source guidance policy.
use std::collections::BTreeSet;

pub(super) const REMOVED: &[&str] = &[
    "azami report",
    "azami inbox",
    "member current",
    "team seat",
    "run start",
    "run status",
    "run seat",
    "run end",
    "run panes",
    "task reports",
    "member self",
    "member coordinator",
    "task report",
];
const FLAGS: &[&str] = &["--run", "--as-member", "--as-team", "--vacate", "--reseat"];

pub(super) fn words(text: &str) -> Vec<(usize, usize, &str)> {
    let mut result = Vec::new();
    let mut start = None;
    for (offset, c) in text.char_indices() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
            start.get_or_insert(offset);
        } else if let Some(begin) = start.take() {
            result.push((begin, offset, &text[begin..offset]));
        }
    }
    if let Some(begin) = start {
        result.push((begin, text.len(), &text[begin..]));
    }
    result
}

pub(super) fn matches(text: &str, command_context: bool) -> BTreeSet<&'static str> {
    let tokens = words(text);
    let mut found = BTreeSet::new();
    if text.contains("<RUN>") {
        found.insert("<RUN>");
    }
    if text.trim() == "Run" || text.contains("\"Run\"") {
        found.insert("Run");
    }
    for &flag in FLAGS {
        if tokens.iter().any(|token| token.2 == flag) {
            found.insert(flag);
        }
    }
    let separated = |left: &(usize, usize, &str), right: &(usize, usize, &str)| {
        text[left.1..right.0].chars().all(char::is_whitespace)
    };
    for &form in REMOVED {
        let pattern: Vec<_> = form.split_whitespace().collect();
        for (index, window) in tokens.windows(pattern.len()).enumerate() {
            if window
                .iter()
                .map(|token| token.2)
                .eq(pattern.iter().copied())
                && window.windows(2).all(|pair| separated(&pair[0], &pair[1]))
                && (form.starts_with("azami ")
                    || command_context
                    || (index > 0
                        && tokens[index - 1].2 == "azami"
                        && separated(&tokens[index - 1], &tokens[index])))
            {
                found.insert(form);
            }
        }
    }
    found
}

pub(super) fn scan_presentation(text: &str, found: &mut BTreeSet<&'static str>) {
    if !found.contains("azami inbox")
        && words(text)
            .iter()
            .any(|&(start, _, token)| token == "inbox" && !text[..start].ends_with('$'))
    {
        found.insert("inbox");
    }
}

pub(super) fn rendered_line_forms(line: &str) -> BTreeSet<&'static str> {
    let mut forms = matches(line, true);
    scan_presentation(line, &mut forms);
    let tokens = words(line);
    if tokens.iter().enumerate().any(|(index, token)| {
        token.2 == "Run" && tokens.get(index + 1).is_none_or(|next| next.2 != "azami")
    }) {
        forms.insert("Run");
    }
    forms
}
