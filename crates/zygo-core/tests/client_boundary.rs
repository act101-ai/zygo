//! The boundary check (K§6.1.4, K§11 item 26): no string literal outside the client descriptors has a whole value
//! that equals a registered client name.
//!
//! The scan parses each `crates/*/src/**/*.rs` file with `syn` and walks each token, also the token streams inside
//! macro calls and attributes. It flags each string literal (normal, raw, byte or C string) whose whole value equals a
//! name read from `Agent::ALL` at test time: the `spec()` id, program, verb and config folder, the `Debug` kind name
//! and the display name. Doc attributes are not scanned. The subtree of each `syn` node with a test-only outer `cfg` is
//! skipped, as is the module or file of a test-only inner `cfg` and the file of an out-of-line `#[cfg(test)] mod x;`.
//! The allowed folders and the entries of `docs/conformance/boundary-exceptions.toml` are not flagged.
//!
//! `proc-macro2` gives no source location outside a proc macro without its `span-locations` feature, and this test
//! adds no dependency. So the scan finds the location of each literal itself: it aligns the token stream with the
//! source text, then tags each string literal with a suffix that holds its index, and reads the index back from the
//! literal in the syntax tree. Each tagged literal must be reached by the walk; a literal it does not reach fails the
//! test, so the walk cannot miss a part of the tree.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde::Deserialize;
use syn::buffer::{Cursor, TokenBuffer};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{AttrStyle, Attribute, Expr, Lit, Meta, MetaList, Token};
use zygo_core::Agent;

/// The folders whose files may hold a registered name (K§6.1.4).
const ALLOWED: [&str; 3] =
    ["crates/zygo-core/src/client/", "crates/zygo-launch/src/client/", "crates/zygo/src/cmd/client/"];

/// The exception list, relative to the workspace root.
const LIST: &str = "docs/conformance/boundary-exceptions.toml";

/// The suffix that tags a string literal with its index in the source.
const TAG: &str = "__zygo_boundary_lit_";

/// The longest reason of an exception, in characters.
const REASON_MAX: usize = 300;

/// One entry of the exception list.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exception {
    file: String,
    item: Option<String>,
    reason: String,
    approved: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExceptionList {
    #[serde(default)]
    exception: Vec<Exception>,
}

/// Reads the exception list under the K§6.2.5 input rules: an unknown key is refused; the file is a relative path with
/// no `..`; the reason is one line of at most 300 characters; the approval is not empty.
fn parse_exceptions(text: &str) -> Result<Vec<Exception>, String> {
    let list: ExceptionList = toml::from_str(text).map_err(|e| e.to_string())?;
    for e in &list.exception {
        check_list_path(&e.file)?;
        if e.item.as_deref().is_some_and(|i| i.trim().is_empty()) {
            return Err(format!("{}: the item is empty", e.file));
        }
        if e.reason.trim().is_empty() || e.reason.contains(['\n', '\r']) || e.reason.chars().count() > REASON_MAX {
            return Err(format!("{}: the reason must be one line of 1 to {REASON_MAX} characters", e.file));
        }
        if e.approved.trim().is_empty() {
            return Err(format!("{}: the approval is empty", e.file));
        }
    }
    Ok(list.exception)
}

fn check_list_path(file: &str) -> Result<(), String> {
    let drive = file.as_bytes().get(1) == Some(&b':');
    let absolute = file.starts_with(['/', '\\']) || drive || Path::new(file).is_absolute();
    if file.is_empty() || absolute || file.contains('\\') {
        return Err(format!("{file:?}: the file must be a relative path with `/` separators"));
    }
    if file.split('/').any(|c| c == ".." || c == "." || c.is_empty()) {
        return Err(format!("{file:?}: the file must not hold `..`, `.` or an empty component"));
    }
    Ok(())
}

/// The registered names, read from `Agent::ALL` (K§6.1.4).
fn registered_names() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for a in Agent::ALL {
        let s = a.spec();
        names.extend([s.id, s.program, s.verb, s.config_dir, s.name].map(String::from));
        names.insert(format!("{a:?}"));
    }
    names
}

/// One flagged literal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Violation {
    file: String,
    line: usize,
    column: usize,
    literal: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{} {}", self.file, self.line, self.column, self.literal)
    }
}

fn render(v: &[Violation]) -> String {
    v.iter().map(|v| format!("{v}\n")).collect()
}

/// The place of one string literal in the source.
struct LitPos {
    /// The byte offset just after the literal.
    end: usize,
    line: usize,
    column: usize,
    /// The literal as written in the source.
    repr: String,
}

/// An out-of-line `mod x;` and the files it can load.
struct ModDecl {
    candidates: Vec<String>,
    skipped: bool,
}

/// What the scan of one file found.
struct FileScan {
    violations: Vec<Violation>,
    mods: Vec<ModDecl>,
}

