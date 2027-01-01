//! INI parsing and typed section access. Values borrow the input.

use std::collections::BTreeMap;
use std::str::FromStr;

use crate::{errf, Error, Ret};

/// Resolve all host paths against the executable, including CLI and environment overrides.
pub fn executable_path(path: impl AsRef<std::path::Path>) -> Ret<std::path::PathBuf> {
    let path = path.as_ref();
    if path.is_absolute() || path.as_os_str().is_empty() {
        return Ok(path.to_owned());
    }
    let exe = std::env::current_exe().map_err(|e| errf!("resolve executable: {e}"))?;
    Ok(exe
        .parent()
        .ok_or_else(|| errf!("missing executable directory"))?
        .join(path))
}

#[derive(Default)]
struct Entries<'a> {
    line: usize,
    values: BTreeMap<&'a str, &'a str>,
    lines: BTreeMap<&'a str, usize>,
}
pub struct Ini<'a>(BTreeMap<&'a str, Entries<'a>>);

impl<'a> Ini<'a> {
    pub fn parse(text: &'a str) -> Ret<Self> {
        let mut sections: BTreeMap<_, Entries<'a>> = BTreeMap::new();
        let mut section = "default";
        for (index, raw) in text.lines().enumerate() {
            let number = index + 1;
            let line = strip_comment(raw)
                .ok_or_else(|| errf!("config line {number}: unclosed quote"))?
                .trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                let Some(name) = name.strip_suffix(']') else {
                    return Err(errf!("config line {} section format invalid", index + 1));
                };
                section = name.trim();
                if section.is_empty() || section.contains(['[', ']']) {
                    return Err(errf!("config line {number}: invalid section"));
                }
                if sections
                    .insert(
                        section,
                        Entries {
                            line: number,
                            ..Default::default()
                        },
                    )
                    .is_some()
                {
                    return Err(errf!("config line {number}: duplicate section [{section}]"));
                }
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                return Err(errf!("config line {} key value format invalid", index + 1));
            };
            let name = name.trim();
            if name.is_empty() {
                return Err(errf!("config line {} key is empty", index + 1));
            }
            let value = value.trim();
            let entries = sections.entry(section).or_default();
            if entries.lines.insert(name, number).is_some() {
                return Err(errf!("config line {number}: duplicate [{section}].{name}"));
            }
            entries.values.insert(name, value);
        }
        Ok(Self(sections))
    }

    pub fn take(&mut self, name: &'static str) -> Section<'a> {
        Section {
            name,
            entries: self.0.remove(name).unwrap_or_default(),
        }
    }

    pub fn finish(self) -> Ret<()> {
        if let Some((name, entries)) = self.0.into_iter().next() {
            let line = if entries.line == 0 {
                entries.lines.values().copied().min().unwrap_or(1)
            } else {
                entries.line
            };
            return Err(errf!("config line {line}: unknown section [{name}]"));
        }
        Ok(())
    }
}

pub struct Section<'a> {
    name: &'static str,
    entries: Entries<'a>,
}

impl<'a> Section<'a> {
    pub fn take(&mut self, key: &str) -> Option<&'a str> {
        self.entries
            .values
            .remove(key)
            .filter(|v| !v.is_empty())
            .map(unquote)
    }

    pub fn value<T: FromStr>(&mut self, key: &str, default: T) -> Ret<T> {
        match self.entries.values.remove(key).map(unquote) {
            Some(value) => value.parse().map_err(|_| self.invalid(key)),
            None => Ok(default),
        }
    }

    pub fn flag(&mut self, key: &str) -> Ret<bool> {
        match self.entries.values.remove(key).map(unquote) {
            Some("true") => Ok(true),
            Some("false") => Ok(false),
            Some(_) => Err(self.invalid(key)),
            None => Ok(false),
        }
    }

    pub fn list(&mut self, key: &str) -> impl Iterator<Item = &'a str> {
        self.take(key)
            .into_iter()
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    pub fn invalid(&self, key: &str) -> Error {
        // Do not include the parsed value or the error from a lower layer.
        let line = self
            .entries
            .lines
            .get(key)
            .copied()
            .unwrap_or(self.entries.line);
        Error::fault(format!(
            "config line {line}: [{}].{key} is invalid",
            self.name
        ))
    }

    pub fn finish(self) -> Ret<()> {
        if let Some((key, _)) = self.entries.values.into_iter().next() {
            return Err(errf!(
                "config line {}: section [{}] has unknown field {key}",
                self.entries.lines[key],
                self.name
            ));
        }
        Ok(())
    }
}

fn strip_comment(line: &str) -> Option<&str> {
    let mut quote = None;
    for (index, ch) in line.char_indices() {
        match (quote, ch) {
            (Some(active), ch) if active == ch => quote = None,
            (None, '\'' | '"') => quote = Some(ch),
            (None, '#' | ';') => return Some(&line[..index]),
            _ => {}
        }
    }
    quote.is_none().then_some(line)
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(value) = value
            .strip_prefix(quote)
            .and_then(|value| value.strip_suffix(quote))
        {
            return value;
        }
    }
    value
}
