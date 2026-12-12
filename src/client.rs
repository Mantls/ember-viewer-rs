//! Tokio based Ember+ consumer connection.
//!
//! A [`Client`] owns a background task that manages one TCP/S101 session at a time.
//! Incoming Glow data is merged into the shared [`Tree`](crate::model::Tree); the UI
//! sends [`Request`]s over an unbounded channel.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use crate::ember::glow::*;
use crate::ember::s101::{self, S101Decoder, S101Event};
use crate::model::{ConnState, ElementKind, LogLevel, Shared, path_to_string};

#[derive(Debug, Clone)]
pub enum Request {
    Connect {
        host: String,
        port: u16,
    },
    Disconnect,
    /// getDirectory on an element; empty path = root.
    GetDirectory(Path),
    SetValue(Path, Value),
    Subscribe(Path),
    Unsubscribe(Path),
    MatrixConnect {
        path: Path,
        target: u32,
        sources: Vec<u32>,
        operation: ConnectionOperation,
    },
    /// Several connection changes on one matrix, sent as a single Glow message.
    MatrixConnectMany {
        path: Path,
        connections: Vec<Connection>,
    },
    Invoke {
        path: Path,
        invocation_id: i32,
        arguments: Vec<Value>,
    },
}

pub type Repaint = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Client {
    tx: mpsc::UnboundedSender<Request>,
}

impl Client {
    pub fn spawn(
        rt: &tokio::runtime::Handle,
        shared: Arc<Mutex<Shared>>,
        repaint: Repaint,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        rt.spawn(manager(rx, shared, repaint));
        Client { tx }
    }

    pub fn send(&self, req: Request) {
        let _ = self.tx.send(req);
    }
}

async fn manager(
    mut rx: mpsc::UnboundedReceiver<Request>,
    shared: Arc<Mutex<Shared>>,
    repaint: Repaint,
) {
    let mut next: Option<(String, u16)> = None;
    loop {
        let (host, port) = match next.take() {
            Some(t) => t,
            None => match rx.recv().await {
                Some(Request::Connect { host, port }) => (host, port),
                Some(_) => continue, // not connected: drop requests
                None => return,
            },
        };
        let target = format!("{host}:{port}");
        {
            let mut s = shared.lock().unwrap();
            s.state = ConnState::Connecting(target.clone());
            s.session += 1;
            s.tree.clear();
            s.log(LogLevel::Info, format!("Connecting to {target}…"));
        }
        repaint();

        let outcome = match tokio::time::timeout(
            Duration::from_secs(5),
            TcpStream::connect((host.as_str(), port)),
        )
        .await
        {
            Ok(Ok(stream)) => session(stream, &target, &mut rx, &shared, &repaint).await,
            Ok(Err(e)) => SessionEnd::Error(format!("connect failed: {e}")),
            Err(_) => SessionEnd::Error("connect timed out".into()),
        };
        {
            let mut s = shared.lock().unwrap();
            match &outcome {
                SessionEnd::Error(e) => {
                    s.log(LogLevel::Error, e.clone());
                    s.state = ConnState::Error(e.clone());
                }
                SessionEnd::Closed | SessionEnd::Reconnect(..) => {
                    s.log(LogLevel::Info, format!("Disconnected from {target}"));
                    s.state = ConnState::Disconnected;
                }
                SessionEnd::Quit => return,
            }
        }
        repaint();
        if let SessionEnd::Reconnect(h, p) = outcome {
            next = Some((h, p));
        }
    }
}

enum SessionEnd {
    Closed,
    Error(String),
    Reconnect(String, u16),
    Quit,
}

