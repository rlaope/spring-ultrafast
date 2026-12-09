use ultrafast_translate::runtime::{Field, Heap, Value};

#[test]
fn alias_preserves_object_identity_and_owner_qualified_fields() {
    let mut heap = Heap::default();
    let fields = [
        Field::new("base#n", "int"),
        Field::new("child#n", "long"),
        Field::new("child#other", "java.lang.Object"),
    ];
    let a = heap.object("child", &fields);
    let b = heap.object("child", &fields);
    let alias = a;
    assert_eq!(a, alias);
    assert_ne!(a, b);
    assert_eq!(heap.get(alias, "child#n"), Ok(Value::Long(0)));
    assert_eq!(heap.get(alias, "child#other"), Ok(Value::Null));
    assert_eq!(
        heap.put(alias, "base#n", Value::Int(42)),
        Ok(Value::Int(42))
    );
    assert_eq!(heap.get(a, "base#n"), Ok(Value::Int(42)));
    assert_eq!(heap.get(b, "base#n"), Ok(Value::Int(0)));
    let error = heap.get(Value::Null, "base#n").unwrap_err();
    assert_eq!(heap.class(error.0), Some("java.lang.NullPointerException"));
}

#[test]
fn strings_are_utf16_references_with_separate_interning() {
    let mut heap = Heap::default();
    let units = [0xd83d, 0xde03, 0xd800];
    let literal = heap.intern(&units);
    assert_eq!(literal, heap.intern(&units));
    let dynamic = heap.string(units.to_vec());
    assert_ne!(dynamic, literal);
    assert_eq!(heap.string_units(dynamic), Some(units.as_slice()));
    assert_eq!(heap.class(literal), Some("java.lang.String"));
}

#[test]
fn arrays_have_java_defaults_and_bounds() {
    let mut heap = Heap::default();
    let array = heap.array("char", 2).unwrap();
    assert_eq!(heap.array_get(array, 1), Ok(Value::Char(0)));
    assert_eq!(
        heap.array_put(array, 1, Value::Char(0xd800)),
        Ok(Value::Char(0xd800))
    );
    assert_eq!(heap.array_get(array, 1), Ok(Value::Char(0xd800)));
    let invalid = heap.array_get(array, 2).unwrap_err();
    assert_eq!(
        heap.class(invalid.0),
        Some("java.lang.ArrayIndexOutOfBoundsException")
    );
    let negative = heap.array("int", -1).unwrap_err();
    assert_eq!(
        heap.class(negative.0),
        Some("java.lang.NegativeArraySizeException")
    );
    let refs = heap.array("java.lang.String", 1).unwrap();
    let value = heap.object("java.lang.Object", &[]);
    let invalid = heap.array_put(refs, 0, value).unwrap_err();
    assert_eq!(heap.class(invalid.0), Some("java.lang.ArrayStoreException"));
    assert_eq!(heap.array_get(refs, 0), Ok(Value::Null));
}
