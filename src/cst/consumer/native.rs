//! Lexical recognition of opaque native bodies. No foreign statement is parsed
//! as Corbo. Interpolations and their source locations are built once here and
//! retained in the CST for all later stages.
use super::*;

pub(super) const BODY_PATTERN: &str = "native block body";
pub(super) const BODY_TOKEN: &str = "__native_body";

pub(super) fn uses_body(node: &grammar::Node) -> bool {
    match node {
        Node::SpecialSequence(s) => s.trim() == BODY_PATTERN,
        Node::OneOf(n)
        | Node::Group(n)
        | Node::Optional(n)
        | Node::Repeated(n)
        | Node::Sequence(n) => n.iter().any(uses_body),
        Node::Except(a, b) => a.iter().chain(b).any(uses_body),
        _ => false,
    }
}
fn at(chars: &[cst::Char], start: usize, text: &str) -> bool {
    text.chars()
        .enumerate()
        .all(|(i, c)| chars.get(start + i).is_some_and(|v| v.value == c))
}
fn error(chars: &[cst::Char], start: usize, message: &str) -> ParseError {
    let c = &chars[start.min(chars.len() - 1)];
    ParseError::NativeSyntax {
        start: c.start,
        end: c.end,
        message: message.into(),
    }
}
fn word(chars: &[cst::Char], start: usize, end: usize, name: &str) -> cst::Node {
    let c = &chars[start];
    cst::Node::Word(cst::Word {
        production_name: name.into(),
        value: chars[start..end].iter().map(|c| c.value).collect(),
        start: c.start,
        end: chars[end - 1].end,
        line: c.line,
        column: c.column,
    })
}
fn tree(
    chars: &[cst::Char],
    start: usize,
    end: usize,
    name: &str,
    nodes: Vec<cst::Node>,
) -> cst::Node {
    let c = &chars[start];
    cst::Node::Tree(cst::Tree {
        production_name: name.into(),
        subtrees: nodes.into(),
        start: c.start,
        end: chars[end - 1].end,
        line: c.line,
        column: c.column,
    })
}
fn quoted(chars: &[cst::Char], start: usize) -> Result<usize, ParseError> {
    let quote = chars[start].value;
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i].value == '\\' {
            i += 2;
        } else if chars[i].value == quote {
            return Ok(i + 1);
        } else {
            i += 1;
        }
    }
    Err(error(chars, start, "unterminated native quoted text"))
}
// Skip strings/comments as complete lexical units. Their braces and ${...}
// belong to the foreign language, not Corbo interpolation or block structure.
fn opaque_end(chars: &[cst::Char], i: usize) -> Result<Option<usize>, ParseError> {
    if at(chars, i, "//") {
        let mut end = i + 2;
        while end < chars.len() {
            if chars[end].value == '\\' && chars.get(end + 1).is_some_and(|c| c.value == '\n') {
                end += 2;
            } else if chars[end].value == '\n' {
                break;
            } else {
                end += 1;
            }
        }
        return Ok(Some(end));
    }
    if at(chars, i, "/*") {
        let mut end = i + 2;
        while end < chars.len() {
            if at(chars, end, "*/") {
                return Ok(Some(end + 2));
            }
            end += 1;
        }
        return Err(error(chars, i, "unterminated native block comment"));
    }
    if at(chars, i, "R\"") {
        let mut open = i + 2;
        while open < chars.len() && open - i <= 18 && chars[open].value != '(' {
            if chars[open].value.is_whitespace() || matches!(chars[open].value, ')' | '\\') {
                break;
            }
            open += 1;
        }
        if chars.get(open).is_some_and(|c| c.value == '(') {
            let delimiter: String = chars[i + 2..open].iter().map(|c| c.value).collect();
            let close = format!("){delimiter}\"");
            let mut end = open + 1;
            while end < chars.len() {
                if at(chars, end, &close) {
                    return Ok(Some(end + close.chars().count()));
                }
                end += 1;
            }
            return Err(error(chars, i, "unterminated native raw string"));
        }
    }
    let c = chars[i].value;
    let digit_separator = c == '\''
        && i > 0
        && chars[i - 1].value.is_ascii_alphanumeric()
        && chars
            .get(i + 1)
            .is_some_and(|v| v.value.is_ascii_alphanumeric());
    if c == '"' || (c == '\'' && !digit_separator) {
        return quoted(chars, i).map(Some);
    }
    Ok(None)
}

/// Returns the native body only; the surrounding @language/includes header is
/// still recognized by the normal grammar and consumers.
pub(super) fn body_at(
    chars: &[cst::Char],
    start: usize,
) -> Result<Option<(usize, usize, cst::Node)>, ParseError> {
    if !at(chars, start, "@") {
        return Ok(None);
    }
    let length = ["c++", "asm", "c"]
        .into_iter()
        .find(|s| at(chars, start + 1, s))
        .map(str::len);
    let Some(length) = length else {
        return Ok(None);
    };
    let mut i = start + 1 + length;
    if chars
        .get(i)
        .is_some_and(|c| c.value.is_ascii_alphanumeric() || c.value == '_')
    {
        return Ok(None);
    }
    while chars.get(i).is_some_and(|c| c.value.is_whitespace()) {
        i += 1;
    }
    if chars.get(i).is_some_and(|c| c.value == '(') {
        let mut depth = 1;
        i += 1;
        while i < chars.len() && depth != 0 {
            if let Some(end) = opaque_end(chars, i)? {
                i = end;
                continue;
            }
            match chars[i].value {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return Err(error(chars, start, "unterminated native header"));
        }
        while chars.get(i).is_some_and(|c| c.value.is_whitespace()) {
            i += 1;
        }
    }
    if !chars.get(i).is_some_and(|c| c.value == '{') {
        return Ok(None);
    }
    let body_start = i;
    let mut children = vec![];
    let mut fragment = i;
    let mut depth = 1;
    i += 1;
    while i < chars.len() {
        if let Some(end) = opaque_end(chars, i)? {
            i = end;
            continue;
        }
        if at(chars, i, "${") {
            if fragment < i {
                children.push(word(chars, fragment, i, "__native_text"));
            }
            let begin = i;
            i += 2;
            let name = i;
            if !chars
                .get(i)
                .is_some_and(|c| c.value.is_ascii_alphabetic() || c.value == '_')
            {
                return Err(error(
                    chars,
                    begin,
                    "native operand must name a Corbo binding",
                ));
            }
            while chars
                .get(i)
                .is_some_and(|c| c.value.is_ascii_alphanumeric() || c.value == '_')
            {
                i += 1;
            }
            if !chars.get(i).is_some_and(|c| c.value == '}') {
                return Err(error(chars, begin, "native operand must be ${name}"));
            }
            let spelling = word(chars, name, i, "NAME");
            i += 1;
            children.push(tree(
                chars,
                begin,
                i,
                "__native_operand",
                vec![
                    cst::Node::Char(chars[begin].clone()),
                    cst::Node::Char(chars[begin + 1].clone()),
                    spelling,
                    cst::Node::Char(chars[i - 1].clone()),
                ],
            ));
            fragment = i;
            continue;
        }
        match chars[i].value {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    i += 1;
                    if fragment < i {
                        children.push(word(chars, fragment, i, "__native_text"));
                    }
                    return Ok(Some((
                        body_start,
                        i,
                        tree(chars, body_start, i, BODY_TOKEN, children),
                    )));
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(error(chars, body_start, "unterminated native body"))
}
