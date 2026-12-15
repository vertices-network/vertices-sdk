//! Exercise the same no_std task on Embassy's host executor and time driver.
use embassy_executor::Spawner;
use vertices_bench::{compare_embassy, console};
use vertices_crypto::software::SoftwareEd25519Signer;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let signer = SoftwareEd25519Signer::from_seed([0x42; 32]);
    println!("start,embassy,-,compare");
    let result = compare_embassy(&signer, console::sample).await;
    std::process::exit(console::finish(result));
}
