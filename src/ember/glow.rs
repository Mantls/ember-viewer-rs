//! Ember+ Glow DTD (v2.50) data model with BER encoding / decoding.

use super::ber::{BerError, Result, Tag, Tlv, universal};

pub type Path = Vec<u32>;

pub mod app {
    pub const ROOT: u32 = 0;
    pub const PARAMETER: u32 = 1;
    pub const COMMAND: u32 = 2;
    pub const NODE: u32 = 3;
    pub const ELEMENT_COLLECTION: u32 = 4;
    pub const STREAM_ENTRY: u32 = 5;
    pub const STREAM_COLLECTION: u32 = 6;
    pub const STRING_INTEGER_PAIR: u32 = 7;
    pub const STRING_INTEGER_COLLECTION: u32 = 8;
    pub const QUALIFIED_PARAMETER: u32 = 9;
    pub const QUALIFIED_NODE: u32 = 10;
    pub const ROOT_ELEMENT_COLLECTION: u32 = 11;
    pub const STREAM_DESCRIPTION: u32 = 12;
    pub const MATRIX: u32 = 13;
    pub const TARGET: u32 = 14;
    pub const SOURCE: u32 = 15;
    pub const CONNECTION: u32 = 16;
    pub const QUALIFIED_MATRIX: u32 = 17;
    pub const LABEL: u32 = 18;
    pub const FUNCTION: u32 = 19;
    pub const QUALIFIED_FUNCTION: u32 = 20;
    pub const TUPLE_ITEM_DESCRIPTION: u32 = 21;
    pub const INVOCATION: u32 = 22;
    pub const INVOCATION_RESULT: u32 = 23;
    pub const TEMPLATE: u32 = 24;
    pub const QUALIFIED_TEMPLATE: u32 = 25;
}

pub mod command {
    pub const SUBSCRIBE: i32 = 30;
    pub const UNSUBSCRIBE: i32 = 31;
    pub const GET_DIRECTORY: i32 = 32;
    pub const INVOKE: i32 = 33;
}

pub mod field_flags {
    pub const SPARSE: i32 = -2;
    pub const ALL: i32 = -1;
    pub const DEFAULT: i32 = 0;
    pub const IDENTIFIER: i32 = 1;
    pub const DESCRIPTION: i32 = 2;
    pub const TREE: i32 = 3;
    pub const VALUE: i32 = 4;
    pub const CONNECTIONS: i32 = 5;
}

// ---------------------------------------------------------------------------
// Simple types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Integer(i64),
    Real(f64),
    String(String),
    Boolean(bool),
    Octets(Vec<u8>),
    Null,
}

impl Value {
    pub fn to_tlv(&self) -> Tlv {
        match self {
            Value::Integer(v) => Tlv::int(*v),
            Value::Real(v) => Tlv::real(*v),
            Value::String(s) => Tlv::utf8(s),
            Value::Boolean(b) => Tlv::boolean(*b),
            Value::Octets(o) => Tlv::octets(o),
            Value::Null => Tlv::null(),
        }
    }

    pub fn from_tlv(t: &Tlv) -> Result<Value> {
        if t.tag.class != super::ber::Class::Universal {
            return Err(BerError::UnexpectedTag(t.tag));
        }
        Ok(match t.tag.number {
            universal::INTEGER | universal::ENUMERATED => Value::Integer(t.as_int()?),
            universal::REAL => Value::Real(t.as_real()?),
            universal::UTF8_STRING => Value::String(t.as_string()?),
            universal::BOOLEAN => Value::Boolean(t.as_bool()?),
            universal::OCTET_STRING => Value::Octets(t.bytes()?.to_vec()),
            universal::NULL => Value::Null,
            _ => return Err(BerError::UnexpectedTag(t.tag)),
        })
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Integer(i) => Some(*i as f64),
            Value::Real(r) => Some(*r),
            Value::Boolean(b) => Some(*b as i64 as f64),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            Value::Real(r) => Some(*r as i64),
            Value::Boolean(b) => Some(*b as i64),
            _ => None,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Integer(v) => write!(f, "{v}"),
            Value::Real(v) => write!(f, "{v}"),
            Value::String(s) => write!(f, "{s:?}"),
            Value::Boolean(b) => write!(f, "{b}"),
            Value::Octets(o) => {
                for (i, b) in o.iter().enumerate() {
                    if i > 0 {
                        write!(f, " ")?;
                    }
                    write!(f, "{b:02X}")?;
                }
                Ok(())
            }
            Value::Null => write!(f, "null"),
        }
    }
}

macro_rules! int_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $val:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),* }
        impl $name {
            pub fn from_i64(v: i64) -> Option<Self> {
                match v { $(x if x == $val => Some($name::$variant),)* _ => None }
            }
            pub fn to_i64(self) -> i64 {
                match self { $($name::$variant => $val),* }
            }
            pub const ALL: &'static [$name] = &[$($name::$variant),*];
        }
    };
}

