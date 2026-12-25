//! Ends with the code that is given as the argument.

fn main() {
    let code = std::env::args().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    println!("{}", std::env::var("GREETING").unwrap_or_default());
    std::process::exit(code);
}
