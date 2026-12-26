//! Newline-delimited JSON over a pair of streams.

use crate::protocol::{Event, Request};
use crate::service::{Service, ServiceError};
use codeatlas_index::CancelToken;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

type Active = Arc<Mutex<HashMap<u64, CancelToken>>>;

struct Output<W>(Mutex<W>);

impl<W: Write> Output<W> {
    fn send(&self, message: &Value) {
        let mut stream = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // A failed write means that the client is gone; the loop ends when
        // its input closes.
        let _ = writeln!(stream, "{message}").and_then(|()| stream.flush());
    }
}

/// Answers requests until `input` ends, then finishes the running ones.
/// Requests run concurrently and responses may arrive out of order.
pub fn serve(
    input: impl BufRead,
    output: impl Write + Send + 'static,
    cache_dir: Option<PathBuf>,
) -> io::Result<()> {
    let output = Arc::new(Output(Mutex::new(output)));
    let sink = output.clone();
    let service = Arc::new(Service::new(
        cache_dir,
        Arc::new(move |event: Event| {
            if let Ok(message) = serde_json::to_value(&event) {
                sink.send(&message);
            }
        }),
    ));
    let active: Active = Arc::default();
    let mut threads = Vec::new();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (id, message) = match parse(&line) {
            Ok(parsed) => parsed,
            Err((id, message)) => {
                output.send(&failure(id, "invalid_request", &message));
                continue;
            }
        };
        let tokens = |active: &Active, action: &mut dyn FnMut(&mut HashMap<u64, CancelToken>)| {
            action(&mut active.lock().unwrap_or_else(PoisonError::into_inner));
        };
        let request = match message {
            Message::Cancel => {
                tokens(&active, &mut |a| {
                    if let Some(token) = a.get(&id) {
                        token.cancel();
                    }
                });
                continue;
            }
            Message::Request(request) => request,
        };
        let cancel = CancelToken::default();
        tokens(&active, &mut |a| {
            a.insert(id, cancel.clone());
        });
        let (service, output, active) = (service.clone(), output.clone(), active.clone());
        threads.retain(|t: &std::thread::JoinHandle<()>| !t.is_finished());
        threads.push(std::thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| service.handle(*request, &cancel)))
                .unwrap_or_else(|_| Err(ServiceError::Internal("the request failed".into())));
            active
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            output.send(&match result {
                Ok(result) => json!({ "id": id, "result": result }),
                Err(error) => failure(Some(id), error.code(), &error.to_string()),
            });
        }));
    }
    for thread in threads {
        let _ = thread.join();
    }
    Ok(())
}

fn failure(id: Option<u64>, code: &str, message: &str) -> Value {
    json!({ "id": id, "error": { "code": code, "message": message } })
}

enum Message {
    Request(Box<Request>),
    /// Refers to the request with the same identifier.
    Cancel,
}

fn parse(line: &str) -> Result<(u64, Message), (Option<u64>, String)> {
    let mut value: Value = serde_json::from_str(line).map_err(|e| (None, e.to_string()))?;
    let id = value["id"]
        .as_u64()
        .ok_or_else(|| (None, "`id` must be a non-negative integer".to_owned()))?;
    if value["method"] == "cancel" {
        return Ok((id, Message::Cancel));
    }
    if let Some(fields) = value.as_object_mut() {
        fields.remove("id");
    }
    serde_json::from_value(value)
        .map(|request| (id, Message::Request(Box::new(request))))
        .map_err(|e| (Some(id), e.to_string()))
}
