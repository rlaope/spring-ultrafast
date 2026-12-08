# PetClinic MockMvc controller ports

Reference: Spring PetClinic `1a87d2987d2cb7bd4247859db286b068cad1c40c`. Each Rust test is named for the corresponding Java `Class#method` (including `@Nested` class names where present). Tests run the real Rust application, not mocked controller responses or repository methods. Each uses a fresh PostgreSQL schema, generated from random bytes, and seeds it via the same PetClinic SQL scripts. It closes its context and drops only its own schema even when an HTTP assertion fails. The role in `DATABASE_URL` needs schema creation rights in its database.

MockMvc in this port observes the rendered HTTP response, not `ModelAndView`, `BindingResult`, Mockito call counts, annotation metadata or a Java exception type. The exact adaptations are:

| Java controller methods | Rust evidence and omitted assertions |
| --- | --- |
| `OwnerControllerTests#initCreationForm`, `#initFindForm` | Status plus the corresponding form and owner input in rendered HTML. No model-attribute existence or exact view-name call. |
| `OwnerControllerTests#processCreationFormSuccess` | 3xx, session-rewritten target and cookie, then the new owner's name through the real repository. |
| `OwnerControllerTests#processCreationFormHasErrors`, `#processUpdateOwnerFormHasErrors` | Status, form, and two rendered blank-field messages with the given address/telephone inputs. No `BindingResult` field metadata. Update also verifies the old owner is still stored. |
| `OwnerControllerTests#processCreationFormRejectsCityLongerThanColumn`, `#processCreationFormRejectsAddressLongerThanColumn` | Status, form and field-specific rendered maximum (`80`/`255`), not a Java `Size` error code or an actual database column-length exception. |
| `OwnerControllerTests#processFindFormSuccess`, `#processFindFormWithWhitespaceOnlyLastNameReturnsAllOwners` | Status, owners listing and real seeded owner names rather than a stubbed Java `Page` and a view name. No assertion on the repository argument or method call count. |
| `OwnerControllerTests#processFindFormRedirectsOutOfBoundsPageToFirstPage`, `#processFindFormByLastName`, `#processFindFormIgnoresSurroundingWhitespace` | Actual 3xx and `Location` for the page bounds or Franklin's owner route. Does not verify Mockito's repository invocation count. |
| `OwnerControllerTests#processFindFormNoOwnersFound` | Status and rendered search form with the not-found message. Does not inspect `BindingResult` for the `notFound` code. |
| `OwnerControllerTests#initUpdateOwnerForm`, `#showOwner` | Owner properties are read from the form or details HTML, not model objects. The details test uses seeded owner 6, Jean Coleman, to verify nested pet and visit data because seeded George Franklin has no visits. |
| `OwnerControllerTests#processUpdateOwnerFormSuccess` | Actual redirect location including session rewriting, then persisted owner data. Not a check of the Java redirect view expression. |
| `PetControllerTests#initCreationForm`, `PetControllerTests.ProcessCreationFormHasErrors#initUpdateForm` | Status and rendered add/edit form with the appropriate button and birth-date/pet value; no private pet model or view name. |
| `PetControllerTests#processCreationFormSuccess` | Actual redirect and persisted Betty/hamster visible in owner details. |
| `PetControllerTests.ProcessCreationFormHasErrors#processCreationFormWithDuplicateName` | Uses the existing seeded pet Leo (instead of the stubbed `petty`) and asserts rendered duplicate-name text, not `BindingResult`'s `duplicate` code or absence of Java owner model errors. |
| `VisitControllerTests#initNewVisitForm`, `#processNewVisitFormSuccess`, `#processNewVisitFormHasErrorsWhenVisitDateIsNotInFuture` | Uses seeded Samantha (owner 6, pet 7). Checks visit form, actual redirect and stored date/description, or the rendered invalid-date message. No view name or `typeMismatch.visitDate` code inspection. |
| `VetControllerTests#showVetListHtml`, `#showVetListRedirectsOutOfBoundsPageToFirstPage`, `#showResourcesVetList` | Renders a seeded vet in the HTML list rather than inspecting `listVets`. The out-of-bounds high page is `3` rather than `2` because the real data occupies two pages. JSON checks the same status, media type and first vet ID as Java. |
| `WelcomeControllerTests#welcome` | Status and the rendered Welcome heading, not the template name. |

Methods not represented in `mock_mvc_controllers.rs` are unported in this test slice. In particular, the tests do not simulate repository-thrown constraint failures or mismatched owner IDs inserted through Java flash/model state.
