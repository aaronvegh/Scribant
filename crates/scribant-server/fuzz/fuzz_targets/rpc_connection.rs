//! A whole RPC connection, before and after sign-in, fed with arbitrary frames.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| scribant_server::fuzzing::rpc_connection(data));
