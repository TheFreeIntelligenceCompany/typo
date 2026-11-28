use crate::Error;
use crate::terminal::{Key, Mode, Terminal};
use json::{JsonValue as Value, object};
use std::io::Write;

#[derive(Default)]
pub(super) struct Views {
    terminal: Option<Terminal>,
    layers: Vec<Value>,
    deferred: Vec<u8>,
}

impl Views {
    pub(super) fn active(&self) -> bool {
        self.terminal.is_some()
    }

    fn paint(terminal: &mut Terminal, frame: &Value, erase: bool) -> Result<(), Error> {
        let row = frame["row"].as_usize().unwrap_or(0);
        let col = frame["col"].as_usize().unwrap_or(0);
        let width = frame["width"]
            .as_usize()
            .unwrap_or(0)
            .min(terminal.width.saturating_sub(col));
        for (offset, line) in frame["lines"]
            .members()
            .take(terminal.height.saturating_sub(row))
            .enumerate()
        {
            write!(
                terminal.output,
                "\x1b[{};{}H\x1b[0m",
                row + offset + 1,
                col + 1
            )?;
            if erase {
                write!(terminal.output, "{:width$}", "")?;
            } else {
                write!(
                    terminal.output,
                    "{}\x1b[0m",
                    crate::width::normalize_terminal_text(line.as_str().unwrap_or(""))
                )?;
            }
        }
        Ok(())
    }
    pub(super) fn apply(&mut self, frame: Value) -> Result<Option<Value>, Error> {
        let id = frame["id"].clone();
        let index = self.layers.iter().position(|layer| layer["id"] == id);
        let closing = frame["closed"] == true;
        if index.is_some_and(|i| self.layers[i] == frame) || (closing && index.is_none()) {
            return Ok(None);
        }
        let opening = self.terminal.is_none();
        if opening {
            self.terminal = Some(Terminal::open(Mode::DialogEditor)?);
        }
        let terminal = self.terminal.as_mut().unwrap();
        if let Some(index) = index {
            Self::paint(terminal, &self.layers[index], true)?;
            if closing {
                self.layers.remove(index);
            } else {
                self.layers[index] = frame;
            }
        } else {
            self.layers.push(frame);
        }
        for layer in &self.layers {
            Self::paint(terminal, layer, false)?;
        }
        terminal.output.flush()?;
        let resized = opening.then(|| {
            object! {op:"custom_ui_event",id:id,kind:"resize",columns:terminal.width,rows:terminal.height}
        });
        if self.layers.is_empty() {
            self.restore();
        }
        Ok(resized)
    }
    pub(super) fn poll(&mut self) -> Result<Option<Value>, Error> {
        let Some(terminal) = &mut self.terminal else {
            return Ok(None);
        };
        let Some((key, raw)) = terminal.component_input()? else {
            return Ok(None);
        };
        let top = self.layers.last().unwrap();
        let result = match key {
            Key::Resize => Some(
                object! {op:"custom_ui_event",kind:"resize",ids:self.layers.iter().map(|layer|layer["id"].clone()).collect::<Vec<_>>(),columns:terminal.width,rows:terminal.height},
            ),
            Key::Eof => Some(object! {op:"custom_ui_event",kind:"eof",id:top["id"].clone()}),
            _ if raw.is_empty() => None,
            _ => {
                if let Some(layer) = self
                    .layers
                    .iter()
                    .rev()
                    .find(|layer| layer["focused"] == true)
                {
                    Some(
                        object! {op:"custom_ui_event",kind:"input",id:layer["id"].clone(),data:String::from_utf8_lossy(&raw).as_ref()},
                    )
                } else {
                    self.deferred.extend(raw);
                    None
                }
            }
        };
        Ok(result)
    }
    fn restore(&mut self) {
        if let Some(mut terminal) = self.terminal.take() {
            terminal.replay_component_input(std::mem::take(&mut self.deferred));
        }
    }
}
impl Drop for Views {
    fn drop(&mut self) {
        self.restore();
    }
}
