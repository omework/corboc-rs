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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Let,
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
    Plus,
    Minus,
    Time,
    Slash,
    LeftBracket,
    RightBracket,
    Sharp,
    Equal,
    NotEqual,
    And,
    Or,
    AssignAdd,
    AssignSubstract,
    AssignMultiply,
    AssignDivide,
    AssignRest,
    DoubleColon,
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
    StructNameOrConst,
    SyntaxicalError,
    StructName,
    Not,
    Caret,
    Pipe,
    Percent,
    Pub,
    Fn,
    ConstKeyword,
    LitteralSize,
    TypeSelf,
    Tilde,
    AssignBitwiseAnd,
    AssignBitwiseOr,
    AssignBitwiseXor
}

pub const TOKENS: [(&str, TokenKind); 64] = [
    ("pub", TokenKind::Pub),
    ("fn", TokenKind::Fn),
    ("const", TokenKind::ConstKeyword),
    ("let", TokenKind::Let),
    ("self", TokenKind::Self2),
    ("mut", TokenKind::Mut),
    ("=", TokenKind::Assign),
    (";", TokenKind::Semicolon),
    ("use", TokenKind::Use),
    ("async", TokenKind::Async),
    ("(", TokenKind::LeftParen),
    (")", TokenKind::RightParen),
    ("&", TokenKind::AmperSand),
    (",", TokenKind::Comma),
    (":", TokenKind::Colon),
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
    ("+", TokenKind::Plus),
    ("-", TokenKind::Minus),
    ("*", TokenKind::Time),
    ("/", TokenKind::Slash),
    ("%", TokenKind::Percent),
    ("[", TokenKind::LeftBracket),
    ("]", TokenKind::RightBracket),
    ("#", TokenKind::Sharp),
    ("==", TokenKind::Equal),
    ("!=", TokenKind::NotEqual),
    ("&&", TokenKind::And),
    ("||", TokenKind::Or),
    ("+=", TokenKind::AssignAdd),
    ("-=", TokenKind::AssignSubstract),
    ("*=", TokenKind::AssignMultiply),
    ("/=", TokenKind::AssignDivide),
    ("%=", TokenKind::AssignRest),
    ("::", TokenKind::DoubleColon),
    ("!", TokenKind::Not),
    ("^", TokenKind::Caret),
    ("|", TokenKind::Pipe),
    ("Self", TokenKind::TypeSelf),
    ("~", TokenKind::Tilde),
    ("&=", TokenKind::AssignBitwiseAnd),
    ("|=", TokenKind::AssignBitwiseOr),
    ("^=", TokenKind::AssignBitwiseXor),
];

pub const BREAKING_CHARS: [char; 32] = [
    // Whitespace
    ' ', '\t', '\n', '\r', // Delimiters
    '(', ')', '{', '}', '[', ']', // Punctuation
    ',', ';', ':', '.', // Operators
    '=', '+', '-', '*', '/', '%', '<', '>', '!', '&', '|', '^', // Special characters
    '#', '@', '"', '\'', '\0', '~'
];

pub const SPECIAL_SEQUENCE_START: [(char, char); 13] = [
    ('=', '='),
    ('!', '='),
    ('&', '&'),
    ('|', '|'),
    ('+', '='),
    ('-', '='),
    ('*', '='),
    ('/', '='),
    ('%', '='),
    (':', ':'),
    ('&', '='),
    ('|', '='),
    ('^', '=')
];

pub const DOT: char = '.';
pub const DOUBLE_QUOTE: char = '"';
pub const SINGLE_QUOTE: char = '\''; 

impl TokenKind {
    pub fn to_str(&self) -> &'static str {
        match self {
            TokenKind::LitteralInt => "int",
            TokenKind::LitteralFloat => "float",
            TokenKind::LitteralText => "text",
            TokenKind::LitteralChar => "char",
            TokenKind::LitteralSize => "size",
            TokenKind::StructName => "object",
            TokenKind::StructNameOrConst => "object|const",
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

        let clean_text = text
            .replace("\n", "\\\\n")
            .replace("\0", "\\\\0");

        let kind_str = self.kind.to_str();
        write!(f, "{:<15}{:<20}line={:<5} column={:<3} start={:<4} end={:<4}",
            kind_str, clean_text, self.line, self.column, self.start, self.end
        )
    }
}

pub struct Lexer {
    source: String,
    cursor: usize,
    bytes_cursor: usize,
    last_char: Option<char>,
    line: usize,
    column: usize,
    last_line_last_column: usize,
    token: Token,
}

impl Lexer {

