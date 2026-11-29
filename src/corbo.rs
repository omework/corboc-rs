use std::{
    collections::{HashMap, HashSet},
    fmt::Display,
};

// todo: use source[x..y] for token content

struct CharsTrack {
    delimiter: char,
    started: bool,
    closed: bool,
    last_escaped: bool,
    invalid_espace: bool,
}

impl CharsTrack {
    fn is_char(&self) -> bool {
        self.delimiter == '\''
    }

    fn is_starting_char(&self, c: &char) -> bool {
        c == &'"' || c == &'\''
    }

    fn is_escapable_char(&self, c: &char) -> bool {
        if self.is_char() {
            return ['n', 'r', 't', '0', '\\', '\''].contains(c);
        }
        return ['n', 'r', 't', '0', '"', '\\'].contains(c);
    }

    /*fn char_escapables(&self) -> [char; 6] {
        ['n', 'r', 't', '0', '\\', '\'']
    }

    fn str_escapables(&self) -> [char; 6] {
        ['n', 'r', 't', '0', '"', '\\']
    }*/
}

pub enum Value {
    Text(String),
    Float(String),
    Int(String),
}

pub const TOKENS: [(&str, TokenKind); 58] = [
    ("let", TokenKind::Let),
    ("\r", TokenKind::Lr),
    ("\n", TokenKind::Lf),
    ("mut", TokenKind::Mut),
    ("=", TokenKind::Assign),
    (";", TokenKind::Semicolon),
    ("use", TokenKind::Use),
    ("async", TokenKind::Async),
    ("(", TokenKind::LeftParen),
    (")", TokenKind::RightParen),
    ("&", TokenKind::AmperSand),
    (",", TokenKind::Comma),
    (":", TokenKind::Self2),
    ("u8", TokenKind::TypeU8),
    ("u16", TokenKind::TypeU16),
    ("u32", TokenKind::TypeU32),
    ("u64", TokenKind::TypeU64),
    ("i8", TokenKind::TypeI8),
    ("i16", TokenKind::TypeI16),
    ("i32", TokenKind::TypeI32),
    ("i64", TokenKind::TypeI64),
    ("isize", TokenKind::TypeISize),
    ("usize", TokenKind::TypeUSize),
    ("f32", TokenKind::TypeF32),
    ("f64", TokenKind::TypeF64),
    ("str", TokenKind::TypeSTR),
    ("bool", TokenKind::TypeBool),
    ("true", TokenKind::BoolTrue),
    ("false", TokenKind::BoolFalse),
    ("char", TokenKind::TypeChar),
    ("struct", TokenKind::TypeStruct),
    ("<", TokenKind::LessThan),
    (">", TokenKind::MoreThan),
    ("{", TokenKind::LeftBrace),
    ("}", TokenKind::RightBrace),
    (".", TokenKind::Dot),
    ("_", TokenKind::Underscore),
    ("+", TokenKind::Plus),
    ("-", TokenKind::Minus),
    ("*", TokenKind::Time),
    ("/", TokenKind::Slash),
    ("[", TokenKind::LeftBracket),
    ("]", TokenKind::RightBracket),
    ("#", TokenKind::Sharp),
    ("==", TokenKind::Equal),
    ("!=", TokenKind::NotEqual),
    (">=", TokenKind::GreaterEq),
    ("<=", TokenKind::LowerEq),
    ("&&", TokenKind::And),
    ("||", TokenKind::Or),
    ("+=", TokenKind::AssignAdd),
    ("-=", TokenKind::AssignSubstract),
    ("*=", TokenKind::AssignMultiply),
    ("/=", TokenKind::AssignDivide),
    ("%=", TokenKind::AssignRest),
    ("+=", TokenKind::AssignPower),
    ("**", TokenKind::Power),
    ("::", TokenKind::DoubleColon),
];

pub const BREAKING_CHARS: [char; 30] = [
    // Whitespace
    ' ', '\t', '\n', '\r', // Delimiters
    '(', ')', '{', '}', '[', ']', // Punctuation
    ',', ';', ':', '.', // Operators
    '=', '+', '-', '*', '/', '%', '<', '>', '!', '&', '|', '^', // Special characters
    '#', '@', '"', '\'',
];

