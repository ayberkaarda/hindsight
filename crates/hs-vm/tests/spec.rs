//! Runs the official WebAssembly test suite with the interpreter and with
//! compiled code. Both must also stop in the same states.
//!
//! `docs/testsuite.md` lists what was skipped and why. The test fails if the
//! list is out of date, so a skipped file can never go unnoticed. Set
//! `UPDATE_REPORT=1` to write the list.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hs_jit::Engine;
use hs_vm::{
    Exit, Extern, FuncType, GlobalType, Limits, LinkError, Machine, MemoryType, Module, ModuleError, Store,
    TableType, Trap, ValType,
};
use wast::core::{AbstractHeapType, HeapType, NanPattern, WastArgCore, WastRetCore};
use wast::parser::{self, ParseBuffer};
use wast::token::Id;
use wast::{QuoteWat, Wast, WastArg, WastDirective, WastExecute, WastInvoke, WastRet, Wat};

/// Single directives that cannot pass, with the reason. All others must.
const EXCEPTIONS: [(&str, &[usize], &str); 3] = [
    ("3.0/linking0", &[42], OTHER_MODULE),
    ("3.0/load1", &[25, 26, 27, 28, 29], OTHER_MODULE),
    ("3.0/utf8-invalid-encoding", &[210], "a stricter parser of the text format, which is a test tool here"),
];
const OTHER_MODULE: &str = "the result of a skipped module (multi memory)";

/// Why a directive did not pass.
enum Miss {
    /// Outside the supported set, with the reason.
    Skipped(String),
    Failed(String),
}

type Outcome<T = ()> = Result<T, Miss>;

/// The results of a run. A slot has no type, so each value has the one that
/// the function or global declares.
type Values = Vec<(ValType, u64)>;

fn failed<T>(text: impl Into<String>) -> Outcome<T> {
    Err(Miss::Failed(text.into()))
}

#[derive(Default)]
struct Report {
    passed: usize,
    skipped: usize,
    reasons: BTreeSet<String>,
    failures: Vec<String>,
    /// Of all states in which a run stopped
    states: u64,
}

struct Runner {
    machine: Machine,
    spectest: HashMap<&'static str, Extern>,
    /// The last module; the text is the reason if it was skipped.
    latest: Result<u32, String>,
    named: HashMap<String, Result<u32, String>>,
    registered: HashMap<String, Result<u32, String>>,
    definitions: HashMap<Option<String>, Result<Arc<Module>, String>>,
    /// The compiler, if it is its turn
    engine: Option<Engine>,
    states: DefaultHasher,
}

impl Runner {
    fn new(engine: Option<Engine>) -> Self {
        use ValType::{F32, F64, FuncRef, I32, I64};
        let mut store = Store::new(Limits::default());
        let mut spectest = HashMap::new();
        let prints: [(&str, &[ValType]); 7] = [
            ("print", &[]),
            ("print_i32", &[I32]),
            ("print_i64", &[I64]),
            ("print_f32", &[F32]),
            ("print_f64", &[F64]),
            ("print_i32_f32", &[I32, F32]),
            ("print_f64_f64", &[F64, F64]),
        ];
        for (name, params) in prints {
            let ty = FuncType { params: params.to_vec(), results: Vec::new() };
            spectest.insert(name, store.add_host_func(&ty, 0));
        }
        let globals = [
            ("global_i32", I32, 666),
            ("global_i64", I64, 666),
            ("global_f32", F32, u64::from(666.6_f32.to_bits())),
            ("global_f64", F64, 666.6_f64.to_bits()),
        ];
        for (name, value, bits) in globals {
            spectest.insert(name, store.add_global(GlobalType { value, mutable: false }, bits).unwrap());
        }
        let table = TableType { element: FuncRef, initial: 10, maximum: Some(20) };
        spectest.insert("table", store.add_table(table).unwrap());
        spectest.insert("memory", store.add_memory(MemoryType { initial: 1, maximum: Some(2) }).unwrap());
        Self {
            machine: Machine::new(store),
            spectest,
            latest: Err("no module".to_owned()),
            named: HashMap::new(),
            registered: HashMap::new(),
            definitions: HashMap::new(),
            engine,
            states: DefaultHasher::new(),
        }
    }

