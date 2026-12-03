//! wasm32-browser (spec §12.3, decision 258): the program is a wasm module on linear memory
//! with the pikoc GC, plus ES module glue (`app.js`) that instantiates it, stands in for the
//! handful of WASI preview 1 calls wasi-libc makes (output to the console, clocks, random,
//! arguments and environment) and drives the event loop from browser timers.
//!
//! `@export("js")` functions get JavaScript functions in the glue and declarations in
//! `app.d.ts`: numbers, `bool` and `string` convert, structs are copied to and from plain
//! objects (laid out in linear memory as the generated code lays them out), and class
//! instances are handles that keep their object alive until they're freed or collected.

use pikoc_mir::mir::{ArrayOp, Export, MemberKind, Program};
use pikoc_sema::hir::ExportAbi;
use pikoc_sema::ty::{FloatTy, IntTy, Ty};
use std::fmt::Write;
use std::path::{Path, PathBuf};

const GLUE: &str = include_str!("browser/glue.js");
const GLUE_GC: &str = include_str!("browser/glue_gc.js");
/// Pointers are 4 bytes on wasm32.
const PTR: u64 = 4;

/// The files a browser build writes for `out` (`app`, `app.js` or `app.wasm`).
pub struct Files {
    pub wasm: PathBuf,
    pub js: PathBuf,
    pub dts: PathBuf,
}

pub fn files(out: &Path) -> Files {
    let base = match out.extension().and_then(|e| e.to_str()) {
        Some("js" | "wasm") => out.with_extension(""),
        _ => out.to_path_buf(),
    };
    let name = base.file_name().unwrap_or_default().to_string_lossy();
    Files {
        wasm: base.with_file_name(format!("{name}.wasm")),
        js: base.with_file_name(format!("{name}.js")),
        dts: base.with_file_name(format!("{name}.d.ts")),
    }
}

/// Links `obj` into the module and writes the glue and its declarations next to it.
/// `notices`: the license notices file to write too (#106).
pub fn build(
    mir: &Program,
    obj: &Path,
    out: &Path,
    packages: &[String],
    notices: Option<&Path>,
) -> Result<(), String> {
    let f = files(out);
    let t = crate::target::Target::parse("wasm32-browser").expect("a known target");
    crate::link::link_browser(t, obj, &f.wasm, notices)?;
    let wasm = f.wasm.file_name().unwrap_or_default().to_string_lossy();
    let base = wasm.trim_end_matches(".wasm");
    let mut g = Gen {
        p: mir,
        js: String::new(),
        dts: String::new(),
        classes: Vec::new(),
        structs: Vec::new(),
        gc: false,
        gc_structs: Vec::new(),
        enums: Vec::new(),
        members: Default::default(),
        arrays: array_elems(mir),
        enum_done: Vec::new(),
    };
    let exports: Vec<&Export> = mir
        .exports
        .iter()
        // (`__` exports are the library's own: std/js's callback entry; but the array
        // proxies' operations, #77.)
        .filter(|e| {
            e.abi == ExportAbi::Js
                && (!e.name.starts_with("__") || e.array.is_some() || e.promise_value.is_some())
        })
        .collect();
    for e in &exports {
        g.export(e);
    }
    g.array_types();
    let glue = GLUE
        .replace("__PIKOC_WASM__", &wasm)
        .replace("__PIKOC_BASE__", base)
        .replace("/*__PIKOC_EXPORTS__*/\n", &g.js)
        .replace("/*__PIKOC_JS_MODULES__*/\n", &js_modules(packages));
    write(&f.js, &glue)?;
    write(&f.dts, &g.declarations(base))
}

/// The glue's imports of the npm packages `js:npm/…` names (resolved by the page's import map
/// or bundler in a browser, by `node_modules` under Node.js).
fn js_modules(packages: &[String]) -> String {
    let mut out = String::new();
    for p in packages {
        let _ = writeln!(
            out,
            "  jsModules[{:?}] = await import({p:?});",
            format!("npm/{p}")
        );
    }
    out
}

/// `PIKOC_BACKEND=wasmgc`: the WasmGC backend (P8.7, decision 264) instead of LLVM.
pub fn wasmgc_selected() -> bool {
    std::env::var("PIKOC_BACKEND").is_ok_and(|b| b == "wasmgc")
}

