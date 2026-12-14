#![no_std]
#![forbid(unsafe_code)]

//! Fixed-buffer ABI support for Base registry commitments.

pub mod batch;

pub trait RpcTransport {
    type Error;
    fn post_json(&mut self, request: &[u8], response: &mut [u8]) -> Result<usize, Self::Error>;
}
