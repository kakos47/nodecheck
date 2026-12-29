use std::{
    fmt::Write as _,
    io,
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

const DEFAULT_TIMEOUT_MS: u64 = 1500;

#[derive(Debug)]
struct Node<'a> {
    name: &'a str,
    host: &'a str,
    port: u16,
    timeout: Duration,
}

fn parse_config(text: &str) -> Result<Vec<Node<'_>>, String> {
    let mut nodes = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let err = |message: &str| format!("строка {}: {message}", index + 1);
        let parts: Vec<_> = line.split(';').map(str::trim).collect();
        let [name, host, port, rest @ ..] = parts.as_slice() else {
            return Err(err("формат: имя;хост;порт[;тайм-аут_мс]"));
        };
        if rest.len() > 1 {
            return Err(err("слишком много полей"));
        }
        let host = host
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(host);
        if name.is_empty()
            || name.chars().any(char::is_control)
            || host.is_empty()
            || host.chars().any(char::is_whitespace)
            || host.contains(['/', '[', ']'])
        {
            return Err(err(
                "укажите имя и хост без URL, порта или пробелов в хосте",
            ));
        }
        if host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(err("некорректный IPv6; указывайте порт отдельным полем"));
        }
        let port = port
            .parse::<u16>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or_else(|| err("порт должен быть в диапазоне 1–65535"))?;
        let timeout_ms = match rest.first() {
            None => DEFAULT_TIMEOUT_MS,
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=60_000).contains(n))
                .ok_or_else(|| err("тайм-аут должен быть в диапазоне 1–60000 мс"))?,
        };
        nodes.push(Node {
            name,
            host,
            port,
            timeout: Duration::from_millis(timeout_ms),
        });
    }
    if nodes.is_empty() {
        return Err("нет ни одного узла в конфиге".into());
    }
    Ok(nodes)
}

fn check(node: &Node<'_>) -> Result<(std::net::SocketAddr, Duration), String> {
    let addresses: Vec<_> = (node.host, node.port)
        .to_socket_addrs()
        .map_err(|e| format!("разрешение адреса: {e}"))?
        .collect();
    if addresses.is_empty() {
        return Err("имя не разрешилось ни в один адрес".into());
    }
    let started = Instant::now();
    let mut last_error: Option<(std::net::SocketAddr, io::Error)> = None;
    for (index, address) in addresses.iter().enumerate() {
        let remaining = node.timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err("истёк тайм-аут TCP".into());
        }
        // Split the remaining budget so a slow IPv6 address cannot starve IPv4.
        let left = u32::try_from(addresses.len() - index).unwrap_or(u32::MAX);
        let budget = (remaining / left)
            .max(Duration::from_millis(1))
            .min(remaining);
        let attempt = Instant::now();
        match TcpStream::connect_timeout(address, budget) {
            Ok(_) => return Ok((*address, attempt.elapsed())),
            Err(e) => last_error = Some((*address, e)),
        }
    }
    let (address, err) = last_error.ok_or("не выполнено ни одной попытки TCP")?;
    Err(format!("{address}: {err}"))
}

/// Check the entries in a UTF-8 Nodecheck config; return report text and overall status.
pub fn report(config: &str) -> Result<(String, bool), String> {
    let nodes = parse_config(config)?;
    let mut output = String::new();
    macro_rules! write_line {
        ($($arg:tt)*) => { writeln!(&mut output, $($arg)*).expect("writing to a String cannot fail") }
    }
    let mut failed = 0;
    for node in &nodes {
        match check(node) {
            Ok((address, duration)) => write_line!(
                "[OK] {} — {address} ({:.1} мс)",
                node.name,
                duration.as_secs_f64() * 1000.0
            ),
            Err(error) => {
                let target = if node.host.contains(':') {
                    format!("[{}]:{}", node.host, node.port)
                } else {
                    format!("{}:{}", node.host, node.port)
                };
                write_line!("[FAIL] {} — {target}: {error}", node.name);
                failed += 1;
            }
        }
    }
    write_line!(
        "Доступно по TCP: из {} — {}; ошибок: {failed}",
        nodes.len(),
        nodes.len() - failed
    );
    Ok((output, failed == 0))
}
