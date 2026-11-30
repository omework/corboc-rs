use std::{
    collections::{HashMap},
    fmt::Display,
};

// todo: use source[x..y] for token content

struct CharsTracker {
    delimiter: char,
    closed: bool,
    last_escaped: bool,
    invalid_espace: bool,
}

impl CharsTracker {

    fn new(delimiter: char) -> Self {
        CharsTracker {
            delimiter,
            closed: false,
            last_escaped: false,
            invalid_espace: false,
        }
    }

    fn is_char(&self) -> bool {
        self.delimiter == '\''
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

pub const CHAR_ZERO: char = '\0';
pub const DOT: char = '.';
pub const DOUBLE_QUOTE: char = '"';
pub const SINGLE_QUOTE: char = '\''; 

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

impl TokenKind {
    pub fn to_str(&self) -> &'static str {
        match self {
            TokenKind::LitteralInt => "int",
            TokenKind::LitteralFloat => "float",
            TokenKind::LitteralText => "text",
            TokenKind::LitteralChar => "char",
            TokenKind::TypeStruct => "struct",
            TokenKind::TypeStructOrConst => "struct|const",
            TokenKind::Name => "name",
            TokenKind::Const => "const",
            TokenKind::SyntaxicalError => "Syntax Error!",
            TokenKind::InvalidChar => "invalid char!",
            TokenKind::UnterminatedStringLiteral => "unterminated!",
            TokenKind::InvalidEscapeSequence => "escape!",
            TokenKind::UnterminatedCharLiteral => "unterminated!",
            TokenKind::Sequence => "seq",
            _ => ""
        }
    }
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
        let clean_text = text.replace("\n", "\\\\n");
        let kind_str = self.kind.to_str();
        write!(f, "{:<15}{:<20}line={:<5} column={:<3} start={:<4} end={:<4}",
            kind_str, clean_text, self.line, self.column, self.start, self.end
        )
    }
}

pub struct Lexer {
    source: String,
    cursor: usize,
    line: usize,
    column: usize,
    last_line_last_column: usize,
    token: Token,
}

impl Lexer {

    pub fn new(source: &str) -> Self {
        Self {
            cursor: 0,
            source: source.into(),
            line: 0,
            column: 0,
            last_line_last_column: 0,
            token: Token { 
                kind: TokenKind::Sequence, 
                word: None, 
                start: 0, end: 0, line: 0, column: 0 
            },
        }
    }

