//! One frame, read as a change to an annotation the way the client core reads what the server
//! sends (decision 0028). A change that reads must write back and read again the same.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    use scribant_proto::scribant_capnp::annotation_change;
    use scribant_proto::convert::{ReadChange, read_annotation_change, write_annotation_change};
    let Ok(message) = scribant_proto::wire::decode(data) else {
        return;
    };
    let Ok(root) = message.get_root::<annotation_change::Reader<'_>>() else {
        return;
    };
    let Ok(change) = read_annotation_change(root) else {
        return;
    };
    let model = match &change {
        ReadChange::Set(a) => scribant_model::AnnotationChange::Set(a.clone()),
        ReadChange::Cleared(id) => scribant_model::AnnotationChange::Cleared {
            id: *id,
            object: scribant_model::ObjectId::generate(),
        },
    };
    let mut builder = capnp::message::Builder::new_default();
    write_annotation_change(builder.init_root(), &model);
    let reader = builder.get_root_as_reader::<annotation_change::Reader<'_>>().unwrap();
    assert_eq!(read_annotation_change(reader).unwrap(), change);
});