    pub fn new(source: &str) -> Self {
        Self {
            cursor: 0,
            bytes_cursor: 0,
            last_char: None,
            source: source.into(),
            line: 1,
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

        if let Some(prefix) = seq.strip_suffix(['K', 'M', 'G']) {
            if !prefix.is_empty()
                && prefix.chars().all(|c| c.is_ascii_digit())
            {
                return TokenKind::LitteralSize;
            }
        }

        let first_char = seq.chars().nth(0).unwrap();
        if !first_char.is_ascii_alphabetic() {
            return TokenKind::SyntaxicalError;
        }

        let last_char = seq.chars().last().unwrap();
        if !last_char.is_ascii_alphanumeric() {
            return TokenKind::SyntaxicalError;
        }

        let mut all_valid_chars = true;
        let mut all_uppercase = true;
        let mut contains_underscore = false;
        let mut contains_lowercase = false;

        for c in seq.chars() {
            all_valid_chars = all_valid_chars && (c.is_ascii_alphanumeric() || c == '_');
            all_uppercase = all_uppercase && (c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            contains_underscore = contains_underscore || c == '_';
            contains_lowercase = contains_lowercase || c.is_ascii_lowercase();
        }

        if !all_valid_chars {
            return TokenKind::SyntaxicalError;
        }

        if first_char.is_lowercase() {
            return TokenKind::Name;
        }

        if all_uppercase{
            if contains_underscore {
                return TokenKind::Const;
            }
            return TokenKind::StructNameOrConst;
        }

        if first_char.is_ascii_uppercase() && !all_uppercase && !contains_underscore {
            return TokenKind::StructName;
        }

        TokenKind::SyntaxicalError
    }

    fn inc_cursor(& mut self) {
        if let Some(last_char) = self.last_char {
            self.bytes_cursor += last_char.len_utf8();
            self.cursor += 1;
        }
    }

    fn peek(& mut self) -> Option<char> {
        self.source[self.bytes_cursor..].chars().next()
    }

    fn peek_at(& mut self, offset: usize) -> Option<char> {
        let new_index = self.bytes_cursor + offset; 
        self.source[new_index..].chars().next()
    }

    fn consume(&mut self) -> Option<char> {
        self.last_char = self.source[self.bytes_cursor..].chars().next();
        if let Some(c) = self.last_char {
            self.inc_cursor();
            if c == '\n' {
                self.last_line_last_column = self.column;
                self.line += 1;
                self.column = 0;
            } else {
                self.column += 1;
            }
        }
        self.last_char.clone()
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
                
                if c == '/' && self.peek_at(c.len_utf8()).unwrap_or('\0') == '/' {
                    self.consume_comment_line();
                    continue;
                }

                if c == '"' || c == '\'' {
                    return Some(self.consume_text_litteral());
                }

                if c.is_ascii_digit() || c == DOT {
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

    fn consume_comment_line(& mut self) {
        self.dropn(2);
        loop {
            let c = self.consume().unwrap_or('\n');
            if c == '\r' || c == '\n' {
                return;
            }
        }
    }

    fn consume_text_litteral(& mut self) -> Token {
        let mut word = String::new();

        self.set_token_start();
        let mut tracker = CharsTracker::new(self.consume().unwrap());

        loop {
            let c = match self.consume(){
                Some(c) => c,
                None => break
            };
            
            if c == tracker.delimiter {
                tracker.closed = true;
                break;
            }

            word.push(c);
            if c == '\\' {
                let next = match self.consume(){
                    Some(c) => c,
                    None => {
                        tracker.invalid_espace = true;
                        continue;
                    }
                };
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

    fn consume_numeric_litteral(& mut self) -> Option<Token> {
        let first = self.peek().unwrap();
        if first == DOT && !self.peek_at(first.len_utf8()).iter().any(|c| c.is_ascii_digit()) {
            return self.consume_generic_sequence();
        }

        let mut dot_count = 0;
        let mut all_digits = true;
        let mut word= String::new();

        self.set_token_start();

        word.push(self.consume().unwrap());
        if first == DOT {
            dot_count += 1;
        }

        loop {
            let c = match self.peek() {
                Some(c) => c,
                None => {
                    break;
                }
            };

            if BREAKING_CHARS.contains(&c) && c != DOT {
                break;
            }
    
            word.push(self.consume().unwrap());

            let is_dot = c == '.';
            if is_dot {
                dot_count += 1;
            }

            all_digits = all_digits && (c.is_ascii_digit() || is_dot);            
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
            let c = match self.peek() {
                Some(c) => c,
                None => break
            };
            
            if !BREAKING_CHARS.contains(&c) {
                word.push(self.consume().unwrap());
                continue;
            }

            if matches!(c, ' ' | '\t' | '\n' | '\r') && word.is_empty()  {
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
        let c = self.peek()?;
        for (start, next) in SPECIAL_SEQUENCE_START {
            if start == c && next == self.peek_at(c.len_utf8())? {
                self.set_token_start();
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


// tests generated by AI
#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    // Bounded iteration: a lexer returning zero-width tokens must fail,
    // rather than hang the test suite.
    fn lex(source: &str) -> Vec<Token> {
        let mut lexer = Lexer::new(source);
        let mut tokens = Vec::new();
        let chars: Vec<char> = source.chars().collect();
        let mut previous_end = 0;
        for _ in 0..=chars.len() {
            match (&mut lexer).next() {
                None => return tokens,
                Some(t) => {
                    assert!(t.start < t.end, "zero-width token: {t}");
                    assert!(t.start >= previous_end && t.end <= chars.len(), "invalid span: {t}");
                    let prefix = &chars[..t.start];
                    let line = 1 + prefix.iter().filter(|&&c| c == '\n').count();
                    let column = 1 + prefix.iter().rev().take_while(|&&c| c != '\n').count();
                    assert_eq!((t.line, t.column), (line, column), "position: {t}");
                    previous_end = t.end;
                    tokens.push(t);
                }
            }
        }
        panic!("lexer did not terminate for {source:?}");
    }

    fn check(source: &str, expected: &[(TokenKind, &str)]) {
        let tokens = lex(source);
        assert_eq!(tokens.len(), expected.len(), "token count for {source:?}");
        let chars: Vec<char> = source.chars().collect();
        for (i, (token, (kind, raw))) in tokens.iter().zip(expected).enumerate() {
            assert_eq!(&token.kind, kind, "kind at token {i} in {source:?}");
            let actual: String = chars[token.start..token.end].iter().collect();
            assert_eq!(&actual, raw, "source span at token {i}");
        }
    }

    fn word(source: &str, kind: TokenKind, expected: &str) {
        let tokens = lex(source);
        assert_eq!(tokens.len(), 1, "{source:?}");
        assert_eq!(tokens[0].kind, kind);
        assert_eq!(tokens[0].word.as_deref(), Some(expected));
        assert_eq!((tokens[0].start, tokens[0].end), (0, source.chars().count()));
    }

    #[test]
    fn empty_inputs() {
        for s in ["", "   ", "\t\r\n", "// commentaire"] { check(s, &[]); }
    }

    #[test]
    fn eof() {
        word("42", LitteralInt, "42");
        word("bonjour", Name, "bonjour");
        check(";", &[(Semicolon, ";")]);
        check("let a=42;// commentaire", &[(Let,"let"),(Name,"a"),(Assign,"="),(LitteralInt,"42"),(Semicolon,";")]);
    }

    #[test]
    fn identifiers() {
        for s in ["a", "a_B2", "a__b", "bonjour", "let2", "trueValue"] { word(s, Name, s); }
        for s in ["_abc", "__abc", "abc_", "__", "MAX__", "MAX_", "Max_Size", "A_b", "bon$jour", "café", "My$Struct", "MAX_٢"] { check(s, &[(SyntaxicalError,s)]); }
        for s in ["MAX_SIZE", "MAX2_SIZE", "MAX__SIZE"] { word(s, Const, s); }
        // Use the classification labels for the two recently renamed variants.
        for (s, label) in [("A","object|const"),("AB","object|const"),("A2","object|const"),("MaxSize","object"),("Struct","object")] {
            let t = lex(s);
            assert_eq!(t.len(), 1);
            assert_eq!(t[0].kind.to_str(), label);
            assert_eq!(t[0].word.as_deref(), Some(s));
            assert_eq!((t[0].start,t[0].end),(0,s.chars().count()));
        }
    }

    #[test]
    fn reserved_words() {
        check("let letter let2 let_mut mut mutable self self2 u32 u32x true trueValue", &[
            (Let,"let"),(Name,"letter"),(Name,"let2"),(Name,"let_mut"),(Mut,"mut"),(Name,"mutable"),
            (Self2,"self"),(Name,"self2"),(TypeU32,"u32"),(Name,"u32x"),(BoolTrue,"true"),(Name,"trueValue")]);
    }

    #[test]
    fn numbers() {
        for s in ["0","42","123"] { word(s,LitteralInt,s); }
        for s in ["12.50","12.",".50"] { word(s,LitteralFloat,s); }
        for s in ["١٢٣","12.٥","½","12.50.32",".50.32","12..","12.foo","12.5.foo","12..foo","12abc","12_34","12.5abc","0xFF","1e10"] {
            check(s,&[(SyntaxicalError,s)]);
        }
        check(".",&[(Dot,".")]);
    }

    #[test]
    fn operators() {
        check("a+++b a***b a&&&b a:::b a!==b", &[
            (Name,"a"),(Plus,"+"),(Plus,"+"),(Plus,"+"),(Name,"b"),
            (Name,"a"),(Time,"*"),(Time,"*"),(Time,"*"),(Name,"b"),
            (Name,"a"),(And,"&&"),(AmperSand,"&"),(Name,"b"),
            (Name,"a"),(DoubleColon,"::"),(Colon,":"),(Name,"b"),
            (Name,"a"),(NotEqual,"!="),(Assign,"="),(Name,"b")
        ]);

        check("== != && || += -= *= /= %= ::", &[
            (Equal,"=="),(NotEqual,"!="),(And,"&&"),(Or,"||"),
            (AssignAdd,"+="),(AssignSubstract,"-="),
            (AssignMultiply,"*="),(AssignDivide,"/="),
            (AssignRest,"%="),(DoubleColon,"::")
        ]);

        check("< > <= >= << >>", &[
            (LessThan,"<"),(MoreThan,">"),
            (LessThan,"<"),(Assign,"="),
            (MoreThan,">"),(Assign,"="),
            (LessThan,"<"),(LessThan,"<"),
            (MoreThan,">"),(MoreThan,">")
        ]);

        check("& | ^ ~ &= |= ^= <<= >>=", &[
            (AmperSand,"&"),(Pipe,"|"),(Caret,"^"),(Tilde,"~"),
            (AssignBitwiseAnd,"&="),
            (AssignBitwiseOr,"|="),
            (AssignBitwiseXor,"^="),
            (LessThan,"<"),(LessThan,"<"),(Assign,"="),
            (MoreThan,">"),(MoreThan,">"),(Assign,"=")
        ]);
    }

    #[test]
    fn fixed_tokens() {
        for (raw, kind) in TOKENS.iter() {
            // Deliberate exceptions: whitespace, split angle operators,
            if ["\r","\n",">=","<="].contains(raw) { continue; }
            check(raw, &[(kind.clone(), *raw)]);
        }
    }

    #[test]
    fn strings() {
        for (s, value) in [(r#""""#, ""),(r#""hello""#, "hello"),(r#""a\\""#,r"a\\"),(r#""b\\\"c""#,r#"b\\\"c"#),(r#""d\\\\""#,r"d\\\\"),("\"hello\0world\"","hello\0world"),("\"é🐦\nworld\"","é🐦\nworld")] {
            word(s,LitteralText,value);
        }
        check("\"hello",&[(UnterminatedStringLiteral,"\"hello")]);
        check("\"hello\\",&[(InvalidEscapeSequence,"\"hello\\")]);
    }

    #[test]
    fn characters() {
        for (s,value) in [(r"'\\'",r"\\"),(r"'\''",r"\'"),(r"'\n'",r"\n"),(r"'\0'",r"\0"),("'\"'","\""),("'é'","é"),("'🐦'","🐦")] { word(s,LitteralChar,value); }
        check(r"'' 'ab' '\q' 'éa' 'x'",&[(InvalidChar,"''"),(InvalidChar,"'ab'"),(InvalidEscapeSequence,r"'\q'"),(InvalidChar,"'éa'"),(LitteralChar,"'x'")]);
        check("'x",&[(UnterminatedCharLiteral,"'x")]);
    }

    #[test]
    fn recovery() {
        check("let a=42;\0let b=24;",&[(Let,"let"),(Name,"a"),(Assign,"="),(LitteralInt,"42"),(Semicolon,";"),(SyntaxicalError,"\0"),(Let,"let"),(Name,"b"),(Assign,"="),(LitteralInt,"24"),(Semicolon,";")]);
        check(r#"let a="hello\qworld";let b=42;"#,&[(Let,"let"),(Name,"a"),(Assign,"="),(InvalidEscapeSequence,r#""hello\qworld""#),(Semicolon,";"),(Let,"let"),(Name,"b"),(Assign,"="),(LitteralInt,"42"),(Semicolon,";")]);
    }

    #[test]
    fn comments_and_positions() {
        check("let a=42;\r\nlet b=24;",&[(Let,"let"),(Name,"a"),(Assign,"="),(LitteralInt,"42"),(Semicolon,";"),(Let,"let"),(Name,"b"),(Assign,"="),(LitteralInt,"24"),(Semicolon,";")]);
        check(r#""https://corbo.dev" '/' // "hello"
let a=42;"#,&[(LitteralText,"\"https://corbo.dev\""),(LitteralChar,"'/'"),(Let,"let"),(Name,"a"),(Assign,"="),(LitteralInt,"42"),(Semicolon,";")]);
        check("\n\t a!=b&&c==d;",&[(Name,"a"),(NotEqual,"!="),(Name,"b"),(And,"&&"),(Name,"c"),(Equal,"=="),(Name,"d"),(Semicolon,";")]);
    }

    #[test]
    fn literal_sizes() {
        for s in ["4G", "100M", "64K", "0M", "1024G"] {
            word(s, LitteralSize, s);
        }

        for s in ["4g", "4.5G", ".5M", "4.G", "4GB",
                "4GG", "4T", "4G2", "4_G"] {
            check(s, &[(SyntaxicalError, s)]);
        }
    }

}
