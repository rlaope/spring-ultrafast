//! The translated request's authentication lives on the original Java heap.

use ultrafast_translate::runtime::{Heap, JavaResult, Value};

const HOLDER: &str = "org.springframework.security.core.context.SecurityContextHolder";
const CONTEXT: &str = "org.springframework.security.core.context.SecurityContext";
const CONTEXT_IMPL: &str = "org.springframework.security.core.context.SecurityContextImpl";
const CONTEXT_SLOT: &str =
    "org.springframework.security.core.context.SecurityContextHolder#current";
const TOKEN: &str = "org.springframework.security.authentication.AbstractAuthenticationToken";
#[cfg(feature = "dsl")]
const ANONYMOUS: &str = "org.springframework.security.authentication.AnonymousAuthenticationToken";
const AUTHENTICATION: &str = "org.springframework.security.core.Authentication";
const AUTHORITY: &str = "org.springframework.security.core.GrantedAuthority";
const CREDENTIALS_CONTAINER: &str = "org.springframework.security.core.CredentialsContainer";

struct AuthenticationToken {
    // Copy the collection rather than keeping the caller's mutable collection.
    // Its entries remain references on the same heap.
    _authorities: Vec<Value>,
    authenticated: bool,
}

pub fn authentication_type(heap: &mut Heap) {
    heap.set_parents(
        AUTHENTICATION,
        &["java.security.Principal", "java.io.Serializable"],
    );
}

pub fn token_type(heap: &mut Heap) {
    authentication_type(heap);
    heap.set_parents(
        TOKEN,
        &["java.lang.Object", AUTHENTICATION, CREDENTIALS_CONTAINER],
    );
    heap.register_virtual(TOKEN, "setAuthenticated(boolean)", set_authenticated);
    heap.register_virtual(TOKEN, "isAuthenticated()", is_authenticated);
}

pub fn initialize_token(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [collection] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    let mut authorities = Vec::new();
    if collection != Value::Null {
        let iter = heap.invoke_virtual(collection, "iterator()", &[])?;
        loop {
            match heap.invoke_virtual(iter, "hasNext()", &[])? {
                Value::Boolean(false) => break,
                Value::Boolean(true) => {
                    let authority = heap.invoke_virtual(iter, "next()", &[])?;
                    if authority == Value::Null {
                        return Err(heap.throw_with_message(
                            "java.lang.IllegalArgumentException",
                            "Authorities collection cannot contain any null elements",
                        ));
                    }
                    if !heap.is_instance(authority, AUTHORITY) {
                        return Err(heap.throw("java.lang.ClassCastException"));
                    }
                }
                _ => return Err(heap.throw("java.lang.VerifyError")),
            }
        }
        let snapshot = heap.invoke_virtual(collection, "toArray()", &[])?;
        let Value::Int(len) = heap.array_length(snapshot)? else {
            return Err(heap.throw("java.lang.VerifyError"));
        };
        for index in 0..len {
            authorities.push(heap.array_get(snapshot, index)?);
        }
    }
    heap.set_native_traced(
        receiver,
        AuthenticationToken {
            _authorities: authorities,
            authenticated: false,
        },
        |state, visit| state._authorities.iter().copied().for_each(visit),
    )?;
    Ok(Value::Void)
}

pub fn is_authenticated(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(Value::Boolean(
        heap.native_mut::<AuthenticationToken>(receiver)?
            .authenticated,
    ))
}

pub fn set_authenticated(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [Value::Boolean(authenticated)] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    heap.native_mut::<AuthenticationToken>(receiver)?
        .authenticated = authenticated;
    Ok(Value::Void)
}

pub fn abstract_method(heap: &mut Heap, _: Value, _: &[Value]) -> JavaResult {
    Err(heap.throw("java.lang.AbstractMethodError"))
}

pub fn context_type(heap: &mut Heap) {
    heap.set_parents(CONTEXT, &["java.io.Serializable"]);
    heap.set_parents(CONTEXT_IMPL, &["java.lang.Object", CONTEXT]);
    heap.register_virtual(CONTEXT_IMPL, "getAuthentication()", get_authentication);
    heap.register_virtual(
        CONTEXT_IMPL,
        "setAuthentication(org.springframework.security.core.Authentication)",
        set_authentication,
    );
}

pub fn holder_type(heap: &mut Heap) {
    context_type(heap);
    heap.set_parents(HOLDER, &["java.lang.Object"]);
    heap.set_static(CONTEXT_SLOT, Value::Null);
}

fn empty_context(heap: &mut Heap) -> JavaResult {
    let context = heap.object(CONTEXT_IMPL, &[]);
    heap.set_native_traced(context, Value::Null, |value, visit| visit(*value))?;
    Ok(context)
}

pub fn get_context(heap: &mut Heap, _: &[Value]) -> JavaResult {
    let context = heap.get_static(CONTEXT_SLOT).unwrap_or(Value::Null);
    if context == Value::Null {
        let context = empty_context(heap)?;
        heap.set_static(CONTEXT_SLOT, context);
        Ok(context)
    } else {
        Ok(context)
    }
}

pub fn clear_context(heap: &mut Heap, _: &[Value]) -> JavaResult {
    heap.set_static(CONTEXT_SLOT, Value::Null);
    Ok(Value::Void)
}

fn get_authentication(heap: &mut Heap, receiver: Value, _: &[Value]) -> JavaResult {
    Ok(*heap.native_mut::<Value>(receiver)?)
}

