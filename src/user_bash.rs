//! The extension owns its operations object in Node. Capture its byte stream
//! with the same decoder, truncation limits, and spill file as local commands.
use crate::{Error, extensions::Commands, provider::Cancellation, shell};
use base64::{Engine, engine::general_purpose::STANDARD};
use json::JsonValue as Value;
use std::{
    io::{self, Write},
    thread,
};

pub(crate) enum Execution {
    Supplied(Value),
    Streamed(Value),
}

impl Execution {
    pub fn into_result(self) -> Value {
        match self {
            Self::Supplied(value) | Self::Streamed(value) => value,
        }
    }
}

pub(crate) struct Hook {
    commands: Commands,
    context: Value,
    event: Value,
}
impl Hook {
    pub fn new(
        commands: &Commands,
        mut context: Value,
        settings: &shell::Settings,
        script: &str,
        excluded: bool,
    ) -> Self {
        context["shellCommand"] = settings.prefixed(script).as_ref().into();
        Self {
            commands: commands.clone(),
            context,
            event: json::object! {"type":"user_bash",command:script,cwd:settings.cwd.to_string_lossy().as_ref(),excludeFromContext:excluded},
        }
    }
}

pub(crate) fn run(
    settings: &shell::Settings,
    script: &str,
    hook: Option<Hook>,
    cancel: &Cancellation,
    chunks: impl Fn(&str) + Send + Sync + 'static,
    notify: impl FnMut(Value) -> Result<(), Error>,
) -> Result<Execution, Error> {
    if let Some(hook) = hook
        && let Some(result) = intercept(
            &hook.commands,
            hook.context,
            hook.event,
            cancel,
            &chunks,
            notify,
        )?
    {
        return Ok(result);
    }
    shell::run(settings, script, None, cancel, chunks).map(Execution::Streamed)
}

pub(crate) fn message(script: &str, result: &Value, excluded: Option<bool>) -> Value {
    let mut message =
        json::object! {role:"bashExecution",command:script,timestamp:crate::session::millis()};
    for name in [
        "output",
        "exitCode",
        "cancelled",
        "truncated",
        "fullOutputPath",
    ] {
        if result.has_key(name) {
            message[name] = result[name].clone();
        }
    }
    // The message is what gets saved and sent to the model, so vault values are replaced here.
    if let Some(output) = message["output"].as_str().and_then(crate::secret_command::redact) {
        message["output"] = output.into();
    }
    if let Some(excluded) = excluded {
        message["excludeFromContext"] = excluded.into();
    }
    message
}
fn intercept(
    commands: &Commands,
    context: Value,
    event: Value,
    cancel: &Cancellation,
    chunks: impl FnMut(&str) + Send,
    mut notify: impl FnMut(Value) -> Result<(), Error>,
) -> Result<Option<Execution>, Error> {
    let (mut reader, mut writer) = io::pipe()?;
    thread::scope(|scope| {
        let capture = scope.spawn(move || shell::capture(&mut reader, None, chunks));
        let reply = commands.lifecycle(&event, context, cancel, |update| {
            if let Some(data) = update["bashData"].as_str() {
                writer.write_all(&STANDARD.decode(data)?)?;
            } else {
                notify(update)?;
            }
            Ok(())
        });
        drop(writer);
        let mut output = capture.join().map_err(|_| "Shell output reader failed")??;
        let mut reply = reply?;
        if reply.has_key("result") {
            return Ok(Some(Execution::Supplied(reply.remove("result"))));
        }
        if reply["executed"] != true {
            return Ok(None);
        }
        output["cancelled"] = cancel.aborted().into();
        if !cancel.aborted() && reply.has_key("exitCode") {
            output["exitCode"] = reply.remove("exitCode");
        }
        Ok(Some(Execution::Streamed(output)))
    })
}
