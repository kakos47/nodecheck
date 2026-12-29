use std::{
    fs,
    net::TcpListener,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Config(PathBuf);
impl Config {
    fn new(contents: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "nodecheck-test-{}-{}.txt",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, contents).unwrap();
        Self(path)
    }
    fn run(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nodecheck"))
            .arg(&self.0)
            .output()
            .unwrap()
    }
}
impl Drop for Config {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn accepts_utf8_bom_comments_and_crlf_and_reports_open_tcp() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Config::new(&format!(
        "\u{feff}# Локальная проверка\r\n\r\nТест ; 127.0.0.1 ; {port}\r\n"
    ));
    let out = config.run();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("[OK] Тест"));
}

#[test]
fn reports_failed_connection_and_returns_one() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let config = Config::new(&format!("Закрытый порт;127.0.0.1;{port};500\n"));
    let out = config.run();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("[FAIL] Закрытый порт"));
}

#[test]
fn reports_line_number_for_invalid_ports_before_checking_any_node() {
    let config = Config::new("# comment\nInvalid;node.invalid;0\n");
    let out = config.run();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("строка 2"));
    assert!(out.stdout.is_empty());
}

#[test]
fn rejects_empty_configuration() {
    let out = Config::new("# comment\n").run();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}

#[test]
fn help_does_not_read_config() {
    let out = Command::new(env!("CARGO_BIN_EXE_nodecheck"))
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("nodes.txt"));
}
