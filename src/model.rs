//! The consumer-side tree model: merges Glow updates into a path-indexed store.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::time::Instant;

use crate::ember::glow::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// Referenced (e.g. as a parent of a qualified element) but not yet received.
    Unknown,
    Node,
    Parameter,
    Matrix,
    Function,
    Template,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TargetConnection {
    pub sources: BTreeSet<u32>,
    pub disposition: Option<ConnectionDisposition>,
}

#[derive(Debug, Clone, Default)]
pub struct MatrixState {
    pub contents: MatrixContents,
    pub targets: Option<Vec<u32>>,
    pub sources: Option<Vec<u32>>,
    pub connections: BTreeMap<u32, TargetConnection>,
}

impl MatrixState {
    pub fn matrix_type(&self) -> MatrixType {
        self.contents.matrix_type.unwrap_or(MatrixType::OneToN)
    }

    /// Target numbers in display order.
    pub fn target_list(&self) -> Vec<u32> {
        match (&self.targets, self.contents.addressing_mode) {
            (Some(t), _) if !t.is_empty() => t.clone(),
            _ => (0..self.contents.target_count.unwrap_or(0).max(0) as u32).collect(),
        }
    }

    /// Source numbers in display order.
    pub fn source_list(&self) -> Vec<u32> {
        match (&self.sources, self.contents.addressing_mode) {
            (Some(s), _) if !s.is_empty() => s.clone(),
            _ => (0..self.contents.source_count.unwrap_or(0).max(0) as u32).collect(),
        }
    }

    pub fn is_connected(&self, target: u32, source: u32) -> bool {
        self.connections
            .get(&target)
            .is_some_and(|c| c.sources.contains(&source))
    }

    /// Base path of the matrix parameters (spec "Matrix Extensions"), if any.
    /// Below it: `1.<target>` target parameters, `2.<source>` source parameters,
    /// `3.<target>.<source>` connection (crosspoint) parameters.
    pub fn parameters_base(&self, matrix_path: &[u32]) -> Option<Path> {
        match self.contents.parameters_location.as_ref()? {
            ParametersLocation::BasePath(p) => Some(p.clone()),
            ParametersLocation::Inline(n) => {
                let mut p = matrix_path.to_vec();
                p.push(*n as u32);
                Some(p)
            }
        }
    }

    pub fn target_params_path(&self, matrix_path: &[u32], target: u32) -> Option<Path> {
        self.parameters_base(matrix_path).map(|mut p| {
            p.extend([1, target]);
            p
        })
    }
    pub fn source_params_path(&self, matrix_path: &[u32], source: u32) -> Option<Path> {
        self.parameters_base(matrix_path).map(|mut p| {
            p.extend([2, source]);
            p
        })
    }
    pub fn connection_params_path(
        &self,
        matrix_path: &[u32],
        target: u32,
        source: u32,
    ) -> Option<Path> {
        self.parameters_base(matrix_path).map(|mut p| {
            p.extend([3, target, source]);
            p
        })
    }
}

#[derive(Debug, Clone)]
pub struct TreeElement {
    pub path: Path,
    pub kind: ElementKind,
    pub node: NodeContents,
    pub param: ParameterContents,
    pub matrix: MatrixState,
    pub function: FunctionContents,
    pub template_description: Option<String>,
    pub children: BTreeSet<u32>,
    /// A getDirectory request has been sent for this element.
    pub dir_requested: bool,
    /// A response to the getDirectory request arrived.
    pub dir_received: bool,
    pub subscribed: bool,
    pub last_update: Option<Instant>,
}

impl TreeElement {
    fn new(path: Path) -> Self {
        TreeElement {
            path,
            kind: ElementKind::Unknown,
            node: NodeContents::default(),
            param: ParameterContents::default(),
            matrix: MatrixState::default(),
            function: FunctionContents::default(),
            template_description: None,
            children: BTreeSet::new(),
            dir_requested: false,
            dir_received: false,
            subscribed: false,
            last_update: None,
        }
    }

