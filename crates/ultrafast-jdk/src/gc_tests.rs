use super::{collections, comparator, list, optional, stream};
use std::{fs, path::Path};
use ultrafast_translate::runtime::{Heap, Value};

#[test]
fn native_registrations_are_classified() {
    // Check even feature-gated constructors that a default test would not run.
    fn check(dir: &Path, violations: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path, violations);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                for (line, text) in fs::read_to_string(&path).unwrap().lines().enumerate() {
                    if text
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .any(|token| token == concat!("set_", "native"))
                    {
                        violations.push(format!("{}:{}", path.display(), line + 1));
                    }
                }
            }
        }
    }
    let mut violations = Vec::new();
    check(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut violations,
    );
    violations.sort();
    assert!(
        violations.is_empty(),
        "Unaudited native registrations: {violations:?}"
    );
}

fn assert_reachability(heap: &mut Heap, root: Value, reachable: &[Value]) {
    let garbage = heap.object("test.Garbage", &[]);
    assert!(heap.collect_at_safe_point([root]).unwrap() > 0);
    assert_eq!(heap.class(garbage), None);
    for &value in reachable {
        assert!(heap.class(value).is_some(), "lost live edge {value:?}");
    }
}

#[test]
fn array_list_traces_its_current_backing_array_and_collects_a_cycle() {
    let mut heap = Heap::default();
    let list = list::new_array_list(&mut heap).unwrap();
    let item = heap.object("test.Item", &[]);
    for value in [list, item] {
        heap.invoke_virtual(list, "add(java.lang.Object)", &[value])
            .unwrap();
    }
    assert_reachability(&mut heap, list, &[list, item]);
    assert_eq!(
        heap.invoke_virtual(list, "get(int)", &[Value::Int(1)]),
        Ok(item)
    );
    assert_eq!(heap.collect_at_safe_point([]), Ok(3));
    assert_eq!(heap.class(list), None);
    assert_eq!(heap.class(item), None);
}

#[test]
fn list_iterator_traces_its_owner() {
    let mut heap = Heap::default();
    let list = list::new_array_list(&mut heap).unwrap();
    let item = heap.object("test.Item", &[]);
    heap.invoke_virtual(list, "add(java.lang.Object)", &[item])
        .unwrap();
    let iterator = collections::iterator_of(&mut heap, list).unwrap();
    assert_reachability(&mut heap, iterator, &[list, item]);
    assert_eq!(collections::next(&mut heap, iterator), Ok(item));
    assert_eq!(heap.collect_at_safe_point([]), Ok(4));
}

#[test]
fn optional_traces_its_item() {
    let mut heap = Heap::default();
    let item = heap.object("test.Item", &[]);
    let optional = optional::of(&mut heap, &[item]).unwrap();
    assert_reachability(&mut heap, optional, &[item]);
    assert_eq!(optional::get(&mut heap, optional, &[]), Ok(item));
    assert_eq!(heap.collect_at_safe_point([]), Ok(2));
}

#[test]
fn comparator_traces_extractor_and_ordering() {
    let mut heap = Heap::default();
    let extractor = heap.object("test.Extractor", &[]);
    let ordering = heap.object("test.Ordering", &[]);
    comparator::comparator_type(&mut heap);
    let comparator = comparator::comparing(&mut heap, &[extractor, ordering]).unwrap();
    assert_reachability(&mut heap, comparator, &[extractor, ordering]);
    assert_eq!(heap.collect_at_safe_point([]), Ok(3));
}

#[test]
fn stream_traces_source_and_every_stage() {
    let mut heap = Heap::default();
    let source = list::new_array_list(&mut heap).unwrap();
    let item = heap.object("test.Item", &[]);
    heap.invoke_virtual(source, "add(java.lang.Object)", &[item])
        .unwrap();
    let predicate = heap.object("test.Predicate", &[]);
    let mapper = heap.object("test.Mapper", &[]);
    let ordering = heap.object("test.Ordering", &[]);
    let head = stream::collection_stream(&mut heap, source, &[]).unwrap();
    let filtered = heap
        .invoke_virtual(head, "filter(java.util.function.Predicate)", &[predicate])
        .unwrap();
    let mapped = heap
        .invoke_virtual(filtered, "map(java.util.function.Function)", &[mapper])
        .unwrap();
    let sorted = heap
        .invoke_virtual(mapped, "sorted(java.util.Comparator)", &[ordering])
        .unwrap();
    assert_reachability(
        &mut heap,
        sorted,
        &[source, item, predicate, mapper, ordering],
    );
    for stage in [head, filtered, mapped] {
        assert_eq!(heap.class(stage), None);
    }
    assert_eq!(heap.collect_at_safe_point([]), Ok(7));
}

