//! A simulated checkout release. Only sends local activity updates.
//! Run with `cargo run -p island-sdk --example pipeline`.
//! After an interruption, append ` -- --clear` to remove the three demo entries.

use island_sdk::{remove, Activity, Error, Kind, State};
use std::{env, process::ExitCode, thread::sleep, time::Duration};

// Stable names make --clear work even after the original process has exited.
const BUILD: &str = "demo.checkout.assets";
const TESTS: &str = "demo.checkout.tests";
const RELEASE: &str = "demo.checkout.release";

fn clear() -> Result<(), Error> {
    let mut result = Ok(());
    for id in [BUILD, TESTS, RELEASE] {
        // Try every ID, even if a previous request failed.
        result = result.and(remove(id));
    }
    result
}

fn demo() -> Result<(), Error> {
    let build = Activity::new(BUILD, "Demo · Checkout build", Kind::Build);
    let tests = Activity::new(TESTS, "Demo · Cart tests", Kind::Test);
    let release = Activity::new(RELEASE, "Demo · Preview release", Kind::Task);

    // Each update is a complete snapshot. In a real integration these calls
    // would be driven by the build, test runner and deployment callbacks.
    build
        .clone()
        .detail("Bundling assets")
        .progress(25)
        .publish()?;
    tests
        .clone()
        .detail("Checking discounts")
        .progress(50)
        .publish()?;
    release
        .clone()
        .state(State::Waiting)
        .detail("Waiting for checks")
        .publish()?;
    sleep(Duration::from_secs(3));

    build
        .clone()
        .detail("Optimizing images")
        .progress(80)
        .publish()?;
    tests
        .clone()
        .state(State::Failed)
        .detail("Discount rounding failed")
        .publish()?;
    sleep(Duration::from_secs(4));

    build
        .state(State::Succeeded)
        .detail("Bundle ready")
        .progress(100)
        .publish()?;
    tests
        .clone()
        .detail("Retrying after a fix")
        .progress(75)
        .publish()?;
    sleep(Duration::from_secs(3));

    tests
        .state(State::Succeeded)
        .detail("All 24 passed")
        .progress(100)
        .publish()?;
    release
        .clone()
        .detail("Preparing preview")
        .progress(60)
        .publish()?;
    sleep(Duration::from_secs(3));

    release
        .state(State::Succeeded)
        .detail("Preview ready")
        .progress(100)
        .publish()?;
    sleep(Duration::from_secs(4));
    Ok(())
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let result = match (args.next(), args.next()) {
        (None, None) => {
            println!(
                "Simulating a checkout release for 17 seconds. Demo entries clear automatically."
            );
            let run = demo();
            run.and(clear())
        }
        (Some(flag), None) if flag == "--clear" => clear(),
        _ => {
            eprintln!("Usage: cargo run -p island-sdk --example pipeline [-- --clear]");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Demo failed. {error}");
            ExitCode::FAILURE
        }
    }
}
