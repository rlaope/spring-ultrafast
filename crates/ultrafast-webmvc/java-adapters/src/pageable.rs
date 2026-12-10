//! The servlet Pageable resolver, configured by an original translated customizer.

use ultrafast_translate::runtime::{Heap, JavaResult, Value};
use ultrafast_webmvc::Request;

pub const CUSTOMIZER: &str =
    "org.springframework.data.web.config.PageableHandlerMethodArgumentResolverCustomizer";
pub const CUSTOMIZER_DESCRIPTOR: &str =
    "Lorg/springframework/data/web/config/PageableHandlerMethodArgumentResolverCustomizer;";
pub const PAGEABLE_DESCRIPTOR: &str = "Lorg/springframework/data/domain/Pageable;";
const RESOLVER: &str = "org.springframework.data.web.PageableHandlerMethodArgumentResolver";
const SUPPORT: &str = "org.springframework.data.web.PageableHandlerMethodArgumentResolverSupport";
const CUSTOMIZE: &str =
    "customize(org.springframework.data.web.PageableHandlerMethodArgumentResolver)";

pub fn types(heap: &mut Heap) {
    heap.set_parents(CUSTOMIZER, &["java.lang.Object"]);
    heap.set_parents(SUPPORT, &["java.lang.Object"]);
    heap.set_parents(RESOLVER, &[SUPPORT]);
}

#[derive(Clone, Debug)]
pub struct Resolver {
    page: String,
    size: String,
}

impl Default for Resolver {
    fn default() -> Self {
        Self {
            page: "page".to_owned(),
            size: "size".to_owned(),
        }
    }
}

impl Resolver {
    /// Call the original bean once with its original heap. Snapshot only the
    /// argument names; no Java reference escapes the heap with the HTTP request.
    pub fn install(heap: &mut Heap, customizer: Value) -> JavaResult<Self> {
        types(heap);
        let resolver = heap.object(RESOLVER, &[]);
        // The resolver holds only owned page and size parameter names.
        heap.set_native_leaf(resolver, Self::default())?;
        heap.invoke_virtual(customizer, CUSTOMIZE, &[resolver])?;
        Ok(heap.native_mut::<Self>(resolver)?.clone())
    }

    /// For unqualified, unannotated Pageable with Spring Data defaults. The
    /// Boot host constructs its normal PageRequest from these numeric values.
    pub fn page_and_size(&self, request: &Request) -> (i32, i32) {
        let page = request
            .param(&self.page)
            .map(parse_nonnegative)
            .unwrap_or(0);
        let size = request
            .param(&self.size)
            .map(parse_nonnegative)
            .filter(|n| *n > 0)
            .unwrap_or(20);
        (page, size.min(2000))
    }
}

fn parse_nonnegative(text: &str) -> i32 {
    text.parse::<i32>().unwrap_or(0).max(0)
}

pub fn set_page_parameter_name(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    set_name(heap, receiver, args, true)
}

pub fn set_size_parameter_name(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    set_name(heap, receiver, args, false)
}

fn set_name(heap: &mut Heap, receiver: Value, args: &[Value], page: bool) -> JavaResult {
    let [name] = args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = heap
        .string_units(*name)
        .and_then(|units| String::from_utf16(units).ok());
    // Java Character.isWhitespace does not include its nonbreaking spaces.
    let Some(name) = name.filter(|s| s.chars().any(|c| !java_whitespace(c))) else {
        let message = if page {
            "Page parameter name must not be null or empty"
        } else {
            "Size parameter name must not be null or empty"
        };
        return Err(heap.throw_with_message("java.lang.IllegalArgumentException", message));
    };
    let resolver = heap.native_mut::<Resolver>(receiver)?;
    if page {
        resolver.page = name;
    } else {
        resolver.size = name;
    }
    Ok(Value::Null)
}

fn java_whitespace(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | '\u{1c}'..='\u{20}' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{205f}' | '\u{3000}')
}
