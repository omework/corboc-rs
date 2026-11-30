use corboc_rs::corbo;

fn main() {
    let source = r#"
let a=12;
let b=12.;
let c=12.50;
let d=user.age;
let e=12.50+3.14;
let f=12.50.32;
let g=.50;
let h=MAX_SIZE_2;
let i=Vector<u32>;
"#;
    
    let mut lexer = corbo::Lexer::new(source);
    for token in & mut lexer {
        print!("{token}\n")
    }
}