/// The boundary scan over `files` (path relative to the workspace root, source), with `exceptions`.
fn scan(files: &[(String, String)], exceptions: &[Exception]) -> Vec<Violation> {
    let names = registered_names();
    let mut scans: BTreeMap<&str, FileScan> = BTreeMap::new();
    for (path, source) in files {
        if is_tests_path(path) {
            continue;
        }
        let entries: Vec<&Exception> = exceptions.iter().filter(|e| e.file == *path).collect();
        let whole = ALLOWED.iter().any(|a| path.starts_with(a)) || entries.iter().any(|e| e.item.is_none());
        let items: BTreeSet<String> = entries.iter().filter_map(|e| e.item.clone()).collect();
        scans.insert(path, scan_file(path, source, &names, whole, &items));
    }
    // A file loaded by a skipped out-of-line module is skipped, and so is each file it loads in turn.
    let mut skipped: BTreeSet<String> = BTreeSet::new();
    let mut queue: Vec<String> =
        scans.values().flat_map(|s| &s.mods).filter(|m| m.skipped).flat_map(|m| m.candidates.clone()).collect();
    while let Some(file) = queue.pop() {
        if skipped.insert(file.clone())
            && let Some(s) = scans.get(file.as_str())
        {
            queue.extend(s.mods.iter().flat_map(|m| m.candidates.clone()));
        }
    }
    let mut out: Vec<Violation> = scans
        .into_iter()
        .filter(|(path, _)| !skipped.contains(*path))
        .flat_map(|(_, s)| s.violations)
        .collect();
    out.sort();
    out
}

fn is_tests_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() > 2 && parts[0] == "crates" && parts[2] == "tests"
}

fn scan_file(path: &str, source: &str, names: &BTreeSet<String>, whole: bool, items: &BTreeSet<String>) -> FileScan {
    let lits = locate_literals(source).unwrap_or_else(|e| panic!("{path}: cannot align the tokens: {e}"));
    let mut tagged = String::with_capacity(source.len() + lits.len() * (TAG.len() + 4));
    let mut from = 0;
    for (i, l) in lits.iter().enumerate() {
        tagged.push_str(&source[from..l.end]);
        tagged.push_str(&format!("{TAG}{i}"));
        from = l.end;
    }
    tagged.push_str(&source[from..]);
    let file = syn::parse_file(&tagged).unwrap_or_else(|e| panic!("{path}: cannot parse: {e}"));
    let mut w = Walker {
        path,
        names,
        lits: &lits,
        seen: vec![false; lits.len()],
        items,
        skip: 0,
        excepted: usize::from(whole),
        mod_dirs: Vec::new(),
        file_dir: parent_dir(path),
        root_dir: module_dir(path),
        violations: Vec::new(),
        mods: Vec::new(),
    };
    let skip = test_only_cfg(&file.attrs, true);
    w.skip += usize::from(skip);
    w.visit_file(&file);
    if let Some(i) = w.seen.iter().position(|s| !s) {
        let l = &lits[i];
        panic!("{path}:{}:{} {}: the walk did not reach this literal", l.line, l.column, l.repr);
    }
    FileScan { violations: w.violations, mods: w.mods }
}

fn parent_dir(path: &str) -> String {
    path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
}

