//! Shared allocation-free benchmark. The application supplies the runtime and panic handler.
#![cfg_attr(target_os = "none", no_std)]

#[cfg(feature = "portable")]
mod measure;
#[cfg(feature = "portable")]
pub use measure::*;

#[cfg(all(feature = "compare", not(target_os = "none")))]
pub mod console {
    use super::{Portable, Sample};
    use vertices_crypto::Error;

    pub fn sample(mode: Portable, trial: usize, s: Sample, evidence: &[u8]) {
        let label = match mode {
            Portable::Reduced => "reduced",
            Portable::Full => "full",
        };
        println!(
            "sample,{label},{trial},{},{},{},{},{},-",
            s.count,
            s.build_us,
            s.sign_us,
            s.verify_us,
            evidence.len()
        );
    }

    pub fn finish(result: Result<(), Error>) -> i32 {
        let status = i32::from(result.is_err());
        println!("done,{status},-,-,-");
        status
    }
}
