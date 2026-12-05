const SECTIONS: [&str; 7] = [
    "Question",
    "Responsibility",
    "Invariants",
    "Non-goals",
    "Authorities",
    "Verification",
    "Exit",
];

const PROHIBITED: [&str; 5] = ["Roadmap", "Question", "Responsibility", "Non-goals", "Exit"];

pub(super) struct Charter<'a> {
    starts: bool,
    sections: Vec<Section<'a>>,
}

struct Section<'a> {
    depth: usize,
    name: &'a str,
    exact: bool,
    body: bool,
    lines: Vec<&'a str>,
}

struct Fence {
    mark: char,
    width: usize,
}

impl<'a> Charter<'a> {
    pub(super) fn read(text: &'a str) -> Self {
        let mut lines = text.lines().peekable();
        let starts = lines.peek().is_some_and(|line| {
            line.strip_prefix("# ").is_some()
                && heading(line).is_some_and(|(depth, name)| depth == 1 && !name.is_empty())
        });
        let mut sections = Vec::<Section<'_>>::new();
        let mut fence = None::<Fence>;
        while let Some(line) = lines.next() {
            let visible = Fence::visible(line, &mut fence);
            if let Some((depth, name)) = visible
                .then(|| heading(line).or_else(|| setext(line, &mut lines)))
                .flatten()
                && depth <= 2
            {
                let exact = line.strip_prefix("## ") == Some(name);
                sections.push(Section {
                    depth,
                    name,
                    exact,
                    body: false,
                    lines: Vec::new(),
                });
                continue;
            }
            if let Some(section) = sections.last_mut() {
                section.body |= !line.trim().is_empty();
                if visible {
                    section.lines.push(line);
                }
            }
        }
        Self { starts, sections }
    }

    pub(super) fn valid(&self) -> bool {
        if !self.starts || self.sections.len() != SECTIONS.len() + 1 {
            return false;
        }
        self.sections[1..]
            .iter()
            .zip(SECTIONS)
            .all(|(section, name)| section.exact && section.name == name && section.body)
    }

    fn authority(&self) -> impl Iterator<Item = &Section<'a>> {
        self.sections
            .iter()
            .filter(|section| section.depth == 2 && section.name == "Authorities")
    }

    pub(super) fn authorities(&self) -> bool {
        self.authority().next().is_some()
    }

    pub(super) fn cites(&self, path: &str) -> bool {
        self.authority()
            .flat_map(|section| section.lines.iter())
            .any(|line| {
                line.split(|mark: char| {
                    !mark.is_alphanumeric() && !matches!(mark, '.' | '/' | '-' | '_' | '\\' | '%')
                })
                .any(|word| {
                    let word = word.trim_end_matches('.');
                    word.strip_prefix("./").unwrap_or(word) == path
                })
            })
    }

    pub(super) fn prohibited(&self) -> Option<&'a str> {
        self.sections
            .iter()
            .find(|section| section.depth == 2 && PROHIBITED.contains(&section.name))
            .map(|section| section.name)
    }
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let line = indent(line)?;
    let depth = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&depth) {
        return None;
    }
    let tail = &line[depth..];
    if !tail.is_empty() && !tail.starts_with([' ', '\t']) {
        return None;
    }
    let tail = tail.trim_end();
    let title = tail.trim_end_matches('#');
    let name = if title.ends_with([' ', '\t']) {
        title
    } else {
        tail
    };
    Some((depth, name.trim()))
}

fn setext<'a>(
    line: &'a str,
    lines: &mut std::iter::Peekable<std::str::Lines<'a>>,
) -> Option<(usize, &'a str)> {
    let name = indent(line)?.trim();
    if name.is_empty() || name.starts_with(['<', '>', '#', '*', '-', '+', '\t']) {
        return None;
    }
    let next = indent(lines.peek()?)?.trim_end();
    let depth = match next.as_bytes().first()? {
        b'=' if next.bytes().all(|byte| byte == b'=') => 1,
        b'-' if next.bytes().all(|byte| byte == b'-') => 2,
        _ => return None,
    };
    lines.next();
    Some((depth, name))
}

fn indent(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    (line.len() - trimmed.len() <= 3).then_some(trimmed)
}

impl Fence {
    fn visible(line: &str, fence: &mut Option<Self>) -> bool {
        let candidate = indent(line).and_then(Self::prefix);
        if let Some(open) = fence {
            if candidate.is_some_and(|(held, tail)| {
                held.mark == open.mark && held.width >= open.width && tail.trim().is_empty()
            }) {
                *fence = None;
            }
            return false;
        }
        if let Some((held, tail)) = candidate
            && (held.mark == '~' || !tail.contains('`'))
        {
            *fence = Some(held);
            return false;
        }
        true
    }

    fn prefix(line: &str) -> Option<(Self, &str)> {
        let mark = line
            .chars()
            .next()
            .filter(|mark| matches!(mark, '`' | '~'))?;
        let width = line.bytes().take_while(|byte| *byte == mark as u8).count();
        (width >= 3).then(|| (Self { mark, width }, &line[width..]))
    }
}

#[cfg(test)]
mod tests {
    use super::Charter;

    #[test]
    fn fences() {
        let text = "# Design\n~~~text\n## Roadmap\n```\n~~\n## Exit\n~~~\n## Question\n";
        assert_eq!(Charter::read(text).prohibited(), Some("Question"));
    }

    #[test]
    fn headings() {
        let text = "# Design\n\nRoadmap\n-------\n";
        assert_eq!(Charter::read(text).prohibited(), Some("Roadmap"));
        let text = "# Design\n\n   ## Roadmap ###\n";
        assert_eq!(Charter::read(text).prohibited(), Some("Roadmap"));
    }
}