pub const SPECIAL_SEQUENCE_START: [(char, char); 11] = [
    ('=', '='),
    ('!', '='),
    ('&', '&'),
    ('|', '|'),
    ('+', '='),
    ('-', '='),
    ('*', '='),
    ('/', '='),
    ('%', '='),
    ('*', '*'),
    (':', ':'),
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Let,
    Lf,
    Lr,
    Mut,
    Assign,
    Semicolon,
    Use,
    Async,
    LeftParen,
    RightParen,
    AmperSand,
    Colon,
    Comma,
    Self2,
    TypeU8,
    TypeU16,
    TypeU32,
    TypeU64,
    TypeI8,
    TypeI16,
    TypeI32,
    TypeI64,
    TypeISize,
    TypeUSize,
    TypeF32,
    TypeF64,
    TypeSTR,
    TypeBool,
    BoolTrue,
    BoolFalse,
    TypeChar,
    TypeStruct,
    LessThan,
    MoreThan,
    LeftBrace,
    RightBrace,
    Dot,
    Underscore,
    Plus,
    Minus,
    Time,
    Slash,
    LeftBracket,
    RightBracket,
    Sharp,
    Equal,
    NotEqual,
    GreaterEq,
    LowerEq,
    And,
    Or,
    AssignAdd,
    AssignSubstract,
    AssignMultiply,
    AssignDivide,
    AssignRest,
    Power,
    DoubleColon,
    AssignPower,
    Sequence,
    LitteralFloat,
    LitteralInt,
    LitteralText,
    LitteralChar,
    UnterminatedStringLiteral,
    InvalidEscapeSequence,
    InvalidChar,
    UnterminatedCharLiteral,
    Name,
    Const,
    TypeStructOrConst,
    SyntaxicalError,
}

impl Display for TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self == &Self::UnterminatedCharLiteral {
            return write!(f, "UnterminatedCharLiteral!");
        }

        if self == &Self::InvalidChar {
            return write!(f, "InvalidChar!");
        }

        if self == &Self::InvalidEscapeSequence {
            return write!(f, "InvalideEscapeSequence!");
        }

        if self == &Self::UnterminatedStringLiteral {
            return write!(f, "UnterminatedStringLiteral!");
        }

        let values: HashMap<TokenKind, &str> = TOKENS
            .iter()
            .map(|(word, token)| (token.clone(), *word))
            .collect();

        if let Some(value) = values.get(self) {
            return write!(f, "{}", value);
        }
        Ok(())
    }
}

pub struct Token {
    pub kind: TokenKind,
    pub word: Option<String>,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

impl Token {
    fn new(kind: TokenKind, word: Option<String>, start: usize, end: usize, line: usize, column: usize) -> Self {
        Token { kind, word, start, end, line, column}
    }
}

impl Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match &self.word {
            Some(t) => t.as_str(),
            None => ""
        };
        match self.kind {
            TokenKind::LitteralInt => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "int", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::LitteralFloat => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "float", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::LitteralText => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "text", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::LitteralChar => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "char", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::TypeStruct => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "struct", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::TypeStructOrConst => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "struct|const", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::Name => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "name", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::Const => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "const", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::SyntaxicalError => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "Syntax Error!", text, self.line, self.column, self.start, self.end);
            }
            TokenKind::Sequence => {
                return write!(f, "{}'{}'\nline={}, column={}, start={}, end={}", "seq", text, self.line, self.column, self.start, self.end);
            }
            _ => {
                return write!(f, "{}\nline={}, column={}, start={}, end={}", self.kind, self.line, self.column, self.start, self.end);
            }
        };
    }
}

pub struct Lexer<'a> {
    breaking_chars: HashSet<&'a char>,
    tokens: HashMap<&'a &'a str, &'a TokenKind>,
    source: String,
    cursor: usize,
    line: usize,
    column: usize,
    last_line_last_column: usize,
    last_sequence: Option<String>,
    token: Token
}

impl<'a> Lexer<'a> {

    pub fn new(source: &str) -> Self {
        let breaking_chars: HashSet<&char> = BREAKING_CHARS.iter().collect();

        let tokens = TOKENS.iter().map(|(word, token)| (word, token)).collect();

        Self {
            cursor: 0,
            source: source.into(),
            breaking_chars,
            tokens,
            last_sequence: None,
            line: 0,
            column: 0,
            last_line_last_column: 0,
            token: Token { 
                kind: TokenKind::Sequence, 
                word: None, 
                start: 0, end: 0, line: 0, column: 0 
            }
        }
    }