async fn session(
    mut stream: TcpStream,
    target: &str,
    rx: &mut mpsc::UnboundedReceiver<Request>,
    shared: &Arc<Mutex<Shared>>,
    repaint: &Repaint,
) -> SessionEnd {
    let _ = stream.set_nodelay(true);
    {
        let mut s = shared.lock().unwrap();
        s.state = ConnState::Connected(target.to_string());
        s.log(LogLevel::Info, format!("Connected to {target}"));
        s.tree.mark_dir_requested(&[]);
    }
    repaint();

    // Initial root getDirectory.
    let first = Root::Elements(vec![Element::Command(Command::get_directory())]);
    if let Err(e) = stream.write_all(&s101::encode_ember(&first.encode())).await {
        return SessionEnd::Error(format!("write failed: {e}"));
    }
    log(shared, LogLevel::Tx, "getDirectory (root)".to_string());

    let mut decoder = S101Decoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut events = Vec::new();
    let mut keepalive = tokio::time::interval(Duration::from_secs(5));
    keepalive.tick().await;
    let mut last_rx = tokio::time::Instant::now();

    loop {
        tokio::select! {
            r = stream.read(&mut buf) => {
                let n = match r {
                    Ok(0) => return SessionEnd::Error("connection closed by provider".into()),
                    Ok(n) => n,
                    Err(e) => return SessionEnd::Error(format!("read failed: {e}")),
                };
                last_rx = tokio::time::Instant::now();
                decoder.feed(&buf[..n], &mut events);
                let mut replies = Vec::new();
                let mut changed = false;
                {
                    let mut s = shared.lock().unwrap();
                    for ev in events.drain(..) {
                        match ev {
                            S101Event::Ember(payload) => match Root::decode_all(&payload) {
                                Ok(roots) => {
                                    for root in &roots {
                                        // Streams (meters) arrive at high rates: don't flood the log.
                                        if !matches!(root, Root::Streams(_)) {
                                            let summary = summarize_root(root);
                                            s.log(LogLevel::Rx, format!("{summary} ({} bytes)", payload.len()));
                                        }
                                        s.tree.apply_root(root);
                                        for n in std::mem::take(&mut s.tree.notices) {
                                            s.log(LogLevel::Info, n);
                                        }
                                    }
                                    changed = true;
                                }
                                Err(e) => s.log(LogLevel::Error, format!("Glow decode error: {e} ({} bytes)", payload.len())),
                            },
                            S101Event::KeepAliveRequest => replies.push(s101::keepalive_response()),
                            S101Event::KeepAliveResponse => {}
                            S101Event::Error(e) => s.log(LogLevel::Error, format!("S101: {e}")),
                        }
                    }
                }
                for r in replies {
                    if let Err(e) = stream.write_all(&r).await {
                        return SessionEnd::Error(format!("write failed: {e}"));
                    }
                }
                if changed {
                    repaint();
                }
            }
            req = rx.recv() => {
                let Some(req) = req else { return SessionEnd::Quit };
                let bytes = match req {
                    Request::Disconnect => return SessionEnd::Closed,
                    Request::Connect { host, port } => return SessionEnd::Reconnect(host, port),
                    other => {
                        let mut s = shared.lock().unwrap();
                        let (root, summary) = build_request(&s, &other);
                        s.log(LogLevel::Tx, summary);
                        s101::encode_ember(&root.encode())
                    }
                };
                if let Err(e) = stream.write_all(&bytes).await {
                    return SessionEnd::Error(format!("write failed: {e}"));
                }
                repaint();
            }
            _ = keepalive.tick() => {
                if last_rx.elapsed() > Duration::from_secs(30) {
                    return SessionEnd::Error("provider not responding (keep-alive timeout)".into());
                }
                if let Err(e) = stream.write_all(&s101::keepalive_request()).await {
                    return SessionEnd::Error(format!("write failed: {e}"));
                }
            }
        }
    }
}

fn log(shared: &Arc<Mutex<Shared>>, level: LogLevel, text: String) {
    shared.lock().unwrap().log(level, text);
}

