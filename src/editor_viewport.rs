//! Scrollable transcript rows for the fullscreen editor.
use crate::display_rows::{DisplayRow, display_rows};
use std::io::{self, Write};

#[derive(Clone, Copy, PartialEq)]
pub enum Scroll {
    Top,
    Bottom,
    PageUp,
    PageDown,
    HalfUp,
    HalfDown,
    LineUp,
    LineDown,
    PreviousPrompt,
    NextPrompt,
}

struct Row {
    message: usize,
    content: DisplayRow,
}

#[derive(Default)]
pub struct Viewport {
    messages: Vec<(bool, String)>,
    rows: Vec<Row>,
    prompts: Vec<usize>,
    width: usize,
    height: usize,
    top: usize,
    follow: bool,
}

impl Viewport {
    pub fn new(messages: Vec<(bool, String)>) -> Self {
        Self {
            messages,
            follow: true,
            ..Self::default()
        }
    }

    fn reflow(&mut self, width: usize) {
        self.width = width;
        self.rows.clear();
        self.prompts.clear();
        for (i, (prompt, text)) in self.messages.iter().enumerate() {
            if *prompt {
                self.prompts.push(self.rows.len());
            }
            self.rows
                .extend(display_rows(text, width).into_iter().map(|content| Row {
                    message: i,
                    content,
                }));
        }
    }

    pub fn replace_messages(&mut self, messages: Vec<(bool, String)>) {
        let remaining = self.rows.len().saturating_sub(self.top);
        self.messages = messages;
        self.reflow(self.width.max(1));
        if !self.follow && self.top != 0 {
            self.top = self.rows.len().saturating_sub(remaining);
        }
        self.height = 0;
    }

    pub fn show_initial(
        mut self,
        width: usize,
        height: usize,
        out: &mut impl Write,
    ) -> io::Result<()> {
        self.reflow(width.max(1));
        if self.rows.len() > height {
            self.draw(width, height, None, out)?;
        } else {
            for (_, text) in self.messages {
                writeln!(out, "{text}")?;
            }
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        width: usize,
        height: usize,
        movement: Option<Scroll>,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let width = width.max(1);
        if self.width == width && self.height == height && movement.is_none() {
            return Ok(false);
        }
        if self.width != width {
            self.reflow(width);
        }
        self.height = height;
        let bottom = self.rows.len().saturating_sub(height);
        self.top = if self.follow {
            bottom
        } else {
            self.top.min(bottom)
        };
        let page = height.saturating_sub(4).max(1);
        let half = (height / 2).max(1);
        if let Some(scroll) = movement {
            self.top = match scroll {
                Scroll::Top => 0,
                Scroll::Bottom => bottom,
                Scroll::PageUp => self.top.saturating_sub(page),
                Scroll::PageDown => self.top.saturating_add(page),
                Scroll::HalfUp => self.top.saturating_sub(half),
                Scroll::HalfDown => self.top.saturating_add(half),
                Scroll::LineUp => self.top.saturating_sub(1),
                Scroll::LineDown => self.top.saturating_add(1),
                Scroll::PreviousPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .rev()
                    .find(|i| *i < self.top)
                    .unwrap_or(self.top),
                Scroll::NextPrompt => self
                    .prompts
                    .iter()
                    .copied()
                    .find(|i| *i > self.top)
                    .unwrap_or(self.top),
            }
            .min(bottom);
            self.follow = self.top == bottom;
        }
        write!(out, "\x1b[H\x1b[2J")?;
        for (index, row) in self.rows.iter().skip(self.top).take(height).enumerate() {
            write!(
                out,
                "\x1b[{};1H{}",
                index + 1,
                row.content.text(&self.messages[row.message].1)
            )?;
        }
        write!(out, "\x1b[{};1H", height + 1)?;
        Ok(true)
    }
}