fn set_authentication(heap: &mut Heap, receiver: Value, args: &[Value]) -> JavaResult {
    let [authentication] = *args else {
        return Err(heap.throw("java.lang.VerifyError"));
    };
    *heap.native_mut::<Value>(receiver)? = authentication;
    Ok(Value::Void)
}

/// Start a fresh context for a synchronous, serialized servlet dispatch.
/// The continuation must run filters and controllers on this same heap.
/// Restore the outer context on return, including a thrown Java exception.
pub fn with_request_context<T>(
    heap: &mut Heap,
    run: impl FnOnce(&mut Heap) -> JavaResult<T>,
) -> JavaResult<T> {
    let previous = heap.get_static(CONTEXT_SLOT).unwrap_or(Value::Null);
    heap.set_static(CONTEXT_SLOT, Value::Null);
    let result = run(heap);
    heap.set_static(CONTEXT_SLOT, previous);
    result
}

#[cfg(feature = "dsl")]
pub(crate) fn request_authentication(heap: &mut Heap) -> JavaResult {
    let context = get_context(heap, &[])?;
    get_authentication(heap, context, &[])
}

#[cfg(feature = "dsl")]
pub(crate) fn install_anonymous(heap: &mut Heap) -> JavaResult<()> {
    let context = get_context(heap, &[])?;
    if get_authentication(heap, context, &[])? != Value::Null {
        return Ok(());
    }
    token_type(heap);
    crate::authority_type(heap);
    heap.set_parents(ANONYMOUS, &[TOKEN]);
    heap.register_virtual(ANONYMOUS, "getPrincipal()", |heap, _, _| {
        Ok(heap.intern(&"anonymousUser".encode_utf16().collect::<Vec<_>>()))
    });
    heap.register_virtual(ANONYMOUS, "getCredentials()", |heap, _, _| {
        Ok(heap.intern(&[]))
    });
    let role = heap.object(
        "org.springframework.security.core.authority.SimpleGrantedAuthority",
        &[],
    );
    let name = heap.intern(&"ROLE_ANONYMOUS".encode_utf16().collect::<Vec<_>>());
    crate::initialize_authority(heap, role, &[name])?;
    let token = heap.object(ANONYMOUS, &[]);
    heap.set_native_traced(
        token,
        AuthenticationToken {
            _authorities: vec![role],
            authenticated: true,
        },
        |state, visit| state._authorities.iter().copied().for_each(visit),
    )?;
    set_authentication(heap, context, &[token])?;
    Ok(())
}

#[cfg(feature = "dsl")]
pub(crate) fn request_is_anonymous(heap: &mut Heap) -> JavaResult<bool> {
    let token = request_authentication(heap)?;
    Ok(token == Value::Null || heap.is_instance(token, ANONYMOUS))
}

#[cfg(feature = "dsl")]
pub(crate) fn request_authenticated(heap: &mut Heap) -> JavaResult<bool> {
    let authentication = request_authentication(heap)?;
    if authentication == Value::Null || heap.is_instance(authentication, ANONYMOUS) {
        return Ok(false);
    }
    match heap.invoke_virtual(authentication, "isAuthenticated()", &[])? {
        Value::Boolean(authenticated) => Ok(authenticated),
        _ => Err(heap.throw("java.lang.VerifyError")),
    }
}

/// Resolve the no-expression form of `@AuthenticationPrincipal` against the
/// current request context. Both the token and its principal keep Java identity.
pub fn principal_argument(
    heap: &mut Heap,
    target: &str,
    error_on_invalid_type: bool,
) -> JavaResult {
    let context = get_context(heap, &[])?;
    let authentication = get_authentication(heap, context, &[])?;
    if authentication == Value::Null {
        return Ok(Value::Null);
    }
    let principal = heap.invoke_virtual(authentication, "getPrincipal()", &[])?;
    if principal == Value::Null || heap.is_instance(principal, target) {
        Ok(principal)
    } else if error_on_invalid_type {
        Err(heap.throw("java.lang.ClassCastException"))
    } else {
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn principal_scope_restores_outer_context_after_a_throw() -> JavaResult<()> {
        let mut heap = Heap::default();
        holder_type(&mut heap);
        let outer = get_context(&mut heap, &[])?;
        heap.register_virtual("test.Token", "getPrincipal()", |heap, receiver, _| {
            Ok(*heap.native_mut::<Value>(receiver)?)
        });
        let token = heap.object("test.Token", &[]);
        let principal = heap.string("principal".encode_utf16().collect());
        heap.set_native_traced(token, principal, |value, visit| visit(*value))?;
        let sentinel = heap.throw("java.lang.IllegalStateException");
        let result: JavaResult<()> = with_request_context(&mut heap, |heap| {
            assert_eq!(
                principal_argument(heap, "java.lang.String", false)?,
                Value::Null
            );
            let current = get_context(heap, &[])?;
            assert_ne!(current, outer);
            set_authentication(heap, current, &[token])?;
            assert_eq!(
                principal_argument(heap, "java.lang.String", false)?,
                principal
            );
            assert_eq!(
                principal_argument(heap, "java.lang.Integer", false)?,
                Value::Null
            );
            let bad_type = principal_argument(heap, "java.lang.Integer", true).unwrap_err();
            assert_eq!(heap.class(bad_type.0), Some("java.lang.ClassCastException"));
            Err(sentinel)
        });
        assert_eq!(result, Err(sentinel));
        assert_eq!(get_context(&mut heap, &[])?, outer);
        assert_eq!(
            principal_argument(&mut heap, "java.lang.String", false)?,
            Value::Null
        );
        Ok(())
    }
}
