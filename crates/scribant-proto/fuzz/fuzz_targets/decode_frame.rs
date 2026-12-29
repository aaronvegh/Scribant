//! One frame, decoded and walked as an RPC message.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(message) = scribant_proto::wire::decode(data)
        && let Ok(root) = message.get_root::<capnp_rpc::rpc_capnp::message::Reader<'_>>()
    {
        let _ = root.total_size();
        let _ = root.which();
    }
});
