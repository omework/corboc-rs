use corboc_rs::corbo;

fn main() {
    let source = r#"
let a = "Hello
world";
let b = 42;
"#;
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!(" {token}\n")
    }
}
