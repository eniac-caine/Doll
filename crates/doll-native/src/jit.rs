//! The JIT module, the maths functions native code calls, and the one place Doll calls
//! machine code.

use cranelift_codegen::ir::{AbiParam, Signature, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module};
use std::collections::HashMap;

/// Functions of one approximate number, each exactly what the interpreter uses.
pub(crate) const UNARY: &[(&str, extern "C" fn(f64) -> f64)] = &[
    ("sqrt", m_sqrt),
    ("exp", m_exp),
    ("log", m_log),
    ("ln", m_log),
    ("log10", m_log10),
    ("log2", m_log2),
    ("sin", m_sin),
    ("cos", m_cos),
    ("tan", m_tan),
    ("asin", m_asin),
    ("acos", m_acos),
    ("atan", m_atan),
    ("sinh", m_sinh),
    ("cosh", m_cosh),
    ("tanh", m_tanh),
    ("asinh", m_asinh),
    ("acosh", m_acosh),
    ("atanh", m_atanh),
    ("cbrt", m_cbrt),
    ("erf", m_erf),
    ("erfc", m_erfc),
    ("degrees", m_degrees),
    ("radians", m_radians),
];

/// `^` on approximate numbers.
pub(crate) const POWF: &str = "doll_powf";
/// The `power` function on approximate numbers.
pub(crate) const POW: &str = "doll_pow";

macro_rules! unary {
    ($($name:ident => $body:expr),* $(,)?) => {
        $(extern "C" fn $name(x: f64) -> f64 { $body(x) })*
    };
}

unary! {
    m_sqrt => libm::sqrt,
    m_exp => libm::exp,
    m_log => libm::log,
    m_log10 => libm::log10,
    m_log2 => libm::log2,
    m_sin => libm::sin,
    m_cos => libm::cos,
    m_tan => libm::tan,
    m_asin => libm::asin,
    m_acos => libm::acos,
    m_atan => libm::atan,
    m_sinh => libm::sinh,
    m_cosh => libm::cosh,
    m_tanh => libm::tanh,
    m_asinh => libm::asinh,
    m_acosh => libm::acosh,
    m_atanh => libm::atanh,
    m_cbrt => libm::cbrt,
    m_erf => libm::erf,
    m_erfc => libm::erfc,
    m_degrees => |x: f64| x * 180.0 / std::f64::consts::PI,
    m_radians => |x: f64| x * std::f64::consts::PI / 180.0,
}

extern "C" fn m_powf(x: f64, y: f64) -> f64 {
    x.powf(y)
}

extern "C" fn m_pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

pub(crate) struct Jit {
    pub(crate) module: JITModule,
    /// Maths functions declared so far, by symbol.
    pub(crate) maths: HashMap<String, FuncId>,
    /// Formulas defined, to look up once the code is finished.
    defined: Vec<FuncId>,
}

impl Jit {
    pub(crate) fn new() -> Result<Jit, String> {
        let mut flags = settings::builder();
        let set = |f: &mut settings::Builder, k: &str, v: &str| {
            f.set(k, v)
                .map_err(|e| format!("native code isn't available here: {e}"))
        };
        set(&mut flags, "use_colocated_libcalls", "false")?;
        set(&mut flags, "is_pic", "false")?;
        set(&mut flags, "opt_level", "speed")?;
        let isa = cranelift_native::builder()
            .map_err(|e| format!("native code isn't available on this computer: {e}"))?
            .finish(settings::Flags::new(flags))
            .map_err(|e| format!("native code isn't available on this computer: {e}"))?;
        let mut builder = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
        for (name, f) in UNARY {
            builder.symbol(format!("doll_{name}"), *f as *const u8);
        }
        builder.symbol(POWF, m_powf as *const u8);
        builder.symbol(POW, m_pow as *const u8);
        Ok(Jit {
            module: JITModule::new(builder),
            maths: HashMap::new(),
            defined: Vec::new(),
        })
    }

    /// The function `symbol` taking `arity` approximate numbers.
    pub(crate) fn maths(&mut self, symbol: &str, arity: usize) -> Result<FuncId, String> {
        if let Some(id) = self.maths.get(symbol) {
            return Ok(*id);
        }
        let mut sig = self.module.make_signature();
        for _ in 0..arity {
            sig.params.push(AbiParam::new(types::F64));
        }
        sig.returns.push(AbiParam::new(types::F64));
        let id = self
            .module
            .declare_function(symbol, Linkage::Import, &sig)
            .map_err(|e| e.to_string())?;
        self.maths.insert(symbol.to_string(), id);
        Ok(id)
    }

    /// The signature every compiled formula has:
    /// `fn(inputs: *const u64, answer: *mut u64) -> i32`, 0 for an answer.
    pub(crate) fn formula_signature(&self) -> Signature {
        let ptr = self.module.target_config().pointer_type();
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(ptr));
        sig.params.push(AbiParam::new(ptr));
        sig.returns.push(AbiParam::new(types::I32));
        sig
    }

    pub(crate) fn defined(&mut self, id: FuncId) {
        self.defined.push(id);
    }

    /// Finishes the machine code. It stays in memory until the program ends.
    pub(crate) fn finish(self) -> Result<HashMap<FuncId, usize>, String> {
        let mut module = self.module;
        module
            .finalize_definitions()
            .map_err(|e| format!("native code couldn't be finished: {e}"))?;
        let addrs = self
            .defined
            .iter()
            .map(|id| (*id, module.get_finalized_function(*id) as usize))
            .collect();
        // The code must outlive every call, so it is never freed.
        Box::leak(Box::new(module));
        Ok(addrs)
    }
}

/// Calls the compiled formula at `addr`.
#[allow(unsafe_code)]
pub(crate) fn call(addr: usize, args: &[u64]) -> Option<u64> {
    let mut answer = 0u64;
    // SAFETY: `addr` comes from `Jit::finish` for a function generated with
    // `formula_signature`, whose code is never freed. That signature is exactly this
    // type in the platform's C calling convention (Cranelift's default). The function
    // reads `params.len()` values from `args` (checked by `Compiled::call`) and writes
    // one value to `answer`; it touches no other memory.
    let f: extern "C" fn(*const u64, *mut u64) -> i32 = unsafe { std::mem::transmute(addr) };
    (f(args.as_ptr(), &mut answer) == 0).then_some(answer)
}
