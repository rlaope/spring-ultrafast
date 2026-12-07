//! hello-di: four beans wired at compile time, a `#[post_construct]`, a `#[pre_destroy]`, and a
//! deterministic startup line. The Spring equivalent is a `@SpringBootApplication` with a
//! `@Repository`, two `@Service`s and a `@Configuration` + `@Bean`.

use std::sync::Arc;

use ultrafast::context::ApplicationContext;
use ultrafast::{application, configuration, repository, service};

/// Spring: a `@Bean` of type `Greeting` declared in a `@Configuration` class.
pub struct Greeting {
    pub template: &'static str,
}

#[configuration]
pub struct GreetingConfig;

#[configuration]
impl GreetingConfig {
    #[bean]
    fn greeting(&self) -> Greeting {
        Greeting {
            template: "Hello, {}!",
        }
    }
}

/// Spring: `@Repository`.
#[repository]
pub struct UserRepository;

impl UserRepository {
    pub fn find_name(&self, id: u32) -> &'static str {
        match id {
            1 => "Ada",
            2 => "Grace",
            _ => "stranger",
        }
    }
}

/// Spring: `@Service` with two constructor-injected dependencies.
#[service]
pub struct GreetingService {
    repository: Arc<UserRepository>,
    greeting: Arc<Greeting>,
}

impl GreetingService {
    pub fn greet(&self, id: u32) -> String {
        self.greeting
            .template
            .replace("{}", self.repository.find_name(id))
    }
}

/// Spring: a `@Service` with `@PostConstruct` and `@PreDestroy` callbacks.
#[service]
pub struct StartupReporter {
    greetings: Arc<GreetingService>,
}

#[service]
impl StartupReporter {
    #[post_construct]
    fn on_start(&self) {
        println!(
            "[post_construct] StartupReporter ready: {}",
            self.greetings.greet(1)
        );
    }

    #[pre_destroy]
    fn on_stop(&self) {
        println!("[pre_destroy] StartupReporter shutting down");
    }
}

/// Spring Boot: `@SpringBootApplication`.
#[application]
pub struct HelloDi;

fn main() {
    let ctx = ApplicationContext::builder()
        .application::<HelloDi>()
        .refresh()
        .expect("context refresh");
    let mut names = ctx.get_bean_definition_names();
    names.sort();
    println!(
        "Started HelloDi with {} beans: {}",
        names.len(),
        names.join(", ")
    );
    let service = ctx
        .get_bean::<GreetingService>()
        .expect("GreetingService bean");
    println!("{}", service.greet(2));
    ctx.close();
}
