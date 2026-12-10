//! Load and flush collection edges on the owning execution's persistence context.
use super::*;
use ultrafast_data_jpa::dialect::Binds;
use ultrafast_orm::relationship::Relationship;

const LAZY_SET: &str = "ultrafast.jpa.PersistentSet";
const LAZY_FAILURE: &str = "org.hibernate.LazyInitializationException";

#[derive(Clone)]
struct LazySet {
    context: Option<u64>,
    owner: &'static str,
    id: i64,
    field: MemberId<'static>,
    backing: Option<Value>,
}

fn install_set(
    heap: &mut Heap,
    owner: &Entity,
    id: i64,
    collection: &Collection,
    receiver: Value,
) -> JavaResult<()> {
    ultrafast_jdk::hash::set_type(heap);
    heap.set_parents(LAZY_SET, &["java.util.Set"]);
    heap.set_parents(LAZY_FAILURE, &["java.lang.RuntimeException"]);
    macro_rules! forward {
        ($($slot:literal),* $(,)?) => {
            $(heap.register_virtual(LAZY_SET, $slot, |heap, receiver, args| {
                let target = initialize(heap, receiver)?;
                heap.invoke_virtual(target, $slot, args)
            });)*
        };
    }
    forward!(
        "size()",
        "iterator()",
        "contains(java.lang.Object)",
        "add(java.lang.Object)",
        "remove(java.lang.Object)",
        "toArray()",
        "equals(java.lang.Object)",
        "hashCode()",
        "toString()"
    );
    let state = store(heap)?;
    let context = state.transaction.as_ref().map(|_| state.context_id);
    let value = heap.object(LAZY_SET, &[]);
    heap.set_native_traced(
        value,
        LazySet {
            owner: owner.class,
            id,
            field: collection.field,
            context,
            backing: None,
        },
        |state, visit| state.backing.into_iter().for_each(visit),
    )?;
    heap.app_write_field(collection.field, Some(receiver), value)
}

fn initialize(heap: &mut Heap, receiver: Value) -> JavaResult {
    let current = heap.native_mut::<LazySet>(receiver)?.clone();
    if let Some(backing) = current.backing {
        return Ok(backing);
    }
    let state = store(heap)?;
    if state.transaction.is_none() || current.context != Some(state.context_id) {
        return Err(
            heap.throw_with_message(LAZY_FAILURE, "could not initialize collection: no Session")
        );
    }
    let entity = entity_for(heap, current.owner)?;
    let collection = entity
        .collections
        .iter()
        .find(|c| c.field == current.field)
        .ok_or_else(|| heap.throw("java.lang.VerifyError"))?;
    let key = entity.bound_id(heap, current.id)?;
    let values = fetch(heap, &entity, collection, key)?;
    drain(heap)?;
    let backing = associations::set(heap)?;
    associations::materialize(heap, backing, values)?;
    heap.native_mut::<LazySet>(receiver)?.backing = Some(backing);
    Ok(backing)
}

fn select(
    heap: &mut Heap,
    owner: &Entity,
    collection: &Collection,
    target: &Entity,
    key: SqlValue,
) -> JavaResult<Vec<DbRow>> {
    let sql = collection
        .select(owner, target, store(heap)?.dialect)
        .map_err(|error| database_error(heap, error))?;
    rows(heap, &sql, vec![key], false)
}

fn fetch(
    heap: &mut Heap,
    owner: &Entity,
    collection: &Collection,
    key: SqlValue,
) -> JavaResult<Vec<Value>> {
    let target = entity_for(heap, collection.target)?;
    select(heap, owner, collection, &target, key)?
        .iter()
        .map(|record| target.hydrate_row(heap, record))
        .collect()
}

