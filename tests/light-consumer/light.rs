//! Run this consumer on its own. Selecting the CLI or facade tests in the
//! same Cargo invocation enables the client through feature unification.

use modal_rust::{App, Error, MapOrder};
use quickstart::{add, AddCall};

#[test]
fn quickstart_runs_locally() {
    assert_eq!(App::local().add(2, 3).local().unwrap(), 5);
}

fn requires_client<T>(result: modal_rust::Result<T>, method: &str) {
    match result {
        Err(Error::NotImplemented(message)) => {
            assert!(message.contains(method), "{message}");
            assert!(message.contains("`client` feature"), "{message}");
        }
        Err(other) => panic!("{method} returned {other}"),
        Ok(_) => panic!("{method} succeeded without the client"),
    }
}

#[tokio::test]
async fn remote_calls_explain_how_to_enable_the_client() {
    let app = App::local();
    let inputs = || [add::Input { a: 2, b: 3 }];
    requires_client(app.add(2, 3).remote().await, ".remote()");
    requires_client(app.add(2, 3).spawn().await, ".spawn()");
    requires_client(app.add(2, 3).map(inputs()).await, ".map()");
    requires_client(
        app.add(2, 3).map_stream(inputs(), 1, MapOrder::Input),
        ".map_stream()",
    );
    requires_client(
        app.function("add")
            .map_stream::<_, i64, _>(inputs(), 1, MapOrder::Completion),
        ".map_stream()",
    );
}