    fn compile(module: &mut QuoteWat<'_>) -> Outcome<Arc<Module>> {
        let bytes = module.encode().map_err(|error| Miss::Failed(format!("encoding: {error}")))?;
        load(&bytes)
    }

    fn imports(&self, module: &Module) -> Outcome<Vec<Extern>> {
        let mut found = Vec::new();
        for import in module.imports() {
            let item = if import.module == "spectest" {
                self.spectest.get(import.name.as_str()).copied()
            } else {
                match self.registered.get(&import.module) {
                    Some(Ok(instance)) => self.machine.store.export(*instance, &import.name),
                    Some(Err(reason)) => return Err(Miss::Skipped(reason.clone())),
                    None => None,
                }
            };
            found.extend(item);
        }
        Ok(found)
    }

    /// The inner result is the defined failure of the module itself.
    fn instantiate(&mut self, module: &Arc<Module>) -> Outcome<Result<u32, LinkError>> {
        let imports = self.imports(module)?;
        let instance = match self.machine.store.instantiate(module, &imports) {
            Ok(instance) => instance,
            Err(error) => return Ok(Err(error)),
        };
        if let Some(start) = self.machine.store.start(instance)
            && let Err(trap) = self.call(start, &[])?
        {
            return Ok(Err(LinkError::Trap(trap)));
        }
        Ok(Ok(instance))
    }

    fn call(&mut self, func: u32, arguments: &[u64]) -> Outcome<Result<Values, Trap>> {
        if self.machine.store.host_id(func).is_some() {
            return Ok(Ok(Vec::new()));
        }
        let types = self.machine.store.func_type(func).map_or_else(Vec::new, |ty| ty.results.clone());
        self.machine.call(func, arguments).map_err(|error| Miss::Failed(error.to_string()))?;
        loop {
            // Small steps check that a run can be interrupted anywhere.
            let limit = self.machine.tick() + 1000;
            let exit = match &mut self.engine {
                Some(engine) => engine.run(&mut self.machine, limit),
                None => self.machine.run(limit),
            };
            self.remember_state();
            match exit {
                Exit::Limit => {}
                Exit::Host(_) => self.machine.finish_host_call(&[]).unwrap(),
                Exit::Finished => {
                    let values = self.machine.results(types.len()).iter().copied();
                    return Ok(Ok(types.into_iter().zip(values).collect()));
                }
                Exit::Trapped(trap) => return Ok(Err(trap)),
            }
        }
    }

    /// Adds the state and everything written since the last call.
    fn remember_state(&mut self) {
        self.machine.state().hash(&mut self.states);
        for address in 0..self.machine.store.memories() as u32 {
            let memory = self.machine.store.memory_mut(address).unwrap();
            for page in memory.written_pages() {
                (page, memory.tracked_page(page).unwrap()).hash(&mut self.states);
            }
            memory.clear_written();
        }
    }

    fn instance(&self, name: Option<Id<'_>>) -> Outcome<u32> {
        let instance = match name {
            Some(name) => self.named.get(name.name()),
            None => Some(&self.latest),
        };
        match instance {
            Some(Ok(instance)) => Ok(*instance),
            Some(Err(reason)) => Err(Miss::Skipped(reason.clone())),
            None => failed("unknown module"),
        }
    }

    fn invoke(&mut self, invoke: &WastInvoke<'_>) -> Outcome<Result<Values, Trap>> {
        let instance = self.instance(invoke.module)?;
        let Some(Extern::Func(func)) = self.machine.store.export(instance, invoke.name) else {
            return failed(format!("no function {}", invoke.name));
        };
        let arguments = invoke.args.iter().map(argument).collect::<Outcome<Vec<_>>>()?;
        self.call(func, &arguments)
    }

