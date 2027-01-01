fn main() {
    let text = std::env::args().nth(1).unwrap_or_default();
    println!("rust got: {text}");
}
