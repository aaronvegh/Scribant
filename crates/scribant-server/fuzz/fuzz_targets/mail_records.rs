//! Any bytes, as the TXT records a mail domain publishes: reading and judging them as SPF, DKIM
//! and DMARC records never panics (spec 6.8).
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| scribant_server::fuzzing::mail_records(data));
