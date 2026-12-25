//! `hs-diff SECONDS [FIRST_CASE]` compares random programs until the time is
//! over. A finding is written to `target/diff/CASE.wasm`; the same case number
//! repeats it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use hs_diff::{Verdict, check};

/// The random bytes of a case (SplitMix64).
fn random(case: u64) -> Vec<u8> {
    let mut state = case.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut next = || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    };
    let words = 64 + next() % 2048;
    (0..words).flat_map(|_| next().to_le_bytes()).collect()
}

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1).map(|argument| argument.parse::<u64>());
    let (Some(Ok(seconds)), first) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: hs-diff SECONDS [FIRST_CASE]");
        return ExitCode::FAILURE;
    };
    let first = match first {
        Some(Ok(first)) => first,
        // Every run without a number looks at new programs.
        _ => std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs() << 20),
    };
    let next = AtomicU64::new(first);
    let (programs, calls, ticks) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let failed = AtomicBool::new(false);
    let end = Instant::now() + Duration::from_secs(seconds);
    // Leaves processors for whoever works on this computer.
    let threads = std::thread::available_parallelism().map_or(1, |count| (count.get() * 2 / 3).max(1));

    std::thread::scope(|scope| {
        for _ in 0..threads {
            let builder = std::thread::Builder::new().stack_size(8 << 20);
            let worker = builder.spawn_scoped(scope, || {
                while Instant::now() < end && !failed.load(Ordering::Relaxed) {
                    let case = next.fetch_add(1, Ordering::Relaxed);
                    let bytes = random(case);
                    match catch_unwind(AssertUnwindSafe(|| check(&bytes))) {
                        Ok(Ok(Verdict::Unused)) => {}
                        Ok(Ok(Verdict::Agreed { calls: more, ticks: executed })) => {
                            programs.fetch_add(1, Ordering::Relaxed);
                            calls.fetch_add(u64::from(more), Ordering::Relaxed);
                            ticks.fetch_add(executed, Ordering::Relaxed);
                        }
                        Ok(Err(finding)) => {
                            failed.store(true, Ordering::Relaxed);
                            let path = format!("target/diff/{case}.wasm");
                            let saved = std::fs::create_dir_all("target/diff")
                                .and_then(|()| std::fs::write(&path, &finding.module));
                            eprintln!("case {case}: {} ({path}, {saved:?})", finding.text);
                        }
                        Err(_) => {
                            failed.store(true, Ordering::Relaxed);
                            eprintln!("case {case}: panic");
                        }
                    }
                }
            });
            if let Err(error) = worker {
                eprintln!("cannot start a thread: {error}");
            }
        }
    });

    println!(
        "{} programs, {} calls, {} instructions compared, cases {first}..{}",
        programs.into_inner(),
        calls.into_inner(),
        ticks.into_inner(),
        next.into_inner()
    );
    if failed.into_inner() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
