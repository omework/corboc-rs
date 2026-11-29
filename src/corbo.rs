use std::{borrow::Cow, collections::{HashMap, HashSet}, fmt::Display};


struct CharsTrack {
    delimiter: char,
    started: bool,
    closed: bool,
    last_escaped: bool,
    invalid_espace: bool
}

impl CharsTrack {
    fn is_char(& self) -> bool {
        self.delimiter == '\''
    }

    fn is_escapable_char(& self, c: &char) -> bool {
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
    Int(String)
}

pub const TOKENS: [(&str, TokenKind); 58] = [
    ("let", TokenKind::Let), ("\r", TokenKind::Lr), ("\n", TokenKind::Lf), ("mut", TokenKind::Mut), ("=", TokenKind::Assign),
    (";", TokenKind::Semicolon), ("use", TokenKind::Use), ("async", TokenKind::Async), ("(", TokenKind::LeftParen), (")", TokenKind::RightParen),
    ("&", TokenKind::AmperSand), (",", TokenKind::Comma), (":", TokenKind::Self2), ("u8", TokenKind::TypeU8), ("u16", TokenKind::TypeU16), 
    ("u32", TokenKind::TypeU32), ("u64", TokenKind::TypeU64), ("i8", TokenKind::TypeI8), ("i16", TokenKind::TypeI16), ("i32", TokenKind::TypeI32), 
    ("i64", TokenKind::TypeI64), ("isize", TokenKind::TypeISize), ("usize", TokenKind::TypeUSize), ("f32", TokenKind::TypeF32), ("f64", TokenKind::TypeF64),
    ("str", TokenKind::TypeSTR), ("bool", TokenKind::TypeBool), ("true", TokenKind::BoolTrue), ("false", TokenKind::BoolFalse), ("char", TokenKind::TypeChar), 
    ("struct", TokenKind::TypeStruct), ("<", TokenKind::LessThan), (">", TokenKind::MoreThan), ("{", TokenKind::LeftBrace), ("}", TokenKind::RightBrace),
    (".", TokenKind::Dot), ("_", TokenKind::Underscore), ("+", TokenKind::Plus), ("-", TokenKind::Minus), ("*", TokenKind::Time), 
    ("/", TokenKind::Slash), ("[", TokenKind::LeftBracket), ("]", TokenKind::RightBracket), ("#", TokenKind::Sharp), 
    ("==", TokenKind::Equal), ("!=", TokenKind::NotEqual), (">=", TokenKind::GreaterEq), ("<=", TokenKind::LowerEq), ("&&", TokenKind::And), ("||", TokenKind::Or), 
    ("+=", TokenKind::AssignAdd), ("-=", TokenKind::AssignSubstract), ("*=", TokenKind::AssignMultiply), ("/=", TokenKind::AssignDivide), ("%=", TokenKind::AssignRest), 
    ("+=", TokenKind::AssignPower), ("**", TokenKind::Power), ("::", TokenKind::DoubleColon), 
];

pub const BREAKING_CHARS: [char; 30] = [
    // Whitespace
    ' ', '\t', '\n', '\r',
    // Delimiters
    '(', ')',
    '{', '}',
    '[', ']',
    // Punctuation
    ',', ';', ':', '.',
    // Operators
    '=', '+', '-', '*', '/', '%',
    '<', '>', '!', '&', '|', '^',
    // Special characters
    '#', '@', '"', '\'',
];

pub const SPECIAL_SEQUENCE_START: [(char, char); 11] = [
    ('=', '='), ('!', '='), ('&', '&'), ('|', '|'), ('+', '='), ('-', '='), 
    ('*', '='), ('/', '='), ('%', '='), ('*', '*'), (':', ':') 
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Let, Lf, Lr, Mut, Assign, Semicolon, Use, Async, LeftParen, RightParen, AmperSand, Colon, Comma,
    Self2, TypeU8, TypeU16, TypeU32, TypeU64, TypeI8, TypeI16, TypeI32, TypeI64, TypeISize, TypeUSize,
    TypeF32, TypeF64, TypeSTR, TypeBool, BoolTrue, BoolFalse, TypeChar, TypeStruct, LessThan, MoreThan,
    LeftBrace, RightBrace, Dot, Underscore, Plus, Minus, Time, Slash, LeftBracket, RightBracket, Sharp,
    Equal, NotEqual, GreaterEq, LowerEq, And, Or, AssignAdd, AssignSubstract, AssignMultiply, AssignDivide,
    AssignRest, Power, DoubleColon, AssignPower, Sequence, LitteralFloat, LitteralInt, LitteralText, LitteralChar,
    UnterminatedStringLiteral, InvalidEscapeSequence, InvalidChar, UnterminatedCharLiteral, Name, Const, TypeStructOrConst,
    SyntaxicalError
}

impl Display for TokenKind  {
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

