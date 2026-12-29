//! One frame, read as an object the way the client core reads what the server sends.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(message) = scribant_proto::wire::decode(data)
        && let Ok(root) = message.get_root::<scribant_proto::scribant_capnp::object::Reader<'_>>()
    {
        let _ = scribant_proto::convert::read_object(scribant_model::OrgId::generate(), root);
    }
});
