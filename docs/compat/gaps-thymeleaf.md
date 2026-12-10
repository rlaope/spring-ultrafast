# Thymeleaf compatibility

The reference for this port is Thymeleaf `d9b7d84` (3.1.7). Every mapped `StandardLinkBuilderTest` method exercises all upstream parameter rows and asserts the same return value or exception-message fragment. `TemplateEngineTest#testStringTemplate` checks both original outputs, including the locale suffix in the missing-message marker. No mapped assertions were omitted.

The upstream `AbstractWebIntegrationTest#testLinks` also asserts JavaScript inlining, and `#testFragments` tests markup selectors and the explicit `this` selector. The native PetClinic fragment and URL tests do not stand in for those full upstream methods.

## Not yet implemented

| Area | Gap |
| --- | --- |
| HTML dialect | The parser covers the upstream PetClinic HTML inputs, not all of Attoparser's HTML parsing and normalization rules. Other modes, prototype/parser comments, dialect extensions and JavaScript/CSS inlining are not implemented. |
| Expressions | Only the implemented standard expression grammar and restricted SpEL AST are accepted. Arbitrary bean access, arbitrary method dispatch, dynamic fragment paths, complex markup selectors and advanced message-key expressions are not implemented. |
| Utility objects | Only selected methods of `#dates`, `#temporals`, `#strings`, `#numbers`, `#lists`, `#fields` and `#messages` are implemented. Date and temporal formatting accept ISO local dates/date-times and a limited set of pattern tokens, not the Java temporal types, zones and locale-specific formatters in full. |
| Spring forms | The engine reads the model's selection root and native binding errors; checkboxes, radio and file inputs, Spring's conversion/formatter registry, request data value processors and generated Spring binding-result adapters are not implemented. |
| Boot and MVC | The native auto-configuration installs a Servlet view resolver for packaged UTF-8 HTML. This is not the Java `thymeleaf-spring6` extension API. The existing `ModelAndView` owns JSON; the separate `ThymeleafViewResolver::render_model` takes typed `SpelObject` values. Generated application code still has to carry its typed values, locale and binding results to that seam. |
| Build integration | `spring::register_with_origins` contributes a Boot build preflight. It rejects unknown dialect attributes and recognized unsupported constructs even in inactive branches. Translation/build-plugin code must call `Plan::evaluate_build` with the packaged resources, resolved classpath, and property source locations. Not every unsupported expression/variant is detectable statically yet. |

The pinned byte comparison covers the actual twelve PetClinic templates with fixture models. It is not a comparison of the unchanged application's complete request/response behavior, or proof that the build-plugin swap produces a binary.
