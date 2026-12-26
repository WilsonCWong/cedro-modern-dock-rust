//! Lenient JSON reader for `theme.json`: allows `//` and `/* */` comments,
//! trailing commas, and keeps number literals distinguishable (integer vs
//! decimal) so the theme parser can reject decimals where an integer is
//! expected, exactly like the .NET parser.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number { value: f64, is_int: bool },
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn type_name(&self) -> &'static str {
        match self {
            Json::Null => "null",
            Json::Bool(_) => "boolean",
            Json::Number { .. } => "number",
            Json::String(_) => "string",
            Json::Array(_) => "array",
            Json::Object(_) => "object",
        }
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

const MAX_DEPTH: usize = 64;

pub fn parse(input: &str) -> Result<Json, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut p = Parser {
        chars: input.chars().collect(),
        pos: 0,
    };
    p.skip_ws();
    let value = p.parse_value(0)?;
    p.skip_ws();
    if p.pos < p.chars.len() {
        return Err(p.err("unexpected trailing content"));
    }
    Ok(value)
}

impl Parser {
    fn err(&self, msg: &str) -> String {
        format!("{msg} at line {}, column {}", self.line(), self.col())
    }
    fn line(&self) -> usize {
        self.chars[..self.pos.min(self.chars.len())]
            .iter()
            .filter(|&&c| c == '\n')
            .count()
            + 1
    }
    fn col(&self) -> usize {
        let start = self.chars[..self.pos.min(self.chars.len())]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        self.pos.saturating_sub(start) + 1
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            while matches!(self.peek(), Some(c) if c.is_whitespace() || c == '\u{feff}') {
                self.pos += 1;
            }
            if self.peek() == Some('/') {
                match self.chars.get(self.pos + 1).copied() {
                    Some('/') => {
                        self.pos += 2;
                        while let Some(c) = self.peek() {
                            self.pos += 1;
                            if c == '\n' {
                                break;
                            }
                        }
                        continue;
                    }
                    Some('*') => {
                        self.pos += 2;
                        let mut closed = false;
                        while self.pos + 1 < self.chars.len() {
                            if self.chars[self.pos] == '*' && self.chars[self.pos + 1] == '/' {
                                self.pos += 2;
                                closed = true;
                                break;
                            }
                            self.pos += 1;
                        }
                        if !closed {
                            self.pos = self.chars.len();
                        }
                        // An unterminated block comment is caught by the caller
                        // (end of input before a value or closing bracket).
                        continue;
                    }
                    _ => {}
                }
            }
            break;
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err(self.err("nesting too deep"));
        }
        self.skip_ws();
        match self.peek() {
            None => Err(self.err("unexpected end of JSON")),
            Some('{') => self.parse_object(depth),
            Some('[') => self.parse_array(depth),
            Some('"') => Ok(Json::String(self.parse_string()?)),
            Some('t') => {
                self.expect_keyword("true")?;
                Ok(Json::Bool(true))
            }
            Some('f') => {
                self.expect_keyword("false")?;
                Ok(Json::Bool(false))
            }
            Some('n') => {
                self.expect_keyword("null")?;
                Ok(Json::Null)
            }
            Some(c) if c == '-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(self.err(&format!("unexpected character '{c}'"))),
        }
    }

    fn expect_keyword(&mut self, kw: &str) -> Result<(), String> {
        for expected in kw.chars() {
            if self.peek() != Some(expected) {
                return Err(self.err("invalid literal"));
            }
            self.pos += 1;
        }
        Ok(())
    }

    fn parse_object(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // {
        let mut fields: Vec<(String, Json)> = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    return Ok(Json::Object(fields));
                }
                Some('"') => {
                    let key = self.parse_string()?;
                    self.skip_ws();
                    if self.peek() != Some(':') {
                        return Err(self.err("expected ':'"));
                    }
                    self.pos += 1;
                    let value = self.parse_value(depth + 1)?;
                    fields.push((key, value));
                    self.skip_ws();
                    match self.peek() {
                        Some(',') => {
                            self.pos += 1;
                            // trailing comma allowed
                        }
                        Some('}') => {
                            self.pos += 1;
                            return Ok(Json::Object(fields));
                        }
                        _ => return Err(self.err("expected ',' or '}'")),
                    }
                }
                _ => return Err(self.err("expected property name or '}'")),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Json, String> {
        self.pos += 1; // [
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                Some(_) => {
                    items.push(self.parse_value(depth + 1)?);
                    self.skip_ws();
                    match self.peek() {
                        Some(',') => {
                            self.pos += 1;
                        }
                        Some(']') => {
                            self.pos += 1;
                            return Ok(Json::Array(items));
                        }
                        _ => return Err(self.err("expected ',' or ']'")),
                    }
                }
                None => return Err(self.err("unexpected end of array")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(self.err("unterminated string"));
            };
            self.pos += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.peek() else {
                        return Err(self.err("unterminated escape"));
                    };
                    self.pos += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let code = self.read_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                // surrogate pair
                                if self.peek() == Some('\\') && self.chars.get(self.pos + 1) == Some(&'u') {
                                    self.pos += 2;
                                    let low = self.read_hex4()?;
                                    if !(0xDC00..=0xDFFF).contains(&low) {
                                        return Err(self.err("invalid surrogate pair"));
                                    }
                                    let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    match char::from_u32(combined) {
                                        Some(ch) => out.push(ch),
                                        None => return Err(self.err("invalid unicode escape")),
                                    }
                                } else {
                                    return Err(self.err("invalid surrogate pair"));
                                }
                            } else if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            } else {
                                return Err(self.err("invalid unicode escape"));
                            }
                        }
                        _ => return Err(self.err("invalid escape sequence")),
                    }
                }
                c if (c as u32) < 0x20 => return Err(self.err("control character in string")),
                c => out.push(c),
            }
        }
    }

    fn read_hex4(&mut self) -> Result<u32, String> {
        let mut v = 0u32;
        for _ in 0..4 {
            let Some(c) = self.peek() else {
                return Err(self.err("unterminated unicode escape"));
            };
            let Some(d) = c.to_digit(16) else {
                return Err(self.err("invalid unicode escape"));
            };
            v = v * 16 + d;
            self.pos += 1;
        }
        Ok(v)
    }

    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        match self.peek() {
            Some('0') => {
                self.pos += 1;
            }
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.err("invalid number")),
        }
        let mut is_int = true;
        if self.peek() == Some('.') {
            is_int = false;
            self.pos += 1;
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err("invalid number"));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_int = false;
            self.pos += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                return Err(self.err("invalid number"));
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let value: f64 = text.parse().map_err(|_| self.err("invalid number"))?;
        if !value.is_finite() {
            return Err(self.err("number out of range"));
        }
        Ok(Json::Number { value, is_int })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comments_and_trailing_commas() {
        let v = parse("{ // c\n \"ID\": \"abc\", /* x */ \"n\": [1, 2,], \"f\": 1.5, \"e\": 1e2, }").unwrap();
        match v {
            Json::Object(fields) => {
                assert_eq!(fields.len(), 4);
                assert_eq!(fields[0].1, Json::String("abc".into()));
                assert_eq!(fields[1].1, Json::Array(vec![Json::Number { value: 1.0, is_int: true }, Json::Number { value: 2.0, is_int: true }]));
                assert_eq!(fields[2].1, Json::Number { value: 1.5, is_int: false });
                assert_eq!(fields[3].1, Json::Number { value: 100.0, is_int: false });
            }
            _ => panic!(),
        }
    }

    #[test]
    fn rejects_malformed_input() {
        for bad in ["", "not json", "{ \"id\": \"abc\", ", "[]]", "{ a: 1 }", "{ \"a\": 01 }", "\"unterminated"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn unescapes_strings() {
        let v = parse(r#""a\u0041\n\t\"\\\/\ud83d\ude00""#).unwrap();
        assert_eq!(v, Json::String("aA\n\t\"\\/😀".into()));
    }
}