    pub fn number(&self) -> u32 {
        self.path.last().copied().unwrap_or(0)
    }

    pub fn identifier(&self) -> Option<&str> {
        match self.kind {
            ElementKind::Node => self.node.identifier.as_deref(),
            ElementKind::Parameter => self.param.identifier.as_deref(),
            ElementKind::Matrix => self.matrix.contents.identifier.as_deref(),
            ElementKind::Function => self.function.identifier.as_deref(),
            _ => None,
        }
    }

    pub fn description(&self) -> Option<&str> {
        match self.kind {
            ElementKind::Node => self.node.description.as_deref(),
            ElementKind::Parameter => self.param.description.as_deref(),
            ElementKind::Matrix => self.matrix.contents.description.as_deref(),
            ElementKind::Function => self.function.description.as_deref(),
            ElementKind::Template => self.template_description.as_deref(),
            _ => None,
        }
    }

    /// Identifier or, failing that, the element number.
    pub fn display_name(&self) -> String {
        match self.identifier() {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => self.number().to_string(),
        }
    }

    pub fn is_container(&self) -> bool {
        matches!(
            self.kind,
            ElementKind::Node | ElementKind::Matrix | ElementKind::Unknown
        ) || !self.children.is_empty()
    }
}

pub fn path_to_string(path: &[u32]) -> String {
    if path.is_empty() {
        return "(root)".into();
    }
    path.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

pub fn parse_path(s: &str) -> Option<Path> {
    let s = s.trim();
    if s.is_empty() {
        return Some(vec![]);
    }
    s.split(['.', '/']).map(|p| p.trim().parse().ok()).collect()
}

#[derive(Debug, Clone)]
pub struct PendingInvocation {
    pub path: Path,
    pub arguments: Vec<Value>,
    pub sent: Instant,
    pub result: Option<InvocationResult>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnState {
    Disconnected,
    Connecting(String),
    Connected(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub time: Instant,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Tx,
    Rx,
    Error,
}

#[derive(Default)]
pub struct Tree {
    pub elements: HashMap<Path, TreeElement>,
    pub root_children: BTreeSet<u32>,
    pub root_requested: bool,
    pub root_received: bool,
    pub invocations: BTreeMap<i32, PendingInvocation>,
    pub next_invocation_id: i32,
}

impl Tree {
    pub fn clear(&mut self) {
        *self = Tree {
            next_invocation_id: self.next_invocation_id,
            ..Default::default()
        };
    }

    pub fn get(&self, path: &[u32]) -> Option<&TreeElement> {
        self.elements.get(path)
    }

    pub fn get_mut(&mut self, path: &[u32]) -> Option<&mut TreeElement> {
        self.elements.get_mut(path)
    }

    pub fn children_of(&self, path: &[u32]) -> Vec<Path> {
        let set = if path.is_empty() {
            &self.root_children
        } else {
            match self.elements.get(path) {
                Some(e) => &e.children,
                None => return vec![],
            }
        };
        set.iter()
            .map(|n| {
                let mut p = path.to_vec();
                p.push(*n);
                p
            })
            .collect()
    }

    pub fn kind_of(&self, path: &[u32]) -> ElementKind {
        self.elements
            .get(path)
            .map(|e| e.kind)
            .unwrap_or(ElementKind::Unknown)
    }

    /// Human readable identifier path, e.g. `router/matrix/gain`.
    pub fn identifier_path(&self, path: &[u32]) -> String {
        (1..=path.len())
            .map(|i| match self.elements.get(&path[..i]) {
                Some(e) => e.display_name(),
                None => path[i - 1].to_string(),
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Mark a getDirectory as requested. Returns true if it was not requested before.
    pub fn mark_dir_requested(&mut self, path: &[u32]) -> bool {
        if path.is_empty() {
            return !std::mem::replace(&mut self.root_requested, true);
        }
        let e = self.ensure(path);
        !std::mem::replace(&mut e.dir_requested, true)
    }

    pub fn dir_state(&self, path: &[u32]) -> (bool, bool) {
        if path.is_empty() {
            return (self.root_requested, self.root_received);
        }
        self.elements
            .get(path)
            .map(|e| (e.dir_requested, e.dir_received))
            .unwrap_or((false, false))
    }

    fn ensure(&mut self, path: &[u32]) -> &mut TreeElement {
        if !self.elements.contains_key(path) {
            // register in parent
            if let Some((&last, parent)) = path.split_last() {
                if parent.is_empty() {
                    self.root_children.insert(last);
                } else {
                    self.ensure(parent).children.insert(last);
                }
            }
            self.elements
                .insert(path.to_vec(), TreeElement::new(path.to_vec()));
        }
        self.elements.get_mut(path).unwrap()
    }

    pub fn apply_root(&mut self, root: &Root) {
        match root {
            Root::Elements(els) => {
                // Any element answer at root level satisfies the root getDirectory.
                if self.root_requested
                    && els
                        .iter()
                        .any(|e| matches!(elem_addr(e), Some(Addr::Number(_))))
                {
                    self.root_received = true;
                }
                for e in els {
                    self.apply_element(&[], e);
                }
            }
            Root::Streams(entries) => self.apply_streams(entries),
            Root::InvocationResult(r) => {
                if let Some(inv) = self.invocations.get_mut(&r.invocation_id) {
                    inv.result = Some(r.clone());
                }
            }
        }
    }

    fn apply_children(&mut self, path: &[u32], children: &Option<Vec<Element>>) {
        if let Some(children) = children {
            for c in children {
                self.apply_element(path, c);
            }
        }
    }

    pub fn apply_element(&mut self, parent: &[u32], el: &Element) {
        let Some(addr) = elem_addr(el) else { return };
        let path = addr.resolve(parent);
        if path.is_empty() {
            return;
        }
        let now = Instant::now();
        let e = self.ensure(&path);
        e.last_update = Some(now);
        if e.dir_requested {
            e.dir_received = true;
        }
        match el {
            Element::Node {
                contents, children, ..
            } => {
                e.kind = ElementKind::Node;
                if let Some(c) = contents {
                    merge_node(&mut e.node, c);
                }
                self.apply_children(&path, children);
            }
            Element::Parameter {
                contents, children, ..
            } => {
                e.kind = ElementKind::Parameter;
                if let Some(c) = contents {
                    merge_param(&mut e.param, c);
                }
                self.apply_children(&path, children);
            }
            Element::Matrix {
                contents,
                children,
                targets,
                sources,
                connections,
                ..
            } => {
                e.kind = ElementKind::Matrix;
                let m = &mut e.matrix;
                if let Some(c) = contents {
                    merge_matrix(&mut m.contents, c);
                }
                if let Some(t) = targets {
                    m.targets = Some(t.clone());
                }
                if let Some(s) = sources {
                    m.sources = Some(s.clone());
                }
                if let Some(conns) = connections {
                    for c in conns {
                        apply_connection(m, c);
                    }
                }
                self.apply_children(&path, children);
            }
            Element::Function {
                contents, children, ..
            } => {
                e.kind = ElementKind::Function;
                if let Some(c) = contents {
                    merge_function(&mut e.function, c);
                }
                self.apply_children(&path, children);
            }
            Element::Template { description, .. } => {
                e.kind = ElementKind::Template;
                if description.is_some() {
                    e.template_description = description.clone();
                }
            }
            Element::Command(_) => {}
        }
    }

    fn apply_streams(&mut self, entries: &[StreamEntry]) {
        // Group parameters by stream identifier.
        let mut by_stream: HashMap<i32, Vec<Path>> = HashMap::new();
        for (p, e) in &self.elements {
            if e.kind == ElementKind::Parameter
                && let Some(id) = e.param.stream_identifier
            {
                by_stream.entry(id).or_default().push(p.clone());
            }
        }
        for entry in entries {
            let Some(paths) = by_stream.get(&entry.stream_identifier) else {
                continue;
            };
            for p in paths {
                let e = self.elements.get_mut(p).unwrap();
                let value = match (&e.param.stream_descriptor, &entry.value) {
                    (Some(d), Value::Octets(data)) => match d.format {
                        Some(f) => f.decode(data, d.offset.max(0) as usize),
                        None => None,
                    },
                    _ => Some(entry.value.clone()),
                };
                if let Some(v) = value {
                    e.param.value = Some(v);
                    e.last_update = Some(Instant::now());
                }
            }
        }
    }

    pub fn new_invocation(&mut self, path: Path, arguments: Vec<Value>) -> i32 {
        self.next_invocation_id = self.next_invocation_id.wrapping_add(1).max(1);
        let id = self.next_invocation_id;
        self.invocations.insert(
            id,
            PendingInvocation {
                path,
                arguments,
                sent: Instant::now(),
                result: None,
            },
        );
        id
    }

    /// Value of a string parameter, used for matrix labels.
    pub fn string_value(&self, path: &[u32]) -> Option<String> {
        match &self.elements.get(path)?.param.value {
            Some(Value::String(s)) => Some(s.clone()),
            Some(v) => Some(v.to_string()),
            None => None,
        }
    }
}

fn elem_addr(e: &Element) -> Option<&Addr> {
    match e {
        Element::Node { addr, .. }
        | Element::Parameter { addr, .. }
        | Element::Matrix { addr, .. }
        | Element::Function { addr, .. }
        | Element::Template { addr, .. } => Some(addr),
        Element::Command(_) => None,
    }
}

pub fn apply_connection(m: &mut MatrixState, c: &Connection) {
    let entry = m.connections.entry(c.target).or_default();
    let sources: Vec<u32> = c.sources.clone().unwrap_or_default();
    match c.operation.unwrap_or(ConnectionOperation::Absolute) {
        ConnectionOperation::Absolute => entry.sources = sources.into_iter().collect(),
        ConnectionOperation::Connect => entry.sources.extend(sources),
        ConnectionOperation::Disconnect => {
            for s in sources {
                entry.sources.remove(&s);
            }
        }
    }
    entry.disposition = c.disposition;
}

macro_rules! merge {
    ($dst:ident, $src:ident; $($f:ident),*) => {
        $( if $src.$f.is_some() { $dst.$f = $src.$f.clone(); } )*
    };
}

fn merge_node(d: &mut NodeContents, s: &NodeContents) {
    merge!(d, s; identifier, description, is_root, is_online, schema_identifiers, template_reference);
}

fn merge_param(d: &mut ParameterContents, s: &ParameterContents) {
    merge!(d, s; identifier, description, value, minimum, maximum, access, format, enumeration, factor,
        is_online, formula, step, default, param_type, stream_identifier, enum_map, stream_descriptor,
        schema_identifiers, template_reference);
}

fn merge_matrix(d: &mut MatrixContents, s: &MatrixContents) {
    merge!(d, s; identifier, description, matrix_type, addressing_mode, target_count, source_count,
        maximum_total_connects, maximum_connects_per_target, parameters_location, gain_parameter_number,
        labels, schema_identifiers, template_reference);
}

fn merge_function(d: &mut FunctionContents, s: &FunctionContents) {
    merge!(d, s; identifier, description, arguments, result, template_reference);
}

// ---------------------------------------------------------------------------
// Parameter helpers
// ---------------------------------------------------------------------------

impl ParameterContents {
    /// Declared type, or a type inferred from the value / enumeration.
    pub fn effective_type(&self) -> ParameterType {
        if let Some(t) = self.param_type {
            return t;
        }
        if self.enumeration.is_some() || self.enum_map.is_some() {
            return ParameterType::Enum;
        }
        match &self.value {
            Some(Value::Integer(_)) => ParameterType::Integer,
            Some(Value::Real(_)) => ParameterType::Real,
            Some(Value::String(_)) => ParameterType::String,
            Some(Value::Boolean(_)) => ParameterType::Boolean,
            Some(Value::Octets(_)) => ParameterType::Octets,
            Some(Value::Null) | None => ParameterType::Null,
        }
    }

    pub fn access(&self) -> ParameterAccess {
        self.access.unwrap_or(ParameterAccess::Read)
    }

    /// Enumeration entries as (value, label). Entries prefixed with `~` are hidden per spec.
    pub fn enum_entries(&self) -> Vec<(i64, String)> {
        if let Some(map) = &self.enum_map {
            return map.iter().map(|(s, i)| (*i as i64, s.clone())).collect();
        }
        if let Some(e) = &self.enumeration {
            return e
                .split('\n')
                .enumerate()
                .filter(|(_, s)| !s.starts_with('~'))
                .map(|(i, s)| (i as i64, s.to_string()))
                .collect();
        }
        vec![]
    }

    /// Format the current value for display, honouring factor, enumeration and format.
    pub fn display_value(&self) -> String {
        let Some(v) = &self.value else {
            return "–".into();
        };
        if self.effective_type() == ParameterType::Enum
            && let Some(i) = v.as_i64()
        {
            let entries = self.enum_entries();
            let all: Vec<&str> = self
                .enumeration
                .as_deref()
                .map(|e| e.split('\n').collect())
                .unwrap_or_default();
            if let Some((_, l)) = entries.iter().find(|(n, _)| *n == i) {
                return l.clone();
            }
            if let Some(l) = all.get(i as usize) {
                return l.trim_start_matches('~').to_string();
            }
            return i.to_string();
        }
        let factor = self.factor.filter(|f| *f != 0 && *f != 1);
        match (v, factor) {
            (Value::Integer(i), Some(f)) => {
                let x = *i as f64 / f as f64;
                apply_format(self.format.as_deref(), FmtArg::Real(x))
            }
            (Value::Integer(i), None) => apply_format(self.format.as_deref(), FmtArg::Int(*i)),
            (Value::Real(r), _) => apply_format(self.format.as_deref(), FmtArg::Real(*r)),
            (Value::String(s), _) => s.clone(),
            (other, _) => other.to_string(),
        }
    }
}

enum FmtArg {
    Int(i64),
    Real(f64),
}

/// Tiny printf-style formatter supporting `%d %i %u %f %.Nf %g %e %x %X %s %%`.
/// Ember+ format strings may contain a unit after a newline/`°` which we keep verbatim.
fn apply_format(fmt: Option<&str>, arg: FmtArg) -> String {
    let default = || match arg {
        FmtArg::Int(i) => i.to_string(),
        FmtArg::Real(r) => {
            let s = format!("{r:.6}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s.is_empty() || s == "-" {
                "0".to_string()
            } else {
                s.to_string()
            }
        }
    };
    let Some(fmt) = fmt else { return default() };
    let mut out = String::new();
    let mut chars = fmt.chars().peekable();
    let mut used = false;
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            out.push('%');
            continue;
        }
        let mut spec = String::new();
        let mut conv = None;
        while let Some(&n) = chars.peek() {
            chars.next();
            if n.is_ascii_alphabetic() && !matches!(n, 'l' | 'h') {
                conv = Some(n);
                break;
            }
            if !matches!(n, 'l' | 'h') {
                spec.push(n);
            }
        }
        if used {
            continue;
        }
        used = true;
        let precision: Option<usize> = spec.split_once('.').and_then(|(_, p)| p.parse().ok());
        let x = match arg {
            FmtArg::Int(i) => i as f64,
            FmtArg::Real(r) => r,
        };
        let s = match conv {
            Some('d' | 'i' | 'u') => format!("{}", x.round() as i64),
            Some('x') => format!("{:x}", x as i64),
            Some('X') => format!("{:X}", x as i64),
            Some('f' | 'F') => format!("{:.*}", precision.unwrap_or(6), x),
            Some('e' | 'E') => format!("{:.*e}", precision.unwrap_or(6), x),
            Some('g' | 'G') | Some('s') | None => default(),
            Some(_) => default(),
        };
        out.push_str(&s);
    }
    if !used {
        return format!("{} {}", default(), fmt.trim());
    }
    out.replace('\n', " ")
}

/// Everything shared between the network task and the UI.
pub struct Shared {
    pub tree: Tree,
    pub state: ConnState,
    pub log: VecDeque<LogEntry>,
    /// Incremented on every new connection, so the UI can reset per-connection state.
    pub session: u64,
    /// Use qualified elements (QualifiedNode etc.) in requests. Otherwise requests are nested.
    pub use_qualified: bool,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            tree: Tree::default(),
            state: ConnState::Disconnected,
            log: VecDeque::new(),
            session: 0,
            use_qualified: true,
        }
    }
}

impl Shared {
    pub fn log(&mut self, level: LogLevel, text: impl Into<String>) {
        if self.log.len() >= 5000 {
            self.log.pop_front();
        }
        self.log.push_back(LogEntry {
            time: Instant::now(),
            level,
            text: text.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_strings() {
        assert_eq!(
            apply_format(Some("%.2f dB"), FmtArg::Real(-3.14659)),
            "-3.15 dB"
        );
        assert_eq!(apply_format(Some("%d%%"), FmtArg::Int(50)), "50%");
        assert_eq!(apply_format(Some("dB"), FmtArg::Real(1.5)), "1.5 dB");
        assert_eq!(apply_format(None, FmtArg::Real(2.0)), "2");
    }

    #[test]
    fn merge_qualified_and_nested() {
        let mut t = Tree::default();
        t.apply_root(&Root::Elements(vec![Element::Parameter {
            addr: Addr::Path(vec![1, 2, 3]),
            contents: Some(ParameterContents {
                value: Some(Value::Integer(5)),
                ..Default::default()
            }),
            children: None,
        }]));
        assert_eq!(t.kind_of(&[1, 2]), ElementKind::Unknown);
        assert!(t.root_children.contains(&1));
        t.apply_root(&Root::Elements(vec![Element::Node {
            addr: Addr::Number(1),
            contents: Some(NodeContents {
                identifier: Some("a".into()),
                ..Default::default()
            }),
            children: Some(vec![Element::Node {
                addr: Addr::Number(2),
                contents: None,
                children: None,
            }]),
        }]));
        assert_eq!(t.kind_of(&[1, 2]), ElementKind::Node);
        assert_eq!(t.identifier_path(&[1, 2, 3]), "a/2/3");
        assert_eq!(
            t.get(&[1, 2, 3]).unwrap().param.value,
            Some(Value::Integer(5))
        );
    }

    #[test]
    fn connections() {
        let mut m = MatrixState::default();
        apply_connection(
            &mut m,
            &Connection {
                target: 1,
                sources: Some(vec![1, 2]),
                operation: None,
                disposition: None,
            },
        );
        apply_connection(
            &mut m,
            &Connection {
                target: 1,
                sources: Some(vec![2]),
                operation: Some(ConnectionOperation::Disconnect),
                disposition: None,
            },
        );
        apply_connection(
            &mut m,
            &Connection {
                target: 1,
                sources: Some(vec![4]),
                operation: Some(ConnectionOperation::Connect),
                disposition: None,
            },
        );
        assert_eq!(m.connections[&1].sources, BTreeSet::from([1, 4]));
    }
}