    fn execute(&mut self, execute: &mut WastExecute<'_>) -> Outcome<Result<Values, Trap>> {
        match execute {
            WastExecute::Invoke(invoke) => self.invoke(invoke),
            WastExecute::Get { module, global, .. } => {
                let instance = self.instance(*module)?;
                match self.machine.store.export(instance, global) {
                    Some(Extern::Global(address)) => Ok(Ok(self
                        .machine
                        .store
                        .global(address)
                        .map(|(value, ty)| (ty, value))
                        .into_iter()
                        .collect())),
                    _ => failed(format!("no global {global}")),
                }
            }
            WastExecute::Wat(module) => {
                let module = load(&encode(module)?)?;
                match self.instantiate(&module)? {
                    Ok(_) => Ok(Ok(Vec::new())),
                    Err(LinkError::Trap(trap)) => Ok(Err(trap)),
                    Err(error) => failed(error.to_string()),
                }
            }
        }
    }

    fn define(&mut self, name: Option<Id<'_>>, module: &Arc<Module>) -> Outcome {
        let instance = match self.instantiate(module)? {
            Ok(instance) => instance,
            Err(error) => return failed(error.to_string()),
        };
        self.remember(name, Ok(instance));
        Ok(())
    }

    fn remember(&mut self, name: Option<Id<'_>>, instance: Result<u32, String>) {
        if let Some(name) = name {
            self.named.insert(name.name().to_owned(), instance.clone());
        }
        self.latest = instance;
    }

    fn directive(&mut self, directive: WastDirective<'_>) -> Outcome {
        match directive {
            WastDirective::Module(mut module) => {
                let name = module.name();
                let result = Self::compile(&mut module).and_then(|module| self.define(name, &module));
                if let Err(Miss::Skipped(reason) | Miss::Failed(reason)) = &result {
                    self.remember(name, Err(reason.clone()));
                }
                result
            }
            WastDirective::ModuleDefinition(mut module) => {
                let name = module.name().map(|name| name.name().to_owned());
                let compiled = Self::compile(&mut module);
                let kept = match &compiled {
                    Ok(module) => Ok(Arc::clone(module)),
                    Err(Miss::Skipped(reason) | Miss::Failed(reason)) => Err(reason.clone()),
                };
                self.definitions.insert(None, kept.clone());
                self.definitions.insert(name, kept);
                compiled.map(|_| ())
            }
            WastDirective::ModuleInstance { instance, module, .. } => {
                match self.definitions.get(&module.map(|name| name.name().to_owned())).cloned() {
                    Some(Ok(module)) => self.define(instance, &module),
                    Some(Err(reason)) => {
                        self.remember(instance, Err(reason.clone()));
                        Err(Miss::Skipped(reason))
                    }
                    None => failed("unknown module definition"),
                }
            }
            WastDirective::AssertMalformed { mut module, .. }
            | WastDirective::AssertInvalid { mut module, .. } => match module.encode() {
                Err(_) => Ok(()),
                Ok(bytes) => match Module::new(&bytes) {
                    Err(ModuleError::Invalid { .. }) => Ok(()),
                    Err(error) => Err(Miss::Skipped(reason(&error))),
                    Ok(_) => failed("the module was accepted"),
                },
            },
            WastDirective::Register { name, module, .. } => {
                let instance = match module {
                    Some(module) => self.named.get(module.name()).cloned(),
                    None => Some(self.latest.clone()),
                };
                let instance = instance.unwrap_or_else(|| Err("unknown module".to_owned()));
                self.registered.insert(name.to_owned(), instance.clone());
                instance.map(|_| ()).map_err(Miss::Skipped)
            }
            WastDirective::Invoke(invoke) => match self.invoke(&invoke)? {
                Ok(_) => Ok(()),
                Err(trap) => failed(trap.to_string()),
            },
            WastDirective::AssertTrap { mut exec, message, .. } => {
                expect_trap(&self.execute(&mut exec)?, message)
            }
            WastDirective::AssertExhaustion { call, message, .. } => {
                expect_trap(&self.invoke(&call)?, message)
            }
            WastDirective::AssertReturn { mut exec, results, .. } => match self.execute(&mut exec)? {
                Err(trap) => failed(trap.to_string()),
                Ok(values) if values.len() == results.len() => {
                    for ((ty, value), expected) in values.iter().zip(&results) {
                        if !returned(*ty, *value, expected)? {
                            return failed(format!("{ty:?} {value:#x} instead of {expected:?}"));
                        }
                    }
                    Ok(())
                }
                Ok(values) => failed(format!("{} results", values.len())),
            },
            WastDirective::AssertUnlinkable { mut module, .. } => {
                let module = load(&encode(&mut module)?)?;
                match self.instantiate(&module)? {
                    Err(LinkError::Type { .. } | LinkError::Count { .. }) => Ok(()),
                    Err(error) => failed(error.to_string()),
                    Ok(_) => failed("the module was linked"),
                }
            }
            WastDirective::AssertException { .. } => Err(Miss::Skipped("exceptions".to_owned())),
            WastDirective::AssertInvalidCustom { .. } | WastDirective::AssertMalformedCustom { .. } => {
                Err(Miss::Skipped("custom annotations".to_owned()))
            }
            other => {
                Err(Miss::Skipped(format!("{other:?}").chars().take_while(|c| c.is_alphabetic()).collect()))
            }
        }
    }
}