/// The module from the WasmGC backend, and its glue (`@export("js")` functions as in
/// `build`, with structs built and read through the module's `js_new_*`/`js_get_*` exports).
pub fn build_gc(mir: &Program, out: &Path, packages: &[String]) -> Result<(), String> {
    let f = files(out);
    let tz = std::fs::read(pikoc_runtime::tzdata_dir().join("tzdata.bin")).unwrap_or_default();
    let bytes = pikoc_codegen::wasmgc::emit(mir, &tz)?;
    std::fs::write(&f.wasm, bytes)
        .map_err(|e| format!("cannot write {}: {e}", f.wasm.display()))?;
    let wasm = f.wasm.file_name().unwrap_or_default().to_string_lossy();
    let base = wasm.trim_end_matches(".wasm");
    let mut g = Gen {
        p: mir,
        js: String::new(),
        dts: String::new(),
        classes: Vec::new(),
        structs: Vec::new(),
        gc: true,
        gc_structs: Vec::new(),
        enums: Vec::new(),
        members: Default::default(),
        arrays: array_elems(mir),
        enum_done: Vec::new(),
    };
    for e in &mir.exports {
        if e.abi == ExportAbi::Js
            && (!e.name.starts_with("__") || e.array.is_some() || e.promise_value.is_some())
        {
            g.export(e);
        }
    }
    g.array_types();
    // `std/crypto` runs in a companion module (#78): Mbed TLS needs linear memory.
    let uses_crypto = {
        let live = pikoc_mir::mir::live_functions(mir);
        mir.fns
            .iter()
            .zip(&live)
            .any(|(f, l)| *l && f.name == "__cryptoOp")
    };
    let crypto = if uses_crypto {
        let path = f.wasm.with_extension("crypto.wasm");
        crate::link::link_crypto_wasm(&path)?;
        format!(
            "{:?}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
    } else {
        "null".to_string()
    };
    let glue = GLUE_GC
        .replace("__PIKOC_CRYPTO__", &crypto)
        .replace("__PIKOC_WASM__", &wasm)
        .replace("__PIKOC_BASE__", base)
        .replace("__PIKOC_FILE__", &format!("{:?}", mir.file))
        .replace("/*__PIKOC_EXPORTS__*/\n", &g.js)
        .replace("/*__PIKOC_JS_MODULES__*/\n", &js_modules(packages));
    write(&f.js, &glue)?;
    write(&f.dts, &g.declarations(base))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

struct Gen<'a> {
    p: &'a Program,
    /// The export functions (inside `init`).
    js: String,
    /// The `App` interface's members.
    dts: String,
    /// Handle classes (by name) and structs (by name) used so far.
    classes: Vec<String>,
    structs: Vec<pikoc_sema::hir::StructId>,
    /// The WasmGC glue (`build_gc`), and the structs whose converters it has so far.
    gc: bool,
    gc_structs: Vec<pikoc_sema::hir::StructId>,
    /// Enums used so far (their types in `app.d.ts`).
    enums: Vec<pikoc_sema::hir::EnumId>,
    /// The enums whose converters the glue has so far (#77).
    enum_done: Vec<pikoc_sema::hir::EnumId>,
    /// The handle classes' members in `app.d.ts`, by class (#77).
    members: std::collections::BTreeMap<String, Vec<String>>,
    /// The element types of the arrays shared with JavaScript, by key (#77).
    arrays: Vec<Ty>,
}

/// The element types of the arrays shared with JavaScript, by key: from their `push`
/// operations (`(a: T[], v: T)`).
fn array_elems(mir: &Program) -> Vec<Ty> {
    let mut out: Vec<(usize, Ty)> = mir
        .exports
        .iter()
        .filter_map(|e| match e.array {
            Some((k, ArrayOp::Push)) => Some((k, e.params[1].1.clone())),
            _ => None,
        })
        .collect();
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, t)| t).collect()
}

