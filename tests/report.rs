use std::net::TcpListener;

#[test]
fn report_accepts_the_existing_bom_and_crlf_config() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let cfg = format!("\u{feff}# existing config\r\nСервер;127.0.0.1;{port};500\r\n");
    let (text, all_ok) = nodecheck::report(&cfg).unwrap();
    assert!(all_ok);
    assert!(text.contains("[OK] Сервер"), "{text}");
    assert!(text.contains("ошибок: 0"), "{text}");
}

#[test]
fn report_rejects_bad_config_with_line_number() {
    let error = nodecheck::report("# comment\r\nbroken;127.0.0.1;0").unwrap_err();
    assert!(error.contains("строка 2"), "{error}");
}

#[test]
fn report_continues_after_connection_failure() {
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = closed.local_addr().unwrap().port();
    let open = TcpListener::bind("127.0.0.1:0").unwrap();
    let open_port = open.local_addr().unwrap().port();
    drop(closed);
    let cfg = format!("offline;127.0.0.1;{closed_port};500\nonline;127.0.0.1;{open_port};500");
    let (text, all_ok) = nodecheck::report(&cfg).unwrap();
    assert!(!all_ok);
    assert!(text.contains("[FAIL] offline"), "{text}");
    assert!(text.contains("[OK] online"), "{text}");
}
