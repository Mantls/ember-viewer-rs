//! End-to-end: the real client against the in-process demo provider.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ember_viewer::client::{Client, Request};
use ember_viewer::demo_provider::Provider;
use ember_viewer::ember::glow::{Connection, ConnectionOperation, Value};
use ember_viewer::model::{ConnState, ElementKind, Shared};

async fn wait_for(shared: &Arc<Mutex<Shared>>, what: &str, f: impl Fn(&Shared) -> bool) {
    for _ in 0..200 {
        if f(&shared.lock().unwrap()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let s = shared.lock().unwrap();
    for l in &s.log {
        eprintln!("{:?} {}", l.level, l.text);
    }
    panic!("timed out waiting for {what}");
}

fn e2e(qualified: bool) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(Provider::new().serve(listener));

        let shared = Arc::new(Mutex::new(Shared::default()));
        shared.lock().unwrap().use_qualified = qualified;
        let client = Client::spawn(
            &tokio::runtime::Handle::current(),
            shared.clone(),
            Arc::new(|| {}),
        );
        client.send(Request::Connect {
            host: "127.0.0.1".into(),
            port,
        });

        wait_for(&shared, "root", |s| {
            matches!(s.state, ConnState::Connected(_)) && s.tree.root_received
        })
        .await;
        assert_eq!(
            shared
                .lock()
                .unwrap()
                .tree
                .get(&[1])
                .unwrap()
                .display_name(),
            "device"
        );

        // Browse
        client.send(Request::GetDirectory(vec![1]));
        wait_for(&shared, "device children", |s| {
            s.tree.kind_of(&[1, 3]) == ElementKind::Matrix
        })
        .await;
        client.send(Request::GetDirectory(vec![1, 2]));
        wait_for(&shared, "settings", |s| {
            s.tree
                .get(&[1, 2, 1])
                .is_some_and(|e| e.param.value.is_some())
        })
        .await;

        // Set parameter
        client.send(Request::SetValue(vec![1, 2, 1], Value::Real(3.5)));
        wait_for(&shared, "gain echo", |s| {
            s.tree.get(&[1, 2, 1]).unwrap().param.value == Some(Value::Real(3.5))
        })
        .await;
        client.send(Request::SetValue(
            vec![1, 2, 4],
            Value::String("Hello".into()),
        ));
        wait_for(&shared, "name echo", |s| {
            s.tree.string_value(&[1, 2, 4]).as_deref() == Some("Hello")
        })
        .await;

        // Stream (meter)
        let before = shared
            .lock()
            .unwrap()
            .tree
            .get(&[1, 2, 7])
            .unwrap()
            .param
            .value
            .clone();
        wait_for(&shared, "meter stream", |s| {
            s.tree.get(&[1, 2, 7]).unwrap().param.value != before
        })
        .await;

        // Matrix: contents, tally, connect
        client.send(Request::GetDirectory(vec![1, 3]));
        wait_for(&shared, "router", |s| {
            !s.tree.get(&[1, 3]).unwrap().matrix.connections.is_empty()
        })
        .await;
        {
            let s = shared.lock().unwrap();
            let m = &s.tree.get(&[1, 3]).unwrap().matrix;
            assert_eq!(m.target_list().len(), 8);
            assert!(m.is_connected(2, 2));
            assert_eq!(m.parameters_base(&[1, 3]), Some(vec![1, 3, 10]));
        }
        client.send(Request::MatrixConnect {
            path: vec![1, 3],
            target: 2,
            sources: vec![5],
            operation: ConnectionOperation::Absolute,
        });
        wait_for(&shared, "crosspoint", |s| {
            let m = &s.tree.get(&[1, 3]).unwrap().matrix;
            m.is_connected(2, 5) && !m.is_connected(2, 2)
        })
        .await;

        // Inline matrix parameters: connection gain at <matrix>.10.3.<t>.<s>.1
        client.send(Request::GetDirectory(vec![1, 3, 10, 3, 2, 5]));
        wait_for(&shared, "crosspoint params", |s| {
            s.tree
                .get(&[1, 3, 10, 3, 2, 5, 1])
                .is_some_and(|e| e.param.value.is_some())
        })
        .await;
        client.send(Request::SetValue(
            vec![1, 3, 10, 3, 2, 5, 1],
            Value::Real(-12.0),
        ));
        wait_for(&shared, "xp gain", |s| {
            s.tree.get(&[1, 3, 10, 3, 2, 5, 1]).unwrap().param.value == Some(Value::Real(-12.0))
        })
        .await;

        // Labels
        client.send(Request::GetDirectory(vec![1, 4, 2]));
        wait_for(&shared, "labels", |s| {
            s.tree.string_value(&[1, 4, 2, 3]).as_deref() == Some("CAM 4")
        })
        .await;

        // Non-linear nToN matrix with base path parameters
        client.send(Request::GetDirectory(vec![1, 6]));
        wait_for(&shared, "mixer", |s| {
            s.tree.get(&[1, 6]).unwrap().matrix.targets.is_some()
        })
        .await;
        client.send(Request::MatrixConnect {
            path: vec![1, 6],
            target: 3,
            sources: vec![2],
            operation: ConnectionOperation::Connect,
        });
        client.send(Request::MatrixConnect {
            path: vec![1, 6],
            target: 3,
            sources: vec![6],
            operation: ConnectionOperation::Connect,
        });
        wait_for(&shared, "nToN", |s| {
            let m = &s.tree.get(&[1, 6]).unwrap().matrix;
            m.is_connected(3, 2) && m.is_connected(3, 6)
        })
        .await;
        assert_eq!(
            shared
                .lock()
                .unwrap()
                .tree
                .get(&[1, 6])
                .unwrap()
                .matrix
                .target_list(),
            vec![1, 3, 5, 7]
        );

        // Bulk connect: several targets in one message
        client.send(Request::MatrixConnectMany {
            path: vec![1, 3],
            connections: (4..8)
                .map(|t| Connection {
                    target: t,
                    sources: Some(vec![7 - t]),
                    operation: Some(ConnectionOperation::Absolute),
                    disposition: None,
                })
                .collect(),
        });
        wait_for(&shared, "bulk connect", |s| {
            let m = &s.tree.get(&[1, 3]).unwrap().matrix;
            (4..8).all(|t| m.is_connected(t, 7 - t))
        })
        .await;

        // Function
        let id = shared
            .lock()
            .unwrap()
            .tree
            .new_invocation(vec![1, 5], vec![]);
        client.send(Request::Invoke {
            path: vec![1, 5],
            invocation_id: id,
            arguments: vec![Value::Integer(2), Value::Integer(40)],
        });
        wait_for(&shared, "invocation", |s| {
            s.tree.invocations[&id].result.is_some()
        })
        .await;
        let r = shared.lock().unwrap().tree.invocations[&id]
            .result
            .clone()
            .unwrap();
        assert_eq!(r.result, vec![Value::Integer(42)]);
        assert_eq!(r.success, Some(true));

        client.send(Request::Disconnect);
        wait_for(&shared, "disconnect", |s| {
            s.state == ConnState::Disconnected
        })
        .await;
    });
}

#[test]
fn end_to_end_qualified() {
    e2e(true);
}

#[test]
fn end_to_end_nested() {
    e2e(false);
}
