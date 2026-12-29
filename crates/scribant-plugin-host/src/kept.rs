//! An action's result as the store keeps it, so that sending it again gives it back
//! (decision 0053).

use scribant_model::{Object, ObjectId};
use scribant_sdk::{Error, Outcome, Result};
use serde_json::{Value, json};

/// `result` as JSON. A server failure is never kept, so it is not written.
pub(crate) fn write(result: &Result<Outcome>) -> Value {
    match result {
        Ok(outcome) => json!({
            "ok": {
                "message": outcome.message,
                "open": outcome.open,
                "refresh": outcome.refresh,
                "data": outcome.data,
            }
        }),
        Err(error) => json!({ "error": error_json(error) }),
    }
}

fn error_json(error: &Error) -> Value {
    match error {
        Error::NotFound => json!({ "not_found": null }),
        Error::Denied { action } => json!({ "denied": action }),
        Error::OutOfScope(what) => json!({ "out_of_scope": what }),
        Error::Invalid(errors) => json!({ "invalid": errors }),
        Error::Conflict { current } => json!({ "conflict": current }),
        Error::Refused(why) => json!({ "refused": why }),
        Error::Failed => json!({ "failed": null }),
    }
}

fn corrupt() -> Error {
    tracing::error!("a kept action result could not be read");
    Error::Failed
}

fn text(value: &Value) -> Result<String> {
    value.as_str().map(str::to_owned).ok_or_else(corrupt)
}

/// The result `write` kept.
pub(crate) fn read(kept: &Value) -> Result<Outcome> {
    if let Some(ok) = kept.get("ok") {
        let open = match ok.get("open") {
            None | Some(Value::Null) => None,
            Some(id) => {
                Some(serde_json::from_value::<ObjectId>(id.clone()).map_err(|_| corrupt())?)
            }
        };
        return Ok(Outcome {
            message: ok.get("message").and_then(Value::as_str).map(str::to_owned),
            open,
            refresh: ok.get("refresh").and_then(Value::as_bool).unwrap_or(false),
            data: ok.get("data").filter(|d| !d.is_null()).cloned(),
        });
    }
    let error = kept
        .get("error")
        .and_then(Value::as_object)
        .ok_or_else(corrupt)?;
    let (name, value) = error.iter().next().ok_or_else(corrupt)?;
    Err(match name.as_str() {
        "not_found" => Error::NotFound,
        "denied" => Error::Denied {
            action: text(value)?,
        },
        "out_of_scope" => Error::OutOfScope(text(value)?),
        "invalid" => Error::Invalid(
            serde_json::from_value::<Vec<String>>(value.clone()).map_err(|_| corrupt())?,
        ),
        "conflict" => Error::Conflict {
            current: serde_json::from_value::<Option<Box<Object>>>(value.clone())
                .map_err(|_| corrupt())?,
        },
        "refused" => Error::Refused(text(value)?),
        _ => return Err(corrupt()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_read_back_as_written() {
        let outcomes = [
            Ok(Outcome::none()),
            Ok(Outcome::message("done")
                .refresh()
                .with_data(json!({ "a": [1, 2] }))),
            Ok(Outcome::open(ObjectId::generate())),
            Err(Error::NotFound),
            Err(Error::Denied {
                action: "edit".into(),
            }),
            Err(Error::OutOfScope("write on `x.y`".into())),
            Err(Error::Invalid(vec!["name: too long".into()])),
            Err(Error::Conflict { current: None }),
            Err(Error::Refused("archived".into())),
        ];
        for outcome in outcomes {
            assert_eq!(read(&write(&outcome)), outcome);
        }
    }

    #[test]
    fn anything_else_is_a_failure() {
        assert_eq!(read(&json!({})), Err(Error::Failed));
        assert_eq!(read(&json!({ "error": { "what": 1 } })), Err(Error::Failed));
        assert_eq!(
            read(&json!({ "error": { "failed": null } })),
            Err(Error::Failed)
        );
    }
}
