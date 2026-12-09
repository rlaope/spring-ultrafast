//! Controller @ModelAttribute factory methods that populate the live view model.
use ultrafast_boot::web::mvc::{HandlerError, Invocation};
use ultrafast_translate::runtime::{
    AnnotationSite, AppMetadata, ClassMetadata, Heap, MemberId, Value,
};

use super::{
    arguments::Argument,
    beans::site,
    forms,
    responses::handler_error,
    servlet::{UsedSites, at},
    views,
};

pub(super) struct Factory {
    name: String,
    member: MemberId<'static>,
    arguments: Vec<Input>,
}

enum Input {
    Named(Argument),
    Model,
}

pub(super) fn plan(
    metadata: &AppMetadata,
    controller: &ClassMetadata,
    used: &mut UsedSites,
) -> Result<Vec<Factory>, String> {
    let mut result: Vec<Factory> = Vec::new();
    for method in controller.methods {
        let Some(annotation) = site(method.annotations, forms::MODEL_ATTRIBUTE) else {
            continue;
        };
        let (_, ret) = method
            .id
            .descriptor
            .split_once(')')
            .ok_or_else(|| at(annotation, "invalid model factory descriptor"))?;
        if !ret.starts_with('L') || method.modifiers & (0x0002 | 0x0008 | 0x0400) != 0 {
            return Err(at(
                annotation,
                "translated model factory requires an accessible instance method returning an object",
            ));
        }
        let (name, binding) = forms::attribute_options(annotation)?;
        if !binding {
            return Err(at(
                annotation,
                "translated model factory requires default binding",
            ));
        }
        let name = name.ok_or_else(|| {
            at(
                annotation,
                "translated model factory requires an explicit name",
            )
        })?;
        if result.iter().any(|prior| prior.name == name) {
            return Err(at(annotation, "duplicate translated model factory name"));
        }
        let mut arguments = Vec::new();
        for param in method.parameters {
            if param.annotations.is_empty()
                && matches!(
                    param.descriptor,
                    "Ljava/util/Map;"
                        | "Lorg/springframework/ui/Model;"
                        | "Lorg/springframework/ui/ModelMap;"
                )
            {
                arguments.push(Input::Model);
            } else {
                let (arg, annotation) = Argument::plan(metadata, param, annotation)?;
                used.insert((annotation.target, annotation.name));
                arguments.push(Input::Named(arg));
            }
        }
        used.insert((annotation.target, annotation.name));
        result.push(Factory {
            name: name.into(),
            member: method.id,
            arguments,
        });
    }
    Ok(result)
}

impl Factory {
    pub fn validate_path(&self, path: &str, mapping: &AnnotationSite) -> Result<(), String> {
        if self
            .arguments
            .iter()
            .any(|input| matches!(input, Input::Named(arg) if !arg.matches_path(path)))
        {
            return Err(at(
                mapping,
                "translated model factory requires declared path variables",
            ));
        }
        Ok(())
    }

    pub fn populate(
        &self,
        heap: &mut Heap,
        receiver: Value,
        inv: &Invocation,
        model: Value,
    ) -> Result<(), HandlerError> {
        if views::model_contains(heap, model, &self.name).map_err(|e| handler_error(heap, e))? {
            return Ok(());
        }
        let args = self
            .arguments
            .iter()
            .map(|arg| match arg {
                Input::Named(arg) => arg
                    .resolve(inv)?
                    .in_heap(heap)
                    .map_err(|e| handler_error(heap, e)),
                Input::Model => Ok(model),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let value = heap
            .app_invoke(self.member, Some(receiver), &args)
            .map_err(|e| handler_error(heap, e))?;
        views::put(heap, model, self.name.clone(), value).map_err(|e| handler_error(heap, e))
    }
}