fn reason(error: &ModuleError) -> String {
    match error {
        ModuleError::Unsupported { feature, .. } => feature.clone(),
        other => other.to_string(),
    }
}

fn load(bytes: &[u8]) -> Outcome<Arc<Module>> {
    match Module::new(bytes) {
        Ok(module) => Ok(Arc::new(module)),
        Err(error @ ModuleError::Unsupported { .. }) => Err(Miss::Skipped(reason(&error))),
        Err(error) => failed(error.to_string()),
    }
}

fn encode(module: &mut Wat<'_>) -> Outcome<Vec<u8>> {
    module.encode().map_err(|error| Miss::Failed(format!("encoding: {error}")))
}

fn expect_trap(result: &Result<Values, Trap>, message: &str) -> Outcome {
    match result {
        Err(trap) if message.starts_with(&trap.to_string()) => Ok(()),
        Err(trap) => failed(format!("trap \"{trap}\" instead of \"{message}\"")),
        Ok(_) => failed(format!("no trap instead of \"{message}\"")),
    }
}

fn argument(argument: &WastArg<'_>) -> Outcome<u64> {
    let WastArg::Core(argument) = argument else { return failed("component value") };
    Ok(match argument {
        WastArgCore::I32(value) => u64::from(*value as u32),
        WastArgCore::I64(value) => *value as u64,
        WastArgCore::F32(value) => u64::from(value.bits),
        WastArgCore::F64(value) => value.bits,
        WastArgCore::RefNull(_) => 0,
        WastArgCore::RefExtern(value) => u64::from(*value) + 1,
        other => return Err(Miss::Skipped(format!("the value {other:?}"))),
    })
}

fn returned(ty: ValType, value: u64, expected: &WastRet<'_>) -> Outcome<bool> {
    let WastRet::Core(expected) = expected else { return failed("component value") };
    core_returned(ty, value, expected)
}

/// The type that a result must have. Nothing if there are several, or if the
/// value is outside the supported set.
fn expected_type(expected: &WastRetCore<'_>) -> Option<ValType> {
    let heap = |ty: &HeapType<'_>| match ty {
        HeapType::Abstract { ty: AbstractHeapType::Func, .. } => Some(ValType::FuncRef),
        HeapType::Abstract { ty: AbstractHeapType::Extern, .. } => Some(ValType::ExternRef),
        _ => None,
    };
    match expected {
        WastRetCore::I32(_) => Some(ValType::I32),
        WastRetCore::I64(_) => Some(ValType::I64),
        WastRetCore::F32(_) => Some(ValType::F32),
        WastRetCore::F64(_) => Some(ValType::F64),
        WastRetCore::RefNull(ty) => ty.as_ref().and_then(heap),
        WastRetCore::RefExtern(_) => Some(ValType::ExternRef),
        WastRetCore::RefFunc(_) => Some(ValType::FuncRef),
        _ => None,
    }
}

