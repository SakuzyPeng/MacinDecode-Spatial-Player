use super::{
    LyricLine, MAX_DEPTH, MAX_LINE_BYTES, error, secondary,
    timing::{Children, Clock, Window, ms},
};
use crate::lyrics::TimedSpan;
use roxmltree::{Node, NodeId};
use std::ops::Range;

#[derive(Default)]
struct Text {
    value: String,
    count: usize,
    space: bool,
}

impl Text {
    fn push(&mut self, text: &str, preserve: bool) -> Result<Range<usize>, String> {
        // Indentation between individually wrapped CJK syllables is not
        // an authored word separator. A literal space between spans is.
        if !preserve
            && text.contains('\n')
            && text.trim().is_empty()
            && !self.value.ends_with(|c: char| c.is_ascii_graphic())
        {
            return Ok(self.count..self.count);
        }
        let mut start = None;
        for ch in text.chars() {
            if !preserve && ch.is_ascii_whitespace() {
                self.space = self.count > 0;
                continue;
            }
            if self.space {
                self.value.push(' ');
                self.count += 1;
                self.space = false;
            }
            start.get_or_insert(self.count);
            self.value
                .push(if ch.is_ascii_whitespace() { ' ' } else { ch });
            self.count += 1;
            if self.value.len() > MAX_LINE_BYTES {
                return Err("TTML: lyric line exceeds 16384 bytes".into());
            }
        }
        Ok(start.unwrap_or(self.count)..self.count)
    }
}

#[derive(Default)]
struct Paragraph {
    main: Text,
    sub: Text,
    spans: Vec<TimedSpan>,
    last_id: Option<NodeId>,
}

#[derive(Clone, Copy, Default)]
struct Style {
    word: Option<(NodeId, Window)>,
    preserve: bool,
    sub: bool,
}

impl Paragraph {
    fn text(&mut self, style: Style, text: &str) -> Result<(), String> {
        if style.sub {
            self.sub.push(text, style.preserve)?;
            return Ok(());
        }
        let range = self.main.push(text, style.preserve)?;
        if range.is_empty() {
            return Ok(());
        }
        if let Some((id, time)) = style.word {
            let start = ms(time.start);
            let end = time.end.map_or(i64::MAX, ms);
            if let Some(last) = self.spans.last_mut()
                && (self.last_id == Some(id)
                    || (last.start == start && last.end == end && self.last_id.is_some()))
            {
                last.chars.end = range.end;
            } else {
                self.spans.push(TimedSpan {
                    chars: range,
                    start,
                    end,
                });
            }
            self.last_id = Some(id);
        } else {
            self.last_id = None;
        }
        Ok(())
    }

    fn inline(
        &mut self,
        node: Node<'_, '_>,
        clock: Clock,
        window: Window,
        mut style: Style,
        depth: usize,
    ) -> Result<Option<f64>, String> {
        if depth > MAX_DEPTH {
            return Err(error(node, "too many nested spans"));
        }
        if let Some(space) = node.attribute((roxmltree::NS_XML_URI, "space")) {
            style.preserve = space == "preserve";
        }
        let mut children = Children::new(node, window)?;
        let children_clock = clock.for_children(node, window);
        for child in node.children() {
            if child.is_text() {
                self.text(style, child.text().unwrap_or_default())?;
                continue;
            }
            if !child.is_element() || child.tag_name().namespace() != node.tag_name().namespace() {
                continue;
            }
            match child.tag_name().name() {
                "br" => self.text(style, " ")?,
                "span" => {
                    let time = children.next(child, children_clock)?;
                    if time.empty() {
                        children.advance(time.end);
                        continue;
                    }
                    let mut nested = style;
                    if secondary(child) && !style.sub {
                        nested.sub = true;
                        self.sub.space = self.sub.count > 0;
                    }
                    if time.timed() {
                        nested.word = Some((child.id(), time));
                    }
                    let end = self.inline(child, clock, time, nested, depth + 1)?;
                    children.advance(end);
                }
                _ => {}
            }
        }
        Ok(children.end())
    }
}

pub(super) fn read(
    node: Node<'_, '_>,
    clock: Clock,
    window: Window,
) -> Result<(LyricLine, bool, Option<f64>), String> {
    let mut paragraph = Paragraph::default();
    let preserve = node
        .ancestors()
        .find_map(|n| n.attribute((roxmltree::NS_XML_URI, "space")))
        == Some("preserve");
    let end = paragraph.inline(
        node,
        clock,
        window,
        Style {
            preserve,
            ..Style::default()
        },
        0,
    )?;
    let Paragraph {
        main,
        sub,
        mut spans,
        ..
    } = paragraph;
    let timed = window.timed() || !spans.is_empty();
    let start = if window.anchored {
        ms(window.start)
    } else {
        spans.first().map_or(ms(window.start), |s| s.start)
    };
    // The painter binary searches the scalar ranges and their ends.
    // Preserve real rests and never extend a word over the next onset.
    let mut next = end.map_or(i64::MAX, ms);
    for word in spans.iter_mut().rev() {
        word.end = word.end.min(next);
        next = next.min(word.start);
    }
    spans.retain(|s| s.end > s.start);
    let (text, translation) = if main.value.trim().is_empty() {
        (sub.value, String::new())
    } else {
        (main.value, sub.value)
    };
    let line = LyricLine {
        start,
        end: end.map(ms),
        text,
        translation,
        spans,
    };
    Ok((line, timed, end))
}
