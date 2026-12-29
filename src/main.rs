use std::{env, fs, path::Path, process::ExitCode};

fn run(path: &Path) -> Result<bool, String> {
    let config = fs::read_to_string(path)
        .map_err(|e| format!("не удалось прочитать {}: {e}", path.display()))?;
    let (output, all_ok) =
        nodecheck::report(&config).map_err(|e| format!("{}: {e}", path.display()))?;
    print!("{output}");
    Ok(all_ok)
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let path = args.next();
    if args.next().is_some() {
        eprintln!("Использование: nodecheck [nodes.txt]");
        return ExitCode::from(2);
    }
    if path.as_deref().is_some_and(|p| p == "--help" || p == "-h") {
        println!("Использование: nodecheck [nodes.txt]\nФормат UTF-8: имя;хост;порт[;тайм-аут_мс]\nКоды выхода: 0 — все доступны; 1 — есть ошибки TCP/DNS; 2 — ошибка запуска или конфига.");
        return ExitCode::SUCCESS;
    }
    if path
        .as_deref()
        .is_some_and(|p| p.to_string_lossy().starts_with('-'))
    {
        eprintln!("Неизвестный параметр. Использование: nodecheck [nodes.txt]");
        return ExitCode::from(2);
    }
    let path = path
        .as_deref()
        .map(Path::new)
        .unwrap_or(Path::new("nodes.txt"));
    match run(path) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("Ошибка: {error}");
            ExitCode::from(2)
        }
    }
}
