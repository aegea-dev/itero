//! A component for itero's tests: a command that may call itero's not-yet.
wit_bindgen::generate!({ path: "wit", world: "bilesen" });
use std::io::Read;

fn main() {
    let mut stdin = String::new();
    std::io::stdin().read_to_string(&mut stdin).unwrap();
    match std::env::var("what").as_deref() {
        Ok("notyet") => {
            println!("{{\"kalan\":3}}");
            itero::action::step::not_yet();
            println!("hiç");
        }
        Ok("exit1") => std::process::exit(1),
        _ => println!("{{\"ok\":\"bileşen\"}}"),
    }
}
