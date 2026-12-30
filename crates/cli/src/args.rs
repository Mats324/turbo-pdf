use std::collections::VecDeque;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

pub struct Args(VecDeque<String>);

impl Args {
    pub fn new(a: impl Iterator<Item = String>) -> Self {
        Self(a.collect())
    }
    pub fn next(&mut self) -> Option<String> {
        self.0.pop_front()
    }
    pub fn flag(&mut self, name: &str) -> bool {
        self.0.iter().position(|a| a == name).map(|i| self.0.remove(i)).is_some()
    }
    pub fn opt(&mut self, name: &str) -> Result<Option<String>> {
        let Some(i) = self.0.iter().position(|a| a == name) else { return Ok(None) };
        self.0.remove(i);
        self.0.remove(i).with_context(|| format!("{name} vuole un valore")).map(Some)
    }
    pub fn num<T: std::str::FromStr>(&mut self, name: &str, default: T) -> Result<T> {
        match self.opt(name)? {
            Some(v) => v.parse().map_err(|_| anyhow::anyhow!("{name}: «{v}» non è un numero")),
            None => Ok(default),
        }
    }
    pub fn path(&mut self, what: &str) -> Result<PathBuf> {
        self.next().map(PathBuf::from).with_context(|| format!("manca {what}"))
    }
    pub fn out(&mut self) -> Result<PathBuf> {
        self.opt("--out")?.map(PathBuf::from).context("manca --out <file>")
    }
    /// I file che restano; un'opzione non riconosciuta non è un file.
    pub fn rest(&mut self) -> Result<Vec<PathBuf>> {
        if let Some(a) = self.0.iter().find(|a| a.starts_with("--")) { bail!("opzione sconosciuta: {a}") }
        Ok(self.0.drain(..).map(PathBuf::from).collect())
    }
    pub fn end(self) -> Result<()> {
        if let Some(a) = self.0.front() { bail!("argomento di troppo: {a}") }
        Ok(())
    }
}