        let values: HashMap<TokenKind, &str> = 
            TOKENS
            .iter()
            .map(|(word, token)| (token.clone(), *word))
            .collect();

        if let Some(value) = values.get(self) {
            return write!(f, "{}", value);
        }

        Ok(())
    }
}

pub struct Token<'a> {
    pub kind: TokenKind,
    pub word: Cow<'a, str>
}

impl<'a> Display for Token<'a>  {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            TokenKind::LitteralInt => {return write!(f, "{:>12}'{}'", "int", self.word);},
            TokenKind::LitteralFloat => {return write!(f, "{:>12}'{}'", "float", self.word);},
            TokenKind::LitteralText => {return write!(f, "{:>12}'{}'", "text", self.word);},
            TokenKind::LitteralChar => {return write!(f, "{:>12}'{}'", "char", self.word);},
            TokenKind::TypeStruct => {return write!(f, "{:>12}'{}'", "struct", self.word);},
            TokenKind::TypeStructOrConst => {return write!(f, "{:>12}'{}'", "struct|const", self.word);},
            TokenKind::Name => {return write!(f, "{:>12}'{}'", "name", self.word);},
            TokenKind::Const => {return write!(f, "{:>12}'{}'", "const", self.word);},
            TokenKind::SyntaxicalError => { return write!(f, "{:>12}'{}'", "Syntax Error!", self.word);},
            TokenKind::Sequence => { return write!(f, "{:>12}'{}'", "seq", self.word);},
            _ => {
                return write!(f, "{}", self.kind);
            }
        };
    }
}

pub struct Lexer<'a> {
    breaking_chars: HashSet<&'a char>,
    tokens: HashMap<&'a &'a str, &'a TokenKind>,
    source: String,
    cursor: usize,
    column: usize,
    position: usize,
    last_sequence: Option<String>
}

impl<'a> Lexer<'a> {

    pub fn new(source: &str) -> Self {
        let breaking_chars: HashSet<&char> = 
                BREAKING_CHARS
                .iter()
                .collect();

        let tokens = 
            TOKENS
                .iter()
                .map(|(word, token)| 
                    { (word, token)})
                .collect();
        
        Self {
            cursor: 0,
            source: source.into(),
            breaking_chars,
            tokens,
            last_sequence: None,
            column: 0, position: 0
        }
    }

    pub fn last_sequence(& self) -> String {
        if let Some(seq) = &self.last_sequence {
            return seq.clone();
        }
        "".into()
    }

    fn is_char_at(&self, at: usize, c: &char) -> bool {
        match self.source.chars().nth(at) {
            Some(ch) => &ch == c,
            None => false
        }
    }

    /*fn is_char_at_in(&self, at: usize, chars: &[char]) -> bool {
        match self.source.chars().nth(at) {
            Some(ch) => chars.contains(&ch),
            None => false
        }
    }*/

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
        let mut contains_lowercase= false;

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
                },
                None => break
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

    fn next(& mut self) -> Option<char> {
        let val = self.source.chars().nth(self.cursor);
        if val.is_some() {
            self.cursor += 1;
        }
        val
    }

    fn move_back(& mut self) {
        self.cursor -= 1;
    }

    fn peek(&self) -> Option<char> {
        self.source.chars().nth(self.cursor)
    }

}

impl<'a> Iterator for & mut Lexer<'a>  {

    type Item = Token<'a>;

