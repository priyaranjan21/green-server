//! Sets up QEMU in a data folder: `setup <data folder>`.
fn main() {
    let folder = std::env::args().nth(1).expect("data folder");
    let engine = engine::Engine::open_at(folder).unwrap();
    let started = std::time::Instant::now();
    engine.setup_backend().unwrap();
    while engine.backend_setup().active {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    println!("{:?} after {:?}", engine.backend_setup(), started.elapsed());
    println!("{:?}", engine.host().backend);
}
