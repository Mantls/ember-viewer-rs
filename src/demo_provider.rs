//! A small in-memory Ember+ provider used for demos and integration tests.
//!
//! Tree:
//! ```text
//! 1 device
//!   1 identity      (product, version)
//!   2 settings      (gain, mute, mode, name, level, reset, meter[stream], data)
//!   3 router        matrix oneToN 8x8 linear, inline parameters at child 10, labels at 1.4
//!     10 parameters (1 targets / 2 sources / 3 connections)
//!   4 labels        (1 targets / 2 sources)
//!   5 add           function (a, b) -> sum
//!   6 mixer         matrix nToN non-linear, parameters at base path 1.7
//!   7 mixparams     (1 targets / 2 sources / 3 connections)
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

use crate::ember::glow::*;
use crate::ember::s101::{self, S101Decoder, S101Event};

enum Kind {
    Node(NodeContents),
    Param(ParameterContents),
    Matrix {
        contents: MatrixContents,
        targets: Vec<u32>,
        sources: Vec<u32>,
        conns: BTreeMap<u32, BTreeSet<u32>>,
    },
    Function(FunctionContents),
}

struct PEl {
    number: u32,
    kind: Kind,
    children: Vec<PEl>,
}

fn node(number: u32, id: &str, children: Vec<PEl>) -> PEl {
    PEl {
        number,
        kind: Kind::Node(NodeContents {
            identifier: Some(id.into()),
            is_online: Some(true),
            ..Default::default()
        }),
        children,
    }
}

fn param(number: u32, id: &str, c: ParameterContents) -> PEl {
    PEl {
        number,
        kind: Kind::Param(ParameterContents {
            identifier: Some(id.into()),
            ..c
        }),
        children: vec![],
    }
}

fn rw() -> Option<ParameterAccess> {
    Some(ParameterAccess::ReadWrite)
}

fn string_param(number: u32, id: &str, v: &str, access: ParameterAccess) -> PEl {
    param(
        number,
        id,
        ParameterContents {
            value: Some(Value::String(v.into())),
            param_type: Some(ParameterType::String),
            access: Some(access),
            ..Default::default()
        },
    )
}

fn real_param(number: u32, id: &str, v: f64, min: f64, max: f64) -> PEl {
    param(
        number,
        id,
        ParameterContents {
            value: Some(Value::Real(v)),
            minimum: Some(Value::Real(min)),
            maximum: Some(Value::Real(max)),
            format: Some("%.1f dB".into()),
            param_type: Some(ParameterType::Real),
            access: rw(),
            ..Default::default()
        },
    )
}