/// The folder that holds the files of the out-of-line modules of `path`.
fn module_dir(path: &str) -> String {
    let dir = parent_dir(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    let root = matches!(name, "lib.rs" | "main.rs" | "mod.rs") || dir.ends_with("/src/bin");
    if root { dir } else { join(&dir, name.strip_suffix(".rs").unwrap_or(name)) }
}

/// Joins `rel` to `dir` and resolves `.` and `..`.
fn join(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// Whether one of the `cfg` attributes of the given style has a test-only predicate (K§6.1.4).
fn test_only_cfg(attrs: &[Attribute], inner: bool) -> bool {
    attrs.iter().any(|a| {
        matches!(a.style, AttrStyle::Inner(_)) == inner
            && a.path().is_ident("cfg")
            && a.parse_args::<Meta>().is_ok_and(|p| test_only(&p))
    })
}

/// P is test-only when P is `test`; or `all(…)` with a test-only argument; or `any(…)` with at least one argument and
/// each argument test-only. No other predicate is test-only.
fn test_only(p: &Meta) -> bool {
    match p {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(l) if l.path.is_ident("all") => cfg_args(l).iter().any(test_only),
        Meta::List(l) if l.path.is_ident("any") => {
            let args = cfg_args(l);
            !args.is_empty() && args.iter().all(test_only)
        }
        _ => false,
    }
}

fn cfg_args(l: &MetaList) -> Vec<Meta> {
    l.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map(|p| p.into_iter().collect())
        .unwrap_or_default()
}

fn is_bracket<D: fmt::Debug>(d: &D) -> bool {
    format!("{d:?}") == "Bracket"
}

/// Walks the syntax tree of one tagged file.
struct Walker<'a> {
    path: &'a str,
    names: &'a BTreeSet<String>,
    lits: &'a [LitPos],
    seen: Vec<bool>,
    items: &'a BTreeSet<String>,
    /// The depth of skipped subtrees (test-only `cfg` or doc attribute) around the walk.
    skip: usize,
    /// The depth of allowed places (folder, exception file or exception item) around the walk.
    excepted: usize,
    /// The folder of each inline module around the walk.
    mod_dirs: Vec<String>,
    file_dir: String,
    root_dir: String,
    violations: Vec<Violation>,
    mods: Vec<ModDecl>,
}

impl Walker<'_> {
    /// Walks `f` under `attrs`: a test-only outer `cfg` skips the subtree, and an item named by an exception entry
    /// allows it.
    fn node(&mut self, attrs: &[Attribute], name: Option<&syn::Ident>, f: impl FnOnce(&mut Self)) {
        let skip = test_only_cfg(attrs, false);
        let excepted = name.is_some_and(|n| self.items.contains(&n.to_string()));
        self.skip += usize::from(skip);
        self.excepted += usize::from(excepted);
        f(self);
        self.skip -= usize::from(skip);
        self.excepted -= usize::from(excepted);
    }

    fn check(&mut self, value: &[u8], suffix: &str) {
        let Some(at) = suffix.rfind(TAG) else {
            assert!(self.skip > 0, "{}: a string literal with no source place outside a doc attribute", self.path);
            return;
        };
        let i: usize = suffix[at + TAG.len()..].parse().expect("tag index");
        self.seen[i] = true;
        if self.skip > 0 || self.excepted > 0 {
            return;
        }
        if self.names.iter().any(|n| n.as_bytes() == value) {
            let l = &self.lits[i];
            self.violations.push(Violation {
                file: self.path.to_string(),
                line: l.line,
                column: l.column,
                literal: l.repr.clone(),
            });
        }
    }

    fn check_lit(&mut self, lit: &Lit) {
        match lit {
            Lit::Str(s) => self.check(s.value().as_bytes(), s.suffix()),
            Lit::ByteStr(b) => self.check(&b.value(), b.suffix()),
            Lit::CStr(c) => self.check(c.value().as_bytes(), c.suffix()),
            _ => {}
        }
    }

    /// Walks a token stream: each literal is checked, and each doc attribute in it is skipped.
    fn tokens(&mut self, mut c: Cursor<'_>) {
        while !c.eof() {
            if let Some((p, next)) = c.punct()
                && p.as_char() == '#'
            {
                let mut after = next;
                if let Some((bang, n)) = after.punct()
                    && bang.as_char() == '!'
                {
                    after = n;
                }
                if let Some((inside, delim, _, rest)) = after.any_group()
                    && is_bracket(&delim)
                    && inside.ident().is_some_and(|(i, _)| i == "doc")
                {
                    self.skip += 1;
                    self.tokens(inside);
                    self.skip -= 1;
                    c = rest;
                    continue;
                }
                c = next;
                continue;
            }
            if let Some((inside, _, _, rest)) = c.any_group() {
                self.tokens(inside);
                c = rest;
                continue;
            }
            if let Some((lit, rest)) = c.literal() {
                self.check_lit(&Lit::new(lit));
                c = rest;
                continue;
            }
            let (_, rest) = c.token_tree().expect("a token");
            c = rest;
        }
    }

    fn buffer(&mut self, buffer: TokenBuffer) {
        self.tokens(buffer.begin());
    }

    fn current_mod_dir(&self) -> String {
        self.mod_dirs.last().cloned().unwrap_or_else(|| self.root_dir.clone())
    }
}

/// Overrides the visit of each `syn` node that carries `attrs`, so that a test-only outer `cfg` skips its subtree.
/// A node given a name expression is an item that an exception entry can name.
macro_rules! attr_nodes {
    ($a:lifetime; $($method:ident($ty:ident) $(=> |$n:ident| $name:expr)?;)*) => {$(
        fn $method(&mut self, node: &$a syn::$ty) {
            let name: Option<&syn::Ident> = None $(.or({
                let $n = node;
                $name
            }))?;
            self.node(&node.attrs, name, |v| visit::$method(v, node));
        }
    )*};
}

