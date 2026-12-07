//! Compile-time bean graph check for `#[application]`.
//!
//! Reads the crate's module tree from disk, starting at the file that contains `#[application]`
//! (it must be the crate root: `main.rs`, `lib.rs` or a single-file bin/test). Collects every
//! stereotype struct and `#[bean]` method, then reports, for injection points whose type is
//! declared in this crate (only this crate's macros can register beans of its own types):
//! missing beans, ambiguous candidates and dependency cycles.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use syn::{FnArg, ImplItem, Item, Pat, ReturnType, Type};

use crate::util::{
    BeanOpts, Kind, arc_inner, attr_name, camel, classify, default_bean_name, take_point_opts,
    type_key,
};

const STEREOTYPES: &[&str] = &[
    "component",
    "service",
    "repository",
    "controller",
    "configuration",
    "rest_controller",
];

struct Point {
    kind: Kind,
    key: String,
    qualifier: Option<String>,
    name: Option<String>,
    label: String,
}

struct Bean {
    name: String,
    keys: Vec<String>,
    primary: bool,
    fallback: bool,
    priority: Option<i64>,
    qualifiers: Vec<String>,
    aliases: Vec<String>,
    autowire_candidate: bool,
    default_candidate: bool,
    points: Vec<Point>,
    /// Registered only under some profiles (`#[profile]`): never counted as an extra candidate
    /// for ambiguity, and never relied on to satisfy a required dependency.
    conditional: bool,
    file: String,
}

#[derive(Default)]
struct Crate {
    beans: Vec<Bean>,
    /// Local type name -> number of declarations.
    local_types: HashMap<String, usize>,
}

fn is_stereo(attrs: &[syn::Attribute]) -> Option<(String, proc_macro2::TokenStream)> {
    attrs.iter().find_map(|a| {
        let n = attr_name(a)?;
        STEREOTYPES.contains(&n.as_str()).then(|| {
            let args = match &a.meta {
                syn::Meta::List(l) => l.tokens.clone(),
                _ => proc_macro2::TokenStream::new(),
            };
            (n, args)
        })
    })
}

fn lit_int(e: &Option<syn::Expr>) -> Option<i64> {
    match e {
        Some(syn::Expr::Lit(l)) => match &l.lit {
            syn::Lit::Int(i) => i.base10_parse().ok(),
            _ => None,
        },
        Some(syn::Expr::Unary(u)) if matches!(u.op, syn::UnOp::Neg(_)) => {
            lit_int(&Some((*u.expr).clone())).map(|v| -v)
        }
        _ => None,
    }
}

