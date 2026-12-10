use corboc_rs::grammar::Parser;


const GRAMMAR_TEXT: &str = include_str!("./corbo.ebnf");


fn main() {
    let mut parser = Parser::new(GRAMMAR_TEXT);
    parser.parse().unwrap();
    print!("{}", parser.grammar.chars.len());
}