impl Gen<'_> {
    /// The glue of export `e` (a function on `app`, or a handle class's member) and its line
    /// in `app.d.ts`. On linear memory structs go through buffers (`pikoc_js_alloc`); on WasmGC
    /// (`ex.js_<name>`) references go as they are.
    fn export(&mut self, e: &Export) {
        let gc = self.gc;
        let member = e.member.clone();
        // (A member's first parameter is the handle: `this` on the JavaScript side.)
        let skip = usize::from(member.is_some());
        let params: Vec<String> = e.params[skip..].iter().map(|(n, _)| js_name(n)).collect();
        let mut body = String::new();
        let mut args = Vec::new();
        let out = !gc && e.promise.is_none() && by_buffer(&e.ret);
        if e.promise.is_some() {
            let _ = writeln!(body, "    const [id$, promise$] = promised();");
            args.push("BigInt(id$)".to_string());
        }
        if out {
            let (size, _) = self.p.size_align_with(&e.ret, PTR);
            let _ = writeln!(body, "    const out = ex.pikoc_js_alloc({size});");
            let _ = writeln!(body, "    temps.push(() => ex.pikoc_js_free(out));");
            args.push("out".to_string());
        }
        if let Some((cls, ..)) = &member {
            self.class(cls);
            let f = if gc { "refOf" } else { "ptrOf" };
            args.push(format!("{f}(this, {})", js_name(cls)));
        }
        // (An array operation's array, a promise whose value is read: the handle, as it is.)
        let raw_first =
            matches!(e.array, Some((_, op)) if op != ArrayOp::New) || e.promise_value.is_some();
        for (k, (name, (_, t))) in params.iter().zip(&e.params[skip..]).enumerate() {
            if raw_first && k == 0 {
                args.push(name.clone());
            } else if gc {
                args.push(self.gc_to_wasm(t, name));
            } else if by_buffer(t) {
                let (size, _) = self.p.size_align_with(t, PTR);
                let buf = format!("{name}$");
                let _ = writeln!(body, "    const {buf} = ex.pikoc_js_alloc({size});");
                let _ = writeln!(body, "    temps.push(() => ex.pikoc_js_free({buf}));");
                let store = self.store(t, &buf, "0", name);
                let _ = writeln!(body, "    {store}");
                args.push(buf);
            } else {
                args.push(self.js_to_wasm(t, name));
            }
        }
        let callexpr = if gc {
            format!("ex[{:?}]({})", format!("js_{}", e.name), args.join(", "))
        } else {
            format!("ex.{}({})", crate::export_symbol(e), args.join(", "))
        };
        if e.promise.is_some() {
            // (The pikoc promise, held until it settles: then its value is read.)
            let value = e
                .promise_key
                .map(|k| format!("prom{k}_value"))
                .unwrap_or("null".into());
            let _ = writeln!(
                body,
                "    const h$ = {callexpr};\n    if (thrown) return rejected(id$);\n    holdPromise(id$, h$, {value});\n    return promise$;"
            );
        } else if out {
            let _ = writeln!(body, "    {callexpr};\n    if (thrown) return;");
            let load = self.load(&e.ret, "out", "0");
            let _ = writeln!(body, "    return {load};");
        } else if matches!(e.ret, Ty::Void) {
            let _ = writeln!(body, "    {callexpr};\n    if (thrown) return;");
        } else if matches!(e.array, Some((_, ArrayOp::New))) {
            let _ = writeln!(body, "    const r = {callexpr};\n    if (thrown) return;");
            let _ = writeln!(body, "    return r;");
        } else {
            let _ = writeln!(body, "    const r = {callexpr};\n    if (thrown) return;");
            let v = if gc {
                self.gc_to_js(&e.ret, "r")
            } else {
                self.wasm_to_js(&e.ret, "r")
            };
            let _ = writeln!(body, "    return {v};");
        }
        let ps = params.join(", ");
        let f = format!("({ps}) {{\n    return call((temps) => {{\n{body}    }});\n  }}");
        if let Some((k, op)) = e.array {
            let _ = writeln!(
                self.js,
                "  const arr{k}_{} = function {f};",
                array_op_name(op)
            );
            return;
        }
        if let Some(k) = e.promise_value {
            let _ = writeln!(self.js, "  const prom{k}_value = function {f};");
            return;
        }
        let dps: Vec<String> = params
            .iter()
            .zip(&e.params[skip..])
            .map(|(n, (_, t))| format!("{n}: {}", self.ts(t)))
            .collect();
        let ret = self.ts(&e.ret);
        match member {
            None => {
                let _ = writeln!(self.js, "  app[{:?}] = function {f};", e.name);
                let _ = writeln!(self.dts, "  {}({}): {ret};", e.name, dps.join(", "));
            }
            Some((cls, name, kind)) => {
                let c = js_name(&cls);
                let (line, decl) = match kind {
                    MemberKind::Method => (
                        format!("  {c}.prototype[{name:?}] = function {f};"),
                        format!("  {name}({}): {ret};", dps.join(", ")),
                    ),
                    MemberKind::Getter => (
                        format!("  accessor({c}, {name:?}, \"get\", function {f});"),
                        format!("  get {name}(): {ret};"),
                    ),
                    MemberKind::Setter => (
                        format!("  accessor({c}, {name:?}, \"set\", function {f});"),
                        format!("  set {name}({});", dps.join(", ")),
                    ),
                };
                let _ = writeln!(self.js, "{line}");
                self.members.entry(cls).or_default().push(decl);
            }
        }
    }

    /// An enum's converters on linear memory (#77): `storeE<id>(base, off, v, temps)` from its
    /// JavaScript form (a unit variant's name, `{ Name: { field: … } }`), `loadE<id>(base, off)`
    /// back. The tag is an `i32` at the start, a variant's fields from byte 8.
    fn enum_fns(&mut self, eid: pikoc_sema::hir::EnumId) {
        if self.enum_done.contains(&eid) {
            return;
        }
        self.enum_done.push(eid);
        if !self.enums.contains(&eid) {
            self.enums.push(eid);
        }
        let layout = self.p.enum_layout(eid).clone();
        let id = eid.0;
        let mut st = String::new();
        let mut ld = String::new();
        for (tag, v) in layout.variants.iter().enumerate() {
            let mut off: u64 = 8;
            let mut sets = Vec::new();
            let mut gets = Vec::new();
            for (fname, fty) in &v.fields {
                let (size, align) = self.p.size_align_with(fty, PTR);
                if size == 0 {
                    continue;
                }
                off = off.div_ceil(align) * align;
                sets.push(self.store(
                    fty,
                    "base",
                    &format!("off + {off}"),
                    &format!("f[{fname:?}]"),
                ));
                gets.push(format!(
                    "{fname:?}: {}",
                    self.load(fty, "base", &format!("off + {off}"))
                ));
                off += size;
            }
            let name = &v.name;
            let _ = writeln!(
                st,
                "      case {name:?}: view().setInt32(base + off, {tag}, true); {} return;",
                sets.join(" ")
            );
            if v.fields.is_empty() && !v.has_parens {
                let _ = writeln!(ld, "      case {tag}: return {name:?};");
            } else {
                let _ = writeln!(
                    ld,
                    "      case {tag}: return {{ {name:?}: {{ {} }} }};",
                    gets.join(", ")
                );
            }
        }
        let ename = &layout.name;
        let _ = write!(
            self.js,
            "  function storeE{id}(base, off, v, temps) {{
    const [name, f] = enumParts(v, {ename:?});
    switch (name) {{
{st}    }}
    throw new ArgError(`not a {ename}: ${{name}}`);
  }}
  function loadE{id}(base, off) {{
    switch (view().getInt32(base + off, true)) {{
{ld}    }}
  }}