#[cfg(feature = "jdk-hash-data")]
#[test]
fn hash_map_traces_live_entries_and_collects_view_cycles_and_removed_pairs() {
    use super::hash;

    let mut heap = Heap::default();
    hash::hash_map_type(&mut heap);
    heap.register_virtual("test.Key", "hashCode()", |heap, key, _| {
        Ok(Value::Int(heap.identity_hash(key)))
    });
    let map = heap.object("java.util.HashMap", &[]);
    hash::initialize_map(&mut heap, map, &[]).unwrap();
    let key = heap.object("test.Key", &[]);
    let value = heap.object("test.Value", &[]);
    let removed_key = heap.object("test.Key", &[]);
    let removed_value = heap.object("test.Removed", &[]);
    for args in [[key, value], [removed_key, removed_value]] {
        heap.invoke_virtual(map, "put(java.lang.Object,java.lang.Object)", &args)
            .unwrap();
    }
    let keys = heap.invoke_virtual(map, "keySet()", &[]).unwrap();
    let entries = heap.invoke_virtual(map, "entrySet()", &[]).unwrap();
    let iter = collections::iterator_of(&mut heap, entries).unwrap();
    heap.invoke_virtual(map, "remove(java.lang.Object)", &[removed_key])
        .unwrap();
    assert_reachability(&mut heap, iter, &[map, key, value, keys, entries]);
    assert_eq!(heap.class(removed_key), None);
    assert_eq!(heap.class(removed_value), None);
    assert_reachability(&mut heap, map, &[key, value, keys, entries]);
    assert_eq!(heap.class(iter), None);
    assert_eq!(heap.collect_at_safe_point([]), Ok(5));
}

#[test]
fn singleton_set_and_cursor_trace_the_current_item() {
    let mut heap = Heap::default();
    let item = heap.object("test.Item", &[]);
    let set = collections::singleton(&mut heap, &[item]).unwrap();
    assert_reachability(&mut heap, set, &[item]);
    let cursor = collections::iterator_of(&mut heap, set).unwrap();
    assert_reachability(&mut heap, cursor, &[item]);
    assert_eq!(heap.class(set), None);
    assert_eq!(collections::next(&mut heap, cursor), Ok(item));
    assert_eq!(heap.collect_at_safe_point([cursor]), Ok(1));
    assert_eq!(heap.class(item), None);
}

#[test]
fn decimal_traces_the_text_cached_after_construction() {
    use super::math;

    let mut heap = Heap::default();
    let decimal = math::scaled_decimal(&mut heap, &[Value::Long(1234), Value::Int(2)]).unwrap();
    let text = math::decimal_text(&mut heap, decimal, &[]).unwrap();
    assert_reachability(&mut heap, decimal, &[text]);
    assert_eq!(math::decimal_text(&mut heap, decimal, &[]), Ok(text));
    assert_eq!(heap.collect_at_safe_point([]), Ok(2));
}

#[cfg(feature = "jdk-regex-data")]
#[test]
fn regex_traces_pattern_source_matcher_input_and_syntax_error_fields() {
    use super::regex::adapter as regex;

    let mut heap = Heap::default();
    let source = heap.string(vec![97]);
    let pattern = regex::compile(&mut heap, &[source]).unwrap();
    let input = heap.string(vec![97]);
    let matcher = regex::matcher(&mut heap, pattern, &[input]).unwrap();
    assert_reachability(&mut heap, matcher, &[input]);
    assert_eq!(heap.class(pattern), None);
    assert_eq!(
        regex::matches(&mut heap, matcher, &[]),
        Ok(Value::Boolean(true))
    );

    let source = heap.string(vec![97]);
    let pattern = regex::compile(&mut heap, &[source]).unwrap();
    assert_reachability(&mut heap, pattern, &[source]);
    assert_eq!(regex::pattern_source(&mut heap, pattern, &[]), Ok(source));

    let invalid = heap.string(vec![91]);
    let thrown = regex::compile(&mut heap, &[invalid]).unwrap_err().0;
    let description = regex::syntax_description(&mut heap, thrown, &[]).unwrap();
    assert_reachability(&mut heap, thrown, &[invalid, description]);
}

#[cfg(feature = "jdk-formatter-data")]
#[test]
fn formatter_traces_its_locale() {
    use super::formatter;

    let mut heap = Heap::default();
    let locale = heap.object("java.util.Locale", &[]);
    let formatter = heap.object("java.util.Formatter", &[]);
    formatter::initialize(&mut heap, formatter, &[locale]).unwrap();
    assert_reachability(&mut heap, formatter, &[locale]);
    assert_eq!(
        formatter::format_locale(&mut heap, formatter, &[]),
        Ok(locale)
    );
    assert_eq!(heap.collect_at_safe_point([]), Ok(2));
}

#[cfg(feature = "jdk-zone-data")]
#[test]
fn zoned_date_time_traces_its_zone_and_id() {
    use super::time::{instant_of_epoch_second, zones};

    let mut heap = Heap::default();
    let id = heap.string("UTC".encode_utf16().collect());
    let zone = zones::zone_of(&mut heap, &[id]).unwrap();
    let instant = instant_of_epoch_second(&mut heap, &[Value::Long(1), Value::Long(0)]).unwrap();
    let zoned = zones::at_zone(&mut heap, instant, &[zone]).unwrap();
    assert_reachability(&mut heap, zoned, &[zone, id]);
    assert_eq!(zones::get_zone(&mut heap, zoned, &[]), Ok(zone));
    assert_eq!(zones::zone_id(&mut heap, zone, &[]), Ok(id));
    assert_eq!(heap.class(instant), None);
    assert_eq!(heap.collect_at_safe_point([]), Ok(3));
}
