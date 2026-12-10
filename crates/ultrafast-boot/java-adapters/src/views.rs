//! Model values remain Java references until the dispatcher renders a view.
use std::{collections::BTreeMap, io};
use ultrafast_boot::{
    Plan,
    messages::{self, MessageResources},
    unsupported,
    web::mvc::{HandlerError, Reply, Request, dispatcher::request_locale},
};
use ultrafast_thymeleaf::{
    Binding, Model, Resources, Value as SpelValue,
    spring::{self, ThymeleafViewResolver},
};
use ultrafast_translate::runtime::{AppHost, AppMetadata, Heap, JavaResult, Value};

pub(super) const CONTROLLER: &str = "org.springframework.stereotype.Controller";
const MODEL: &str = "org.springframework.ui.Model";
const MAP: &str = "org.springframework.ui.ModelMap";
const EXTENDED: &str = "org.springframework.ui.ExtendedModelMap";
const BINDING_MODEL: &str = "org.springframework.validation.support.BindingAwareModelMap";
const MAV: &str = "org.springframework.web.servlet.ModelAndView";
pub(super) const MAV_DESCRIPTOR: &str = "Lorg/springframework/web/servlet/ModelAndView;";

pub(super) type Attributes = BTreeMap<String, Value>;
struct View {
    name: String,
    model: Attributes,
}

// Class-literal identities for runtime hints. Actual template calls use the
// checked Thymeleaf utilities; the Java constructors are deliberately unlinked.
pub fn numbers_type(heap: &mut Heap) {
    heap.set_parents("org.thymeleaf.expression.Numbers", &["java.lang.Object"]);
}

pub fn strings_type(heap: &mut Heap) {
    heap.set_parents("org.thymeleaf.expression.Strings", &["java.lang.Object"]);
}

pub fn temporals_type(heap: &mut Heap) {
    heap.set_parents("org.thymeleaf.expression.Temporals", &["java.lang.Object"]);
}

pub fn model_type(heap: &mut Heap) {
    heap.set_parents(MODEL, &["java.lang.Object"]);
    model_map_type(heap);
    heap.set_parents(EXTENDED, &[MAP, MODEL]);
    heap.set_parents(BINDING_MODEL, &[EXTENDED]);
}

pub fn model_map_type(heap: &mut Heap) {
    heap.set_parents(MAP, &["java.util.LinkedHashMap", "java.util.Map"]);
}

pub fn model_and_view_type(heap: &mut Heap) {
    heap.set_parents(MAV, &["java.lang.Object"]);
}

pub(super) fn string(heap: &mut Heap, value: Value) -> JavaResult<String> {
    let Some(units) = heap.string_units(value) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    String::from_utf16(units).map_err(|err| {
        heap.throw_with_message("java.lang.IllegalArgumentException", &err.to_string())
    })
}

pub fn add_attribute(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.invoke_virtual(
        receiver,
        "put(java.lang.Object,java.lang.Object)",
        &[name, value],
    )?;
    Ok(receiver)
}

pub fn model_and_view_name(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    model_and_view(heap, receiver, &[name, Value::Null])
}

pub fn add_object(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [value] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if value == Value::Null {
        return Err(heap.throw_with_message(
            "java.lang.IllegalArgumentException",
            "Model object must not be null",
        ));
    }
    let Some(class) = heap.class(value).map(str::to_owned) else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let (name, plural) = if let Some(component) = class.strip_suffix("[]") {
        (heap.java_class_name(component, true), true)
    } else if heap.is_instance(value, "java.util.Collection") {
        let iterator = heap.invoke_virtual(value, "iterator()", &[])?;
        match heap.invoke_virtual(iterator, "hasNext()", &[])? {
            Value::Boolean(false) => return Ok(receiver),
            Value::Boolean(true) => {}
            _ => return Err(heap.throw("java.lang.VerifyError")),
        }
        let element = heap.invoke_virtual(iterator, "next()", &[])?;
        if element == Value::Null {
            return Err(heap.throw_with_message(
                "java.lang.IllegalStateException",
                "Unable to peek ahead in non-empty collection - only null element found",
            ));
        }
        let Some(element_class) = heap.class(element) else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        (heap.java_class_name(element_class, true), true)
    } else {
        (heap.java_class_name(&class, true), false)
    };
    let mut name = super::forms::property_name(name.rsplit('$').next().unwrap_or(&name));
    if plural {
        name.push_str("List");
    }
    heap.native_mut::<View>(receiver)?.model.insert(name, value);
    Ok(receiver)
}

pub fn model_and_view(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [name, model] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let name = string(heap, name)?;
    // The mapped constructor requires an attributed ModelMap argument. Copy
    // the map, not its values; later Java getter calls see the same objects.
    let model = if model == Value::Null {
        Attributes::new()
    } else {
        attributes(heap, model)?
    };
    heap.set_native_traced(receiver, View { name, model }, |view, visit| {
        view.model.values().copied().for_each(visit);
    })?;
    Ok(Value::Void)
}

pub(super) fn new_model(heap: &mut Heap) -> JavaResult {
    ultrafast_jdk::hash::linked_map_type(heap);
    model_type(heap);
    let model = heap.object(BINDING_MODEL, &[]);
    ultrafast_jdk::hash::initialize_linked_map(heap, model, &[])?;
    Ok(model)
}

