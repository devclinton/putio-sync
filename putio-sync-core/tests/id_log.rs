//! An id as a log field (feature 069): a Put.io id is a number in a JSON log line, as it
//! was when ids were `i64`; a text id is a string.

use putio_sync_client::RemoteId;
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_putio_id_is_logged_as_a_number_and_a_text_id_as_a_string() {
    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .json()
        .with_writer(move || writer.clone())
        .finish();
    let number = RemoteId::from(1_234_567_890_123);
    let text: Option<RemoteId> = Some("rd:ABC123".parse().unwrap());
    let none: Option<RemoteId> = None;
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(
            file_id = number.log(),
            transfer_id = text.as_ref().map(RemoteId::log),
            parent_id = none.as_ref().map(RemoteId::log),
            "one line"
        );
    });
    let bytes = sink.0.lock().unwrap().clone();
    let line: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        line["fields"]["file_id"],
        serde_json::json!(1_234_567_890_123i64)
    );
    assert_eq!(
        line["fields"]["transfer_id"],
        serde_json::json!("rd:ABC123")
    );
    assert!(line["fields"].get("parent_id").is_none(), "{line}");
}
