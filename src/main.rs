use corboc_rs::corbo;

fn main() {
    let source = r#"
2abc
abc$
_name
name_
café
123abc
"#;
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!(" {token}\n")
    }
}
