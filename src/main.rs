use corboc_rs::corbo;

fn main() {
    let source = r#"
let a="";
let b=' ';
print("été",42);
"#;
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!(" {token}\n")
    }
}
