use corboc_rs::corbo;

fn main() {
    let source = "4";
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!("{token}\n")
    }
}