int_enum!(ParameterType { Null = 0, Integer = 1, Real = 2, String = 3, Boolean = 4, Trigger = 5, Enum = 6, Octets = 7 });
int_enum!(ParameterAccess { None = 0, Read = 1, Write = 2, ReadWrite = 3 });
int_enum!(MatrixType { OneToN = 0, OneToOne = 1, NToN = 2 });
int_enum!(MatrixAddressingMode { Linear = 0, NonLinear = 1 });
int_enum!(ConnectionOperation { Absolute = 0, Connect = 1, Disconnect = 2 });
int_enum!(ConnectionDisposition { Tally = 0, Modified = 1, Pending = 2, Locked = 3 });
int_enum!(StreamFormat {
    UInt8 = 0, UInt16BE = 2, UInt16LE = 3, UInt32BE = 4, UInt32LE = 5, UInt64BE = 6, UInt64LE = 7,
    Int8 = 8, Int16BE = 10, Int16LE = 11, Int32BE = 12, Int32LE = 13, Int64BE = 14, Int64LE = 15,
    Float32BE = 20, Float32LE = 21, Float64BE = 22, Float64LE = 23,
});

impl ParameterAccess {
    pub fn can_write(self) -> bool {
        matches!(self, ParameterAccess::Write | ParameterAccess::ReadWrite)
    }
    pub fn can_read(self) -> bool {
        matches!(self, ParameterAccess::Read | ParameterAccess::ReadWrite)
    }
}