/// Build a Glow request (qualified, or nested if the user disabled qualified addressing).
fn build_request(s: &Shared, req: &Request) -> (Root, String) {
    let tree = &s.tree;
    let kind = |p: &[u32]| tree.kind_of(p);
    let name = |p: &[u32]| format!("{} [{}]", tree.identifier_path(p), path_to_string(p));

    let (path, leaf_kind, leaf, summary): (Path, ElementKind, LeafBody, String) = match req {
        Request::GetDirectory(p) if p.is_empty() => {
            return (
                Root::Elements(vec![Element::Command(Command::get_directory())]),
                "getDirectory (root)".into(),
            );
        }
        Request::GetDirectory(p) => (
            p.clone(),
            kind(p),
            LeafBody::Children(vec![Element::Command(Command::get_directory())]),
            format!("getDirectory {}", name(p)),
        ),
        Request::Subscribe(p) => (
            p.clone(),
            kind(p),
            LeafBody::Children(vec![Element::Command(Command::subscribe())]),
            format!("subscribe {}", name(p)),
        ),
        Request::Unsubscribe(p) => (
            p.clone(),
            kind(p),
            LeafBody::Children(vec![Element::Command(Command::unsubscribe())]),
            format!("unsubscribe {}", name(p)),
        ),
        Request::SetValue(p, v) => (
            p.clone(),
            ElementKind::Parameter,
            LeafBody::Value(v.clone()),
            format!("set {} = {v}", name(p)),
        ),
        Request::MatrixConnect {
            path,
            target,
            sources,
            operation,
        } => (
            path.clone(),
            ElementKind::Matrix,
            LeafBody::Connections(vec![Connection {
                target: *target,
                sources: Some(sources.clone()),
                operation: Some(*operation),
                disposition: None,
            }]),
            format!(
                "matrix {} {operation:?} target {target} ← sources {sources:?}",
                name(path)
            ),
        ),
        Request::MatrixConnectMany { path, connections } => (
            path.clone(),
            ElementKind::Matrix,
            LeafBody::Connections(connections.clone()),
            format!(
                "matrix {} bulk: {} connection change(s) [{}]",
                name(path),
                connections.len(),
                connections
                    .iter()
                    .take(6)
                    .map(|c| format!(
                        "{:?} {}←{:?}",
                        c.operation.unwrap_or(ConnectionOperation::Absolute),
                        c.target,
                        c.sources.clone().unwrap_or_default()
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
                    + if connections.len() > 6 { ", …" } else { "" }
            ),
        ),
        Request::Invoke {
            path,
            invocation_id,
            arguments,
        } => (
            path.clone(),
            ElementKind::Function,
            LeafBody::Children(vec![Element::Command(Command::invoke(
                *invocation_id,
                arguments.clone(),
            ))]),
            format!("invoke {} #{invocation_id} {arguments:?}", name(path)),
        ),
        Request::Connect { .. } | Request::Disconnect => unreachable!(),
    };

    let leaf_kind = if leaf_kind == ElementKind::Unknown {
        ElementKind::Node
    } else {
        leaf_kind
    };
    let root = if s.use_qualified {
        Root::Elements(vec![make_element(
            Addr::Path(path.clone()),
            leaf_kind,
            leaf,
        )])
    } else {
        // Nested: wrap the leaf in its ancestors, using the known kind of each ancestor.
        let mut el = make_element(Addr::Number(*path.last().unwrap()), leaf_kind, leaf);
        for i in (1..path.len()).rev() {
            let anc = &path[..i];
            let k = match kind(anc) {
                ElementKind::Unknown => ElementKind::Node,
                k => k,
            };
            el = make_element(Addr::Number(anc[i - 1]), k, LeafBody::Children(vec![el]));
        }
        Root::Elements(vec![el])
    };
    (root, summary)
}

enum LeafBody {
    Children(Vec<Element>),
    Value(Value),
    Connections(Vec<Connection>),
}

fn make_element(addr: Addr, kind: ElementKind, body: LeafBody) -> Element {
    match (kind, body) {
        (_, LeafBody::Value(v)) => Element::Parameter {
            addr,
            contents: Some(ParameterContents {
                value: Some(v),
                ..Default::default()
            }),
            children: None,
        },
        (_, LeafBody::Connections(c)) => Element::Matrix {
            addr,
            contents: None,
            children: None,
            targets: None,
            sources: None,
            connections: Some(c),
        },
        (ElementKind::Parameter, LeafBody::Children(c)) => Element::Parameter {
            addr,
            contents: None,
            children: Some(c),
        },
        (ElementKind::Matrix, LeafBody::Children(c)) => Element::Matrix {
            addr,
            contents: None,
            children: Some(c),
            targets: None,
            sources: None,
            connections: None,
        },
        (ElementKind::Function, LeafBody::Children(c)) => Element::Function {
            addr,
            contents: None,
            children: Some(c),
        },
        (_, LeafBody::Children(c)) => Element::Node {
            addr,
            contents: None,
            children: Some(c),
        },
    }
}

fn summarize_root(root: &Root) -> String {
    match root {
        Root::Elements(els) => {
            let mut counts = [0usize; 5];
            fn walk(e: &Element, c: &mut [usize; 5]) {
                let children = match e {
                    Element::Node { children, .. } => {
                        c[0] += 1;
                        children
                    }
                    Element::Parameter { children, .. } => {
                        c[1] += 1;
                        children
                    }
                    Element::Matrix { children, .. } => {
                        c[2] += 1;
                        children
                    }
                    Element::Function { children, .. } => {
                        c[3] += 1;
                        children
                    }
                    _ => {
                        c[4] += 1;
                        &None
                    }
                };
                if let Some(ch) = children {
                    for x in ch {
                        walk(x, c);
                    }
                }
            }
            for e in els {
                walk(e, &mut counts);
            }
            let mut parts = vec![];
            for (n, label) in
                counts
                    .iter()
                    .zip(["node", "parameter", "matrix", "function", "other"])
            {
                if *n > 0 {
                    let plural = if label == "matrix" {
                        "matrices".to_string()
                    } else {
                        format!("{label}s")
                    };
                    parts.push(if *n == 1 {
                        format!("{n} {label}")
                    } else {
                        format!("{n} {plural}")
                    });
                }
            }
            format!(
                "elements: {}",
                if parts.is_empty() {
                    "none".into()
                } else {
                    parts.join(", ")
                }
            )
        }
        Root::Streams(s) => format!("streams: {} entries", s.len()),
        Root::InvocationResult(r) => {
            format!(
                "invocation result #{} success={:?} {:?}",
                r.invocation_id, r.success, r.result
            )
        }
    }
}
