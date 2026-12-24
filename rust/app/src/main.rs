#![windows_subsystem = "windows"]
//! Starts Game Text Reader.
use gtr::shell::{run, Options};

fn main() {
    let mut options = Options::default();
    let mut arguments = std::env::args_os().skip(1);
    while let Some(a) = arguments.next() {
        match a.to_str() {
            Some("--settings") => options.settings = arguments.next().and_then(|p| std::path::absolute(p).ok()),
            Some("--no-integrations") => options.no_integrations = true,
            Some("--startup") => options.startup = true,
            Some("--silent") => options.silent = true,
            _ => {}
        }
    }
    std::process::exit(run(options));
}
