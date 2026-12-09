use ultrafast_jackson::{
    MAPPER, name_id, new_mapper, read_value, wrapper_object, write_value_as_string,
};
use ultrafast_translate::runtime::{Heap, Value};

#[test]
fn mapper_is_a_heap_local_identity() {
    let mut heap = Heap::default();
    let first = new_mapper(&mut heap).unwrap();
    let second = new_mapper(&mut heap).unwrap();
    assert_ne!(first, second);
    assert_eq!(heap.class(first), Some(MAPPER));
    let result = write_value_as_string(&mut heap, first, &[Value::Null]).unwrap();
    assert_eq!(
        heap.string_units(result),
        Some([110, 117, 108, 108].as_slice())
    );
    let error = read_value(&mut heap, first, &[Value::Null, Value::Null]).unwrap_err();
    assert_eq!(
        heap.class(error.0),
        Some("java.lang.IllegalArgumentException")
    );
}

#[test]
fn mapped_enum_constants_preserve_identity_and_ordinals() {
    let mut heap = Heap::default();
    let name = name_id(&mut heap).unwrap();
    let wrapper = wrapper_object(&mut heap).unwrap();
    assert_eq!(name, name_id(&mut heap).unwrap());
    assert_eq!(wrapper, wrapper_object(&mut heap).unwrap());
    assert_eq!(heap.get(name, "$enum_ordinal").unwrap(), Value::Int(3));
    assert_eq!(heap.get(wrapper, "$enum_ordinal").unwrap(), Value::Int(1));
}
