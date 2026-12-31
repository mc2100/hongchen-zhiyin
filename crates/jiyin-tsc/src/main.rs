//! External TypeScript-to-JavaScript compiler component for jiyin.
//!
//! This used to be linked into the main executable (via `jiyin-plugin`).
//! It now ships as the separate on-disk component
//! `packs/ts-compiler/jiyin-tsc.exe`; the app invokes it only when a
//! TypeScript plugin has no cached JavaScript yet, so startup and runtime
//! cost stay unchanged.
//!
//! Usage: `jiyin-tsc <extension>` (ts, tsx, mts, cts, js, jsx, mjs, cjs)
//! Source is read from stdin, JavaScript is written to stdout, diagnostics go
//! to stderr with a non-zero exit code.

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};
use std::io::{Read, Write};
use std::path::PathBuf;

fn compile(extension: &str, source: &str) -> Result<String, String> {
    let clean = extension.trim().trim_start_matches('.').to_ascii_lowercase();
    let file = PathBuf::from(format!("plugin.{clean}"));
    let source_type = SourceType::from_path(&file)
        .map_err(|reason| format!("TypeScript: {reason}"))?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(problem) = parsed.diagnostics.first() {
        return Err(format!("TypeScript: {problem}"));
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(&program)
        .semantic
        .into_scoping();
    let options = TransformOptions::default();
    let transformed =
        Transformer::new(&allocator, &file, &options).build_with_scoping(scoping, &mut program);
    if let Some(problem) = transformed.diagnostics.first() {
        return Err(format!("TypeScript: {problem}"));
    }
    Ok(Codegen::new().build(&program).code)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let extension = args.next().unwrap_or_else(|| "ts".to_string());
    if extension == "--version" || extension == "-V" {
        println!("jiyin-tsc {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut source = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut source) {
        eprintln!("TypeScript: can't read source: {error}");
        std::process::exit(2);
    }
    match compile(&extension, &source) {
        Ok(js) => {
            let mut out = std::io::stdout().lock();
            if out.write_all(js.as_bytes()).is_err() {
                std::process::exit(2);
            }
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}