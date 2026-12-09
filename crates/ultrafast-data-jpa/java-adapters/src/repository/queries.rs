//! Bounded PartTree plans over attributed scalar, embedded and relationship properties.
use super::*;
use ultrafast_data_jpa::{dialect::Binds, part_tree::IgnoreCase};
use ultrafast_orm::relationship::Relationship;
use ultrafast_translate::runtime::MethodMetadata;

const PAGEABLE: &str = "Lorg/springframework/data/domain/Pageable;";
const PAGE: &str = "Lorg/springframework/data/domain/Page;";
const OPTIONAL: &str = "Ljava/util/Optional;";

#[derive(Clone)]
enum Input {
    Scalar,
    Field(embedded::Path, MemberId<'static>),
    Entity(MemberId<'static>),
}

enum Test {
    Equals {
        column: String,
        subquery: Option<String>,
    },
    Member(String),
}

struct Property {
    path: String,
    input: Input,
    descriptor: String,
    test: Test,
}

#[derive(Clone, Copy)]
enum ResultShape {
    First,
    Page,
    Delete,
}

pub(super) struct Query {
    from: String,
    projection: String,
    shape: ResultShape,
    predicates: Vec<Property>,
    dialect: Dialect,
}

impl Query {
    pub(super) fn build(
        method: &MethodMetadata,
        entity: &Entity,
        entity_descriptor: &str,
        entities: &Entities,
        dialect: Dialect,
    ) -> Result<Self, String> {
        let err = |detail: &str| at(method.origin, detail);
        let mut catalog = properties(entity, entities, dialect, "r", None);
        for f in &entity.fields {
            if let Some(target) = f.reference {
                let target = &entities[target];
                let ident = |name| dialect.identifier(name);
                let path = f.path.property(f.field.name);
                let from = format!(
                    "SELECT 1 FROM {} t WHERE t.{} = r.{} AND ",
                    ident(target.table),
                    ident(target.id_column()),
                    ident(&f.name)
                );
                let joined = properties(target, entities, dialect, "t", Some(&from));
                catalog.extend(
                    joined
                        .into_iter()
                        .filter(|p| matches!(p.test, Test::Equals { .. }))
                        .map(|p| Property {
                            path: format!("{path}.{}", p.path),
                            ..p
                        }),
                );
            }
        }
        let props = catalog.iter().map(|p| p.path.as_str()).collect::<Vec<_>>();
        let tree = PartTree::parse(method.id.name, &props).map_err(|e| err(&e.to_string()))?;
        let (input, output) = method
            .id
            .descriptor
            .split_once(')')
            .ok_or_else(|| err("invalid repository descriptor"))?;
        let input = &input[1..];
        let generic = |ty: &str| {
            format!(
                "({input}){}<{entity_descriptor}>;",
                ty.trim_end_matches(';')
            )
        };
        let shape = match (tree.kind, tree.limit, output) {
            (Kind::Select, Some(1), OPTIONAL)
                if method.generic_signature == Some(generic(OPTIONAL).as_str()) =>
            {
                ResultShape::First
            }
            (Kind::Select, None, PAGE)
                if method.generic_signature == Some(generic(PAGE).as_str()) =>
            {
                ResultShape::Page
            }
            (Kind::Delete, None, "V") => ResultShape::Delete,
            _ => {
                return Err(err(
                    "translated derived query requires Optional findFirst, Page or void delete",
                ));
            }
        };
        let [parts] = tree.groups.as_slice() else {
            return Err(err(
                "translated repository requires a conjunction of derived predicates",
            ));
        };
        if parts.is_empty()
            || tree.distinct
            || !tree.sort.is_empty()
            || parts.iter().any(|p| p.ignore_case != IgnoreCase::Never)
        {
            return Err(err(
                "unsupported distinct, case-insensitive or ordered derived query",
            ));
        }
        let mut predicates = Vec::new();
        let mut expected = String::new();
        for part in parts {
            let (index, _) = catalog.iter().enumerate().find(|(_, p)| p.path == part.property &&
                matches!((&p.test, part.operator), (Test::Equals { .. }, Operator::Equals) | (Test::Member(_), Operator::Containing)))
                .ok_or_else(|| err("translated predicate must compare a mapped scalar/value or test collection membership"))?;
            let property = catalog.swap_remove(index);
            expected.push_str(&property.descriptor);
            predicates.push(property);
        }
        if matches!(shape, ResultShape::Page) {
            expected.push_str(PAGEABLE);
        }
        if input != expected {
            return Err(err(
                "translated derived arguments must match the attributed property types",
            ));
        }
        let projection = entity
            .fields
            .iter()
            .map(|f| format!("r.{}", dialect.identifier(&f.name)))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(Self {
            from: format!(" FROM {} r", dialect.identifier(entity.table)),
            projection,
            shape,
            predicates,
            dialect,
        })
    }

    pub(super) fn invoke(&self, heap: &mut Heap, entity: &Entity, args: &[Value]) -> JavaResult {
        let mut from = self.from.clone();
        let mut binds = Binds::new(self.dialect);
        let mut params = Vec::new();
        for (index, (property, value)) in self.predicates.iter().zip(args).enumerate() {
            let value = if *value == Value::Null {
                SqlValue::Null
            } else {
                match &property.input {
                    Input::Scalar => host_sql(heap, *value)?,
                    Input::Entity(id) => {
                        let id = heap.app_read_field(*id, Some(*value))?;
                        if id == Value::Null {
                            return Err(crate::argument(
                                heap,
                                "query entity parameter has no persistent id",
                            ));
                        }
                        host_sql(heap, id)?
                    }
                    Input::Field(path, member) => {
                        let field = path.read(heap, *value, *member)?;
                        host_sql(heap, field)?
                    }
                }
            };
            from.push_str(if index == 0 { " WHERE " } else { " AND " });
            match &property.test {
                Test::Equals { column, subquery } => {
                    if let Some(sql) = subquery {
                        from.push_str("EXISTS (");
                        from.push_str(sql);
                    }
                    from.push_str(column);
                    if value.is_null() {
                        from.push_str(" IS NULL");
                    } else {
                        from.push_str(" = ");
                        from.push_str(&binds.marker(params.len()));
                        params.push(value);
                    }
                    if subquery.is_some() {
                        from.push(')');
                    }
                }
                Test::Member(sql) => {
                    from.push_str(sql);
                    from.push_str(&binds.marker(params.len()));
                    from.push(')');
                    params.push(value);
                }
            }
        }
        let select = format!("SELECT {}{from}", self.projection);
        match self.shape {
            ResultShape::First => {
                let sql = format!("{select}{}", self.dialect.page(1, 0));
                let result = rows(heap, &sql, params, false)?;
                let value = result
                    .first()
                    .map(|row| entity.hydrate_row(heap, row))
                    .transpose()?
                    .unwrap_or(Value::Null);
                ultrafast_jdk::optional::of_nullable(heap, &[value])
            }
            ResultShape::Page => {
                let pageable = *args
                    .last()
                    .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
                page(
                    heap,
                    entity,
                    (&select, &format!("SELECT count(*){from}")),
                    params,
                    pageable,
                    "r.",
                )
            }
            ResultShape::Delete => {
                if store(heap)?.transaction.is_none() || store(heap)?.read_only {
                    let exception = "jakarta.persistence.TransactionRequiredException";
                    heap.set_parents(exception, &["java.lang.RuntimeException"]);
                    return Err(heap.throw_with_message(
                        exception,
                        "entity removal requires a writable transaction",
                    ));
                }
                let selected = rows(heap, &select, params, false)?;
                graph::delete(heap, entity, selected)?;
                Ok(Value::Null)
            }
        }
    }
}

fn properties(
    entity: &Entity,
    entities: &Entities,
    dialect: Dialect,
    alias: &str,
    from: Option<&str>,
) -> Vec<Property> {
    let ident = |name: &str| dialect.identifier(name);
    let eq = |column: &str| Test::Equals {
        column: format!("{alias}.{}", ident(column)),
        subquery: from.map(str::to_owned),
    };
    let mut result = Vec::new();
    let mut components = BTreeMap::<String, Vec<(&Column, embedded::Path, &'static str)>>::new();
    for field in &entity.fields {
        let path = field.path.property(field.field.name);
        if let Some(target) = field.reference {
            result.push(Property {
                path,
                input: Input::Entity(entities[target].id),
                descriptor: field.field.descriptor.into(),
                test: eq(&field.name),
            });
        } else if field.field == entity.id || field.field.descriptor == TEXT {
            result.push(Property {
                path,
                input: Input::Scalar,
                descriptor: field.field.descriptor.into(),
                test: eq(&field.name),
            });
        }
        for (component, descriptor, suffix) in field.path.prefixes() {
            components
                .entry(component)
                .or_default()
                .push((field, suffix, descriptor));
        }
    }
    for (path, fields) in components {
        if let [(field, suffix, descriptor)] = fields.as_slice()
            && field.field.descriptor == TEXT
            && !entity.collections.iter().any(|rel| {
                rel.path
                    .property(rel.field.name)
                    .starts_with(&format!("{path}."))
            })
        {
            result.push(Property {
                path,
                input: Input::Field(suffix.clone(), field.field),
                descriptor: (*descriptor).into(),
                test: eq(&field.name),
            });
        }
    }
    if from.is_none() {
        for collection in &entity.collections {
            if let Some(Relationship::JoinTable {
                table,
                owner,
                target,
            }) = collection.owned()
            {
                let target_id = &entities[collection.target];
                let binary = target_id.class.replace('.', "/");
                result.push(Property {
                    path: collection.path.property(collection.field.name),
                    input: Input::Entity(target_id.id),
                    descriptor: format!("L{binary};"),
                    test: Test::Member(format!(
                        "EXISTS (SELECT 1 FROM {} j WHERE j.{} = r.{} AND j.{} = ",
                        ident(table),
                        ident(owner),
                        ident(entity.id_column()),
                        ident(target)
                    )),
                });
            }
        }
    }
    result
}

pub(super) fn page(
    heap: &mut Heap,
    entity: &Entity,
    (select, count_sql): (&str, &str),
    params: Vec<SqlValue>,
    pageable: Value,
    qualifier: &str,
) -> JavaResult {
    let page = page_request(heap, pageable)?;
    let dialect = store(heap)?.dialect;
    let mut order_by = Vec::new();
    for order in crate::page::sort(heap, pageable)? {
        let column = entity
            .fields
            .iter()
            .find(|column| {
                column.reference.is_none()
                    && column.path.property(column.field.name) == order.property
            })
            .ok_or_else(|| {
                database_error(
                    heap,
                    format!("unsupported repository sort property {}", order.property),
                )
            })?;
        let column_sql = format!("{qualifier}{}", dialect.identifier(&column.name));
        let column_sql = if order.ignore_case && column.field.descriptor == TEXT {
            format!("LOWER({column_sql})")
        } else {
            column_sql
        };
        let direction = if order.descending { "DESC" } else { "ASC" };
        order_by.push(format!("{column_sql} {direction}"));
    }
    let sort = if order_by.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", order_by.join(", "))
    };
    let sql = format!("{select}{sort}{}", dialect.page(page.size(), page.offset()));
    let data = rows(heap, &sql, params.clone(), false)?;
    let content = data
        .iter()
        .map(|row| entity.hydrate_row(heap, row))
        .collect::<JavaResult<Vec<_>>>()?;
    let size = i64::try_from(content.len()).map_err(|err| database_error(heap, err))?;
    let total = if size < page.size() && (page.offset() == 0 || size != 0) {
        page.offset() + size
    } else {
        rows(heap, count_sql, params, false)?
            .first()
            .ok_or_else(|| heap.throw("java.lang.VerifyError"))?
            .count()
            .map_err(|err| database_error(heap, err))?
    };
    crate::page_from_values(heap, &content, pageable, total)
}