fn core_returned(ty: ValType, value: u64, expected: &WastRetCore<'_>) -> Outcome<bool> {
    if expected_type(expected).is_some_and(|expected| expected != ty) {
        return Ok(false);
    }
    Ok(match expected {
        WastRetCore::I32(expected) => value == u64::from(*expected as u32),
        WastRetCore::I64(expected) => value == *expected as u64,
        WastRetCore::F32(NanPattern::Value(expected)) => value == u64::from(expected.bits),
        // The upper half of the slot must be zero.
        WastRetCore::F32(NanPattern::CanonicalNan) => value & !(1 << 31) == 0x7fc0_0000,
        WastRetCore::F32(NanPattern::ArithmeticNan) => value & !0x803f_ffff == 0x7fc0_0000,
        WastRetCore::F64(NanPattern::Value(expected)) => value == expected.bits,
        WastRetCore::F64(NanPattern::CanonicalNan) => value & (u64::MAX >> 1) == 0x7ff8 << 48,
        WastRetCore::F64(NanPattern::ArithmeticNan) => value & 0x7ff8 << 48 == 0x7ff8 << 48,
        WastRetCore::RefNull(_) => ty.is_reference() && value == 0,
        WastRetCore::RefExtern(Some(expected)) => value == u64::from(*expected) + 1,
        WastRetCore::RefExtern(None) | WastRetCore::RefFunc(_) => value != 0,
        WastRetCore::Either(options) => {
            for option in options {
                if core_returned(ty, value, option)? {
                    return Ok(true);
                }
            }
            false
        }
        other => return Err(Miss::Skipped(format!("the value {other:?}"))),
    })
}

fn run_file(path: &Path, engine: Option<Engine>) -> Report {
    run_text(path, &std::fs::read_to_string(path).unwrap(), engine)
}

fn run_text(path: &Path, text: &str, engine: Option<Engine>) -> Report {
    let mut report = Report::default();
    let mut lexer = wast::lexer::Lexer::new(text);
    // Some tests contain confusing characters on purpose.
    lexer.allow_confusing_unicode(true);
    let parsed = ParseBuffer::new_with_lexer(lexer);
    let parsed = parsed.as_ref().map_err(ToString::to_string);
    let script =
        parsed.and_then(|buffer| parser::parse::<Wast<'_>>(buffer).map_err(|error| error.to_string()));
    let script = match script {
        Ok(script) => script,
        Err(error) => {
            report.failures.push(format!("the file cannot be read: {error}"));
            return report;
        }
    };
    let mut runner = Runner::new(engine);
    for directive in script.directives {
        let line = directive.span().linecol_in(text).0 + 1;
        let mut outcome = runner.directive(directive);
        let exception = EXCEPTIONS
            .iter()
            .find(|(file, lines, _)| path.with_extension("").ends_with(file) && lines.contains(&line));
        if let Some((_, _, reason)) = exception {
            outcome = match outcome {
                Err(Miss::Failed(_)) => Err(Miss::Skipped((*reason).to_owned())),
                _ => failed("this exception is not needed any more"),
            };
        }
        match outcome {
            Ok(()) => report.passed += 1,
            Err(Miss::Skipped(reason)) => {
                report.skipped += 1;
                report.reasons.insert(reason);
            }
            Err(Miss::Failed(error)) => report.failures.push(format!("line {line}: {error}")),
        }
    }
    report.states = runner.states.finish();
    report
}

fn run_all(files: &[PathBuf], engine: Option<&Engine>) -> BTreeMap<String, Report> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, usize::from).min(files.len());
    std::thread::scope(|scope| {
        let work = || {
            let mut reports = Vec::new();
            while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                reports.push((name, run_file(path, engine.cloned())));
            }
            reports
        };
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    })
}

