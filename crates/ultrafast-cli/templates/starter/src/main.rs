//! Application entry point, equivalent to Spring Boot's `@SpringBootApplication`.
#![forbid(unsafe_code)]

mod hello;
#[cfg(test)]
mod tests;

#[ultrafast::application]
struct Starter;

#[tokio::main]
async fn main() -> Result<(), ultrafast::context::ContextError> {
    ultrafast::context::run::<Starter>().await
}
