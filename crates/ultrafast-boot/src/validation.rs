//! Default native Bean Validation adapter for generated constraint types.
use crate::{AutoConfiguration, BeanSelector, Condition, Plan};
use ultrafast_context::BeanDefinition;

#[derive(Default)]
pub struct Validator;

impl Validator {
    pub fn validate<T: validator::Validate>(
        &self,
        value: &T,
    ) -> Result<(), validator::ValidationErrors> {
        value.validate()
    }
}

pub fn register(plan: Plan) -> Plan {
    plan.configuration(
        AutoConfiguration::new(
            "org.springframework.boot.validation.autoconfigure.ValidationAutoConfiguration",
            || {
                vec![
                    BeanDefinition::builder::<Validator>("defaultValidator")
                        .supplier(|| std::sync::Arc::new(Validator))
                        .build(),
                ]
            },
        )
        .when(Condition::MissingBeans(vec![
            BeanSelector::of::<Validator>(),
            BeanSelector::Name("defaultValidator".to_string()),
        ])),
    )
}