    fn token_kind_from_sequence(&self, seq: &str) -> TokenKind {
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
                    all_uppercase = all_uppercase && (c.is_ascii_uppercase() || c.is_numeric() || c == '_');
                    contains_underscore = contains_underscore || c == '_';
                    contains_lowercase = contains_lowercase || c.is_lowercase();
                    cursor += 1;
                }
                None => break,
            };
        }

        if first_char.is_lowercase() {
            return TokenKind::Name;
        }

        if all_uppercase{
            if contains_underscore {
                return TokenKind::Const;
            }
            return TokenKind::TypeStructOrConst;
        }

        if first_char.is_ascii_uppercase() && !all_uppercase && !contains_underscore {
            return TokenKind::TypeStruct;
        }

        TokenKind::SyntaxicalError
    }

    fn peek(& mut self) -> Option<char> {
        self.source.chars().nth(self.cursor)
    }

    fn peek_at(& mut self, n: usize) -> Option<char> {
        self.source.chars().nth(self.cursor + n)
    }

    fn consume(&mut self) -> Option<char> {
        let val = self.source.chars().nth(self.cursor);
        if self.last_line_last_column == 0 && self.line == 0 && self.column == 0 {
            self.line = 1;
            self.column = 0;
            self.cursor = 0;
        }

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
    
    fn dropn(& mut self, n: usize) {
        let mut i = 0;
        while i < n {
            _ = self.consume();
            i +=1;
        }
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

    fn get_next_token(& mut self) -> Option<Token> {
        self.set_token_start();

        loop {
            if let Some(c) = self.peek() {
                
                if c == '/' && self.peek_at(1).unwrap_or('\0') == '/' {
                    self.consume_comment_line();
                    continue;
                }

                if c == '"' || c == '\'' {
                    return Some(self.consume_text_litteral());
                }

                if c.is_numeric() || c == DOT {
                    return self.consume_numeric_litteral();
                }

                let token =  self.attempt_special_sequence();
                if token.is_some(){
                     return token;
                }

                let token = self.consume_generic_sequence();
                if token.is_some() {
                    return token;
                }
                
                continue;
            } 

            return None;   
        }
    }

    fn consume_text_litteral(& mut self) -> Token {
        let mut word = String::new();

        self.set_token_start();
        let mut tracker = CharsTracker::new(self.consume().unwrap());

        loop {
            let c = self.consume().unwrap_or(CHAR_ZERO);
            if c == CHAR_ZERO {
                break;
            }

            if c == tracker.delimiter {
                if word.is_empty() {
                    tracker.closed = true;
                    break;
                }

                let previous_char = word.chars().last().unwrap();
                if previous_char == '\\' && !tracker.last_escaped {
                    word.push(c);
                    continue;
                }

                tracker.closed = true;
                break;
            }

            word.push(c);
            if c == '\\' {
                let next = self.consume().unwrap_or('\0');
                if c == CHAR_ZERO {
                    tracker.invalid_espace = true;
                    continue;
                }
                word.push(next);

                if !tracker.is_escapable_char(&next) {
                    tracker.invalid_espace = true;
                    continue;
                }
                
                tracker.last_escaped = next == '\\';
            }     
        }

        if tracker.invalid_espace {
            return self.token(
                TokenKind::InvalidEscapeSequence,
                None,
            );
        }

        if tracker.is_char() {
            if !tracker.closed {
                return self.token(
                    TokenKind::UnterminatedCharLiteral,
                    None
                );
            }

            if word.chars().count() != 1 && (!word.starts_with("\\") || word.len() != 2 ){
                return self.token(
                    TokenKind::InvalidChar,
                    None,
                );
            }
            return self.token(
                TokenKind::LitteralChar,
                Some(word.clone()),
            );
        }

        if tracker.closed {
            return self.token(
                TokenKind::LitteralText,
                Some(word),
            );
        }

        return self.token(
            TokenKind::UnterminatedStringLiteral,
            None,
        );
    }

    fn consume_comment_line(& mut self) {
        self.dropn(2);
        loop {
            let c = self.consume().unwrap_or('\n');
            if c == '\n' {
                return;
            }
        }
    }

    fn consume_numeric_litteral(& mut self) -> Option<Token> {
        let (first, second) = (
            self.peek().unwrap_or(CHAR_ZERO), 
            self.peek_at(1).unwrap_or(CHAR_ZERO));

        if first == DOT && !second.is_numeric() {
            return self.consume_generic_sequence();
        }

        let mut dot_count = 0;
        let mut all_digits = true;
        let mut word= String::new();

        self.set_token_start();

        word.push(self.consume().unwrap());

        loop {
            let c = self.peek().unwrap_or(CHAR_ZERO);

            if BREAKING_CHARS.contains(&c) && c != DOT {
                break;
            }
    
            word.push(self.consume().unwrap());

            let is_dot = c == '.';
            if is_dot {
                dot_count += 1;
            }

            all_digits = all_digits && (c.is_numeric() || is_dot);            
        }
 
        if !all_digits || dot_count > 1 {
            return Some(self.token(
                self.token_kind_from_sequence(&word), 
                Some(word)));
        }

        if word.contains(".") {
            return Some(self.token(
                TokenKind::LitteralFloat,
                Some(word))
            );
        }

        Some(self.token(
            TokenKind::LitteralInt,
            Some(word)
        ))
    }

    fn consume_generic_sequence(& mut self) -> Option<Token> {
        let mut word= String::new();
        self.set_token_start();
        loop {
            let c = self.peek().unwrap_or(CHAR_ZERO);
            if c == CHAR_ZERO {
                return None;
            }
            
            if !BREAKING_CHARS.contains(&c) {
                word.push(self.consume().unwrap());
                continue;
            }

            if c.is_ascii_whitespace() && word.is_empty() {
                self.consume().unwrap();
                return None;
            }

            if word.is_empty() {
                word.push(self.consume().unwrap());
            }

            break;
        }

        for (token_word, kind) in &TOKENS {
            if word == *token_word {
                return Some(self.token(kind.clone(),Some(word)));
            }
        }

        Some(self.token(
            self.token_kind_from_sequence(&word),
            Some(word)
        ))
    }

    fn attempt_special_sequence(& mut self) -> Option<Token> {
        let c = self.peek().unwrap_or(CHAR_ZERO);
        for (start, next) in SPECIAL_SEQUENCE_START {
            if start == c && next == self.peek_at(1).unwrap_or(CHAR_ZERO) {
                self.dropn(2);
                let word: String = vec![start, next].into_iter().collect();
                for (token_word, kind) in &TOKENS {
                    if word == *token_word {
                        return Some(self.token(kind.clone(),Some(word)));
                    }
                }
                return Some(self.token(
                    self.token_kind_from_sequence(&word), 
                    Some(word)));   
            }
        }
        None
    }

}

impl Iterator for &mut Lexer {
    type Item = Token;

    fn next(&mut self) -> Option<Self::Item> {
        self.get_next_token()
    }
}