"
        );
    }

    /// The key of array type `t`'s element type (#77).
    fn array_key(&self, t: &Ty) -> usize {
        let Ty::Array(e) = t else {
            unreachable!("an array")
        };
        self.arrays
            .iter()
            .position(|x| x == &**e)
            .expect("lowering made the array's operations")
    }

    /// The array types the proxies use: each element type's operations.
    fn array_types(&mut self) {
        for k in 0..self.arrays.len() {
            let ops: Vec<String> = ["new", "len", "get", "set", "push", "truncate"]
                .iter()
                .map(|op| format!("{op}: arr{k}_{op}"))
                .collect();
            let _ = writeln!(
                self.js,
                "  const Arr{k} = arrayType({{ {} }});",
                ops.join(", ")
            );
        }
    }

    /// A JavaScript value as the WasmGC module takes it.
    fn gc_to_wasm(&mut self, t: &Ty, v: &str) -> String {
        match t {
            Ty::Array(_) => format!("arrIn(Arr{}, {v}, temps)", self.array_key(t)),
            Ty::Nullable(inner) => {
                let x = self.gc_to_wasm(inner, v);
                match gc_box(inner) {
                    // (A number's or `bool`'s `T?` is a box: #77.)
                    Some(b) => format!("({v} == null ? null : ex.js_opt_new_{b}({x}))"),
                    None => format!("({v} == null ? null : {x})"),
                }
            }
            Ty::Enum(eid, ..) => {
                self.gc_enum(*eid);
                format!("toE{}({v}, temps)", eid.0)
            }
            Ty::Str => format!("mkStr({v})"),
            Ty::Struct(sid, ..) => {
                self.gc_struct(*sid);
                format!("toS{}({v}, temps)", sid.0)
            }
            Ty::Class(_, name, _) => {
                self.class(name);
                format!("refOf({v}, {})", js_name(name))
            }
            _ => self.js_to_wasm(t, v),
        }
    }

    /// A WasmGC result as JavaScript sees it.
    fn gc_to_js(&mut self, t: &Ty, v: &str) -> String {
        match t {
            Ty::Array(_) => format!("arrOut(Arr{}, {v})", self.array_key(t)),
            Ty::Nullable(inner) => {
                let get = match gc_box(inner) {
                    Some(b) => format!("ex.js_opt_get_{b}(x$)"),
                    None => "x$".to_string(),
                };
                let x = self.gc_to_js(inner, &get);
                format!("((x$) => (x$ === null ? null : {x}))({v})")
            }
            Ty::Enum(eid, ..) => {
                self.gc_enum(*eid);
                format!("fromE{}({v})", eid.0)
            }
            Ty::Char => format!("String.fromCodePoint({v})"),
            Ty::Str => format!("str({v})"),
            Ty::Struct(sid, ..) => {
                self.gc_struct(*sid);
                format!("fromS{}({v})", sid.0)
            }
            Ty::Int(it) if it.bits() == 64 => format!("Number({v})"),
            Ty::Int(IntTy::U32) => format!("({v}) >>> 0"),
            Ty::Bool => format!("({v}) !== 0"),
            _ => self.wasm_to_js(t, v),
        }
    }

    /// An enum's converters for the WasmGC glue (#77): `toE<id>` (its JavaScript form to a new
    /// variant) and `fromE<id>` (back), through the module's `js_enum_*` exports.
    fn gc_enum(&mut self, eid: pikoc_sema::hir::EnumId) {
        if self.enum_done.contains(&eid) {
            return;
        }
        self.enum_done.push(eid);
        if !self.enums.contains(&eid) {
            self.enums.push(eid);
        }
        let layout = self.p.enum_layout(eid).clone();
        let id = eid.0;
        let mut to = String::new();
        let mut from = String::new();
        for (tag, v) in layout.variants.iter().enumerate() {
            let args: Vec<String> = v
                .fields
                .iter()
                .map(|(f, t)| self.gc_to_wasm(t, &format!("f[{f:?}]")))
                .collect();
            let name = &v.name;
            let _ = writeln!(
                to,
                "      case {name:?}: return ex.js_enum_new_{id}_{tag}({});",
                args.join(", ")
            );
            if v.fields.is_empty() && !v.has_parens {
                let _ = writeln!(from, "      case {tag}: return {name:?};");
            } else {
                let gets: Vec<String> = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(i, (f, t))| {
                        let g = format!("ex.js_enum_get_{id}_{tag}_{i}(r)");
                        format!("{f:?}: {}", self.gc_to_js(t, &g))
                    })
                    .collect();
                let _ = writeln!(
                    from,
                    "      case {tag}: return {{ {name:?}: {{ {} }} }};",
                    gets.join(", ")
                );
            }
        }
        let ename = &layout.name;
        let _ = write!(
            self.js,
            "  function toE{id}(v, temps) {{
    const [name, f] = enumParts(v, {ename:?});
    switch (name) {{
{to}    }}
    throw new ArgError(`not a {ename}: ${{name}}`);
  }}
  function fromE{id}(r) {{
    switch (ex.js_enum_tag_{id}(r)) {{
{from}    }}
  }}
