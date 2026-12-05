//! Markdown outlines: ATX headings (`#` to `######`) outside fenced code
//! and front matter. A section runs until the next heading of its level or
//! above; levels count from the file's largest heading.

use super::Symbol;

pub(super) fn outline(text: &str) -> Vec<Symbol> {
    let lines: Vec<&str> = text.lines().collect();
    let mut headings: Vec<(usize, usize, String)> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut front_matter = lines.first().is_some_and(|l| l.trim_end() == "---");
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if front_matter {
            if i > 0 && line.trim_end() == "---" {
                front_matter = false;
            }
            continue;
        }
        if let Some(open) = fence {
            if trimmed.starts_with(open) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(&trimmed[..3]);
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        let rest = &trimmed[hashes..];
        let indented = line.len() - trimmed.len() >= 4;
        if (1..=6).contains(&hashes) && rest.starts_with([' ', '\t']) && !indented {
            let title = rest.trim().trim_end_matches('#').trim_end();
            headings.push((i, hashes, title.to_owned()));
        }
    }
    let top = headings
        .iter()
        .map(|(_, level, _)| *level)
        .min()
        .unwrap_or(1);
    headings
        .iter()
        .enumerate()
        .map(|(n, (line, level, title))| {
            let next = headings[n + 1..]
                .iter()
                .find(|(_, other, _)| other <= level)
                .map_or(lines.len(), |(next, _, _)| *next);
            // Blank lines before the next heading belong to neither.
            let end = (*line..next)
                .rev()
                .find(|j| !lines[*j].trim().is_empty())
                .unwrap_or(*line);
            Symbol {
                kind: HEADING_MARKS[level - 1],
                name: title.clone(),
                start: line + 1,
                end: end + 1,
                level: level - top,
            }
        })
        .collect()
}

const HEADING_MARKS: [&str; 6] = ["#", "##", "###", "####", "#####", "######"];
