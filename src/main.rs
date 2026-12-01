//! karcode — a light code editor built with Rust and kargui.
#![windows_subsystem = "windows"]

mod app;
mod syntax;
mod terminal;

use std::path::PathBuf;

use kargui::{Font, Image, Locale, Options};

use crate::app::Karcode;

fn icon() -> Image {
    // A VS Code-like blue tile with white angle brackets.
    let mut px = vec![0u8; 64 * 64 * 4];
    for y in 0..64usize {
        for x in 0..64usize {
            let dx = x as f32 - 31.5;
            let dy = y as f32 - 31.5;
            let inside = dx.abs() + dy.abs() < 58.0;
            let c: [u8; 4] = if inside {
                [0x0e, 0x63, 0x9c, 0xff]
            } else {
                [0, 0, 0, 0]
            };
            px[(y * 64 + x) * 4..][..4].copy_from_slice(&c);
        }
    }
    let put = |px: &mut Vec<u8>, x: i32, y: i32, c: [u8; 4]| {
        if (0..64).contains(&x) && (0..64).contains(&y) {
            let i = ((y as usize) * 64 + x as usize) * 4;
            px[i..i + 4].copy_from_slice(&c);
        }
    };
    // "<" and ">" as two thick strokes.
    let white = [0xff, 0xff, 0xff, 0xff];
    for i in 0..16 {
        put(&mut px, 25 - i / 2, 20 + i, white);
        put(&mut px, 25 - i / 2, 43 - i, white);
        put(&mut px, 38 + i / 2, 20 + i, white);
        put(&mut px, 38 + i / 2, 43 - i, white);
    }
    Image::from_rgba(64, 64, px).expect("64x64 icon")
}

fn main() {
    let mut dark = true;
    let mut root = None;
    let mut initial = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--light" => dark = false,
            "--dark" => dark = true,
            "--help" | "-h" => {
                println!(
                    "karcode — Rust と kargui で作った軽いコードエディター\n\n使い方: karcode [--light|--dark] [ファイル|フォルダー]"
                );
                return;
            }
            "--version" | "-V" => {
                println!("karcode {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other => {
                let p = PathBuf::from(other);
                if p.is_dir() {
                    root = Some(p);
                } else if p.is_file() {
                    root = p.parent().map(PathBuf::from);
                    initial = Some(p);
                }
            }
        }
    }
    let root =
        root.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let mut options = Options::new("karcode");
    options.size = (1280.0, 800.0);
    options.min_size = Some((820.0, 520.0));
    options.dark = Some(dark);
    options.locale = Some(Locale::Japanese);
    options.icon = Some(icon());
    options.font = Font::Ui;
    if let Err(e) = kargui::run(options, Karcode::new(root, initial, dark)) {
        eprintln!("karcode: {e}");
    }
}
