//! Standalone test program for the updater's Windows restart protocol.
use std::{env, fs, thread, time::Duration};

fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let hidden = if args.iter().any(|arg| arg == "--start-hidden") {
        "hidden"
    } else {
        "visible"
    };
    if cfg!(previous) {
        assert!(args.iter().any(|arg| arg == "--update-rolled-back"));
        fs::write("recovered.txt", hidden).unwrap();
        return;
    }
    assert!(args.iter().any(|arg| arg == "--after-update"));
    fs::write("attempted.txt", hidden).unwrap();
    match fs::read_to_string("scenario.txt").unwrap().as_str() {
        "exit" => std::process::exit(1),
        "timeout" => thread::sleep(Duration::from_secs(30)),
        "ready-then-exit" => println!("READY"),
        "ready" => {
            println!("READY");
            thread::sleep(Duration::from_millis(1800));
            fs::write("finished.txt", hidden).unwrap();
        }
        _ => panic!("Unknown test scenario"),
    }
}
