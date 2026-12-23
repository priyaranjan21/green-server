//! Downloads one Ubuntu image: `download <data folder> <image id>`.
fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(folder), Some(id)) = (args.next(), args.next()) else {
        eprintln!("usage: download <data folder> <image id>");
        std::process::exit(2);
    };
    let engine = engine::Engine::open_at(folder).expect("data folder");
    let started = std::time::Instant::now();
    engine.download_image(&id).expect("image");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let image = engine
            .images()
            .into_iter()
            .find(|image| image.id == id)
            .unwrap();
        if !image.downloading {
            println!("{image:#?} after {:?}", started.elapsed());
            std::process::exit(i32::from(!image.downloaded));
        }
    }
}
