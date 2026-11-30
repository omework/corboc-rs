use corboc_rs::corbo;

fn main() {
    let source = "4G 100M 64K";
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!("{token}\n")
    }
}
