#![cfg_attr(target_os = "none", no_std)]

#[cfg(feature = "portable")]
mod portable;

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop()
    }
}

#[cfg(feature = "portable")]
mod measure;
#[cfg(feature = "portable")]
pub use measure::*;

#[cfg(all(feature = "portable", target_os = "none"))]
mod device {
    use super::*;
    use vertices_crypto::software::SoftwareEd25519Signer;

    unsafe extern "C" {
        fn bench_now_us() -> u64;
        #[cfg(not(feature = "compare"))]
        fn bench_random(bytes: *mut u8);
        #[cfg(not(feature = "compare"))]
        fn bench_report(n: u32, build: u32, sign: u32, verify: u32, size: u32);
        #[cfg(feature = "compare")]
        fn bench_pair(full: u32, trial: u32, n: u32, build: u32, sign: u32, verify: u32, size: u32);
    }

    #[unsafe(no_mangle)]
    extern "C" fn vertices_benchmark() -> i32 {
        let ed = SoftwareEd25519Signer::from_seed([0x42; 32]);
        #[cfg(feature = "compare")]
        let result = compare(
            &ed,
            || unsafe { bench_now_us() },
            |mode, index, s, evidence| unsafe {
                bench_pair(
                    (mode == Portable::Full).into(),
                    index as u32,
                    s.count.into(),
                    s.build_us,
                    s.sign_us,
                    s.verify_us,
                    evidence.len() as u32,
                )
            },
        );
        #[cfg(not(feature = "compare"))]
        let result = run(
            &ed,
            || unsafe { bench_now_us() },
            |random| unsafe { bench_random(random.as_mut_ptr()) },
            |sample, evidence| unsafe {
                bench_report(
                    sample.count.into(),
                    sample.build_us,
                    sample.sign_us,
                    sample.verify_us,
                    evidence.len() as u32,
                )
            },
        );
        if result.is_ok() { 0 } else { -1 }
    }
}