"
        );
    }

    /// A struct's converters for the WasmGC glue: `toS<id>` (a plain object to a new struct)
    /// and `fromS<id>` (back), through the module's `js_new_<id>`/`js_get_<id>_<field>`.
    fn gc_struct(&mut self, sid: pikoc_sema::hir::StructId) {
        if self.gc_structs.contains(&sid) {
            return;
        }
        self.gc_structs.push(sid);
        self.structs_push(sid);
        let layout = self.p.layout(sid);
        let name = layout.name.clone();
        let fields: Vec<(usize, String, Ty)> = layout
            .fields
            .iter()
            .enumerate()
            .filter(|(_, (_, t))| !matches!(t, Ty::Void | Ty::Never))
            .map(|(i, (n, t))| (i, n.clone(), t.clone()))
            .collect();
        let mut args = Vec::new();
        let mut parts = Vec::new();
        for (i, f, t) in &fields {
            args.push(self.gc_to_wasm(t, &format!("v[{f:?}]")));
            let get = format!("ex.js_get_{}_{i}(r)", sid.0);
            parts.push(format!("{f:?}: {}", self.gc_to_js(t, &get)));
        }
        let id = sid.0;
        let _ = writeln!(
            self.js,
            "  function toS{id}(v, temps) {{
    if (typeof v !== \"object\" || v === null) throw new ArgError(\"expected a {name} object\");
    return ex.js_new_{id}({});
  }}
  const fromS{id} = (r) => ({{ {} }});",
            args.join(", "),
            parts.join(", "),
        );
    }

    /// A JavaScript value as the wasm function takes it (not structs).
    fn js_to_wasm(&mut self, t: &Ty, v: &str) -> String {
        match t {
            Ty::Array(_) => format!("arrIn(Arr{}, {v}, temps)", self.array_key(t)),
            Ty::Int(it) if it.bits() == 64 => {
                if it.signed() {
                    format!("i64({v})")
                } else {
                    format!("u64({v})")
                }
            }
            Ty::Int(_) | Ty::Float(_) => format!("num({v})"),
            Ty::Char => format!("chr({v})"),
            Ty::Bool => format!("({v} ? 1 : 0)"),
            Ty::Str => format!("str({v}, temps)"),
            Ty::Class(_, name, _) => {
                self.class(name);
                format!("ptrOf({v}, {})", js_name(name))
            }
            Ty::Nullable(inner) => {
                let x = self.js_to_wasm(inner, v);
                format!("({v} == null ? 0 : {x})")
            }
            _ => unreachable!("checked by lowering"),
        }
    }

    /// A wasm result as JavaScript sees it (not structs).
    fn wasm_to_js(&mut self, t: &Ty, v: &str) -> String {
        match t {
            Ty::Array(_) => format!("arrOut(Arr{}, {v})", self.array_key(t)),
            Ty::Int(it) if it.bits() == 64 => format!("Number({v})"),
            Ty::Int(IntTy::U32) => format!("{v} >>> 0"),
            Ty::Int(_) | Ty::Float(_) => v.to_string(),
            Ty::Char => format!("String.fromCodePoint({v})"),
            Ty::Bool => format!("{v} !== 0"),
            Ty::Str => format!("readStr({v})"),
            Ty::Class(_, name, _) => {
                self.class(name);
                format!("new {}({v})", js_name(name))
            }
            Ty::Nullable(inner) => {
                let x = self.wasm_to_js(inner, "x$");
                format!("((x$) => (x$ === 0 ? null : {x}))({v})")
            }
            _ => unreachable!("checked by lowering"),
        }
    }

    /// Statements storing JavaScript value `val` of type `t` at `base + off`. (Every access
    /// takes a new view: allocating a string can grow the memory, detaching old views.)
    fn store(&mut self, t: &Ty, base: &str, off: &str, val: &str) -> String {
        let at = format!("{base} + {off}");
        match t {
            Ty::Int(it) => {
                let (m, conv) = match (it.bits(), it.signed()) {
                    (8, true) => ("setInt8", val.to_string()),
                    (8, false) => ("setUint8", val.to_string()),
                    (16, true) => ("setInt16", val.to_string()),
                    (16, false) => ("setUint16", val.to_string()),
                    (32, true) => ("setInt32", val.to_string()),
                    (32, false) => ("setUint32", val.to_string()),
                    (_, true) => ("setBigInt64", format!("i64({val})")),
                    (_, false) => ("setBigUint64", format!("u64({val})")),
                };
                if it.bits() == 8 {
                    format!("view().{m}({at}, {conv});")
                } else {
                    format!("view().{m}({at}, {conv}, true);")
                }
            }
            Ty::Float(FloatTy::F32) => format!("view().setFloat32({at}, num({val}), true);"),
            Ty::Float(_) => format!("view().setFloat64({at}, num({val}), true);"),
            Ty::Bool => format!("view().setUint8({at}, {val} ? 1 : 0);"),
            Ty::Char => format!("view().setUint32({at}, chr({val}), true);"),
            // A value that may be null: a presence byte, then the value (#77).
            Ty::Nullable(inner) if !inner.is_ref() => {
                let io = self.p.size_align_with(inner, PTR).1.max(1);
                let st = self.store(inner, base, &format!("{off} + {io}"), val);
                format!(
                    "if ({val} == null) view().setUint8({at}, 0); else {{ view().setUint8({at}, 1); {st} }}"
                )
            }
            Ty::Enum(eid, ..) => {
                self.enum_fns(*eid);
                format!("storeE{}({base}, {off}, {val}, temps);", eid.0)
            }
            // (The pointer first: making a string may grow the memory, detaching a view.)
            Ty::Str | Ty::Class(..) | Ty::Nullable(_) | Ty::Array(_) => {
                let p = self.js_to_wasm(t, val);
                format!("{{ const p$ = {p}; view().setUint32({at}, p$, true); }}")
            }
            Ty::Struct(sid, name, _) => {
                self.structs_push(*sid);
                let mut s = format!(
                    "if (typeof {val} !== \"object\" || {val} === null) throw new ArgError(\"expected a {name} object\");"
                );
                for (fname, fty, foff) in self.fields(*sid) {
                    let inner = format!("{val}[{fname:?}]");
                    s.push(' ');
                    s.push_str(&self.store(&fty, base, &format!("{off} + {foff}"), &inner));
                }
                s
            }
            _ => unreachable!("checked by lowering"),
        }
    }

    /// An expression reading a value of type `t` at `base + off`.
    fn load(&mut self, t: &Ty, base: &str, off: &str) -> String {
        let at = format!("{base} + {off}");
        match t {
            Ty::Int(it) => match (it.bits(), it.signed()) {
                (8, true) => format!("view().getInt8({at})"),
                (8, false) => format!("view().getUint8({at})"),
                (16, true) => format!("view().getInt16({at}, true)"),
                (16, false) => format!("view().getUint16({at}, true)"),
                (32, true) => format!("view().getInt32({at}, true)"),
                (32, false) => format!("view().getUint32({at}, true)"),
                (_, true) => format!("Number(view().getBigInt64({at}, true))"),
                (_, false) => format!("Number(view().getBigUint64({at}, true))"),
            },
            Ty::Float(FloatTy::F32) => format!("view().getFloat32({at}, true)"),
            Ty::Float(_) => format!("view().getFloat64({at}, true)"),
            Ty::Bool => format!("view().getUint8({at}) !== 0"),
            Ty::Char => format!("String.fromCodePoint(view().getUint32({at}, true))"),
            Ty::Nullable(inner) if !inner.is_ref() => {
                let io = self.p.size_align_with(inner, PTR).1.max(1);
                let ld = self.load(inner, base, &format!("{off} + {io}"));
                format!("(view().getUint8({at}) ? {ld} : null)")
            }
            Ty::Enum(eid, ..) => {
                self.enum_fns(*eid);
                format!("loadE{}({base}, {off})", eid.0)
            }
            Ty::Str | Ty::Class(..) | Ty::Nullable(_) | Ty::Array(_) => {
                let p = format!("view().getUint32({at}, true)");
                self.wasm_to_js(t, &p)
            }
            Ty::Struct(sid, _, _) => {
                self.structs_push(*sid);
                let parts: Vec<String> = self
                    .fields(*sid)
                    .into_iter()
                    .map(|(fname, fty, foff)| {
                        let l = self.load(&fty, base, &format!("{off} + {foff}"));
                        format!("{fname:?}: {l}")
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            }
            _ => unreachable!("checked by lowering"),
        }
    }

    /// A struct's fields with their offsets (as the generated code lays them out on wasm32).
    fn fields(&self, sid: pikoc_sema::hir::StructId) -> Vec<(String, Ty, u64)> {
        let mut off: u64 = 0;
        let mut out = Vec::new();
        for (name, t) in &self.p.layout(sid).fields {
            let (size, align) = self.p.size_align_with(t, PTR);
            if size == 0 {
                continue;
            }
            off = off.div_ceil(align) * align;
            out.push((name.clone(), t.clone(), off));
            off += size;
        }
        out
    }

    fn structs_push(&mut self, sid: pikoc_sema::hir::StructId) {
        if !self.structs.contains(&sid) {
            self.structs.push(sid);
        }
    }

    fn class(&mut self, name: &str) {
        if !self.classes.iter().any(|c| c == name) {
            self.classes.push(name.to_string());
            let n = js_name(name);
            let _ = writeln!(
                self.js,
                "  class {n} extends Handle {{}}\n  app[{name:?}] = {n};"
            );
        }
    }

    /// The TypeScript type of `t`.
    fn ts(&mut self, t: &Ty) -> String {
        match t {
            Ty::Void => "void".into(),
            Ty::Int(_) | Ty::Float(_) => "number".into(),
            Ty::Bool => "boolean".into(),
            Ty::Str => "string".into(),
            Ty::Struct(sid, name, _) => {
                self.structs_push(*sid);
                name.to_string()
            }
            Ty::Class(_, name, args) if name.as_ref() == "Promise" && !args.is_empty() => {
                format!("Promise<{}>", self.ts(&args[0]))
            }
            Ty::Class(_, name, args) if name.as_ref() == "Map" && args.len() == 2 => {
                format!("Record<string, {}>", self.ts(&args[1]))
            }
            Ty::Class(_, name, _) => {
                self.class(name);
                name.to_string()
            }
            Ty::Char => "string".into(),
            Ty::Array(e) => {
                let s = self.ts(e);
                if s.contains(' ') {
                    format!("({s})[]")
                } else {
                    format!("{s}[]")
                }
            }
            Ty::Nullable(inner) => format!("{} | null", self.ts(inner)),
            Ty::Enum(eid, name, _) => {
                if !self.enums.contains(eid) {
                    self.enums.push(*eid);
                }
                name.to_string()
            }
            Ty::Lits(..) | Ty::Distinct(..) | Ty::Immutable(_) => self.ts(&t.erase()),
            _ => "unknown".into(),
        }
    }

    /// `app.d.ts`.
    /// Enum `self.enums[k]`'s type as JSON writes it (spec §11.4): a unit variant is its name,
    /// one with fields a one-key object.
    fn enum_decl(&mut self, k: usize) -> String {
        let layout = self.p.enum_layout(self.enums[k]).clone();
        let mut forms = Vec::new();
        for v in &layout.variants {
            if v.fields.is_empty() && !v.has_parens {
                forms.push(format!("{:?}", v.name));
            } else {
                let fs: Vec<String> = v
                    .fields
                    .iter()
                    .map(|(f, t)| format!("{f}: {}", self.ts(t)))
                    .collect();
                forms.push(format!("{{ {}: {{ {} }} }}", v.name, fs.join("; ")));
            }
        }
        format!("export type {} = {};\n\n", layout.name, forms.join(" | "))
    }

    fn declarations(&mut self, base: &str) -> String {
        let mut out = format!(
            "// Generated by pikoc for {base}.wasm (wasm32-browser): the exported API.\n\n"
        );
        // Struct interfaces (their fields may name more structs).
        let mut i = 0;
        let mut k = 0;
        let mut decls = String::new();
        while i < self.structs.len() || k < self.enums.len() {
            if i == self.structs.len() {
                decls.push_str(&self.enum_decl(k));
                k += 1;
                continue;
            }
            let sid = self.structs[i];
            let name = self.p.layout(sid).name.clone();
            let fields: Vec<String> = self
                .fields(sid)
                .into_iter()
                .map(|(f, t, _)| format!("  {f}: {};", self.ts(&t)))
                .collect();
            let _ = writeln!(
                decls,
                "export interface {name} {{\n{}\n}}\n",
                fields.join("\n")
            );
            i += 1;
        }
        out.push_str(&decls);
        for c in &self.classes {
            let members: String = self
                .members
                .get(c)
                .map(|ms| ms.iter().map(|m| format!("{m}\n")).collect())
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "/** A handle to a pikoc `{c}`: keeps it alive until freed (or collected). */\nexport declare class {c} {{\n  private constructor();\n{members}  free(): void;\n  [Symbol.dispose](): void;\n}}\n"
            );
        }
        let _ = write!(
            out,
            "export interface App {{\n  readonly instance: WebAssembly.Instance;\n  /** The exit code, once nothing is pending (or the program exits). */\n  readonly done: Promise<number>;\n{}",
            self.dts
        );
        for c in &self.classes {
            let _ = writeln!(out, "  readonly {c}: typeof {c};");
        }
        out.push_str("}\n\n");
        out.push_str(
            "export interface InitOptions {\n  module?: string | URL | BufferSource | WebAssembly.Module;\n  name?: string;\n  args?: string[];\n  env?: Record<string, string>;\n  stdout?: (bytes: Uint8Array) => void;\n  stderr?: (bytes: Uint8Array) => void;\n}\n\n/** Instantiates the program and runs its top-level code. */\nexport default function init(options?: InitOptions): Promise<App>;\n",
        );
        out
    }
}