const INTRODUCTION: &str = "\
# Official test suite

Written by `just testsuite-report`; `cargo test` fails if it is out of date.

The suite runs with the interpreter and with compiled code, in two versions. 2.0 is the last state before the features of WebAssembly 3.0 were mixed \
into the files; it covers the supported set best. 3.0 is the state of December 2026.

A directive is skipped only if its module uses a feature outside the supported set, or if it depends on such \
a module. Single directives that cannot pass for another reason are listed in `crates/hs-vm/tests/spec.rs`. \
The folders `legacy` and `proposals` are not part of the standard and are not run.
";

fn describe(version: &str, reports: &BTreeMap<String, Report>) -> String {
    let complete = reports.values().filter(|report| report.skipped == 0).count();
    let passed: usize = reports.values().map(|report| report.passed).sum();
    let skipped: usize = reports.values().map(|report| report.skipped).sum();
    let mut text = format!(
        "\n## Version {version}\n\n\
         - Files: {}, of which {complete} ran without a skipped directive\n\
         - Passed directives: {passed}\n\
         - Skipped directives: {skipped}\n\
         - Failed directives: 0\n\n\
         | File | Passed | Skipped | Needs |\n|---|---:|---:|---|\n",
        reports.len(),
    );
    for (name, report) in reports.iter().filter(|(_, report)| report.skipped > 0) {
        let reasons: Vec<_> = report.reasons.iter().map(String::as_str).collect();
        writeln!(text, "| {name} | {} | {} | {} |", report.passed, report.skipped, reasons.join("; "))
            .unwrap();
    }
    text
}

#[test]
fn official_test_suite() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut text = INTRODUCTION.to_owned();
    for version in ["2.0", "3.0"] {
        let entries =
            std::fs::read_dir(root.join("testsuite").join(version)).expect("run `just testsuite` first");
        let mut files: Vec<_> = entries
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "wast"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "run `just testsuite` first");

        let reports = run_all(&files, None);
        let engine = Engine::default();
        let compiled = run_all(&files, Engine::is_supported().then_some(&engine));
        #[cfg(target_arch = "x86_64")]
        assert!(Engine::is_supported(), "this processor is too old to compare the engines");
        let failures: Vec<_> = reports
            .iter()
            .chain(&compiled)
            .flat_map(|(name, report)| {
                report.failures.iter().map(move |failure| format!("{name}: {failure}"))
            })
            .collect();
        assert!(failures.is_empty(), "{version}: {} failures:\n{}", failures.len(), failures.join("\n"));
        for (name, report) in &reports {
            assert_eq!(report.states, compiled[name].states, "{version}/{name}: the engines differ");
        }
        text.push_str(&describe(version, &reports));
    }

    let path = root.join("docs/testsuite.md");
    if std::env::var_os("UPDATE_REPORT").is_some() {
        std::fs::write(&path, text).unwrap();
    } else {
        let known = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(known, text, "run `just testsuite-report`");
    }
}

/// A slot has no type, so the runner has to compare the types itself.
#[test]
fn a_result_of_another_type_is_a_failure() {
    let script = |value: &str, expected: &str| {
        let ty = match value {
            "ref.null func" => "funcref",
            "ref.null extern" => "externref",
            number => &number[..3],
        };
        format!(
            "(module (global (export \"g\") {ty} ({value})) (func (export \"f\") (result {ty}) ({value})))
            (assert_return (invoke \"f\") ({expected}))
            (assert_return (get \"g\") ({expected}))"
        )
    };
    let values =
        ["i32.const 0", "i64.const 0", "f32.const 0", "f64.const 0", "ref.null func", "ref.null extern"];
    for value in values {
        for expected in values {
            let report = run_text(Path::new("types"), &script(value, expected), None);
            let failures = if value == expected { 0 } else { 2 };
            assert_eq!(report.failures.len(), failures, "{value} as {expected}: {:?}", report.failures);
            assert_eq!(report.passed, 3 - failures);
        }
    }
}