impl<'ast> Visit<'ast> for Walker<'_> {
    attr_nodes! { 'ast;
        visit_arm(Arm);
        visit_const_param(ConstParam);
        visit_expr_array(ExprArray);
        visit_expr_assign(ExprAssign);
        visit_expr_async(ExprAsync);
        visit_expr_await(ExprAwait);
        visit_expr_binary(ExprBinary);
        visit_expr_block(ExprBlock);
        visit_expr_break(ExprBreak);
        visit_expr_call(ExprCall);
        visit_expr_cast(ExprCast);
        visit_expr_closure(ExprClosure);
        visit_expr_const(ExprConst);
        visit_expr_continue(ExprContinue);
        visit_expr_field(ExprField);
        visit_expr_for_loop(ExprForLoop);
        visit_expr_group(ExprGroup);
        visit_expr_if(ExprIf);
        visit_expr_index(ExprIndex);
        visit_expr_infer(ExprInfer);
        visit_expr_let(ExprLet);
        visit_expr_lit(ExprLit);
        visit_expr_loop(ExprLoop);
        visit_expr_macro(ExprMacro);
        visit_expr_match(ExprMatch);
        visit_expr_method_call(ExprMethodCall);
        visit_expr_paren(ExprParen);
        visit_expr_path(ExprPath);
        visit_expr_range(ExprRange);
        visit_expr_raw_addr(ExprRawAddr);
        visit_expr_reference(ExprReference);
        visit_expr_repeat(ExprRepeat);
        visit_expr_return(ExprReturn);
        visit_expr_struct(ExprStruct);
        visit_expr_try(ExprTry);
        visit_expr_try_block(ExprTryBlock);
        visit_expr_tuple(ExprTuple);
        visit_expr_unary(ExprUnary);
        visit_expr_unsafe(ExprUnsafe);
        visit_expr_while(ExprWhile);
        visit_expr_yield(ExprYield);
        visit_field(Field);
        visit_field_pat(FieldPat);
        visit_field_value(FieldValue);
        visit_fn_ptr_variadic(FnPtrVariadic);
        visit_foreign_item_fn(ForeignItemFn) => |n| Some(&n.sig.ident);
        visit_foreign_item_macro(ForeignItemMacro);
        visit_foreign_item_static(ForeignItemStatic) => |n| Some(&n.ident);
        visit_foreign_item_type(ForeignItemType) => |n| Some(&n.ident);
        visit_impl_item_const(ImplItemConst) => |n| Some(&n.ident);
        visit_impl_item_fn(ImplItemFn) => |n| Some(&n.sig.ident);
        visit_impl_item_macro(ImplItemMacro);
        visit_impl_item_type(ImplItemType) => |n| Some(&n.ident);
        visit_item_const(ItemConst) => |n| Some(&n.ident);
        visit_item_enum(ItemEnum) => |n| Some(&n.ident);
        visit_item_extern_crate(ItemExternCrate) => |n| Some(&n.ident);
        visit_item_fn(ItemFn) => |n| Some(&n.sig.ident);
        visit_item_foreign_mod(ItemForeignMod);
        visit_item_impl(ItemImpl);
        visit_item_macro(ItemMacro) => |n| n.ident.as_ref();
        visit_item_static(ItemStatic) => |n| Some(&n.ident);
        visit_item_struct(ItemStruct) => |n| Some(&n.ident);
        visit_item_trait(ItemTrait) => |n| Some(&n.ident);
        visit_item_trait_alias(ItemTraitAlias) => |n| Some(&n.ident);
        visit_item_type(ItemType) => |n| Some(&n.ident);
        visit_item_union(ItemUnion) => |n| Some(&n.ident);
        visit_item_use(ItemUse);
        visit_lifetime_param(LifetimeParam);
        visit_local(Local);
        visit_named_arg(NamedArg);
        visit_pat_guard(PatGuard);
        visit_pat_ident(PatIdent);
        visit_pat_or(PatOr);
        visit_pat_paren(PatParen);
        visit_pat_reference(PatReference);
        visit_pat_rest(PatRest);
        visit_pat_slice(PatSlice);
        visit_pat_struct(PatStruct);
        visit_pat_tuple(PatTuple);
        visit_pat_tuple_struct(PatTupleStruct);
        visit_pat_type(PatType);
        visit_pat_wild(PatWild);
        visit_predicate_lifetime(PredicateLifetime);
        visit_predicate_type(PredicateType);
        visit_receiver(Receiver);
        visit_stmt_macro(StmtMacro);
        visit_trait_item_const(TraitItemConst) => |n| Some(&n.ident);
        visit_trait_item_fn(TraitItemFn) => |n| Some(&n.sig.ident);
        visit_trait_item_macro(TraitItemMacro);
        visit_trait_item_type(TraitItemType) => |n| Some(&n.ident);
        visit_type_array(TypeArray);
        visit_type_fn_ptr(TypeFnPtr);
        visit_type_group(TypeGroup);
        visit_type_impl_trait(TypeImplTrait);
        visit_type_infer(TypeInfer);
        visit_type_macro(TypeMacro);
        visit_type_never(TypeNever);
        visit_type_param(TypeParam);
        visit_type_paren(TypeParen);
        visit_type_path(TypePath);
        visit_type_ptr(TypePtr);
        visit_type_reference(TypeReference);
        visit_type_slice(TypeSlice);
        visit_type_trait_object(TypeTraitObject);
        visit_type_tuple(TypeTuple);
        visit_variadic(Variadic);
        visit_variant(Variant);
    }

    /// A module: a test-only outer or inner `cfg` skips it; an out-of-line module records the files it can load.
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        let path_attr = m.attrs.iter().find_map(|a| match &a.meta {
            Meta::NameValue(nv) if a.path().is_ident("path") => match &nv.value {
                Expr::Lit(e) => match &e.lit {
                    Lit::Str(s) => Some(s.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        });
        let inner = test_only_cfg(&m.attrs, true);
        let ident = syn::ext::IdentExt::unraw(&m.ident).to_string();
        self.node(&m.attrs, Some(&m.ident), |v| {
            v.skip += usize::from(inner);
            let base = if v.mod_dirs.is_empty() { v.file_dir.clone() } else { v.current_mod_dir() };
            if m.content.is_none() {
                let dir = v.current_mod_dir();
                let candidates = match &path_attr {
                    Some(p) => vec![join(&base, p)],
                    None => vec![join(&dir, &format!("{ident}.rs")), join(&dir, &format!("{ident}/mod.rs"))],
                };
                v.mods.push(ModDecl { candidates, skipped: v.skip > 0 });
                visit::visit_item_mod(v, m);
            } else {
                let dir = match &path_attr {
                    Some(p) => join(&base, p),
                    None => join(&v.current_mod_dir(), &ident),
                };
                v.mod_dirs.push(dir);
                visit::visit_item_mod(v, m);
                v.mod_dirs.pop();
            }
            v.skip -= usize::from(inner);
        });
    }

    /// An attribute: each token is walked, except in a doc attribute.
    fn visit_attribute(&mut self, a: &'ast Attribute) {
        let doc = a.path().is_ident("doc");
        self.skip += usize::from(doc);
        match &a.meta {
            Meta::Path(_) => {}
            Meta::List(l) => self.buffer(TokenBuffer::new2(l.tokens.clone())),
            Meta::NameValue(nv) => self.visit_expr(&nv.value),
        }
        self.skip -= usize::from(doc);
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        visit::visit_macro(self, m);
        self.buffer(TokenBuffer::new2(m.tokens.clone()));
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        self.check(s.value().as_bytes(), s.suffix());
    }

    fn visit_lit_byte_str(&mut self, b: &'ast syn::LitByteStr) {
        self.check(&b.value(), b.suffix());
    }

    fn visit_lit_cstr(&mut self, c: &'ast syn::LitCStr) {
        self.check(c.value().as_bytes(), c.suffix());
    }

    // The token streams that `syn` keeps unparsed.
    fn visit_expr(&mut self, e: &'ast Expr) {
        match e {
            Expr::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_expr(self, e),
        }
    }

    fn visit_item(&mut self, i: &'ast syn::Item) {
        match i {
            syn::Item::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_item(self, i),
        }
    }

    fn visit_pat(&mut self, p: &'ast syn::Pat) {
        match p {
            syn::Pat::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_pat(self, p),
        }
    }

    fn visit_type(&mut self, t: &'ast syn::Type) {
        match t {
            syn::Type::Verbatim(s) => self.buffer(TokenBuffer::new2(s.clone())),
            _ => visit::visit_type(self, t),
        }
    }

    fn visit_impl_item(&mut self, i: &'ast syn::ImplItem) {
        match i {
            syn::ImplItem::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_impl_item(self, i),
        }
    }

    fn visit_trait_item(&mut self, i: &'ast syn::TraitItem) {
        match i {
            syn::TraitItem::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_trait_item(self, i),
        }
    }

    fn visit_foreign_item(&mut self, i: &'ast syn::ForeignItem) {
        match i {
            syn::ForeignItem::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_foreign_item(self, i),
        }
    }

    fn visit_type_param_bound(&mut self, b: &'ast syn::TypeParamBound) {
        match b {
            syn::TypeParamBound::Verbatim(t) => self.buffer(TokenBuffer::new2(t.clone())),
            _ => visit::visit_type_param_bound(self, b),
        }
    }
}

/// Finds the place of each string literal (normal, raw, byte or C string) in `source`, in token order.
///
/// The token stream is aligned with the source text: between two tokens there is only white space and comments, and
/// a doc comment is the `#[doc = …]` tokens that the lexer makes of it.
fn locate_literals(source: &str) -> Result<Vec<LitPos>, String> {
    let parser = |input: ParseStream| {
        input.step(|cursor| {
            let mut a = Aligner { src: source, pos: 0, line_starts: line_starts(source), lits: Vec::new() };
            let rest = a.walk(*cursor).map_err(|e| cursor.error(e))?;
            a.skip_trivia();
            if a.pos != source.len() {
                return Err(cursor.error(format!("text after the last token at byte {}", a.pos)));
            }
            Ok((a.lits, rest))
        })
    };
    parser.parse_str(source).map_err(|e| e.to_string())
}

fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0).chain(source.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

struct Aligner<'s> {
    src: &'s str,
    pos: usize,
    line_starts: Vec<usize>,
    lits: Vec<LitPos>,
}