/// A JavaScript identifier for a pikoc name (`$` for characters JavaScript doesn't allow).
fn js_name(n: &str) -> String {
    let s: String = n
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '$' {
                c
            } else {
                '$'
            }
        })
        .collect();
    match s.as_str() {
        "default" | "class" | "function" | "var" | "new" | "delete" | "in" | "with" | "this"
        | "out" | "temps" | "v" | "r" | "ex" | "app" | "call" | "str" => format!("{s}$"),
        _ => s,
    }
}

fn array_op_name(op: ArrayOp) -> &'static str {
    match op {
        ArrayOp::New => "new",
        ArrayOp::Len => "len",
        ArrayOp::Get => "get",
        ArrayOp::Set => "set",
        ArrayOp::Push => "push",
        ArrayOp::Truncate => "truncate",
    }
}

/// Whether a value of type `t` goes through a buffer on linear memory: a value aggregate (as
/// lowering's `js_by_ptr` decides).
fn by_buffer(t: &Ty) -> bool {
    match t {
        Ty::Struct(..) | Ty::Enum(..) => true,
        Ty::Nullable(inner) => !inner.is_ref(),
        Ty::Lits(..) | Ty::Distinct(..) | Ty::Immutable(_) => by_buffer(&t.erase()),
        _ => false,
    }
}

/// The box of a `T?` of a number, `bool` or `char` on WasmGC (its value's wasm type), or
/// `None` for a reference type's (a null reference): `js_opt_new_<box>`/`js_opt_get_<box>`.
fn gc_box(t: &Ty) -> Option<&'static str> {
    match t.erase() {
        Ty::Int(it) if it.bits() == 64 => Some("i64"),
        Ty::Int(_) | Ty::Bool | Ty::Char => Some("i32"),
        Ty::Float(FloatTy::F32) => Some("f32"),
        Ty::Float(_) => Some("f64"),
        _ => None,
    }
}
