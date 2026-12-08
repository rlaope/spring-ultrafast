# spring-expression — behaviour gaps found while porting

Spring tests whose behaviour ultrafast-expression lacks or implements differently; the main run picks these up.

- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#collectionGrowingViaIndexer` — `listOfStrings[++index3]='def'` grows the list and `listOfStrings[2]` reads `""` with auto-grow on — missing API `ParserConfiguration` auto-grow options
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#createListsOnAttemptToIndexNull01` — with auto-grow, `list[3]` on a null `List<String>` field creates the list and grows it to 4 empty strings — missing API `ParserConfiguration` auto-grow options
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#createMapsOnAttemptToIndexNull` — with auto-grow, `map['a']` on a null `Map` field creates the map — missing API `ParserConfiguration` auto-grow options
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#createObjectsOnAttemptToReferenceNull` — with auto-grow, `wibble.bar` instantiates the null `Foo` field via its no-arg constructor — missing API `ParserConfiguration` auto-grow options
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#customMethodFilter` — `registerMethodFilter` throws `IllegalStateException` when the reflective method resolver is not in use — missing API `MethodResolver` / `MethodFilter` on `EvaluationContext`
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#initializingCollectionElementsOnWrite` — with auto-grow, `address.crossStreets[3] = 'Wibble'` creates the null `address` and grows the list on write — missing API `ParserConfiguration` auto-grow options
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#limitCollectionGrowing` — `maximumAutoGrowSize(3)` makes `foo[3] = '3'` fail with `UNABLE_TO_GROW_COLLECTION` — missing API `ParserConfiguration::maximum_auto_grow_size`
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#maxOperationsConfiguredViaSpelParserConfigurationOverridesSpringProperty` — the explicit `maximumOperations` beats the `spring.expression.maxOperations` Spring property — missing API: no `SpringProperties` lookup for the max-operations default
- `org.springframework.expression.spel.EvaluationTests$MiscellaneousTests#maxOperationsIsConfigurableViaSpringProperty` — `spring.expression.maxOperations=10` makes the default parser fail with `MAX_OPERATIONS_EXCEEDED` — missing API: no `SpringProperties` lookup for the max-operations default