pub(super) fn drain(heap: &mut Heap) -> JavaResult<()> {
    while let Some((class, id, bean)) = store(heap)?.hydrating.pop_front() {
        let entity = entity_for(heap, class)?;
        for collection in &entity.collections {
            if collection.eager {
                let key = entity.bound_id(heap, id)?;
                let values = fetch(heap, &entity, collection, key)?;
                let receiver = collection.path.owner(heap, bean, !values.is_empty())?;
                if receiver != Value::Null {
                    associations::populate(heap, receiver, collection, values)?;
                }
            } else {
                let receiver = collection.path.owner(heap, bean, false)?;
                if receiver != Value::Null {
                    install_set(heap, &entity, id, collection, receiver)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn flush(heap: &mut Heap) -> JavaResult<()> {
    let managed = store(heap)?.identities.clone();
    for ((class, id), bean) in managed {
        let entity = entity_for(heap, class)?;
        let key = entity.bound_id(heap, id)?;
        save_collections(heap, &entity, bean, key, false)?;
    }
    Ok(())
}

pub(super) fn save_collections(
    heap: &mut Heap,
    entity: &Entity,
    bean: Value,
    key: SqlValue,
    explicit_save: bool,
) -> JavaResult<()> {
    let dialect = store(heap)?.dialect;
    for collection in &entity.collections {
        let mapping = collection.owned();
        if collection.read_only()
            || mapping.is_none() && !collection.cascade.persist
            || !explicit_save && matches!(mapping, Some(Relationship::ForeignKey(_)))
        {
            continue;
        }
        let receiver = collection.path.read(heap, bean, collection.field)?;
        let initialized = if heap.class(receiver) == Some(LAZY_SET) {
            let Some(backing) = heap.native_mut::<LazySet>(receiver)?.backing else {
                // An unfetched member is not state carried by a JPA merge or dirty flush.
                continue;
            };
            backing
        } else {
            receiver
        };
        let target = entity_for(heap, collection.target)?;
        let children = associations::read_collection(heap, initialized)?;
        let mut retained = BTreeSet::new();
        for child in children {
            let child_id = heap.app_read_field(target.id, Some(child))?;
            if collection.cascade.all || child_id == Value::Null && collection.cascade.persist {
                save_graph(heap, &target, child)?;
            }
            let child_id = heap.app_read_field(target.id, Some(child))?;
            let id = host_sql(heap, child_id)?.as_i64().ok_or_else(|| {
                database_error(heap, "transient collection target without cascade PERSIST")
            })?;
            retained.insert(id);
        }
        let Some(mapping) = mapping else {
            // No orphanRemoval: dropping a member of the inverse side is not a delete.
            continue;
        };
        let mut prior = BTreeSet::new();
        for row in select(heap, entity, collection, &target, key.clone())? {
            prior.insert(row_key(heap, &target, &row)?);
        }
        let mut binds = Binds::new(dialect);
        let (first, second) = (binds.marker(0), binds.marker(1));
        let ident = |name| dialect.identifier(name);
        let (insert, delete) = match mapping {
            Relationship::ForeignKey(fk) => {
                let (table, fk, id) = (ident(target.table), ident(fk), ident(target.id_column()));
                (
                    format!("UPDATE {table} SET {fk} = {first} WHERE {id} = {second}"),
                    format!(
                        "UPDATE {table} SET {fk} = NULL WHERE {fk} = {first} AND {id} = {second}"
                    ),
                )
            }
            Relationship::JoinTable {
                table,
                owner,
                target,
            } => {
                let (table, owner, target) = (ident(table), ident(owner), ident(target));
                (
                    format!("INSERT INTO {table} ({owner}, {target}) VALUES ({first}, {second})"),
                    format!("DELETE FROM {table} WHERE {owner} = {first} AND {target} = {second}"),
                )
            }
        };
        for id in prior.difference(&retained) {
            let child = target.bound_id(heap, *id)?;
            rows(heap, &delete, vec![key.clone(), child], true)?;
        }
        for id in retained.difference(&prior) {
            let child = target.bound_id(heap, *id)?;
            rows(heap, &insert, vec![key.clone(), child], true)?;
        }
    }
    Ok(())
}

fn row_key(heap: &mut Heap, entity: &Entity, row: &DbRow) -> JavaResult<i64> {
    row.named(entity.id_column(), true)
        .map_err(|err| database_error(heap, err))?
        .as_i64()
        .ok_or_else(|| heap.throw("java.lang.VerifyError"))
}

pub(super) fn delete(heap: &mut Heap, entity: &Entity, data: Vec<DbRow>) -> JavaResult<()> {
    let mut visited = BTreeSet::new();
    for row in &data {
        let id = row_key(heap, entity, row)?;
        delete_entity(heap, entity, id, &mut visited)?;
    }
    Ok(())
}

fn delete_entity(
    heap: &mut Heap,
    entity: &Entity,
    id: i64,
    visited: &mut BTreeSet<(&'static str, i64)>,
) -> JavaResult<()> {
    if !visited.insert((entity.class, id)) {
        return Ok(());
    }
    let dialect = store(heap)?.dialect;
    let marker = Binds::new(dialect).marker(0);
    let key = entity.bound_id(heap, id)?;
    for collection in &entity.collections {
        let target = entity_for(heap, collection.target)?;
        let cascade = collection.cascade.all || collection.cascade.remove;
        let children = if cascade {
            select(heap, entity, collection, &target, key.clone())?
        } else {
            Vec::new()
        };
        if let Some(Relationship::JoinTable { table, owner, .. }) = collection.owned() {
            let (table, owner) = (dialect.identifier(table), dialect.identifier(owner));
            rows(
                heap,
                &format!("DELETE FROM {table} WHERE {owner} = {marker}"),
                vec![key.clone()],
                true,
            )?;
        } else if collection.owned().is_none()
            && !cascade
            && let Relationship::JoinTable { table, owner, .. } = collection
                .relationship(entity, &target)
                .map_err(|error| database_error(heap, error))?
        {
            let (table, owner) = (dialect.identifier(table), dialect.identifier(owner));
            rows(
                heap,
                &format!("DELETE FROM {table} WHERE {owner} = {marker}"),
                vec![key.clone()],
                true,
            )?;
        }
        for row in &children {
            let child_id = row_key(heap, &target, row)?;
            delete_entity(heap, &target, child_id, visited)?;
        }
    }
    let (table, column) = (
        dialect.identifier(entity.table),
        dialect.identifier(entity.id_column()),
    );
    rows(
        heap,
        &format!("DELETE FROM {table} WHERE {column} = {marker}"),
        vec![key],
        true,
    )?;
    let state = store(heap)?;
    state.identities.remove(&(entity.class, id));
    state.audited.remove(&(entity.class, id));
    Ok(())
}