    fn next(& mut self) -> Option<Self::Item> {
        self.last_sequence = None;
        let mut all_digits: bool = true;
        let mut dot_count: usize = 0;
        let mut track = CharsTrack{delimiter: '\0', started: false, closed: false, invalid_espace: false, last_escaped: false};
        let mut consuming_comment = false;
        let mut word = String::new();

        loop {
            if let Some(c) = self.source.chars().nth(self.cursor) {
                
                if consuming_comment && c != '\r' && c != '\n' {
                    self.cursor += 1;
                    continue;
                }

                if consuming_comment && c == '\n' {
                    self.cursor += 1;
                    consuming_comment = false;
                    continue;
                }

                if track.started {
                    self.cursor += 1;
                    
                    if c != track.delimiter {
                        word.push(c);
                        if c == '\\' {
                            track.last_escaped = false;
                            if let Some(next) = self.source.chars().nth(self.cursor) {
                                if !track.is_escapable_char(&next) {
                                    track.invalid_espace = true;
                                    continue;
                                }

                                word.push(next);
                                self.cursor += 1;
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
                        word.push(c);
                        continue;
                    }

                    track.closed = true;
                    break;
                }

                if c == '/' {
                    if self.is_char_at(self.cursor, &'/') {
                        consuming_comment = true;
                        self.cursor += 1;
                        continue;
                    }
                }

                if c == '"' || c == '\'' {
                    track.started = true;
                    track.delimiter = c;
                    self.cursor += 1;
                    continue;
                }

                if !self.breaking_chars.contains(&c) {
                    all_digits = all_digits && c.is_numeric();
                    word.push(c);
                    self.cursor += 1;

                    let mut found = false;
                    for (start, next) in SPECIAL_SEQUENCE_START {
                        if start == c {
                            if let Some(source_after) = self.source.chars().nth(self.cursor) {
                                if next == source_after {
                                    word.push(source_after);
                                    self.cursor += 1;
                                    found = true;
                                    break;
                                }
                            }
                        }
                    }
                    if found {
                        break;
                    }
                    continue;
                }

                if c.is_whitespace() && word.is_empty() {
                    self.cursor += 1;
                    continue;
                }

                if c == '.' {
                    dot_count += 1;
                }

                if c == '.' && all_digits && !word.is_empty() {
                    word.push(c);
                    self.cursor += 1;
                    continue;
                }
 
                if word.is_empty() {
                    word.push(c);
                    self.cursor += 1;

                    let mut found = false;
                    for (start, next) in SPECIAL_SEQUENCE_START {
                        if start == c {
                            if let Some(source_after) = self.source.chars().nth(self.cursor) {
                                if next == source_after {
                                    word.push(source_after);
                                    self.cursor += 1;
                                    found = true;
                                    break;
                                }
                            }
                        }
                    }

                    if found {
                        break;
                    }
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
                return Some(Token{kind: TokenKind::InvalidEscapeSequence, word: Cow::Borrowed("")});
            }

            if track.is_char() {
                if !track.closed {
                    return Some(Token{kind: TokenKind::UnterminatedCharLiteral, word:Cow::Borrowed("")});
                }

                if word.chars().count() != 1 {
                    return Some(Token{kind: TokenKind::InvalidChar, word: Cow::Borrowed("")});
                }
                return Some(Token{kind: TokenKind::LitteralChar, word: Cow::Owned(word)});
            }

            if track.closed {
                return Some(Token{kind: TokenKind::LitteralText, word: Cow::Owned(word)});
            }

            return Some(Token{kind: TokenKind::UnterminatedStringLiteral, word: Cow::Borrowed("")});
        }

        if let Some(kind) = self.tokens.get(&word.as_str()) {
            return Some(Token{kind: (*kind).clone(), word: Cow::Borrowed("")});
        }

        if all_digits && dot_count < 2 {
            if word.contains(".") {
                return Some(Token{kind: TokenKind::LitteralFloat, word: Cow::Owned(word)});
            }
            return Some(Token{kind: TokenKind::LitteralInt, word: Cow::Owned(word)});
        }

        Some(Token{kind: self.token_from_sequence(word.as_str()), word: Cow::Owned(word)})
    }
}