fn attributes(heap: &mut Heap, model: Value) -> JavaResult<Attributes> {
    let entries = heap.invoke_virtual(model, "entrySet()", &[])?;
    let iterator = heap.invoke_virtual(entries, "iterator()", &[])?;
    let mut output = Attributes::new();
    while heap.invoke_virtual(iterator, "hasNext()", &[])? == Value::Boolean(true) {
        let entry = heap.invoke_virtual(iterator, "next()", &[])?;
        let key = heap.invoke_virtual(entry, "getKey()", &[])?;
        let value = heap.invoke_virtual(entry, "getValue()", &[])?;
        output.insert(string(heap, key)?, value);
    }
    Ok(output)
}

pub(super) fn merge(heap: &mut Heap, model: Value, values: Attributes) -> JavaResult<()> {
    for (name, value) in values {
        put(heap, model, name, value)?;
    }
    Ok(())
}

pub(super) fn put(heap: &mut Heap, model: Value, name: String, value: Value) -> JavaResult<()> {
    let key = heap.string(name.encode_utf16().collect());
    heap.invoke_virtual(
        model,
        "put(java.lang.Object,java.lang.Object)",
        &[key, value],
    )?;
    Ok(())
}

pub(super) fn model_get(heap: &mut Heap, model: Value, name: &str) -> JavaResult<Value> {
    let key = heap.string(name.encode_utf16().collect());
    heap.invoke_virtual(model, "get(java.lang.Object)", &[key])
}

pub(super) fn model_contains(heap: &mut Heap, model: Value, name: &str) -> JavaResult<bool> {
    let key = heap.string(name.encode_utf16().collect());
    Ok(
        heap.invoke_virtual(model, "containsKey(java.lang.Object)", &[key])?
            == Value::Boolean(true),
    )
}

pub(super) struct Render {
    pub(super) name: String,
    pub(super) model: Attributes,
    pub(super) bindings: Vec<(String, Binding)>,
}

impl Render {
    pub(super) fn extract(
        heap: &mut Heap,
        model: Value,
        value: Value,
        model_and_view: bool,
    ) -> JavaResult<Self> {
        if model_and_view {
            let view = heap.native_mut::<View>(value)?;
            let name = view.name.clone();
            let overrides = view.model.clone();
            let mut model = attributes(heap, model)?;
            model.extend(overrides);
            Ok(Self {
                name,
                model,
                bindings: Vec::new(),
            })
        } else {
            let name = string(heap, value)?;
            let model = attributes(heap, model)?;
            Ok(Self {
                name,
                model,
                bindings: Vec::new(),
            })
        }
    }

    pub(super) fn reply(
        self,
        owner: &mut Option<Box<dyn AppHost>>,
        resolver: &ThymeleafViewResolver,
        request: &Request,
    ) -> Result<Reply, HandlerError> {
        let factory = owner
            .as_ref()
            .and_then(|host| host.view_factory())
            .ok_or_else(|| io::Error::other("generated application has no live view factory"))?;
        let host = owner
            .take()
            .ok_or_else(|| io::Error::other("lost translated application execution"))?;
        let scope = factory(host).map_err(io::Error::other)?;
        let result = (|| {
            let mut model = Model::default();
            for (key, value) in self.model {
                let view = scope.value(value).map_err(io::Error::other)?;
                let view = view
                    .downcast::<SpelValue>()
                    .map_err(|_| io::Error::other("mismatched generated expression ABI"))?;
                model = model.with(key, *view);
            }
            for (name, binding) in self.bindings {
                model = model.with_binding(name, binding);
            }
            let rendered = resolver.render_model(&self.name, request, model)?;
            Ok::<_, HandlerError>(Reply::bytes(rendered.body, Some(rendered.content_type)))
        })();
        *owner = Some(scope.into_host().map_err(io::Error::other)?);
        result.map(|reply| {
            reply.with_header(
                "Content-Language",
                request_locale(request).unwrap_or_else(|| "en".into()),
            )
        })
    }
}

pub(super) fn register(plan: Plan, metadata: &AppMetadata) -> Result<Plan, String> {
    let mut resources =
        Resources::default().resource_urls(super::assets::Assets::new(metadata).urls);
    let mut messages = MessageResources::new();
    let mut origins = spring::PropertyOrigins::new();
    for resource in metadata.resources {
        let source = || {
            std::str::from_utf8(resource.bytes)
                .map_err(|err| unsupported("UF0110", &err.to_string(), resource.origin, 1))
        };
        if resource.path.ends_with(".html") {
            resources = resources.packaged(resource.path, source()?);
        }
        if resource.path.ends_with(".properties") {
            messages = messages.packaged(resource.path, source()?);
        }
        if resource.path == "application.properties" {
            for (line, entry) in source()?.lines().enumerate() {
                if let Some((key, _)) = entry.split_once('=')
                    && key.trim().starts_with("spring.thymeleaf.")
                {
                    origins.insert(key.trim().into(), (resource.origin.into(), line + 1));
                }
            }
        }
    }
    let plan = messages::register(plan, messages, "en");
    Ok(spring::register_with_origins(plan, resources, origins))
}
