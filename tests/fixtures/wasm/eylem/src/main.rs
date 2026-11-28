//! A WebAssembly action for itero's tests: what it does is its `what` arg.
use std::io::{Read, Write};

/// `s` as a JSON string.
fn text(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn main() {
    let mut stdin = String::new();
    std::io::stdin().read_to_string(&mut stdin).unwrap();
    let what = std::env::var("what").unwrap_or_default();
    match what.as_str() {
        "notyet" => {
            println!("{{\"ödeme\":\"ödeme-1\"}}");
            std::process::exit(75);
        }
        "exit2" => {
            eprintln!("disk dolu");
            std::process::exit(2);
        }
        "panic" => panic!("ölçü taştı"),
        "spin" => {
            let mut x: u64 = 1;
            loop {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        "hog" => {
            let mut kept: Vec<Vec<u8>> = vec![];
            loop {
                kept.push(vec![1; 16 << 20]);
                eprintln!("{} MB", kept.len() * 16);
            }
        }
        "say" => {
            eprintln!("[1/2] başladı");
            eprintln!("[2/2] bitti");
            println!("{{\"ok\":true}}");
        }
        "where" => {
            let memory = std::env::var("ITERO_MEMORY").unwrap_or_default();
            let wrote = std::fs::File::create(&memory)
                .and_then(|mut f| f.write_all("bellek".as_bytes()))
                .map(|()| std::fs::read_to_string(&memory).unwrap_or_default())
                .unwrap_or_else(|e| format!("cannot: {e}"));
            let env_file = match std::fs::read_to_string(".env") {
                Ok(_) => "read".to_string(),
                Err(e) => e.kind().to_string(),
            };
            let net = match std::net::TcpStream::connect("1.1.1.1:80") {
                Ok(_) => "connected",
                Err(_) => "refused",
            };
            println!(
                "{{\"stdin\":{},\"what\":{},\"memory\":{},\"wrote\":{},\"since\":{},\"env_file\":{},\"net\":{},\"argv\":{}}}",
                text(stdin.trim_end()),
                text(&what),
                text(&memory),
                text(&wrote),
                text(&std::env::var("ITERO_WAITING_SINCE").unwrap_or_default()),
                text(&env_file),
                text(net),
                text(&std::env::args().collect::<Vec<_>>().join(" ")),
            );
        }
        _ => println!("{{\"ok\":{}}}", text(&what)),
    }
}
