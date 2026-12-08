use ultrafast::webmvc::rest_controller;

#[rest_controller]
struct HelloController {
    #[value("${app.greeting}")]
    greeting: String,
}

#[rest_controller]
impl HelloController {
    #[get_mapping("/hello")]
    fn hello(&self) -> String {
        self.greeting.clone()
    }
}