impl Aligner<'_> {
    fn walk<'c>(&mut self, mut c: Cursor<'c>) -> Result<Cursor<'c>, String> {
        while !c.eof() {
            self.skip_trivia();
            if let Some((inside, delim, _, rest)) = c.any_group() {
                let (open, close) = match format!("{delim:?}").as_str() {
                    "Parenthesis" => ("(", ")"),
                    "Brace" => ("{", "}"),
                    "Bracket" => ("[", "]"),
                    other => return Err(format!("a group with the delimiter {other} at byte {}", self.pos)),
                };
                self.expect(open)?;
                self.walk(inside)?;
                self.skip_trivia();
                self.expect(close)?;
                c = rest;
            } else if let Some((p, rest)) = c.punct() {
                if p.as_char() == '#'
                    && let Some(len) = self.doc_comment_len()
                {
                    // The lexer gives a doc comment as `#`, an optional `!`, and a bracket group.
                    self.pos += len;
                    let mut after = rest;
                    if let Some((bang, n)) = after.punct()
                        && bang.as_char() == '!'
                    {
                        after = n;
                    }
                    let (_, _, _, next) = after.any_group().ok_or("a doc comment with no bracket group")?;
                    c = next;
                } else {
                    self.expect(&p.as_char().to_string())?;
                    c = rest;
                }
            } else if let Some((lt, rest)) = c.lifetime() {
                self.expect("'")?;
                self.expect(&lt.ident.to_string())?;
                c = rest;
            } else if let Some((i, rest)) = c.ident() {
                self.expect(&i.to_string())?;
                c = rest;
            } else if let Some((l, rest)) = c.literal() {
                let repr = l.to_string();
                let start = self.pos;
                self.expect(&repr)?;
                if is_string_literal(&repr) {
                    let line = self.line_starts.partition_point(|&s| s <= start);
                    let column = self.src[self.line_starts[line - 1]..start].chars().count() + 1;
                    self.lits.push(LitPos { end: self.pos, line, column, repr });
                }
                c = rest;
            } else {
                return Err(format!("an unknown token at byte {}", self.pos));
            }
        }
        Ok(c)
    }

    fn expect(&mut self, text: &str) -> Result<(), String> {
        if self.src[self.pos..].starts_with(text) {
            self.pos += text.len();
            Ok(())
        } else {
            let found: String = self.src[self.pos..].chars().take(20).collect();
            Err(format!("expected {text:?} at byte {}, found {found:?}", self.pos))
        }
    }

    /// The length of the doc comment at the current place, if there is one.
    fn doc_comment_len(&self) -> Option<usize> {
        let r = &self.src[self.pos..];
        if (r.starts_with("///") && !r.starts_with("////")) || r.starts_with("//!") {
            return Some(r.find('\n').unwrap_or(r.len()));
        }
        if (r.starts_with("/**") && !r.starts_with("/***") && !r.starts_with("/**/")) || r.starts_with("/*!") {
            return Some(block_comment_len(r));
        }
        None
    }

    /// Moves past white space and comments, up to a doc comment or a token.
    fn skip_trivia(&mut self) {
        loop {
            let r = &self.src[self.pos..];
            let ws = r.len() - r.trim_start().len();
            if ws > 0 {
                self.pos += ws;
            } else if self.doc_comment_len().is_some() {
                return;
            } else if r.starts_with("//") {
                self.pos += r.find('\n').unwrap_or(r.len());
            } else if r.starts_with("/*") {
                self.pos += block_comment_len(r);
            } else {
                return;
            }
        }
    }
}