    pub fn last_sequence(&self) -> String {
        if let Some(seq) = &self.last_sequence {
            return seq.clone();
        }
        "".into()
    }

    fn is_char_at(&self, at: usize, c: &char) -> bool {
        match self.source.chars().nth(at) {
            Some(ch) => &ch == c,
            None => false,
        }
    }

    fn token_from_sequence(&self, seq: &str) -> TokenKind {
        if seq.is_empty() {
            return TokenKind::SyntaxicalError;
        }

        let first_char = seq.chars().nth(0).unwrap();
        if !first_char.is_ascii_alphabetic() {
            return TokenKind::SyntaxicalError;
        }

        let last_char = seq.chars().last().unwrap();
        if !last_char.is_ascii_alphanumeric() {
            return TokenKind::SyntaxicalError;
        }

        let mut all_alphanumeric = true;
        let mut all_uppercase = true;
        let mut contains_underscore = false;
        let mut contains_lowercase = false;

        let mut cursor: usize = 0;

        loop {
            match seq.chars().nth(cursor) {
                Some(c) => {
                    all_alphanumeric = all_alphanumeric && c.is_ascii_alphanumeric();
                    all_uppercase = all_uppercase && (c.is_uppercase() || c == '_');
                    contains_underscore = contains_underscore || c == '_';
                    contains_lowercase = contains_lowercase || c.is_lowercase();
                    //print!("{c} | lowercase={}, underscore={}, alphanumeric={}, uppercase={}\n", c.is_lowercase(), c == '_', c.is_alphanumeric(), c.is_uppercase());
                    cursor += 1;
                }
                None => break,
            };
        }

        //print!("! | lowercase={}, underscore={}, alphanumeric={}, uppercase={}\n", contains_lowercase, contains_underscore, all_alphanumeric, all_uppercase);
        if first_char.is_lowercase() {
            return TokenKind::Name;
        }

        if all_alphanumeric && !contains_underscore {
            if all_uppercase || last_char.is_numeric() {
                return TokenKind::TypeStructOrConst;
            }
            return TokenKind::TypeStruct;
        }

        if all_uppercase && contains_underscore || last_char.is_numeric() {
            return TokenKind::Const;
        }

        TokenKind::SyntaxicalError
    }

    fn move_forward(&mut self) -> Option<char> {
        if self.last_line_last_column == 0 && self.line == 0 && self.column == 0 {
            self.line = 1;
            self.column = 0;
            self.cursor = 0;
        }

        let val = self.source.chars().nth(self.cursor);
        if let Some(c) = val {
            self.cursor += 1;
        
            if c == '\n' {
                self.last_line_last_column = self.column;
                self.line += 1;
                self.column = 0;
            } else {
                self.column += 1;
            }
        }
        val
    }
    
    fn move_backward(&mut self) {
        if self.column == 0 {
            self.column = self.last_line_last_column;
            self.line -= 1;
        } else {
            self.column -= 1;
        }
        self.cursor -= 1;
    }

    fn token(&self, kind: TokenKind, word: Option<String>) -> Token {
        Token::new(kind, word, 
            self.token.start, self.cursor, 
            self.token.line, self.token.column + 1)
    }

    fn set_token_start(& mut self) {
        self.token.column = self.column;
        self.token.start = self.cursor;
        self.token.line = self.line;
    }

    fn set_token_start_to_previous(& mut self) {
        self.token.column = self.column - 1;
        self.token.start = self.cursor -1;
    }

}

impl<'a> Iterator for &mut Lexer<'a> {
    type Item = Token;

