//! Пакер SDAR: `pack-archive pack <каталог> <выходной.sdar>` собирает дерево
//! файлов в архив (имена — относительные пути с `/`), `list <файл.sdar>`
//! печатает таблицу записей.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use stardust_fs::{Archive, ArchiveWriter, FsError};

const USAGE: &str = "Использование:\n  \
    pack-archive pack <каталог> <выходной.sdar>\n  \
    pack-archive list <файл.sdar>";

enum AppError {
    Usage(String),
    Failed(String),
}

impl From<FsError> for AppError {
    fn from(e: FsError) -> Self {
        AppError::Failed(e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Failed(format!("ошибка ввода-вывода: {e}"))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(AppError::Usage(message)) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
        Err(AppError::Failed(message)) => {
            eprintln!("Ошибка: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), AppError> {
    match args.get(1).map(String::as_str) {
        Some("pack") if args.len() == 4 => pack(Path::new(&args[2]), Path::new(&args[3])),
        Some("list") if args.len() == 3 => list(Path::new(&args[2])),
        _ => Err(AppError::Usage(USAGE.to_string())),
    }
}

fn pack(dir: &Path, out: &Path) -> Result<(), AppError> {
    if !dir.is_dir() {
        return Err(AppError::Failed(format!(
            "каталог не найден: {}",
            dir.display()
        )));
    }
    let mut writer = ArchiveWriter::new();
    pack_dir(dir, dir, &mut writer)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let bytes = writer.finish();
    let size = bytes.len();
    std::fs::write(out, &bytes)?;
    println!("упаковано в {} ({} байт)", out.display(), size);
    Ok(())
}

fn pack_dir(base: &Path, dir: &Path, writer: &mut ArchiveWriter) -> Result<(), AppError> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        paths.push(entry?.path());
    }
    paths.sort();
    for path in paths {
        let metadata = std::fs::metadata(&path)?;
        if metadata.is_dir() {
            pack_dir(base, &path, writer)?;
        } else if metadata.is_file() {
            let relative = path
                .strip_prefix(base)
                .map_err(|e| AppError::Failed(format!("путь вне каталога: {e}")))?;
            let name = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            writer.add_file(&name, &path)?;
        }
    }
    Ok(())
}

fn list(file: &Path) -> Result<(), AppError> {
    let bytes = std::fs::read(file)?;
    let archive = Archive::open(&bytes)?;
    println!(
        "{:<40} {:>10} {:>10} {:>10}  sha256",
        "имя", "offset", "comp", "raw"
    );
    for entry in archive.entries() {
        println!(
            "{:<40} {:>10} {:>10} {:>10}  {}",
            entry.name, entry.offset, entry.comp_size, entry.raw_size, entry.sha256
        );
    }
    Ok(())
}
