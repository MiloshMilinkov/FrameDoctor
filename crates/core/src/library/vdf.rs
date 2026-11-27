//! Valve KeyValues (VDF) text format: quoted keys and values, nested braces, `//` comments.

#[derive(Debug, Clone, PartialEq)]
pub enum VdfNode {
    Str(String),
    Obj(Vec<(String, VdfNode)>),
}

impl VdfNode {
    /// Child by key, case-insensitive (Steam writes keys in varying case).
    pub fn get(&self, key: &str) -> Option<&VdfNode> {
        match self {
            VdfNode::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            VdfNode::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfNode::Str(s) => Some(s),
            VdfNode::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, VdfNode)] {
        match self {
            VdfNode::Obj(items) => items,
            VdfNode::Str(_) => &[],
        }
    }
}

enum Token {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => return Err("unterminated escape".into()),
                        },
                        Some(ch) => s.push(ch),
                        None => return Err("unterminated string".into()),
                    }
                }
                out.push(Token::Str(s));
            }
            c if c.is_whitespace() => {}
            other => return Err(format!("unexpected character {other:?}")),
        }
    }
    Ok(out)
}

fn parse_items(tokens: &[Token], pos: &mut usize, nested: bool) -> Result<Vec<(String, VdfNode)>, String> {
    let mut items = Vec::new();
    loop {
        match tokens.get(*pos) {
            None if nested => return Err("missing closing brace".into()),
            None => return Ok(items),
            Some(Token::Close) if nested => {
                *pos += 1;
                return Ok(items);
            }
            Some(Token::Close) | Some(Token::Open) => return Err("expected a key".into()),
            Some(Token::Str(key)) => {
                *pos += 1;
                let value = match tokens.get(*pos) {
                    Some(Token::Str(v)) => {
                        *pos += 1;
                        VdfNode::Str(v.clone())
                    }
                    Some(Token::Open) => {
                        *pos += 1;
                        VdfNode::Obj(parse_items(tokens, pos, true)?)
                    }
                    _ => return Err(format!("missing value for {key:?}")),
                };
                items.push((key.clone(), value));
            }
        }
    }
}

/// Parses a whole VDF document into an object node.
pub fn parse(text: &str) -> Result<VdfNode, String> {
    let tokens = tokenize(text)?;
    let mut pos = 0;
    Ok(VdfNode::Obj(parse_items(&tokens, &mut pos, false)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_objects_and_escapes() {
        let text = "\"a\" { \"b\" \"C:\\\\x\\\\y\" \"q\" \"say \\\"hi\\\"\" // note\n \"c\" { \"d\" \"1\" } }";
        let root = parse(text).unwrap();
        let a = root.get("a").unwrap();
        assert_eq!(a.get("b").and_then(VdfNode::as_str), Some(r"C:\x\y"));
        assert_eq!(a.get("q").and_then(VdfNode::as_str), Some("say \"hi\""));
        assert_eq!(a.get("c").and_then(|c| c.get("d")).and_then(VdfNode::as_str), Some("1"));
        assert_eq!(a.get("B").and_then(VdfNode::as_str), Some(r"C:\x\y"), "keys are case-insensitive");
    }

    #[test]
    fn unbalanced_is_error() {
        assert!(parse("\"a\" { \"b\" \"c\"").is_err());
        assert!(parse("\"a\" \"unterminated").is_err());
    }
}