    fn next(&mut self) -> Option<Self::Item> {
        self.last_sequence = None;
        let mut all_digits: bool = true;
        let mut dot_count: usize = 0;
        self.token.start = self.cursor;
        self.token.line = self.line;
        
        let mut track = CharsTrack {
            delimiter: '\0',
            started: false,
            closed: false,
            invalid_espace: false,
            last_escaped: false,
        };
        let mut consuming_comment = false;
        let mut word = String::new();

        loop {
            if let Some(c) = self.move_forward() {
                
                if consuming_comment && c != '\r' && c != '\n' {
                    continue;
                }

                if consuming_comment && c == '\n' {
                    consuming_comment = false;
                    continue;
                }

                if c == '/' {
                    if self.is_char_at(self.cursor, &'/') {
                        consuming_comment = true;
                        continue;
                    }
                }

                if track.started {
                    if c != track.delimiter {
                        word.push(c);
                        if c == '\\' {
                            track.last_escaped = false;
                            if let Some(next) = self.move_forward() {
                                if !track.is_escapable_char(&next) {
                                    self.move_backward();
                                    track.invalid_espace = true;
                                    continue;
                                }

                                word.push(next);
                                track.last_escaped = next == '\\';
                            }
                        }
                        continue;
                    }

                    // closing double quotes
                    if word.is_empty() {
                        track.closed = true;
                        break;
                    }

                    let previous_char = word.chars().last().unwrap();
                    if previous_char == '\\' && !track.last_escaped {
                        self.move_backward();
                        word.push(c);
                        continue;
                    }

                    track.closed = true;
                    break;
                }

                if track.is_starting_char(&c) {
                    self.set_token_start_to_previous();
                    track.started = true;
                    track.delimiter = c;
                    continue;
                }

                if !self.breaking_chars.contains(&c) {
                    all_digits = all_digits && c.is_numeric();
                    word.push(c);
                    if word.is_empty() {
                        self.set_token_start();
                    }

                    let mut found = false;
                    for (start, next) in SPECIAL_SEQUENCE_START {
                        if start == c {
                            if let Some(source_after) = self.move_forward() {
                                if next == source_after {
                                    word.push(source_after);
                                    found = true;
                                    break;
                                }
                            }
                            self.move_backward()
                        }
                    }
                    if found {
                        break;
                    }
                    continue;
                }

                if c.is_whitespace() && word.is_empty() {
                    self.set_token_start();
                    continue;
                }
                
                // from here we are dealing with breaking characters
                // counting dots in case of litteral float
                if c == '.' {
                    dot_count += 1;
                }

                // dot can be part of litteral float, if digits are being consumed so far
                if c == '.' && all_digits && !word.is_empty() {
                    word.push(c);
                    continue;
                }

                if word.is_empty() {
                    self.set_token_start_to_previous();
                    word.push(c);

                    let mut found = false;
                    for (start, next) in SPECIAL_SEQUENCE_START {
                        if start == c {
                            if let Some(source_after) = self.move_forward() {
                                if next == source_after {
                                    word.push(source_after);
                                    found = true;
                                    break;
                                }
                            }
                            self.move_backward();
                        }
                    }

                    if found {
                        break;
                    }
                } else {
                    self.move_backward();
                }

                break;
            } else {
                if word.len() == 0 {
                    return None;
                }
                break;
            }
        }

        if track.started {
            if track.invalid_espace {
                return Some(self.token(
                    TokenKind::InvalidEscapeSequence,
                    None,
                ));
            }

            if track.is_char() {
                if !track.closed {
                    return Some(self.token(
                        TokenKind::UnterminatedCharLiteral,
                        None
                    ));
                }

                if word.chars().count() != 1 {
                    return Some(self.token(
                        TokenKind::InvalidChar,
                        None,
                    ));
                }
                return Some(self.token(
                    TokenKind::LitteralChar,
                    Some(word),
                ));
            }

            if track.closed {
                return Some(self.token(
                    TokenKind::LitteralText,
                    Some(word),
                ));
            }

            return Some(self.token(
                TokenKind::UnterminatedStringLiteral,
                None,
            ));
        }

        if let Some(kind) = self.tokens.get(&word.as_str()) {
            return Some(self.token(
                (*kind).clone(),
                Some(word)
            ));
        }

        if all_digits && dot_count < 2 {
            if word.contains(".") {
                return Some(self.token(
                    TokenKind::LitteralFloat,
                    Some(word)
                ));
            }
            return Some(self.token(
                TokenKind::LitteralInt,
               Some(word)
            ));
        }

        Some(self.token(
            self.token_from_sequence(word.as_str()),
            Some(word)
        ))
    }
}
