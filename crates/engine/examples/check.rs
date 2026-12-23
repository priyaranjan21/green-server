//! Prints what the engine finds on this computer. Downloads and changes nothing.
fn main() {
    let folder = std::env::temp_dir().join("localserver-check");
    let engine = engine::Engine::open_at(folder).expect("data folder");
    println!("{}", serde_json::to_string_pretty(&engine.host()).unwrap());
    println!(
        "{}",
        serde_json::to_string_pretty(&engine.images()).unwrap()
    );
}