/// The length of the block comment at the start of `r`, nested comments included.
fn block_comment_len(r: &str) -> usize {
    let b = r.as_bytes();
    let (mut i, mut depth) = (2, 1);
    while i < b.len() {
        if b[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if b[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    b.len()
}

fn is_string_literal(repr: &str) -> bool {
    ["\"", "r\"", "r#", "b\"", "br\"", "br#", "c\"", "cr\"", "cr#"].iter().any(|p| repr.starts_with(p))
}

// The tree and the list.

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("workspace root")
}

/// Each `crates/*/src/**/*.rs` file, with its path relative to the workspace root.
fn tree() -> Vec<(String, String)> {
    let root = workspace_root();
    let mut out = Vec::new();
    for c in sorted_entries(&root.join("crates")) {
        let src = c.join("src");
        if src.is_dir() {
            collect(&root, &src, &mut out);
        }
    }
    assert!(!out.is_empty(), "no source file under crates/*/src");
    out
}

fn sorted_entries(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .collect();
    v.sort();
    v
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    for p in sorted_entries(dir) {
        if p.is_dir() {
            collect(root, &p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            let rel = p.strip_prefix(root).expect("a path under the root");
            let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            out.push((rel.join("/"), text));
        }
    }
}

fn the_list() -> Vec<Exception> {
    let path = workspace_root().join(LIST);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    parse_exceptions(&text).unwrap_or_else(|e| panic!("{LIST}: {e}"))
}

// The tests.

const PLANTED: &str = "crates/planted/src/lib.rs";

fn planted(source: &str) -> Vec<Violation> {
    scan(&[(PLANTED.to_string(), source.to_string())], &[])
}

/// The planted source fails on exactly one literal, written as `literal`.
fn assert_fails(source: &str, literal: &str) {
    let v = planted(source);
    assert!(
        v.len() == 1 && v[0].literal == literal && v[0].file == PLANTED,
        "expected one violation {literal}, got:\n{}",
        render(&v)
    );
}

fn assert_passes(source: &str) {
    let v = planted(source);
    assert!(v.is_empty(), "expected no violation, got:\n{}", render(&v));
}

fn assert_registered(name: &str) {
    assert!(registered_names().contains(name), "{name:?} is not a registered name: {:?}", registered_names());
}

#[test]
fn tree_passes_with_the_list() {
    let files = tree();
    let list = the_list();
    for e in &list {
        assert!(files.iter().any(|(p, _)| *p == e.file), "{LIST}: {} is not a scanned file", e.file);
    }
    let v = scan(&files, &list);
    assert!(v.is_empty(), "client names outside the client descriptors (K§6.1.4):\n{}", render(&v));
}

#[test]
fn tree_without_the_list_fails_on_guards_only() {
    let v = scan(&tree(), &[]);
    assert!(!v.is_empty(), "the tree with no exception list passes; the guard literals are not seen");
    assert!(
        v.iter().all(|v| v.file == "crates/zygo-work/src/guards.rs"),
        "violations outside the guard:\n{}",
        render(&v)
    );
}

#[test]
fn planted_claude_literal_in_another_file_fails() {
    assert_registered("claude");
    let mut files = tree();
    let planted = "crates/zygo-work/src/planted.rs";
    files.push((planted.to_string(), "pub fn client() -> &'static str {\n    \"claude\"\n}\n".to_string()));
    let v = scan(&files, &the_list());
    assert_eq!(render(&v), "crates/zygo-work/src/planted.rs:2:5 \"claude\"\n");
}

#[test]
fn unknown_list_key_is_refused() {
    let entry = concat!(
        "[[exception]]\nfile = \"crates/a/src/b.rs\"\nitem = \"f\"\n",
        "reason = \"r\"\napproved = \"operator, 2026-11-25\"\n",
    );
    assert!(parse_exceptions(entry).is_ok());
    let unknown = format!("{entry}scope = \"file\"\n");
    assert!(parse_exceptions(&unknown).is_err(), "an unknown key in an entry is accepted");
    let top = format!("version = 1\n{entry}");
    assert!(parse_exceptions(&top).is_err(), "an unknown top-level key is accepted");
}

#[test]
fn absolute_or_dot_dot_list_path_is_refused() {
    for file in ["/crates/a/src/b.rs", "C:/crates/a/src/b.rs", "crates/../a/src/b.rs", "..", "crates\\a\\b.rs", ""] {
        let text = format!("[[exception]]\nfile = {file:?}\nreason = \"r\"\napproved = \"operator\"\n");
        assert!(parse_exceptions(&text).is_err(), "{file:?} is accepted");
    }
}

#[test]
fn reason_of_two_lines_or_over_300_characters_is_refused() {
    let long = "x".repeat(REASON_MAX + 1);
    let max = "x".repeat(REASON_MAX);
    let cases = [("one line", true), (max.as_str(), true), (long.as_str(), false), ("two\nlines", false), ("", false)];
    for (reason, ok) in cases {
        let text =
            format!("[[exception]]\nfile = \"crates/a/src/b.rs\"\nreason = {reason:?}\napproved = \"operator\"\n");
        assert_eq!(parse_exceptions(&text).is_ok(), ok, "reason {reason:?}");
    }
    let no_approval = "[[exception]]\nfile = \"crates/a/src/b.rs\"\nreason = \"r\"\napproved = \"\"\n";
    assert!(parse_exceptions(no_approval).is_err());
}

#[test]
fn opencode_plain_literal_fails() {
    assert_registered("opencode");
    let v = planted("pub fn f() -> &'static str {\n    \"opencode\"\n}\n");
    assert_eq!(render(&v), "crates/planted/src/lib.rs:2:5 \"opencode\"\n");
}

#[test]
fn opencode_in_format_fails() {
    assert_fails("pub fn f() -> String {\n    format!(\"{}\", \"opencode\")\n}\n", "\"opencode\"");
}

#[test]
fn opencode_raw_string_fails() {
    assert_fails("pub fn f() -> &'static str {\n    r#\"opencode\"#\n}\n", "r#\"opencode\"#");
    assert_fails("pub fn f() -> &'static str {\n    r\"opencode\"\n}\n", "r\"opencode\"");
}

#[test]
fn opencode_byte_string_fails() {
    assert_fails("pub fn f() -> &'static [u8] {\n    b\"opencode\"\n}\n", "b\"opencode\"");
    assert_fails("pub fn f() -> &'static [u8] {\n    br\"opencode\"\n}\n", "br\"opencode\"");
}

#[test]
fn opencode_in_item_without_test_cfg_fails() {
    assert_fails("#[cfg(feature = \"test-hooks\")]\npub const CLIENT: &str = \"opencode\";\n", "\"opencode\"");
    assert_fails(
        "pub struct S;\nimpl S {\n    #[cfg(unix)]\n    pub const ID: &'static str = \"opencode\";\n}\n",
        "\"opencode\"",
    );
}

#[test]
fn opencode_kind_and_display_name_fails() {
    assert_registered("OpenCode");
    assert!(Agent::ALL.iter().any(|a| format!("{a:?}") == "OpenCode" && a.spec().name == "OpenCode"));
    assert_fails("pub fn f() -> &'static str {\n    \"OpenCode\"\n}\n", "\"OpenCode\"");
}

#[test]
fn claudecode_kind_name_fails() {
    assert!(Agent::ALL.iter().any(|a| format!("{a:?}") == "ClaudeCode"));
    assert!(Agent::ALL.iter().all(|a| a.spec().name != "ClaudeCode"));
    assert_fails("pub fn f() -> &'static str {\n    \"ClaudeCode\"\n}\n", "\"ClaudeCode\"");
}

#[test]
fn claude_code_display_name_fails() {
    assert!(Agent::ALL.iter().any(|a| a.spec().name == "Claude Code"));
    assert!(Agent::ALL.iter().all(|a| format!("{a:?}") != "Claude Code"));
    assert_fails("pub fn f() -> &'static str {\n    \"Claude Code\"\n}\n", "\"Claude Code\"");
}

#[test]
fn cfg_any_test_unix_fails() {
    assert_registered("claude-code");
    assert_fails("#[cfg(any(test, unix))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_not_not_test_fails() {
    assert_fails("#[cfg(not(not(test)))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_any_empty_fails() {
    assert_fails("#[cfg(any())]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_attr_test_fails() {
    assert_fails(
        "#[cfg_attr(test, allow(unused))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n",
        "\"claude-code\"",
    );
}

#[test]
fn name_inside_longer_literal_passes() {
    assert_passes(concat!(
        "pub fn f() {\n    eprintln!(\"zygo claude: …\");\n    let _ = \"Claude attribution\";\n",
        "    let _ = \"opencode \";\n}\n",
    ));
}

#[test]
fn comment_passes() {
    assert_passes("// \"opencode\"\n/* \"claude-code\" /* \"OpenCode\" */ */\npub fn f() {} // \"Claude Code\"\n");
}

#[test]
fn doc_comment_passes() {
    assert_passes(concat!(
        "//!opencode\n",
        "#![doc = \"claude-code\"]\n",
        "///opencode\n",
        "/**Claude Code*/\n",
        "#[doc = \"opencode\"]\n",
        "pub fn f() {\n",
        "    m! {\n",
        "        ///opencode\n",
        "        #[doc = \"OpenCode\"]\n",
        "        fn g() {}\n",
        "    }\n",
        "}\n",
    ));
}

#[test]
fn cfg_test_item_passes() {
    assert_passes(concat!(
        "#[cfg(test)]\n",
        "pub fn f() -> &'static str {\n",
        "    \"opencode\"\n",
        "}\n",
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    const C: &str = \"claude-code\";\n",
        "}\n",
    ));
}

#[test]
fn cfg_all_test_unix_item_passes() {
    assert_passes("#[cfg(all(test, unix))]\nmod tests {\n    const C: &str = \"claude-code\";\n}\n");
}

#[test]
fn cfg_any_test_all_test_unix_item_passes() {
    assert_passes("#[cfg(any(test, all(test, unix)))]\npub fn f() -> &'static str {\n    \"opencode\"\n}\n");
}

#[test]
fn cfg_test_expression_statement_passes() {
    assert_passes(concat!(
        "pub fn f() {\n    #[cfg(test)]\n    g(\"opencode\");\n",
        "    #[cfg(test)]\n    let _c = \"claude-code\";\n}\n",
    ));
    assert_fails("pub fn f() {\n    #[cfg(unix)]\n    g(\"opencode\");\n}\n", "\"opencode\"");
}

#[test]
fn inner_cfg_test_file_passes() {
    assert_passes("#![cfg(test)]\nconst C: &str = \"opencode\";\n");
    assert_passes("mod m {\n    #![cfg(test)]\n    const C: &str = \"opencode\";\n}\n");
    assert_fails("mod m {\n    #![cfg(unix)]\n    const C: &str = \"opencode\";\n}\n", "\"opencode\"");
}

#[test]
fn out_of_line_cfg_test_mod_file_passes() {
    let file = |p: &str, s: &str| (p.to_string(), s.to_string());
    let files = [
        file(
            "crates/planted/src/lib.rs",
            "#[cfg(test)]\nmod x;\n#[cfg(test)]\nmod z;\nmod y;\nmod w {\n    #[cfg(test)]\n    mod v;\n}\n",
        ),
        file("crates/planted/src/x.rs", "const C: &str = \"opencode\";\nmod inner;\n"),
        file("crates/planted/src/x/inner.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/z/mod.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/w/v.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/y.rs", "const C: &str = \"opencode\";\n"),
    ];
    let v = scan(&files, &[]);
    assert_eq!(render(&v), "crates/planted/src/y.rs:1:17 \"opencode\"\n");
}

#[test]
fn exception_item_and_file_and_allowed_folder_are_not_flagged() {
    let source = concat!(
        "pub fn guard() -> &'static str {\n    \"claude\"\n}\n",
        "pub fn other() -> &'static str {\n    \"claude\"\n}\n",
    );
    let entry = |item: Option<&str>| Exception {
        file: PLANTED.to_string(),
        item: item.map(String::from),
        reason: "r".to_string(),
        approved: "operator".to_string(),
    };
    let files = [(PLANTED.to_string(), source.to_string())];
    assert_eq!(render(&scan(&files, &[entry(Some("guard"))])), "crates/planted/src/lib.rs:5:5 \"claude\"\n");
    assert!(scan(&files, &[entry(None)]).is_empty());
    let allowed = [("crates/zygo-core/src/client/x.rs".to_string(), source.to_string())];
    assert!(scan(&allowed, &[]).is_empty());
}
