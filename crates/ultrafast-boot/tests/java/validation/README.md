# Translated Bean Validation golden

`validation_host_golden.py` validates the same translated Java form and real
Hibernate Validator 9.1.6.Final form. It covers inherited fields, non-null and
non-blank constraints, UTF-16 size, the PetClinic ten-digit phone pattern,
field cascade, group inheritance, and English default/custom messages. The
last build deliberately uses a different pattern and must report `UF0100` at
the annotation with a prefilled issue URL.

The native adapter reads `AppMetadata` and field values from the current heap.
The fixture-only registry invokes it through the same public entry that a
request binder can call. It is not the shipped validator: controller parameter
validation, generic patterns, email, record and getter annotations, container
cascades and complete message bundle semantics need their production routing
and parity cases before enabling a built-in registry entry.