impl StreamFormat {
    /// Decode a value from an octet stream at `offset`.
    pub fn decode(self, data: &[u8], offset: usize) -> Option<Value> {
        use StreamFormat::*;
        let take = |n: usize| data.get(offset..offset + n);
        Some(match self {
            UInt8 => Value::Integer(*data.get(offset)? as i64),
            Int8 => Value::Integer(*data.get(offset)? as i8 as i64),
            UInt16BE => Value::Integer(u16::from_be_bytes(take(2)?.try_into().ok()?) as i64),
            UInt16LE => Value::Integer(u16::from_le_bytes(take(2)?.try_into().ok()?) as i64),
            Int16BE => Value::Integer(i16::from_be_bytes(take(2)?.try_into().ok()?) as i64),
            Int16LE => Value::Integer(i16::from_le_bytes(take(2)?.try_into().ok()?) as i64),
            UInt32BE => Value::Integer(u32::from_be_bytes(take(4)?.try_into().ok()?) as i64),
            UInt32LE => Value::Integer(u32::from_le_bytes(take(4)?.try_into().ok()?) as i64),
            Int32BE => Value::Integer(i32::from_be_bytes(take(4)?.try_into().ok()?) as i64),
            Int32LE => Value::Integer(i32::from_le_bytes(take(4)?.try_into().ok()?) as i64),
            UInt64BE => Value::Integer(u64::from_be_bytes(take(8)?.try_into().ok()?) as i64),
            UInt64LE => Value::Integer(u64::from_le_bytes(take(8)?.try_into().ok()?) as i64),
            Int64BE => Value::Integer(i64::from_be_bytes(take(8)?.try_into().ok()?)),
            Int64LE => Value::Integer(i64::from_le_bytes(take(8)?.try_into().ok()?)),
            Float32BE => Value::Real(f32::from_be_bytes(take(4)?.try_into().ok()?) as f64),
            Float32LE => Value::Real(f32::from_le_bytes(take(4)?.try_into().ok()?) as f64),
            Float64BE => Value::Real(f64::from_be_bytes(take(8)?.try_into().ok()?)),
            Float64LE => Value::Real(f64::from_le_bytes(take(8)?.try_into().ok()?)),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamDescriptor {
    pub format: Option<StreamFormat>,
    pub format_raw: i64,
    pub offset: i32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterContents {
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub value: Option<Value>,
    pub minimum: Option<Value>,
    pub maximum: Option<Value>,
    pub access: Option<ParameterAccess>,
    pub format: Option<String>,
    pub enumeration: Option<String>,
    pub factor: Option<i32>,
    pub is_online: Option<bool>,
    pub formula: Option<String>,
    pub step: Option<i32>,
    pub default: Option<Value>,
    pub param_type: Option<ParameterType>,
    pub stream_identifier: Option<i32>,
    pub enum_map: Option<Vec<(String, i32)>>,
    pub stream_descriptor: Option<StreamDescriptor>,
    pub schema_identifiers: Option<String>,
    pub template_reference: Option<Path>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeContents {
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub is_root: Option<bool>,
    pub is_online: Option<bool>,
    pub schema_identifiers: Option<String>,
    pub template_reference: Option<Path>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParametersLocation {
    BasePath(Path),
    Inline(i32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub base_path: Path,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatrixContents {
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub matrix_type: Option<MatrixType>,
    pub addressing_mode: Option<MatrixAddressingMode>,
    pub target_count: Option<i32>,
    pub source_count: Option<i32>,
    pub maximum_total_connects: Option<i32>,
    pub maximum_connects_per_target: Option<i32>,
    pub parameters_location: Option<ParametersLocation>,
    pub gain_parameter_number: Option<i32>,
    pub labels: Option<Vec<Label>>,
    pub schema_identifiers: Option<String>,
    pub template_reference: Option<Path>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    pub target: u32,
    pub sources: Option<Vec<u32>>,
    pub operation: Option<ConnectionOperation>,
    pub disposition: Option<ConnectionDisposition>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TupleItemDescription {
    pub param_type: ParameterType,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FunctionContents {
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub arguments: Option<Vec<TupleItemDescription>>,
    pub result: Option<Vec<TupleItemDescription>>,
    pub template_reference: Option<Path>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    pub invocation_id: Option<i32>,
    pub arguments: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvocationResult {
    pub invocation_id: i32,
    pub success: Option<bool>,
    pub result: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub number: i32,
    pub dir_field_mask: Option<i32>,
    pub invocation: Option<Invocation>,
}

impl Command {
    pub fn get_directory() -> Self {
        Command {
            number: command::GET_DIRECTORY,
            dir_field_mask: Some(field_flags::ALL),
            invocation: None,
        }
    }
    pub fn subscribe() -> Self {
        Command {
            number: command::SUBSCRIBE,
            dir_field_mask: None,
            invocation: None,
        }
    }
    pub fn unsubscribe() -> Self {
        Command {
            number: command::UNSUBSCRIBE,
            dir_field_mask: None,
            invocation: None,
        }
    }
    pub fn invoke(invocation_id: i32, arguments: Vec<Value>) -> Self {
        Command {
            number: command::INVOKE,
            dir_field_mask: None,
            invocation: Some(Invocation {
                invocation_id: Some(invocation_id),
                arguments,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamEntry {
    pub stream_identifier: i32,
    pub value: Value,
}

/// Element address: `Number` for nested elements, `Path` for qualified ones.
#[derive(Debug, Clone, PartialEq)]
pub enum Addr {
    Number(u32),
    Path(Path),
}

impl Addr {
    /// Resolve to an absolute path given the parent path.
    pub fn resolve(&self, parent: &[u32]) -> Path {
        match self {
            Addr::Number(n) => {
                let mut p = parent.to_vec();
                p.push(*n);
                p
            }
            Addr::Path(p) => p.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    Node {
        addr: Addr,
        contents: Option<NodeContents>,
        children: Option<Vec<Element>>,
    },
    Parameter {
        addr: Addr,
        contents: Option<ParameterContents>,
        children: Option<Vec<Element>>,
    },
    Matrix {
        addr: Addr,
        contents: Option<MatrixContents>,
        children: Option<Vec<Element>>,
        targets: Option<Vec<u32>>,
        sources: Option<Vec<u32>>,
        connections: Option<Vec<Connection>>,
    },
    Function {
        addr: Addr,
        contents: Option<FunctionContents>,
        children: Option<Vec<Element>>,
    },
    Command(Command),
    Template {
        addr: Addr,
        description: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Root {
    Elements(Vec<Element>),
    Streams(Vec<StreamEntry>),
    InvocationResult(InvocationResult),
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

struct Fields(Vec<Tlv>);

impl Fields {
    fn new() -> Self {
        Fields(Vec::new())
    }
    fn add(&mut self, n: u32, t: Tlv) {
        self.0.push(Tlv::ctx_wrap(n, t));
    }
    fn opt<T>(&mut self, n: u32, v: &Option<T>, f: impl FnOnce(&T) -> Tlv) {
        if let Some(v) = v {
            self.add(n, f(v));
        }
    }
}

fn seq_of_ctx0(items: impl IntoIterator<Item = Tlv>) -> Tlv {
    Tlv::sequence(items.into_iter().map(|t| Tlv::ctx_wrap(0, t)).collect())
}

#[allow(clippy::ptr_arg)]
fn str_tlv(s: &String) -> Tlv {
    // &String: used with Option<String>::opt
    Tlv::utf8(s)
}

impl ParameterContents {
    fn to_tlv(&self) -> Tlv {
        let mut f = Fields::new();
        f.opt(0, &self.identifier, str_tlv);
        f.opt(1, &self.description, str_tlv);
        f.opt(2, &self.value, Value::to_tlv);
        f.opt(3, &self.minimum, Value::to_tlv);
        f.opt(4, &self.maximum, Value::to_tlv);
        f.opt(5, &self.access, |a| Tlv::int(a.to_i64()));
        f.opt(6, &self.format, str_tlv);
        f.opt(7, &self.enumeration, str_tlv);
        f.opt(8, &self.factor, |v| Tlv::int(*v as i64));
        f.opt(9, &self.is_online, |v| Tlv::boolean(*v));
        f.opt(10, &self.formula, str_tlv);
        f.opt(11, &self.step, |v| Tlv::int(*v as i64));
        f.opt(12, &self.default, Value::to_tlv);
        f.opt(13, &self.param_type, |v| Tlv::int(v.to_i64()));
        f.opt(14, &self.stream_identifier, |v| Tlv::int(*v as i64));
        f.opt(15, &self.enum_map, |m| {
            Tlv::cons(
                Tag::app(app::STRING_INTEGER_COLLECTION),
                m.iter()
                    .map(|(s, i)| {
                        Tlv::ctx_wrap(
                            0,
                            Tlv::cons(
                                Tag::app(app::STRING_INTEGER_PAIR),
                                vec![
                                    Tlv::ctx_wrap(0, Tlv::utf8(s)),
                                    Tlv::ctx_wrap(1, Tlv::int(*i as i64)),
                                ],
                            ),
                        )
                    })
                    .collect(),
            )
        });
        f.opt(16, &self.stream_descriptor, |d| {
            Tlv::cons(
                Tag::app(app::STREAM_DESCRIPTION),
                vec![
                    Tlv::ctx_wrap(0, Tlv::int(d.format_raw)),
                    Tlv::ctx_wrap(1, Tlv::int(d.offset as i64)),
                ],
            )
        });
        f.opt(17, &self.schema_identifiers, str_tlv);
        f.opt(18, &self.template_reference, |p| Tlv::oid(p));
        Tlv::set(f.0)
    }
}

impl NodeContents {
    fn to_tlv(&self) -> Tlv {
        let mut f = Fields::new();
        f.opt(0, &self.identifier, str_tlv);
        f.opt(1, &self.description, str_tlv);
        f.opt(2, &self.is_root, |v| Tlv::boolean(*v));
        f.opt(3, &self.is_online, |v| Tlv::boolean(*v));
        f.opt(4, &self.schema_identifiers, str_tlv);
        f.opt(5, &self.template_reference, |p| Tlv::oid(p));
        Tlv::set(f.0)
    }
}

impl MatrixContents {
    fn to_tlv(&self) -> Tlv {
        let mut f = Fields::new();
        f.opt(0, &self.identifier, str_tlv);
        f.opt(1, &self.description, str_tlv);
        f.opt(2, &self.matrix_type, |v| Tlv::int(v.to_i64()));
        f.opt(3, &self.addressing_mode, |v| Tlv::int(v.to_i64()));
        f.opt(4, &self.target_count, |v| Tlv::int(*v as i64));
        f.opt(5, &self.source_count, |v| Tlv::int(*v as i64));
        f.opt(6, &self.maximum_total_connects, |v| Tlv::int(*v as i64));
        f.opt(7, &self.maximum_connects_per_target, |v| {
            Tlv::int(*v as i64)
        });
        f.opt(8, &self.parameters_location, |l| match l {
            ParametersLocation::BasePath(p) => Tlv::oid(p),
            ParametersLocation::Inline(n) => Tlv::int(*n as i64),
        });
        f.opt(9, &self.gain_parameter_number, |v| Tlv::int(*v as i64));
        f.opt(10, &self.labels, |labels| {
            seq_of_ctx0(labels.iter().map(|l| {
                Tlv::cons(
                    Tag::app(app::LABEL),
                    vec![
                        Tlv::ctx_wrap(0, Tlv::oid(&l.base_path)),
                        Tlv::ctx_wrap(1, Tlv::utf8(&l.description)),
                    ],
                )
            }))
        });
        f.opt(11, &self.schema_identifiers, str_tlv);
        f.opt(12, &self.template_reference, |p| Tlv::oid(p));
        Tlv::set(f.0)
    }
}

fn tuple_desc_tlv(items: &[TupleItemDescription]) -> Tlv {
    seq_of_ctx0(items.iter().map(|i| {
        let mut f = Fields::new();
        f.add(0, Tlv::int(i.param_type.to_i64()));
        f.opt(1, &i.name, str_tlv);
        Tlv::cons(Tag::app(app::TUPLE_ITEM_DESCRIPTION), f.0)
    }))
}

fn tuple_tlv(values: &[Value]) -> Tlv {
    seq_of_ctx0(values.iter().map(Value::to_tlv))
}

impl FunctionContents {
    fn to_tlv(&self) -> Tlv {
        let mut f = Fields::new();
        f.opt(0, &self.identifier, str_tlv);
        f.opt(1, &self.description, str_tlv);
        f.opt(2, &self.arguments, |a| tuple_desc_tlv(a));
        f.opt(3, &self.result, |a| tuple_desc_tlv(a));
        f.opt(4, &self.template_reference, |p| Tlv::oid(p));
        Tlv::set(f.0)
    }
}

impl Command {
    fn to_tlv(&self) -> Tlv {
        let mut f = Fields::new();
        f.add(0, Tlv::int(self.number as i64));
        if let Some(inv) = &self.invocation {
            let mut i = Fields::new();
            i.opt(0, &inv.invocation_id, |v| Tlv::int(*v as i64));
            i.add(1, tuple_tlv(&inv.arguments));
            f.add(2, Tlv::cons(Tag::app(app::INVOCATION), i.0));
        } else if let Some(m) = self.dir_field_mask {
            f.add(1, Tlv::int(m as i64));
        }
        Tlv::cons(Tag::app(app::COMMAND), f.0)
    }
}

fn children_tlv(children: &[Element]) -> Tlv {
    Tlv::cons(
        Tag::app(app::ELEMENT_COLLECTION),
        children
            .iter()
            .map(|c| Tlv::ctx_wrap(0, c.to_tlv()))
            .collect(),
    )
}

fn addr_fields(addr: &Addr, plain: u32, qualified: u32) -> (Tag, Fields) {
    let mut f = Fields::new();
    let tag = match addr {
        Addr::Number(n) => {
            f.add(0, Tlv::int(*n as i64));
            Tag::app(plain)
        }
        Addr::Path(p) => {
            f.add(0, Tlv::oid(p));
            Tag::app(qualified)
        }
    };
    (tag, f)
}

impl Element {
    pub fn to_tlv(&self) -> Tlv {
        match self {
            Element::Node {
                addr,
                contents,
                children,
            } => {
                let (tag, mut f) = addr_fields(addr, app::NODE, app::QUALIFIED_NODE);
                f.opt(1, contents, NodeContents::to_tlv);
                f.opt(2, children, |c| children_tlv(c));
                Tlv::cons(tag, f.0)
            }
            Element::Parameter {
                addr,
                contents,
                children,
            } => {
                let (tag, mut f) = addr_fields(addr, app::PARAMETER, app::QUALIFIED_PARAMETER);
                f.opt(1, contents, ParameterContents::to_tlv);
                f.opt(2, children, |c| children_tlv(c));
                Tlv::cons(tag, f.0)
            }
            Element::Matrix {
                addr,
                contents,
                children,
                targets,
                sources,
                connections,
            } => {
                let (tag, mut f) = addr_fields(addr, app::MATRIX, app::QUALIFIED_MATRIX);
                f.opt(1, contents, MatrixContents::to_tlv);
                f.opt(2, children, |c| children_tlv(c));
                let signal = |app_tag: u32, n: &u32| {
                    Tlv::cons(
                        Tag::app(app_tag),
                        vec![Tlv::ctx_wrap(0, Tlv::int(*n as i64))],
                    )
                };
                f.opt(3, targets, |t| {
                    seq_of_ctx0(t.iter().map(|n| signal(app::TARGET, n)))
                });
                f.opt(4, sources, |s| {
                    seq_of_ctx0(s.iter().map(|n| signal(app::SOURCE, n)))
                });
                f.opt(5, connections, |c| {
                    seq_of_ctx0(c.iter().map(|c| {
                        let mut cf = Fields::new();
                        cf.add(0, Tlv::int(c.target as i64));
                        cf.opt(1, &c.sources, |s| Tlv::oid(s));
                        cf.opt(2, &c.operation, |o| Tlv::int(o.to_i64()));
                        cf.opt(3, &c.disposition, |d| Tlv::int(d.to_i64()));
                        Tlv::cons(Tag::app(app::CONNECTION), cf.0)
                    }))
                });
                Tlv::cons(tag, f.0)
            }
            Element::Function {
                addr,
                contents,
                children,
            } => {
                let (tag, mut f) = addr_fields(addr, app::FUNCTION, app::QUALIFIED_FUNCTION);
                f.opt(1, contents, FunctionContents::to_tlv);
                f.opt(2, children, |c| children_tlv(c));
                Tlv::cons(tag, f.0)
            }
            Element::Command(c) => c.to_tlv(),
            Element::Template { addr, description } => {
                let (tag, mut f) = addr_fields(addr, app::TEMPLATE, app::QUALIFIED_TEMPLATE);
                f.opt(3, description, str_tlv);
                Tlv::cons(tag, f.0)
            }
        }
    }
}

impl Root {
    pub fn to_tlv(&self) -> Tlv {
        let inner = match self {
            Root::Elements(els) => Tlv::cons(
                Tag::app(app::ROOT_ELEMENT_COLLECTION),
                els.iter().map(|e| Tlv::ctx_wrap(0, e.to_tlv())).collect(),
            ),
            Root::Streams(entries) => Tlv::cons(
                Tag::app(app::STREAM_COLLECTION),
                entries
                    .iter()
                    .map(|e| {
                        Tlv::ctx_wrap(
                            0,
                            Tlv::cons(
                                Tag::app(app::STREAM_ENTRY),
                                vec![
                                    Tlv::ctx_wrap(0, Tlv::int(e.stream_identifier as i64)),
                                    Tlv::ctx_wrap(1, e.value.to_tlv()),
                                ],
                            ),
                        )
                    })
                    .collect(),
            ),
            Root::InvocationResult(r) => {
                let mut f = Fields::new();
                f.add(0, Tlv::int(r.invocation_id as i64));
                f.opt(1, &r.success, |v| Tlv::boolean(*v));
                f.add(2, tuple_tlv(&r.result));
                Tlv::cons(Tag::app(app::INVOCATION_RESULT), f.0)
            }
        };
        Tlv::cons(Tag::app(app::ROOT), vec![inner])
    }

    pub fn encode(&self) -> Vec<u8> {
        self.to_tlv().encode()
    }
}

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

fn opt_string(t: &Tlv, n: u32) -> Option<String> {
    t.ctx(n).and_then(|v| v.as_string().ok())
}
fn opt_i32(t: &Tlv, n: u32) -> Option<i32> {
    t.ctx(n).and_then(|v| v.as_i32().ok())
}
fn opt_i64(t: &Tlv, n: u32) -> Option<i64> {
    t.ctx(n).and_then(|v| v.as_int().ok())
}
fn opt_bool(t: &Tlv, n: u32) -> Option<bool> {
    t.ctx(n).and_then(|v| v.as_bool().ok())
}
fn opt_oid(t: &Tlv, n: u32) -> Option<Path> {
    t.ctx(n).and_then(|v| v.as_oid().ok())
}
fn opt_value(t: &Tlv, n: u32) -> Option<Value> {
    t.ctx(n).and_then(|v| Value::from_tlv(v).ok())
}

/// Iterate the inner TLVs of a `SEQUENCE OF [0] X` (or an application-tagged collection).
fn seq_items(t: &Tlv) -> impl Iterator<Item = &Tlv> {
    t.children()
        .iter()
        .filter(|c| c.tag == Tag::ctx(0))
        .filter_map(|c| c.children().first())
}

/// The contents SET: `[1] SET { ... }`. Tolerates a missing SET wrapper.
fn contents_set(t: &Tlv) -> Option<&Tlv> {
    t.ctx(1)
}

fn decode_parameter_contents(s: &Tlv) -> ParameterContents {
    ParameterContents {
        identifier: opt_string(s, 0),
        description: opt_string(s, 1),
        value: opt_value(s, 2),
        minimum: opt_value(s, 3),
        maximum: opt_value(s, 4),
        access: opt_i64(s, 5).and_then(ParameterAccess::from_i64),
        format: opt_string(s, 6),
        enumeration: opt_string(s, 7),
        factor: opt_i32(s, 8),
        is_online: opt_bool(s, 9),
        formula: opt_string(s, 10),
        step: opt_i32(s, 11),
        default: opt_value(s, 12),
        param_type: opt_i64(s, 13).and_then(ParameterType::from_i64),
        stream_identifier: opt_i32(s, 14),
        enum_map: s.ctx(15).map(|c| {
            seq_items(c)
                .filter_map(|p| Some((opt_string(p, 0)?, opt_i32(p, 1)?)))
                .collect()
        }),
        stream_descriptor: s.ctx(16).and_then(|d| {
            let raw = opt_i64(d, 0)?;
            Some(StreamDescriptor {
                format: StreamFormat::from_i64(raw),
                format_raw: raw,
                offset: opt_i32(d, 1)?,
            })
        }),
        schema_identifiers: opt_string(s, 17),
        template_reference: opt_oid(s, 18),
    }
}

fn decode_node_contents(s: &Tlv) -> NodeContents {
    NodeContents {
        identifier: opt_string(s, 0),
        description: opt_string(s, 1),
        is_root: opt_bool(s, 2),
        is_online: opt_bool(s, 3),
        schema_identifiers: opt_string(s, 4),
        template_reference: opt_oid(s, 5),
    }
}

fn decode_matrix_contents(s: &Tlv) -> MatrixContents {
    MatrixContents {
        identifier: opt_string(s, 0),
        description: opt_string(s, 1),
        matrix_type: opt_i64(s, 2).and_then(MatrixType::from_i64),
        addressing_mode: opt_i64(s, 3).and_then(MatrixAddressingMode::from_i64),
        target_count: opt_i32(s, 4),
        source_count: opt_i32(s, 5),
        maximum_total_connects: opt_i32(s, 6),
        maximum_connects_per_target: opt_i32(s, 7),
        parameters_location: s.ctx(8).and_then(|l| match l.tag.number {
            universal::RELATIVE_OID => l.as_oid().ok().map(ParametersLocation::BasePath),
            universal::INTEGER => l.as_i32().ok().map(ParametersLocation::Inline),
            _ => None,
        }),
        gain_parameter_number: opt_i32(s, 9),
        labels: s.ctx(10).map(|c| {
            seq_items(c)
                .filter_map(|l| {
                    Some(Label {
                        base_path: opt_oid(l, 0)?,
                        description: opt_string(l, 1).unwrap_or_default(),
                    })
                })
                .collect()
        }),
        schema_identifiers: opt_string(s, 11),
        template_reference: opt_oid(s, 12),
    }
}

fn decode_tuple_desc(t: &Tlv) -> Vec<TupleItemDescription> {
    seq_items(t)
        .filter_map(|i| {
            Some(TupleItemDescription {
                param_type: ParameterType::from_i64(opt_i64(i, 0)?).unwrap_or(ParameterType::Null),
                name: opt_string(i, 1),
            })
        })
        .collect()
}

fn decode_tuple(t: &Tlv) -> Vec<Value> {
    seq_items(t)
        .filter_map(|v| Value::from_tlv(v).ok())
        .collect()
}

fn decode_function_contents(s: &Tlv) -> FunctionContents {
    FunctionContents {
        identifier: opt_string(s, 0),
        description: opt_string(s, 1),
        arguments: s.ctx(2).map(decode_tuple_desc),
        result: s.ctx(3).map(decode_tuple_desc),
        template_reference: opt_oid(s, 4),
    }
}

fn decode_children(t: &Tlv) -> Option<Vec<Element>> {
    t.ctx(2).map(|c| {
        seq_items(c)
            .filter_map(|e| Element::from_tlv(e).ok())
            .collect()
    })
}

fn decode_addr(t: &Tlv, qualified: bool) -> Result<Addr> {
    let a = t.ctx(0).ok_or(BerError::Missing("number/path"))?;
    if qualified {
        Ok(Addr::Path(a.as_oid()?))
    } else {
        Ok(Addr::Number(a.as_u32()?))
    }
}

fn decode_command(t: &Tlv) -> Result<Command> {
    Ok(Command {
        number: t
            .ctx(0)
            .ok_or(BerError::Missing("command number"))?
            .as_i32()?,
        dir_field_mask: opt_i32(t, 1),
        invocation: t.ctx(2).map(|i| Invocation {
            invocation_id: opt_i32(i, 0),
            arguments: i.ctx(1).map(decode_tuple).unwrap_or_default(),
        }),
    })
}

fn decode_signals(t: &Tlv) -> Vec<u32> {
    seq_items(t)
        .filter_map(|s| s.ctx(0).and_then(|n| n.as_u32().ok()))
        .collect()
}

fn decode_connections(t: &Tlv) -> Vec<Connection> {
    seq_items(t)
        .filter_map(|c| {
            Some(Connection {
                target: c.ctx(0)?.as_u32().ok()?,
                sources: c.ctx(1).map(|s| s.as_oid().unwrap_or_default()),
                operation: opt_i64(c, 2).and_then(ConnectionOperation::from_i64),
                disposition: opt_i64(c, 3).and_then(ConnectionDisposition::from_i64),
            })
        })
        .collect()
}

impl Element {
    pub fn from_tlv(t: &Tlv) -> Result<Element> {
        if t.tag.class != super::ber::Class::Application {
            return Err(BerError::UnexpectedTag(t.tag));
        }
        let n = t.tag.number;
        Ok(match n {
            app::NODE | app::QUALIFIED_NODE => Element::Node {
                addr: decode_addr(t, n == app::QUALIFIED_NODE)?,
                contents: contents_set(t).map(decode_node_contents),
                children: decode_children(t),
            },
            app::PARAMETER | app::QUALIFIED_PARAMETER => Element::Parameter {
                addr: decode_addr(t, n == app::QUALIFIED_PARAMETER)?,
                contents: contents_set(t).map(decode_parameter_contents),
                children: decode_children(t),
            },
            app::MATRIX | app::QUALIFIED_MATRIX => Element::Matrix {
                addr: decode_addr(t, n == app::QUALIFIED_MATRIX)?,
                contents: contents_set(t).map(decode_matrix_contents),
                children: decode_children(t),
                targets: t.ctx(3).map(decode_signals),
                sources: t.ctx(4).map(decode_signals),
                connections: t.ctx(5).map(decode_connections),
            },
            app::FUNCTION | app::QUALIFIED_FUNCTION => Element::Function {
                addr: decode_addr(t, n == app::QUALIFIED_FUNCTION)?,
                contents: contents_set(t).map(decode_function_contents),
                children: decode_children(t),
            },
            app::COMMAND => Element::Command(decode_command(t)?),
            app::TEMPLATE | app::QUALIFIED_TEMPLATE => Element::Template {
                addr: decode_addr(t, n == app::QUALIFIED_TEMPLATE)?,
                description: opt_string(t, 3),
            },
            _ => return Err(BerError::UnexpectedTag(t.tag)),
        })
    }
}

impl Root {
    pub fn from_tlv(t: &Tlv) -> Result<Root> {
        // Root ::= [APPLICATION 0] CHOICE {...}; tolerate a missing outer wrapper.
        let inner = if t.tag == Tag::app(app::ROOT) {
            t.inner()?
        } else {
            t
        };
        match inner.tag {
            tag if tag == Tag::app(app::ROOT_ELEMENT_COLLECTION) => Ok(Root::Elements(
                seq_items(inner)
                    .filter_map(|e| Element::from_tlv(e).ok())
                    .collect(),
            )),
            tag if tag == Tag::app(app::STREAM_COLLECTION) => Ok(Root::Streams(
                seq_items(inner)
                    .filter_map(|e| {
                        Some(StreamEntry {
                            stream_identifier: opt_i32(e, 0)?,
                            value: opt_value(e, 1)?,
                        })
                    })
                    .collect(),
            )),
            tag if tag == Tag::app(app::INVOCATION_RESULT) => {
                Ok(Root::InvocationResult(InvocationResult {
                    invocation_id: opt_i32(inner, 0).unwrap_or(0),
                    success: opt_bool(inner, 1),
                    result: inner.ctx(2).map(decode_tuple).unwrap_or_default(),
                }))
            }
            other => Err(BerError::UnexpectedTag(other)),
        }
    }

    /// Decode all Root TLVs contained in an EmBER payload.
    pub fn decode_all(data: &[u8]) -> Result<Vec<Root>> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            if data[pos] == 0 {
                // padding / EOC
                pos += 1;
                continue;
            }
            let (tlv, used) = super::ber::decode(&data[pos..])?;
            pos += used;
            out.push(Root::from_tlv(&tlv)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_directory_root_bytes() {
        // Well known getDirectory request for the root as sent by most consumers.
        let root = Root::Elements(vec![Element::Command(Command::get_directory())]);
        let enc = root.encode();
        assert_eq!(
            enc,
            vec![
                0x60, 0x10, 0x6B, 0x0E, 0xA0, 0x0C, 0x62, 0x0A, 0xA0, 0x03, 0x02, 0x01, 0x20, 0xA1,
                0x03, 0x02, 0x01, 0xFF
            ]
        );
        let dec = Root::decode_all(&enc).unwrap();
        assert_eq!(dec, vec![root]);
    }

    #[test]
    fn complex_roundtrip() {
        let root = Root::Elements(vec![
            Element::Node {
                addr: Addr::Number(1),
                contents: Some(NodeContents {
                    identifier: Some("router".into()),
                    description: Some("Router".into()),
                    is_root: None,
                    is_online: Some(true),
                    ..Default::default()
                }),
                children: Some(vec![
                    Element::Parameter {
                        addr: Addr::Number(1),
                        contents: Some(ParameterContents {
                            identifier: Some("gain".into()),
                            value: Some(Value::Real(-3.5)),
                            minimum: Some(Value::Real(-128.0)),
                            maximum: Some(Value::Real(15.0)),
                            access: Some(ParameterAccess::ReadWrite),
                            param_type: Some(ParameterType::Real),
                            enum_map: Some(vec![("a".into(), 1), ("b".into(), 2)]),
                            stream_descriptor: Some(StreamDescriptor {
                                format: Some(StreamFormat::Float32LE),
                                format_raw: 21,
                                offset: 4,
                            }),
                            ..Default::default()
                        }),
                        children: None,
                    },
                    Element::Command(Command::invoke(
                        5,
                        vec![Value::Integer(1), Value::String("x".into())],
                    )),
                ]),
            },
            Element::Matrix {
                addr: Addr::Path(vec![1, 2]),
                contents: Some(MatrixContents {
                    identifier: Some("matrix".into()),
                    matrix_type: Some(MatrixType::NToN),
                    addressing_mode: Some(MatrixAddressingMode::NonLinear),
                    target_count: Some(4),
                    source_count: Some(4),
                    parameters_location: Some(ParametersLocation::Inline(10)),
                    gain_parameter_number: Some(1),
                    labels: Some(vec![Label {
                        base_path: vec![1, 2, 20],
                        description: "Primary".into(),
                    }]),
                    ..Default::default()
                }),
                children: None,
                targets: Some(vec![0, 1, 2, 3]),
                sources: Some(vec![0, 5]),
                connections: Some(vec![Connection {
                    target: 1,
                    sources: Some(vec![0, 5]),
                    operation: Some(ConnectionOperation::Connect),
                    disposition: Some(ConnectionDisposition::Tally),
                }]),
            },
            Element::Function {
                addr: Addr::Path(vec![1, 3]),
                contents: Some(FunctionContents {
                    identifier: Some("add".into()),
                    arguments: Some(vec![TupleItemDescription {
                        param_type: ParameterType::Integer,
                        name: Some("a".into()),
                    }]),
                    result: Some(vec![TupleItemDescription {
                        param_type: ParameterType::Integer,
                        name: None,
                    }]),
                    ..Default::default()
                }),
                children: None,
            },
        ]);
        let enc = root.encode();
        assert_eq!(Root::decode_all(&enc).unwrap(), vec![root]);

        let streams = Root::Streams(vec![StreamEntry {
            stream_identifier: 3,
            value: Value::Octets(vec![1, 2, 3]),
        }]);
        assert_eq!(Root::decode_all(&streams.encode()).unwrap(), vec![streams]);

        let ir = Root::InvocationResult(InvocationResult {
            invocation_id: 7,
            success: Some(true),
            result: vec![Value::Integer(3)],
        });
        assert_eq!(Root::decode_all(&ir.encode()).unwrap(), vec![ir]);
    }
}
