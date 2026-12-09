//! Link MapStruct's generated Java implementation on the original heap.
use ultrafast_translate::runtime::{
    AnnotationSite, AppMetadata, ClassMetadata, Heap, JavaResult, Origin, Value,
};

const FACTORY: &str = "org.mapstruct.factory.Mappers";
const MAPPER: &str = "org.mapstruct.Mapper";

pub fn factory_type(heap: &mut Heap) {
    heap.set_parents(FACTORY, &["java.lang.Object"]);
}

/// CLASS/SOURCE metadata is consumed by the real annotation processor before lowering.
pub fn annotation(_: &mut Heap, _: AnnotationSite) -> JavaResult<()> {
    Ok(())
}

fn implementation(
    metadata: &AppMetadata,
    mapper: &ClassMetadata,
) -> Option<&'static ClassMetadata> {
    let name = format!("{}Impl", mapper.binary_name);
    metadata.classes.iter().find(|candidate| {
        candidate.binary_name == name
            && (candidate.interfaces.contains(&mapper.name) || candidate.superclass == Some(mapper.name))
            && matches!(candidate.origin, Origin::Source { file, .. } if file.starts_with("generated/mapstruct/"))
    })
}

pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    for mapper in metadata
        .classes
        .iter()
        .filter(|class| matches!(class.origin, Origin::Source { .. }))
    {
        if let Some(site) = mapper.annotations.iter().find(|site| site.name == MAPPER)
            && implementation(metadata, mapper).is_none()
        {
            return Err(format!(
                "UF0100 unsupported missing generated MapStruct implementation for {} at {}:{}\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=UF0100%20MapStruct&fqn=org.mapstruct.Mapper&uf-code=UF0100",
                mapper.name, site.file, site.line
            ));
        }
    }
    Ok(())
}

pub fn get_mapper(heap: &mut Heap, args: &[Value]) -> JavaResult {
    let [class] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    if class == Value::Null {
        return Err(heap.throw("java.lang.NullPointerException"));
    }
    let target = heap
        .represented_class(class)
        .zip(heap.app_metadata())
        .and_then(|(name, metadata)| {
            let mapper = metadata.classes.iter().find(|class| class.name == name)?;
            implementation(metadata, mapper).map(|class| class.name)
        });
    let Some(target) = target else {
        return Err(heap.throw("java.lang.RuntimeException"));
    };
    heap.app_construct(target, "()V", &[])
}
