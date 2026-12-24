//! INI parsing and typed section access. Values borrow the input.

use std::collections::BTreeMap;
use std::str::FromStr;

use crate::{errf, Error, Ret};

type Entries<'a> = BTreeMap<&'a str, Option<&'a str>>;

pub struct Ini<'a>(BTreeMap<&'a str, Entries<'a>>);

impl<'a> Ini<'a> {
    pub fn parse(text: &'a str) -> Ret<Self> {
        let mut sections: BTreeMap<_, Entries<'a>> = BTreeMap::new();
        let mut section = "default";
        for (index, raw) in text.lines().enumerate() {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[') {
                let Some(name) = name.strip_suffix(']') else {
                    return Err(errf!("config line {} section format invalid", index + 1));
                };
                section = name.trim();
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
            sections
                .entry(section)
                .or_default()
                .insert(name, (!value.is_empty()).then(|| unquote(value)));
        }
        Ok(Self(sections))
    }

    pub fn take(&mut self, name: &'static str) -> Section<'a> {
        Section {
            name,
            entries: self.0.remove(name).unwrap_or_default(),
        }
    }

    pub fn warn_unused(self, warnings: &mut Vec<String>) {
        for (name, entries) in self.0 {
            if entries.values().any(Option::is_some) {
                warnings.push(format!("[{name}] is not consumed by this host"));
            }
        }
    }
}

pub struct Section<'a> {
    name: &'static str,
    entries: Entries<'a>,
}

impl<'a> Section<'a> {
    pub fn take(&mut self, key: &str) -> Option<&'a str> {
        self.entries.remove(key).flatten()
    }

    pub fn value<T: FromStr>(&mut self, key: &str, default: T) -> Ret<T> {
        match self.take(key) {
            Some(value) => value.parse().map_err(|_| self.invalid(key)),
            None => Ok(default),
        }
    }

    pub fn flag(&mut self, key: &str, default: bool) -> Ret<bool> {
        match self.take(key) {
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            Some(_) => Err(self.invalid(key)),
            None => Ok(default),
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
        Error::fault(format!("config [{}].{key} is invalid", self.name))
    }

    pub fn finish(self) -> Ret<()> {
        if let Some((key, _)) = self.entries.into_iter().find(|(_, value)| value.is_some()) {
            return Err(errf!(
                "config section [{}] has unknown field {key}",
                self.name
            ));
        }
        Ok(())
    }
}

fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    for (index, ch) in line.char_indices() {
        match (quote, ch) {
            (Some(active), ch) if active == ch => quote = None,
            (None, '\'' | '"') => quote = Some(ch),
            (None, '#' | ';') => return &line[..index],
            _ => {}
        }
    }
    line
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