fn collect_items(items: &[Item], dir: &Path, file: &str, out: &mut Crate, depth: usize) {
    if depth > 32 {
        return;
    }
    for it in items {
        match it {
            Item::Struct(s) => {
                *out.local_types.entry(s.ident.to_string()).or_default() += 1;
                if s.attrs
                    .iter()
                    .any(|a| attr_name(a).as_deref() == Some("configuration_properties"))
                {
                    let mut opts = BeanOpts::new();
                    let mut attrs = s.attrs.clone();
                    let _ = opts.take_helpers(&mut attrs);
                    let ty = s.ident.to_string();
                    out.beans.push(Bean {
                        name: default_bean_name(&ty),
                        keys: vec![ty],
                        primary: opts.primary,
                        fallback: opts.fallback,
                        priority: lit_int(&opts.priority),
                        qualifiers: opts.qualifiers.clone(),
                        aliases: Vec::new(),
                        autowire_candidate: true,
                        default_candidate: true,
                        points: Vec::new(),
                        conditional: !opts.profiles.is_empty(),
                        file: file.to_string(),
                    });
                    continue;
                }
                let Some((_, args)) = is_stereo(&s.attrs) else {
                    continue;
                };
                let mut opts = BeanOpts::new();
                let mut attrs = s.attrs.clone();
                if opts.parse_args(args).is_err() || opts.take_helpers(&mut attrs).is_err() {
                    continue;
                }
                let ty = s.ident.to_string();
                let mut keys = vec![ty.clone()];
                keys.extend(opts.provides.iter().filter_map(type_key));
                let mut points = Vec::new();
                for f in &s.fields {
                    let mut fa = f.attrs.clone();
                    let Ok(po) = take_point_opts(&mut fa) else {
                        continue;
                    };
                    if po.default.is_some() || po.value.is_some() {
                        continue;
                    }
                    let Some((kind, t)) = classify(&f.ty) else {
                        continue;
                    };
                    let Some(key) = type_key(t) else { continue };
                    let fname = f.ident.as_ref().map(|i| i.to_string());
                    points.push(Point {
                        kind,
                        key,
                        qualifier: po.qualifier,
                        label: format!("field `{}` of `{ty}`", fname.clone().unwrap_or_default()),
                        name: fname,
                    });
                }
                out.beans.push(Bean {
                    name: opts.name.clone().unwrap_or_else(|| default_bean_name(&ty)),
                    keys,
                    primary: opts.primary,
                    fallback: opts.fallback,
                    priority: lit_int(&opts.priority),
                    qualifiers: opts.qualifiers.clone(),
                    aliases: opts.aliases.clone(),
                    autowire_candidate: opts.autowire_candidate,
                    default_candidate: opts.default_candidate,
                    points,
                    conditional: !opts.profiles.is_empty(),
                    file: file.to_string(),
                });
            }
            Item::Enum(e) => *out.local_types.entry(e.ident.to_string()).or_default() += 1,
            Item::Trait(t) => {
                *out.local_types
                    .entry(format!("dyn {}", t.ident))
                    .or_default() += 1
            }
            Item::Type(t) => *out.local_types.entry(t.ident.to_string()).or_default() += 2,
            Item::Impl(imp) => {
                let Some((stereo, _)) = is_stereo(&imp.attrs) else {
                    continue;
                };
                if stereo != "configuration" {
                    continue;
                }
                let Some(cfg) = type_key(&imp.self_ty) else {
                    continue;
                };
                for ii in &imp.items {
                    let ImplItem::Fn(f) = ii else { continue };
                    let Some(bean_attr) = f
                        .attrs
                        .iter()
                        .find(|a| attr_name(a).as_deref() == Some("bean"))
                    else {
                        continue;
                    };
                    let mut opts = BeanOpts::new();
                    let args = match &bean_attr.meta {
                        syn::Meta::List(l) => l.tokens.clone(),
                        _ => proc_macro2::TokenStream::new(),
                    };
                    let mut attrs = f.attrs.clone();
                    if opts.parse_args(args).is_err() || opts.take_helpers(&mut attrs).is_err() {
                        continue;
                    }
                    let ReturnType::Type(_, ret) = &f.sig.output else {
                        continue;
                    };
                    let Some(key) = bean_key(ret) else { continue };
                    let m = f.sig.ident.to_string();
                    let mut keys = vec![key];
                    keys.extend(opts.provides.iter().filter_map(type_key));
                    let mut points = Vec::new();
                    if matches!(f.sig.inputs.first(), Some(FnArg::Receiver(_))) {
                        points.push(Point {
                            kind: Kind::Required,
                            key: cfg.clone(),
                            qualifier: None,
                            name: None,
                            label: format!("`#[bean] {m}` (its configuration `{cfg}`)"),
                        });
                    }
                    for a in &f.sig.inputs {
                        let FnArg::Typed(pt) = a else { continue };
                        let mut pa = pt.attrs.clone();
                        let Ok(po) = take_point_opts(&mut pa) else {
                            continue;
                        };
                        let Some((kind, t)) = classify(&pt.ty) else {
                            continue;
                        };
                        let Some(k) = type_key(t) else { continue };
                        let pname = match &*pt.pat {
                            Pat::Ident(pi) => Some(pi.ident.to_string()),
                            _ => None,
                        };
                        points.push(Point {
                            kind,
                            key: k,
                            qualifier: po.qualifier,
                            label: format!(
                                "parameter `{}` of `#[bean] {m}`",
                                pname.clone().unwrap_or_default()
                            ),
                            name: pname,
                        });
                    }
                    out.beans.push(Bean {
                        name: opts.name.clone().unwrap_or_else(|| camel(&m)),
                        keys,
                        primary: opts.primary,
                        fallback: opts.fallback,
                        priority: lit_int(&opts.priority),
                        qualifiers: opts.qualifiers.clone(),
                        aliases: opts.aliases.clone(),
                        autowire_candidate: opts.autowire_candidate,
                        default_candidate: opts.default_candidate,
                        points,
                        conditional: !opts.profiles.is_empty(),
                        file: file.to_string(),
                    });
                }
            }
            Item::Mod(m) => {
                let path_attr = m.attrs.iter().find_map(|a| {
                    if attr_name(a).as_deref() != Some("path") {
                        return None;
                    }
                    match &a.meta {
                        syn::Meta::NameValue(nv) => match &nv.value {
                            syn::Expr::Lit(syn::ExprLit {
                                lit: syn::Lit::Str(s),
                                ..
                            }) => Some(s.value()),
                            _ => None,
                        },
                        _ => None,
                    }
                });
                let name = m.ident.to_string();
                if let Some((_, inline)) = &m.content {
                    collect_items(inline, &dir.join(&name), file, out, depth + 1);
                    continue;
                }
                let candidates: Vec<PathBuf> = match path_attr {
                    Some(p) => vec![dir.join(p)],
                    None => vec![
                        dir.join(format!("{name}.rs")),
                        dir.join(&name).join("mod.rs"),
                    ],
                };
                for c in candidates {
                    if let Ok(src) = std::fs::read_to_string(&c) {
                        if let Ok(f) = syn::parse_file(&src) {
                            let is_mod_rs = c.file_name().is_some_and(|n| n == "mod.rs");
                            let child_dir = if is_mod_rs {
                                c.parent().map(Path::to_path_buf).unwrap_or_default()
                            } else {
                                dir.join(&name)
                            };
                            let fname = c.display().to_string();
                            collect_items(&f.items, &child_dir, &fname, out, depth + 1);
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

fn bean_key(ret: &Type) -> Option<String> {
    if let Type::Path(p) = ret {
        if let Some(seg) = p.path.segments.last() {
            if seg.ident == "Result" {
                if let syn::PathArguments::AngleBracketed(a) = &seg.arguments {
                    if let Some(syn::GenericArgument::Type(ok)) = a.args.first() {
                        return type_key(arc_inner(ok).unwrap_or(ok));
                    }
                }
                return None;
            }
        }
    }
    type_key(arc_inner(ret).unwrap_or(ret))
}

fn base_ident(key: &str) -> &str {
    key.split('<').next().unwrap_or(key)
}

/// Runs the check on the crate whose root file is `root`. Returns error messages.
pub fn check(root: &Path) -> Vec<String> {
    let Ok(src) = std::fs::read_to_string(root) else {
        return Vec::new();
    };
    let Ok(file) = syn::parse_file(&src) else {
        return Vec::new();
    };
    let dir = root.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut c = Crate::default();
    collect_items(&file.items, &dir, &root.display().to_string(), &mut c, 0);
    analyze(&c)
}

fn matches_name(b: &Bean, n: &str) -> bool {
    b.name == n || b.aliases.iter().any(|a| a == n)
}

fn analyze(c: &Crate) -> Vec<String> {
    let mut errors = Vec::new();
    // Bean names declared twice would make the analysis guess; Spring rejects them at startup.
    let mut by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for b in &c.beans {
        *by_name.entry(&b.name).or_default() += 1;
    }
    let local = |key: &str| c.local_types.get(base_ident(key)).copied() == Some(1);

    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); c.beans.len()];
    for (i, b) in c.beans.iter().enumerate() {
        for p in &b.points {
            let mut cands: Vec<usize> = c
                .beans
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && o.keys.contains(&p.key) && o.autowire_candidate)
                .filter(|(_, o)| match &p.qualifier {
                    Some(q) => o.qualifiers.iter().any(|x| x == q) || matches_name(o, q),
                    None => o.default_candidate,
                })
                .map(|(j, _)| j)
                .collect();
            if p.kind == Kind::Provider {
                continue;
            }
            if p.kind == Kind::Collection {
                edges[i].extend(cands);
                continue;
            }
            if cands.is_empty() {
                if p.kind == Kind::Required && local(&p.key) {
                    let q = p
                        .qualifier
                        .as_ref()
                        .map(|q| format!(" qualified as \"{q}\""))
                        .unwrap_or_default();
                    errors.push(format!(
                        "NoSuchBeanDefinitionException: {} in {} requires a bean of type `{}`{q}, but no #[component]/#[bean] in this crate provides one",
                        p.label, b.file, p.key
                    ));
                }
                continue;
            }
            if cands.len() > 1 {
                match choose(c, &cands, p) {
                    Ok(j) => cands = vec![j],
                    Err(e) => {
                        // Profile-conditional candidates may be mutually exclusive at runtime;
                        // the startup validation decides for the active profiles.
                        let conditional = cands.iter().any(|&j| c.beans[j].conditional);
                        if local(&p.key) && !conditional {
                            errors.push(format!("NoUniqueBeanDefinitionException: {} in {} requires a single bean of type `{}`, but {e}", p.label, b.file, p.key));
                        }
                        continue;
                    }
                }
            }
            cands.retain(|&j| !c.beans[j].conditional);
            edges[i].extend(cands);
        }
    }
    if let Some(cycle) = find_cycle(&edges) {
        let path: Vec<String> = cycle
            .iter()
            .map(|&i| format!("{} ({})", c.beans[i].name, c.beans[i].keys[0]))
            .collect();
        errors.push(format!(
            "BeanCurrentlyInCreationException: dependency cycle between beans: {}. Break it with ObjectProvider<T> injection on one edge",
            path.join(" -> ")
        ));
    }
    let _ = by_name;
    errors
}

/// Mirrors `DefaultListableBeanFactory::determine_autowire_candidate`.
fn choose(c: &Crate, cands: &[usize], p: &Point) -> Result<usize, String> {
    let names = || {
        cands
            .iter()
            .map(|&j| c.beans[j].name.clone())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let primaries: Vec<usize> = cands
        .iter()
        .copied()
        .filter(|&j| c.beans[j].primary)
        .collect();
    if primaries.len() > 1 {
        return Err(format!(
            "more than one #[primary] bean was found among candidates: [{}]",
            names()
        ));
    }
    if let [j] = primaries[..] {
        return Ok(j);
    }
    let non_fallback: Vec<usize> = cands
        .iter()
        .copied()
        .filter(|&j| !c.beans[j].fallback)
        .collect();
    if let [j] = non_fallback[..] {
        return Ok(j);
    }
    if let Some(n) = &p.name {
        let cn = camel(n);
        if let Some(&j) = cands
            .iter()
            .find(|&&j| matches_name(&c.beans[j], n) || matches_name(&c.beans[j], &cn))
        {
            return Ok(j);
        }
    }
    let prios: Vec<(usize, i64)> = cands
        .iter()
        .filter_map(|&j| c.beans[j].priority.map(|p| (j, p)))
        .collect();
    if let Some(min) = prios.iter().map(|(_, p)| *p).min() {
        let best: Vec<_> = prios.iter().filter(|(_, p)| *p == min).collect();
        if best.len() == 1 {
            return Ok(best[0].0);
        }
        return Err(format!(
            "multiple beans share the highest #[priority({min})] among candidates: [{}]",
            names()
        ));
    }
    Err(format!(
        "{} candidates were found: [{}]. Mark one #[primary], add #[qualifier(\"..\")] to the injection point, or name the field after a bean",
        cands.len(),
        names()
    ))
}

fn find_cycle(edges: &[Vec<usize>]) -> Option<Vec<usize>> {
    let n = edges.len();
    let mut state = vec![0u8; n];
    let mut stack = Vec::new();
    fn dfs(
        v: usize,
        edges: &[Vec<usize>],
        state: &mut [u8],
        stack: &mut Vec<usize>,
    ) -> Option<Vec<usize>> {
        state[v] = 1;
        stack.push(v);
        let mut seen = HashSet::new();
        for &w in &edges[v] {
            if !seen.insert(w) {
                continue;
            }
            if state[w] == 1 {
                let start = stack.iter().position(|&x| x == w).unwrap_or(0);
                let mut cyc = stack[start..].to_vec();
                cyc.push(w);
                return Some(cyc);
            }
            if state[w] == 0 {
                if let Some(c) = dfs(w, edges, state, stack) {
                    return Some(c);
                }
            }
        }
        stack.pop();
        state[v] = 2;
        None
    }
    for v in 0..n {
        if state[v] == 0 {
            if let Some(c) = dfs(v, edges, &mut state, &mut stack) {
                return Some(c);
            }
        }
    }
    None
}
