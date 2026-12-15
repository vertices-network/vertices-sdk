//! Run paired trials on the POSIX host's monotonic clock.
use std::time::Instant;
use vertices_bench::{compare, console};
use vertices_crypto::software::SoftwareEd25519Signer;

fn main() {
    let signer = SoftwareEd25519Signer::from_seed([0x42; 32]);
    println!("start,posix,-,compare");
    let start = Instant::now();
    let result = compare(
        &signer,
        || start.elapsed().as_micros() as u64,
        console::sample,
    );
    std::process::exit(console::finish(result));
}