fn build_tree() -> Vec<PEl> {
    let n_t = 8u32;
    let n_s = 8u32;
    let router_params = node(
        10,
        "parameters",
        vec![
            node(
                1,
                "targets",
                (0..n_t)
                    .map(|t| {
                        node(
                            t,
                            &format!("t{t}"),
                            vec![
                                param(
                                    1,
                                    "delay",
                                    ParameterContents {
                                        value: Some(Value::Integer(0)),
                                        minimum: Some(Value::Integer(0)),
                                        maximum: Some(Value::Integer(1000)),
                                        param_type: Some(ParameterType::Integer),
                                        format: Some("%d ms".into()),
                                        access: rw(),
                                        ..Default::default()
                                    },
                                ),
                                string_param(2, "comment", "", ParameterAccess::ReadWrite),
                            ],
                        )
                    })
                    .collect(),
            ),
            node(
                2,
                "sources",
                (0..n_s)
                    .map(|s| {
                        node(
                            s,
                            &format!("s{s}"),
                            vec![real_param(1, "trim", 0.0, -20.0, 20.0)],
                        )
                    })
                    .collect(),
            ),
            node(
                3,
                "connections",
                (0..n_t)
                    .map(|t| {
                        node(
                            t,
                            &format!("t{t}"),
                            (0..n_s)
                                .map(|s| {
                                    node(
                                        s,
                                        &format!("s{s}"),
                                        vec![real_param(1, "gain", 0.0, -64.0, 6.0)],
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        ],
    );
    let router = PEl {
        number: 3,
        kind: Kind::Matrix {
            contents: MatrixContents {
                identifier: Some("router".into()),
                description: Some("8x8 video router".into()),
                matrix_type: Some(MatrixType::OneToN),
                addressing_mode: Some(MatrixAddressingMode::Linear),
                target_count: Some(n_t as i32),
                source_count: Some(n_s as i32),
                parameters_location: Some(ParametersLocation::Inline(10)),
                gain_parameter_number: Some(1),
                labels: Some(vec![Label {
                    base_path: vec![1, 4],
                    description: "Primary".into(),
                }]),
                ..Default::default()
            },
            targets: vec![],
            sources: vec![],
            conns: (0..n_t).map(|t| (t, BTreeSet::from([t % n_s]))).collect(),
        },
        children: vec![router_params],
    };
    let labels = node(
        4,
        "labels",
        vec![
            node(
                1,
                "targets",
                (0..n_t)
                    .map(|t| {
                        string_param(
                            t,
                            &format!("t{t}"),
                            &format!("OUT {}", t + 1),
                            ParameterAccess::ReadWrite,
                        )
                    })
                    .collect(),
            ),
            node(
                2,
                "sources",
                (0..n_s)
                    .map(|s| {
                        string_param(
                            s,
                            &format!("s{s}"),
                            &format!("CAM {}", s + 1),
                            ParameterAccess::ReadWrite,
                        )
                    })
                    .collect(),
            ),
        ],
    );
    let add = PEl {
        number: 5,
        kind: Kind::Function(FunctionContents {
            identifier: Some("add".into()),
            description: Some("Adds two integers".into()),
            arguments: Some(vec![
                TupleItemDescription {
                    param_type: ParameterType::Integer,
                    name: Some("a".into()),
                },
                TupleItemDescription {
                    param_type: ParameterType::Integer,
                    name: Some("b".into()),
                },
            ]),
            result: Some(vec![TupleItemDescription {
                param_type: ParameterType::Integer,
                name: Some("sum".into()),
            }]),
            template_reference: None,
        }),
        children: vec![],
    };
    let mix_t = [1u32, 3, 5, 7];
    let mix_s = [2u32, 4, 6];
    let mixer = PEl {
        number: 6,
        kind: Kind::Matrix {
            contents: MatrixContents {
                identifier: Some("mixer".into()),
                description: Some("Audio summing matrix (non-linear)".into()),
                matrix_type: Some(MatrixType::NToN),
                addressing_mode: Some(MatrixAddressingMode::NonLinear),
                target_count: Some(mix_t.len() as i32),
                source_count: Some(mix_s.len() as i32),
                parameters_location: Some(ParametersLocation::BasePath(vec![1, 7])),
                gain_parameter_number: Some(1),
                ..Default::default()
            },
            targets: mix_t.to_vec(),
            sources: mix_s.to_vec(),
            conns: BTreeMap::new(),
        },
        children: vec![],
    };
    let mixparams = node(
        7,
        "mixparams",
        vec![
            node(
                1,
                "targets",
                mix_t
                    .iter()
                    .map(|t| {
                        node(
                            *t,
                            &format!("bus{t}"),
                            vec![real_param(1, "master", 0.0, -64.0, 6.0)],
                        )
                    })
                    .collect(),
            ),
            node(
                2,
                "sources",
                mix_s
                    .iter()
                    .map(|s| {
                        node(
                            *s,
                            &format!("ch{s}"),
                            vec![real_param(1, "trim", 0.0, -20.0, 20.0)],
                        )
                    })
                    .collect(),
            ),
            node(
                3,
                "connections",
                mix_t
                    .iter()
                    .map(|t| {
                        node(
                            *t,
                            &format!("bus{t}"),
                            mix_s
                                .iter()
                                .map(|s| {
                                    node(
                                        *s,
                                        &format!("ch{s}"),
                                        vec![real_param(1, "gain", -6.0, -64.0, 6.0)],
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            ),
        ],
    );

    vec![node(
        1,
        "device",
        vec![
            node(
                1,
                "identity",
                vec![
                    string_param(1, "product", "Demo Ember+ Provider", ParameterAccess::Read),
                    string_param(
                        2,
                        "version",
                        env!("CARGO_PKG_VERSION"),
                        ParameterAccess::Read,
                    ),
                ],
            ),
            node(
                2,
                "settings",
                vec![
                    real_param(1, "gain", -10.0, -64.0, 12.0),
                    param(
                        2,
                        "mute",
                        ParameterContents {
                            value: Some(Value::Boolean(false)),
                            param_type: Some(ParameterType::Boolean),
                            access: rw(),
                            ..Default::default()
                        },
                    ),
                    param(
                        3,
                        "mode",
                        ParameterContents {
                            value: Some(Value::Integer(1)),
                            param_type: Some(ParameterType::Enum),
                            enumeration: Some("Off\nOn\nAuto\n~Hidden".into()),
                            access: rw(),
                            ..Default::default()
                        },
                    ),
                    string_param(4, "name", "Channel 1", ParameterAccess::ReadWrite),
                    param(
                        5,
                        "level",
                        ParameterContents {
                            value: Some(Value::Integer(50)),
                            minimum: Some(Value::Integer(0)),
                            maximum: Some(Value::Integer(100)),
                            format: Some("%d%%".into()),
                            param_type: Some(ParameterType::Integer),
                            access: rw(),
                            ..Default::default()
                        },
                    ),
                    param(
                        6,
                        "reset",
                        ParameterContents {
                            param_type: Some(ParameterType::Trigger),
                            access: Some(ParameterAccess::Write),
                            ..Default::default()
                        },
                    ),
                    param(
                        7,
                        "meter",
                        ParameterContents {
                            value: Some(Value::Real(-60.0)),
                            minimum: Some(Value::Real(-60.0)),
                            maximum: Some(Value::Real(0.0)),
                            format: Some("%.1f dBFS".into()),
                            param_type: Some(ParameterType::Real),
                            access: Some(ParameterAccess::Read),
                            stream_identifier: Some(1),
                            ..Default::default()
                        },
                    ),
                    param(
                        8,
                        "data",
                        ParameterContents {
                            value: Some(Value::Octets(vec![0xDE, 0xAD, 0xBE, 0xEF])),
                            param_type: Some(ParameterType::Octets),
                            access: rw(),
                            ..Default::default()
                        },
                    ),
                ],
            ),
            router,
            labels,
            add,
            mixer,
            mixparams,
        ],
    )]
}

impl PEl {
    fn find_mut<'a>(list: &'a mut [PEl], path: &[u32]) -> Option<&'a mut PEl> {
        let (first, rest) = path.split_first()?;
        let el = list.iter_mut().find(|e| e.number == *first)?;
        if rest.is_empty() {
            Some(el)
        } else {
            PEl::find_mut(&mut el.children, rest)
        }
    }

    /// Element description (contents, no children) addressed by number or path.
    fn describe(&self, addr: Addr, with_children: Option<Vec<Element>>) -> Element {
        match &self.kind {
            Kind::Node(c) => Element::Node {
                addr,
                contents: Some(c.clone()),
                children: with_children,
            },
            Kind::Param(c) => Element::Parameter {
                addr,
                contents: Some(c.clone()),
                children: with_children,
            },
            Kind::Function(c) => Element::Function {
                addr,
                contents: Some(c.clone()),
                children: with_children,
            },
            Kind::Matrix {
                contents,
                targets,
                sources,
                conns,
            } => Element::Matrix {
                addr,
                contents: Some(contents.clone()),
                children: with_children,
                targets: (!targets.is_empty()).then(|| targets.clone()),
                sources: (!sources.is_empty()).then(|| sources.clone()),
                connections: Some(
                    conns
                        .iter()
                        .map(|(t, s)| Connection {
                            target: *t,
                            sources: Some(s.iter().copied().collect()),
                            operation: None,
                            disposition: Some(ConnectionDisposition::Tally),
                        })
                        .collect(),
                ),
            },
        }
    }

    fn directory(&self, path: &[u32]) -> Element {
        let children = self
            .children
            .iter()
            .map(|c| c.describe(Addr::Number(c.number), None))
            .collect();
        self.describe(Addr::Path(path.to_vec()), Some(children))
    }
}

pub struct Provider {
    tree: Mutex<Vec<PEl>>,
    tx: broadcast::Sender<Vec<u8>>,
}

impl Provider {
    pub fn new() -> Arc<Self> {
        let (tx, _) = broadcast::channel(1024);
        Arc::new(Provider {
            tree: Mutex::new(build_tree()),
            tx,
        })
    }

    /// Accept connections forever.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) {
        // Meter stream
        let p = self.clone();
        tokio::spawn(async move {
            let mut t = 0f64;
            let mut iv = tokio::time::interval(Duration::from_millis(100));
            loop {
                iv.tick().await;
                t += 0.1;
                let v = -30.0 + 25.0 * (t * 1.3).sin() * (t * 0.37).cos();
                let root = Root::Streams(vec![StreamEntry {
                    stream_identifier: 1,
                    value: Value::Real(v),
                }]);
                let _ = p.tx.send(s101::encode_ember(&root.encode()));
            }
        });
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            let p = self.clone();
            tokio::spawn(async move {
                let _ = p.handle(stream).await;
            });
        }
    }

    async fn handle(self: Arc<Self>, mut stream: TcpStream) -> std::io::Result<()> {
        let mut rx = self.tx.subscribe();
        let mut dec = S101Decoder::new();
        let mut buf = vec![0u8; 16384];
        let mut events = Vec::new();
        loop {
            tokio::select! {
                n = stream.read(&mut buf) => {
                    let n = n?;
                    if n == 0 { return Ok(()); }
                    dec.feed(&buf[..n], &mut events);
                    for ev in events.drain(..) {
                        match ev {
                            S101Event::KeepAliveRequest => stream.write_all(&s101::keepalive_response()).await?,
                            S101Event::Ember(payload) => {
                                let Ok(roots) = Root::decode_all(&payload) else { continue };
                                for root in roots {
                                    let (direct, broadcast) = self.process(&root);
                                    if !direct.is_empty() {
                                        let r = Root::Elements(direct);
                                        stream.write_all(&s101::encode_ember(&r.encode())).await?;
                                    }
                                    for b in broadcast {
                                        let _ = self.tx.send(s101::encode_ember(&b.encode()));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                msg = rx.recv() => {
                    match msg {
                        Ok(bytes) => stream.write_all(&bytes).await?,
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => return Ok(()),
                    }
                }
            }
        }
    }

    /// Returns (direct replies, broadcast messages).
    fn process(&self, root: &Root) -> (Vec<Element>, Vec<Root>) {
        let mut direct = vec![];
        let mut bcast = vec![];
        if let Root::Elements(els) = root {
            let mut tree = self.tree.lock().unwrap();
            for e in els {
                self.process_element(&mut tree, &[], e, &mut direct, &mut bcast);
            }
        }
        (direct, bcast)
    }

    fn process_element(
        &self,
        tree: &mut Vec<PEl>,
        parent: &[u32],
        e: &Element,
        direct: &mut Vec<Element>,
        bcast: &mut Vec<Root>,
    ) {
        let (addr, children) = match e {
            Element::Command(c) if parent.is_empty() && c.number == command::GET_DIRECTORY => {
                direct.extend(
                    tree.iter()
                        .map(|c| c.describe(Addr::Number(c.number), None)),
                );
                return;
            }
            Element::Node { addr, children, .. } | Element::Function { addr, children, .. } => {
                (addr, children)
            }
            Element::Parameter {
                addr,
                children,
                contents,
            } => {
                let path = addr.resolve(parent);
                if let Some(v) = contents.as_ref().and_then(|c| c.value.clone())
                    && let Some(PEl {
                        kind: Kind::Param(pc),
                        ..
                    }) = PEl::find_mut(tree, &path)
                    && pc.access.is_some_and(|a| a.can_write())
                {
                    if pc.param_type != Some(ParameterType::Trigger) {
                        pc.value = Some(v.clone());
                    }
                    bcast.push(Root::Elements(vec![Element::Parameter {
                        addr: Addr::Path(path.clone()),
                        contents: Some(ParameterContents {
                            value: Some(v),
                            ..Default::default()
                        }),
                        children: None,
                    }]));
                }
                (addr, children)
            }
            Element::Matrix {
                addr,
                children,
                connections,
                ..
            } => {
                let path = addr.resolve(parent);
                if let Some(conns) = connections
                    && let Some(PEl {
                        kind:
                            Kind::Matrix {
                                conns: state,
                                contents,
                                ..
                            },
                        ..
                    }) = PEl::find_mut(tree, &path)
                {
                    let mut out = vec![];
                    for c in conns {
                        let entry = state.entry(c.target).or_default();
                        let src = c.sources.clone().unwrap_or_default();
                        match c.operation.unwrap_or(ConnectionOperation::Absolute) {
                            ConnectionOperation::Absolute => *entry = src.into_iter().collect(),
                            ConnectionOperation::Connect => entry.extend(src),
                            ConnectionOperation::Disconnect => {
                                for s in src {
                                    entry.remove(&s);
                                }
                            }
                        }
                        if contents.matrix_type == Some(MatrixType::OneToN) && entry.len() > 1 {
                            let last = *c.sources.as_ref().and_then(|s| s.last()).unwrap_or(&0);
                            *entry = BTreeSet::from([last]);
                        }
                        out.push(Connection {
                            target: c.target,
                            sources: Some(entry.iter().copied().collect()),
                            operation: None,
                            disposition: Some(ConnectionDisposition::Modified),
                        });
                    }
                    bcast.push(Root::Elements(vec![Element::Matrix {
                        addr: Addr::Path(path.clone()),
                        contents: None,
                        children: None,
                        targets: None,
                        sources: None,
                        connections: Some(out),
                    }]));
                }
                (addr, children)
            }
            _ => return,
        };
        let path = addr.resolve(parent);
        for c in children.iter().flatten() {
            match c {
                Element::Command(cmd) if cmd.number == command::GET_DIRECTORY => {
                    if let Some(el) = PEl::find_mut(tree, &path) {
                        direct.push(el.directory(&path));
                    }
                }
                Element::Command(cmd) if cmd.number == command::INVOKE => {
                    let inv = cmd.invocation.clone().unwrap_or(Invocation {
                        invocation_id: None,
                        arguments: vec![],
                    });
                    let sum: Option<i64> = inv.arguments.iter().map(|v| v.as_i64()).sum();
                    let result = InvocationResult {
                        invocation_id: inv.invocation_id.unwrap_or(0),
                        success: Some(sum.is_some() && inv.arguments.len() == 2),
                        result: sum.map(|s| vec![Value::Integer(s)]).unwrap_or_default(),
                    };
                    bcast.push(Root::InvocationResult(result));
                }
                Element::Command(_) => {}
                other => self.process_element(tree, &path, other, direct, bcast),
            }
        }
    }
}
