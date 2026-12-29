//! Any bytes, as an HTTP `Range` header for content of any size: what is served lies within it.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let [s0, s1, s2, s3, s4, s5, s6, s7, header @ ..] = data else {
        return;
    };
    let size = u64::from_le_bytes([*s0, *s1, *s2, *s3, *s4, *s5, *s6, *s7]);
    let Ok(header) = std::str::from_utf8(header) else {
        return;
    };
    if let scribant_proto::range::Requested::Part(range) =
        scribant_proto::range::requested(Some(header), size)
    {
        assert!(range.start < range.end && range.end <= size, "{header:?} for {size}: {range:?}");
    }
});
