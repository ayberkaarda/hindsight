//! Variables with their values as a tree.

use hs_query::{Cancel, Position, Timeline};
use hs_symbols::{Doubt, Missing, Place, Value, Variable};
use hs_vm::{Module, ValType};

use crate::view::{DoubtView, MissingView, PartView, PlaceView, ValueView, VariableView};
use crate::{Session, SessionError};

/// Characters of a value in one line
const MOST_TEXT: usize = 200;

impl Session {
    /// The variables of a function. `frame` is its number in
    /// [`crate::StateView::frames`]. Without debug information these are the
    /// parameters and locals of the module.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such tick or function.
    pub fn variables(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        frame: usize,
        cancel: &Cancel,
    ) -> Result<Vec<VariableView>, SessionError> {
        let program = &timeline.seek(tick, cancel)?.program;
        self.with_call(program, frame, |call, scene| match (self.symbols(), &call.frame, scene.address()) {
            (Some(symbols), Some(frame), Some(address)) => {
                symbols.variables(address, frame, scene).into_iter().map(variable).collect()
            }
            _ => locals(program.module(), call.position),
        })
    }
}

fn variable(variable: Variable) -> VariableView {
    let doubt = variable.doubt.map(|doubt| match doubt {
        Doubt::Reused => DoubtView::Reused,
        Doubt::Constant => DoubtView::Constant,
        Doubt::Unset => DoubtView::Unset,
    });
    let place = match variable.place {
        Some(Place::Memory { address, length }) => Some(PlaceView { start: address, length }),
        _ => None,
    };
    // A path always means the variable that is not hidden.
    let subject = (!variable.hidden).then(|| variable.name.clone());
    let clear = doubt != Some(DoubtView::Reused) && !variable.shared && variable.place.is_some();
    VariableView {
        value: value(&variable.value, subject.as_deref(), 0),
        subject: subject.filter(|_| clear),
        name: variable.name,
        ty: variable.ty,
        parameter: variable.parameter,
        hidden: variable.hidden,
        doubt,
        place,
    }
}

/// `path` leads to the value after `targets` pointers.
fn value(value: &Value, path: Option<&str>, targets: usize) -> ValueView {
    let part = |name: String, subject: Option<String>, inner: &Value| PartView {
        value: self::value(inner, subject.as_deref(), 0),
        name,
        subject,
    };
    // A field is found through any number of pointers.
    let field = |name: &str| path.map(|path| format!("{path}{}{name}", if targets > 0 { "->" } else { "." }));
    let parts = match value {
        Value::Struct(fields) => fields
            .iter()
            .map(|(name, inner)| {
                let name = name.strip_prefix("__").unwrap_or(name);
                part(name.to_owned(), field(name), inner)
            })
            .collect(),
        Value::Variant(_, inner) => self::value(inner, path, targets).parts,
        Value::List { items, .. } => {
            let path = path.filter(|_| targets == 0);
            let items = items.iter().enumerate();
            items
                .map(|(index, inner)| {
                    part(index.to_string(), path.map(|path| format!("{path}[{index}]")), inner)
                })
                .collect()
        }
        Value::Pointer(_, Some(inner)) => match &**inner {
            Value::Struct(_) | Value::Variant(..) => self::value(inner, path, targets + 1).parts,
            Value::Text { .. } => Vec::new(),
            Value::Missing(_) | Value::Cut => Vec::new(),
            other => {
                let stars = "*".repeat(targets + 1);
                let subject = path.map(|path| format!("{stars}{path}"));
                vec![PartView { name: "*".to_owned(), subject, value: self::value(other, path, targets + 1) }]
            }
        },
        _ => Vec::new(),
    };
    let missing = match value {
        Value::Missing(reason) => Some(match reason {
            Missing::OptimisedOut => MissingView::OptimisedOut,
            Missing::NotDeclared => MissingView::NotDeclared,
            Missing::NotStored => MissingView::NotStored,
            Missing::OperandStack => MissingView::OperandStack,
            Missing::OutsideMemory => MissingView::OutsideMemory,
            Missing::Unsupported => MissingView::Unsupported,
        }),
        _ => None,
    };
    ValueView { text: short(value.to_string()), missing, parts }
}

fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MOST_TEXT) {
        text.truncate(end);
        text.push('…');
    }
    text
}

fn locals(module: &Module, position: &Position) -> Vec<VariableView> {
    let values = local_values(module, position).into_iter().enumerate();
    values
        .map(|(index, (ty, text))| VariableView {
            name: index.to_string(),
            ty: type_name(ty).to_owned(),
            parameter: index < usize::from(position.parameters),
            hidden: false,
            value: ValueView { text, missing: None, parts: Vec::new() },
            doubt: None,
            subject: Some(format!("local {index}")),
            place: None,
        })
        .collect()
}

fn type_name(ty: ValType) -> &'static str {
    match ty {
        ValType::I32 => "i32",
        ValType::I64 => "i64",
        ValType::F32 => "f32",
        ValType::F64 => "f64",
        ValType::FuncRef => "funcref",
        ValType::ExternRef => "externref",
    }
}

/// The parameters and locals of a function of the module.
pub(crate) fn local_values(module: &Module, position: &Position) -> Vec<(ValType, String)> {
    let defined = (position.function - module.imported_funcs()) as usize;
    let types = module.functions()[defined].local_types();
    let shown = |(ty, value): (ValType, &u64)| {
        let text = match ty {
            ValType::I32 => (*value as i32).to_string(),
            ValType::I64 => (*value as i64).to_string(),
            ValType::F32 => f32::from_bits(*value as u32).to_string(),
            ValType::F64 => f64::from_bits(*value).to_string(),
            _ => match value.checked_sub(1) {
                Some(address) => format!("reference {address}"),
                None => "null".to_owned(),
            },
        };
        (ty, text)
    };
    types.zip(&position.locals).map(shown).collect()
}
