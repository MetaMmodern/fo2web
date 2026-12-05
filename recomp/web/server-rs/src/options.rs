//! The options: the command line, NFSU2_<OPTION> from the environment, and the checks the server dies with (the
//! Node server's messages, in its order: the tools, the tests, the systemd unit and the container start this server
//! with the command lines they started that one with).
//!
//!   nfsu2-server --data "<game folder>" [--http-port 8080] [--http-bind 127.0.0.1|0.0.0.0]
//!        [--tls-cert <pem> --tls-key <pem> [--port 8443] [--bind <address>] | --behind-proxy --host <name>[,<name>...]]
//!        [--host <name>[,<name>...]] [--state <dir>]
//!        [--trusted-proxies cloudflare,<ip>,<cidr>,...] [--real-ip-header x-forwarded-for|cf-connecting-ip]
//!        [--max-peers 128] [--online on|off] [--roam-hub on|off] [--vault-gb 50] [--access-log]
//!        [--spy-relay[=29900=gpcm.openspy.net:29900,...]] [--spy-udp-ports low-high]
//!        [--dev [--artifacts <dir>] [--lan-impair <spec>] [--online-trace <file>]]
//!
//! Options with a value can also come from the environment as NFSU2_<OPTION> (NFSU2_DATA, NFSU2_PORT,
//! NFSU2_TLS_CERT, ...); switches only from the command line.

use nfsu2_headers::ProxyTrust;
use nfsu2_online::{PORT_BUDDY, PORT_HTTP, PORT_LOBBY, PORT_REDIRECTOR};

use crate::paths;

pub const VALUE_OPTS: [&str; 21] = [
    "--data",
    "--dist",
    "--wasm",
    "--port",
    "--http-port",
    "--http-bind",
    "--bind",
    "--state",
    "--tls-cert",
    "--tls-key",
    "--trusted-proxies",
    "--real-ip-header",
    "--max-peers",
    "--artifacts",
    "--lan-impair",
    "--host",
    "--online",
    "--online-trace",
    "--roam-hub",
    "--vault-gb",
    "--spy-udp-ports",
];
pub const FLAG_OPTS: [&str; 3] = ["--behind-proxy", "--dev", "--access-log"];

/// How TLS is done: by a proxy in front, with the given certificate, or not at all (this machine only).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tls {
    None,
    Cert,
    Proxy,
}

pub struct Options {
    pub data: String,
    pub dist: String,
    /// the test pages and source maps: their own folder next to the page's, looked in only with --dev
    pub dev_dist: String,
    pub wasm: String,
    pub game_json: String,
    pub state: String,
    /// the repo's test scripts (/tests/ with --dev)
    pub tests: String,
    pub https_port: u16,
    pub http_port: u16,
    pub http_bind: String,
    pub tls_cert: String,
    pub tls_key: String,
    pub dev: bool,
    pub access_log: bool,
    pub artifacts: String,
    pub max_peers: usize,
    /// the public names (a domain), comma-separated; '*.' covers one label
    pub hosts: Vec<String>,
    /// a test aid of the LAN-play tests (delay, loss, reordering on the switch; nfsu2-lan implements it)
    pub lan_impair: String,
    /// the game's Online mode (nfsu2-online): on unless --online off
    pub online: bool,
    /// free roam's hub (nfsu2-roam): each player's peers are the players nearest to it; on unless --roam-hub off
    pub roam_hub: bool,
    /// keyphrase saves (nfsu2-vault, /vault): the gigabytes they may take in all, 0 for none (--vault-gb, 50 unless
    /// given)
    pub vault_gb: f64,
    /// a test aid: the lobby protocol's messages, decoded and with every secret redacted, into a file (nfsu2-online's
    /// LobbyTrace)
    pub online_trace: String,
    /// the OpenSpy relay's table (nfsu2-online's spy.rs): the game's connections to these ports go to the real
    /// servers on the internet; empty: the relay is off (--spy-relay)
    pub spy_relay: Vec<(u16, String)>,
    /// the relay's externally reachable UDP worker sockets' port range, `low-high`; None: ephemeral (0.0.0.0:0)
    pub spy_udp_ports: Option<(u16, u16)>,
    pub tls: Tls,
    /// where the TLS port listens: "::" (IPv6 and IPv4, dual stack, so AAAA records work; IPv4 alone where the
    /// machine has no IPv6), unless --bind was given
    pub bind: String,
    pub bind_set: bool,
    pub trust: ProxyTrust,
    pub real_ip: String,
    pub analytics: Option<crate::app::metrics::Config>,
    /// HSTS: over a certificate browsers check, this server's own or the proxy's
    pub hsts_ok: bool,
}

/// an option's name in the environment: --http-port is NFSU2_HTTP_PORT
pub fn env_name(name: &str) -> String {
    format!("NFSU2_{}", name[2..].to_uppercase().replace('-', "_"))
}

/// JS `Number(s)` of a string: trimmed, "" is 0, hex/octal/binary literals, Infinity, a decimal literal, else NaN.
pub fn js_to_number(s: &str) -> f64 {
    let t = nfsu2_util::js::trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0] == b'0' {
        let radix = match b[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let mut v = 0f64;
            for &c in &b[2..] {
                match (c as char).to_digit(radix) {
                    Some(d) => v = v * radix as f64 + d as f64,
                    None => return f64::NAN,
                }
            }
            return v;
        }
    }
    // StrDecimalLiteral: [+-]? (digits [. digits?] | . digits) ([eE] [+-]? digits)?
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - f;
    }
    if int_digits == 0 && frac_digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return f64::NAN;
        }
    }
    if i != b.len() {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// The file system checks the options need (a trait so that the tests can say what exists).
pub trait Fs {
    /// whether p is there
    fn exists(&self, p: &str) -> bool;
    /// p's real path (symbolic links followed), None where there is none
    fn realpath(&self, p: &str) -> Option<String>;
}

/// The real file system.
pub struct RealFs;

impl Fs for RealFs {
    fn exists(&self, p: &str) -> bool {
        std::path::Path::new(p).exists()
    }
    fn realpath(&self, p: &str) -> Option<String> {
        std::fs::canonicalize(p).ok().map(|r| r.to_string_lossy().into_owned())
    }
}

/// the real path of p, or of the nearest folder above it that exists with the rest appended
pub fn real_or_planned(fs: &dyn Fs, p: &str) -> String {
    match fs.realpath(p) {
        Some(r) => r,
        None => {
            let dir = paths::dirname(p);
            if dir == p {
                return p.to_string();
            }
            paths::join(&real_or_planned(fs, &dir), &paths::basename(p))
        }
    }
}

/// a is b or inside it, compared case-insensitively (the Mac's disk)
pub fn within(a: &str, b: &str) -> bool {
    let x = a.to_lowercase();
    let y = b.to_lowercase();
    x == y || x.starts_with(&if y.ends_with('/') { y.clone() } else { format!("{y}/") })
}

/// The OpenSpy relay's table from `--spy-relay`'s value (`29900=gpcm.openspy.net:29900,...`), on top of the
/// defaults (a port's entry stands in the default's place or adds a port); empty: the defaults.
fn spy_table(spec: &str) -> Result<Vec<(u16, String)>, String> {
    let mut t: Vec<(u16, String)> = nfsu2_online::SPY_DEFAULTS.iter().map(|(p, h)| (*p, h.to_string())).collect();
    for e in spec.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let bad = || format!("--spy-relay: 29900=gpcm.openspy.net:29900 (port=host:port), not \"{e}\"");
        let Some((p, hp)) = e.split_once('=') else { return Err(bad()) };
        let Some((h, sp)) = hp.rsplit_once(':') else { return Err(bad()) };
        // a port number, 1 to 65535 (0 is no port of the game's)
        let port = |s: &str| {
            let ok = !s.is_empty() && s.len() <= 5 && s.bytes().all(|c| c.is_ascii_digit());
            s.parse::<u32>().ok().filter(|n| ok && (1..=65535).contains(n)).map(|n| n as u16)
        };
        match (port(p), h.is_empty(), port(sp)) {
            (Some(p), false, Some(sp)) => match t.iter_mut().find(|(q, _)| *q == p) {
                Some((_, up)) => *up = format!("{h}:{sp}"),
                None => t.push((p, format!("{h}:{sp}"))),
            },
            _ => return Err(bad()),
        }
    }
    // the online host's own services' ports are not the relay's (its listeners are made first)
    if let Some((p, _)) = t.iter().find(|(p, _)| *p == PORT_REDIRECTOR || *p == PORT_LOBBY || *p == PORT_BUDDY || *p == PORT_HTTP) {
        return Err(format!("--spy-relay: port {p} is the online host's own service's port: the relay cannot take it"));
    }
    t.sort_by_key(|(p, _)| *p);
    Ok(t)
}

/// The relay's externally reachable UDP worker sockets' port range from `--spy-udp-ports` (`28100-28355`, or a
/// single port).  The worker sockets must be reachable from the internet, so a bounded range lets the firewall
/// allow only those ports.  Empty: None, the relay binds ephemeral sockets as before.
fn udp_port_range(spec: &str) -> Result<Option<(u16, u16)>, String> {
    let t = spec.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let bad = || format!("--spy-udp-ports: low-high (28100-28355), not \"{spec}\"");
    let port = |s: &str| {
        let ok = !s.is_empty() && s.len() <= 5 && s.bytes().all(|c| c.is_ascii_digit());
        s.parse::<u32>().ok().filter(|n| ok && (1..=65535).contains(n)).map(|n| n as u16)
    };
    let (low, high) = match t.split_once('-') {
        Some((l, h)) => (port(l), port(h)),
        None => (port(t), port(t)),
    };
    match (low, high) {
        (Some(l), Some(h)) if l <= h => Ok(Some((l, h))),
        _ => Err(bad()),
    }
}

/// The options from the command line (without the program's name) and the environment; Err: the message the server
/// dies with (main's `die`).  `repo`: the repository the defaults are in; `cwd`: what relative paths are resolved
/// against.
pub fn parse(argv: &[String], env: &dyn Fn(&str) -> Option<String>, repo: &str, cwd: &str, fs: &dyn Fs) -> Result<Options, String> {
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].as_str();
        if VALUE_OPTS.contains(&a) {
            i += 1;
            if i >= argv.len() {
                return Err(format!("{a} needs a value"));
            }
        } else if a != "--spy-relay" && !a.starts_with("--spy-relay=") && !FLAG_OPTS.contains(&a) {
            // (--spy-relay's value, when there is one, is attached with '=', or the flag is bare: the default
            // table; nothing follows it to skip)
            let all: Vec<&str> =
                VALUE_OPTS.iter().copied().chain(std::iter::once("--spy-relay")).chain(FLAG_OPTS.iter().copied()).collect();
            return Err(format!("unknown option {a}\noptions: {}", all.join(" ")));
        }
        i += 1;
    }
    // the first occurrence of the name on the command line (its value is the next argument; None when there is none,
    // the Node server's undefined), else NFSU2_<OPTION>, else the default
    let arg = |name: &str, def: &str| -> Option<String> {
        match argv.iter().position(|a| a == name) {
            Some(i) => argv.get(i + 1).cloned(),
            None => Some(env(&env_name(name)).unwrap_or_else(|| def.to_string())),
        }
    };
    let truthy = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
    let string = |v: Option<String>| v.unwrap_or_else(|| "undefined".into());
    // a path without a value: the message Node's path.resolve(undefined) threw
    let resolve = |v: Option<String>| -> Result<String, String> {
        match v {
            Some(p) => Ok(paths::resolve(cwd, &p)),
            None => Err("The \"paths[0]\" argument must be of type string. Received undefined".into()),
        }
    };
    let resolve_if = |name: &str| -> Result<String, String> {
        let v = arg(name, "");
        if truthy(&v) { resolve(v) } else { Ok(String::new()) }
    };
    // switches only on the command line (--dev must be asked for explicitly)
    let flag = |name: &str| argv.iter().any(|a| a == name);
    let port = |name: &str, def: &str| -> Result<u16, String> {
        let v = string(arg(name, def));
        let ok = !v.is_empty() && v.len() <= 5 && v.bytes().all(|c| c.is_ascii_digit());
        match v.parse::<u32>() {
            Ok(n) if ok && n <= 65535 => Ok(n as u16),
            _ => Err(format!("{name}: a port number (0 = none), not \"{v}\"")),
        }
    };

    let data_arg = arg("--data", "");
    let data = resolve(data_arg.clone())?;
    let dist = resolve(arg("--dist", &paths::join(repo, "web/dist")))?;
    let dev_dist = format!("{dist}-dev");
    let wasm = resolve(arg("--wasm", &paths::join(repo, "out/web/nfsu2.wasm")))?;
    let game_json = match wasm.strip_suffix(".wasm") {
        Some(stem) => format!("{stem}.json"),
        None => wasm.clone(),
    };
    let state = resolve(arg("--state", &paths::join(repo, "out/web/server")))?;
    let https_port = port("--port", "8443")?;
    let http_port = port("--http-port", "8080")?;
    let behind = flag("--behind-proxy");
    let http_bind = string(arg("--http-bind", "127.0.0.1"));
    if http_bind != "127.0.0.1" && http_bind != "0.0.0.0" {
        return Err("--http-bind: use 127.0.0.1 or 0.0.0.0".into());
    }
    if http_bind == "0.0.0.0" && !behind {
        return Err("--http-bind 0.0.0.0 requires --behind-proxy".into());
    }
    let tls_cert = resolve_if("--tls-cert")?;
    let tls_key = resolve_if("--tls-key")?;
    let dev = flag("--dev");
    let access_log = flag("--access-log");
    let artifacts = resolve_if("--artifacts")?;
    let max_peers = arg("--max-peers", "128").map_or(f64::NAN, |v| js_to_number(&v));
    let hosts: Vec<String> = string(arg("--host", ""))
        .split(',')
        .map(|h| {
            let h = nfsu2_util::js::trim(h).to_lowercase();
            h.strip_suffix('.').map(str::to_string).unwrap_or(h)
        })
        .filter(|h| !h.is_empty())
        .collect();
    let lan_impair = arg("--lan-impair", "");
    let online = string(arg("--online", "on")).to_lowercase();
    let roam_hub = string(arg("--roam-hub", "on")).to_lowercase();
    let online_trace = resolve_if("--online-trace")?;
    // (an empty NFSU2_VAULT_GB, as compose passes one that is not set, is the default)
    let vault_gb = match arg("--vault-gb", "") {
        Some(v) if nfsu2_util::js::trim(&v).is_empty() => 50.0,
        Some(v) => js_to_number(&v),
        None => f64::NAN,
    };
    // --spy-relay[=29900=gpcm.openspy.net:29900,...]: the relay on, with the default table or the given one (a
    // port's entry stands in the default's place or adds a port); with the environment, NFSU2_SPY_RELAY names a
    // table of its own (an empty one, as compose passes it when unset, is off)
    let spy_relay = match argv.iter().position(|a| a == "--spy-relay" || a.starts_with("--spy-relay=")) {
        Some(i) => spy_table(argv[i].strip_prefix("--spy-relay=").unwrap_or(""))?,
        None => match env(&env_name("--spy-relay")) {
            Some(v) if !nfsu2_util::js::trim(&v).is_empty() => spy_table(&v)?,
            _ => Vec::new(),
        },
    };
    // the relay's externally reachable UDP worker sockets' ports (None: ephemeral)
    let spy_udp_ports = udp_port_range(&arg("--spy-udp-ports", "").unwrap_or_default())?;

    if !truthy(&data_arg) || (!fs.exists(&paths::join(&data, "SPEED2.EXE")) && !fs.exists(&paths::join(&data, "FlatOut2.exe"))) {
        let got = if truthy(&data_arg) { data.as_str() } else { "nothing" };
        return Err(format!("usage: nfsu2-server --data \"<folder with FlatOut2.exe>\"  (got: {got})"));
    }
    if tls_cert.is_empty() != tls_key.is_empty() {
        return Err("--tls-cert and --tls-key go together".into());
    }
    if behind && !tls_cert.is_empty() {
        return Err("--behind-proxy (the proxy does TLS) or --tls-cert/--tls-key (this server does), not both".into());
    }
    if behind && http_port == 0 {
        return Err("--behind-proxy needs --http-port: the port on 127.0.0.1 the proxy forwards to".into());
    }
    if behind && hosts.is_empty() {
        return Err("--behind-proxy needs --host <name>: the name players open (game.example.com).  The server answers only\n\
             for its own names, so a page of another site cannot use it through a browser that reaches this machine."
            .into());
    }
    for h in &hosts {
        if nfsu2_headers::host_name(h.strip_prefix("*.").unwrap_or(h)).is_empty() {
            return Err(format!("--host: \"{h}\" is not a host name"));
        }
    }
    if !artifacts.is_empty() && !dev {
        return Err("--artifacts is a test aid: it needs --dev".into());
    }
    if truthy(&lan_impair) && !dev {
        return Err("--lan-impair is a test aid: it needs --dev".into());
    }
    if online != "on" && online != "off" {
        return Err("--online: on or off".into());
    }
    if !spy_relay.is_empty() && online == "off" {
        return Err("--spy-relay relays the online mode's connections: it needs --online on".into());
    }
    if roam_hub != "on" && roam_hub != "off" {
        return Err("--roam-hub: on or off".into());
    }
    if !online_trace.is_empty() && !dev {
        return Err("--online-trace is a test aid: it needs --dev".into());
    }
    if !(0.0..=100_000.0).contains(&vault_gb) {
        return Err("--vault-gb: the gigabytes keyphrase saves may take, 0 (none) to 100000".into());
    }
    if !(max_peers.fract() == 0.0 && (1.0..=6000.0).contains(&max_peers)) {
        return Err("--max-peers: 1 to 6000".into());
    }
    let tls = if behind {
        Tls::Proxy
    } else if !tls_cert.is_empty() {
        Tls::Cert
    } else {
        Tls::None
    };
    if tls == Tls::Cert && https_port == 0 {
        return Err("--tls-cert needs --port: the HTTPS port".into());
    }
    let bind_arg = arg("--bind", "");
    let bind_set = bind_arg.as_deref() != Some("");
    if bind_set && tls != Tls::Cert {
        return Err("--bind is for the HTTPS port (--tls-cert); use --http-bind for HTTP".into());
    }
    let bind = if bind_set { string(bind_arg) } else { "::".to_string() };
    if http_port == 0 && tls == Tls::None {
        return Err("no port to listen on: --http-port is 0 and there is no --tls-cert".into());
    }
    let spec = arg("--trusted-proxies", "").unwrap_or_default();
    let trust = ProxyTrust::parse(&spec)?;
    let real_ip = string(arg("--real-ip-header", if trust.cloudflare { "cf-connecting-ip" } else { "x-forwarded-for" })).to_lowercase();
    if real_ip != "x-forwarded-for" && real_ip != "cf-connecting-ip" {
        return Err("--real-ip-header: x-forwarded-for or cf-connecting-ip".into());
    }
    let tests = paths::join(repo, "tests");

    // The state folder holds keys (the ETag key, the switch's token hashes), and a --tls-key is one: never inside a
    // folder this server serves, and the other way round (the audit's F5/DEP-6: --state inside --data served the keys
    // in it at /data/state/...).  Compared as real paths (symbolic links followed), case-insensitively (the Mac's disk).
    let mut served = vec![("--data", data.clone()), ("--dist", dist.clone()), ("the test pages (--dist + \"-dev\")", dev_dist.clone())];
    if dev {
        served.push(("the test scripts", tests.clone()));
    }
    let mut secret = vec![("--state", state.clone())];
    if !artifacts.is_empty() {
        secret.push(("--artifacts", artifacts.clone()));
    }
    if !tls_key.is_empty() {
        secret.push(("--tls-key", tls_key.clone()));
    }
    let served: Vec<(&str, String)> = served.into_iter().map(|(n, p)| (n, real_or_planned(fs, &p))).collect();
    let secret: Vec<(&str, String)> = secret.into_iter().map(|(n, p)| (n, real_or_planned(fs, &p))).collect();
    for (sn, sp) in &secret {
        for (dn, dp) in &served {
            if within(sp, dp) {
                return Err(format!("{sn} ({sp}) is inside {dn} ({dp}), which this server hands to everyone: put it elsewhere"));
            }
            if *sn == "--state" && within(dp, sp) {
                return Err(format!("{dn} ({dp}) is inside --state ({sp}), which holds keys: put them apart"));
            }
        }
    }

    Ok(Options {
        data,
        dist,
        dev_dist,
        wasm,
        game_json,
        state,
        tests,
        https_port,
        http_port,
        http_bind,
        tls_cert,
        tls_key,
        dev,
        access_log,
        artifacts,
        max_peers: max_peers as usize,
        hosts,
        lan_impair: lan_impair.unwrap_or_default(),
        online: online == "on",
        roam_hub: roam_hub == "on",
        vault_gb,
        online_trace,
        spy_relay,
        spy_udp_ports,
        tls,
        bind,
        bind_set,
        hsts_ok: matches!(tls, Tls::Cert | Tls::Proxy),
        trust,
        real_ip,
        analytics: crate::app::metrics::Config::parse(env("UMAMI_URL"), env("UMAMI_WEBSITE_ID")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// a game folder (with SPEED2.EXE) and a repo of its own, in a temporary folder
    struct Setup {
        dir: tempfile::TempDir,
    }
    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join("game/GLOBAL")).unwrap();
            std::fs::write(dir.path().join("game/SPEED2.EXE"), "MZ").unwrap();
            std::fs::create_dir_all(dir.path().join("repo/web/dist")).unwrap();
            Setup { dir }
        }
        fn p(&self, rel: &str) -> String {
            let root = std::fs::canonicalize(self.dir.path()).unwrap();
            paths::join(&root.to_string_lossy(), rel)
        }
        fn parse(&self, args: &[&str], env: &[(&str, &str)]) -> Result<Options, String> {
            let mut argv: Vec<String> = Vec::new();
            if !args.contains(&"--data") {
                argv.extend(["--data".to_string(), self.p("game")]);
            }
            if !args.contains(&"--state") {
                argv.extend(["--state".to_string(), self.p("state")]);
            }
            argv.extend(args.iter().map(|s| s.to_string()));
            let env: HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            parse(&argv, &|k| env.get(k).cloned(), &self.p("repo"), &self.p(""), &RealFs)
        }
        fn err(&self, args: &[&str], env: &[(&str, &str)]) -> String {
            match self.parse(args, env) {
                Ok(_) => panic!("{args:?} parsed"),
                Err(e) => e,
            }
        }
    }

    #[test]
    fn env_names() {
        assert_eq!(env_name("--http-port"), "NFSU2_HTTP_PORT");
        assert_eq!(env_name("--tls-cert"), "NFSU2_TLS_CERT");
        assert_eq!(env_name("--data"), "NFSU2_DATA");
    }

    #[test]
    fn numbers_as_js_reads_them() {
        for (s, v) in [
            ("128", 128.0),
            (" 12 ", 12.0),
            ("", 0.0),
            ("0x10", 16.0),
            ("0b11", 3.0),
            ("0o17", 15.0),
            ("1e3", 1000.0),
            ("128.0", 128.0),
            ("+5", 5.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("-Infinity", f64::NEG_INFINITY),
            ("\u{FEFF}7\n", 7.0),
        ] {
            assert_eq!(js_to_number(s), v, "{s:?}");
        }
        for s in ["12abc", "0x", "-0x10", "1e", "e5", ".", "inf", "NaN", "1_000", "0x1g"] {
            assert!(js_to_number(s).is_nan(), "{s:?}");
        }
    }

    #[test]
    fn within_compares_paths_case_insensitively() {
        assert!(within("/a/b", "/a"));
        assert!(within("/A/b", "/a/"));
        assert!(within("/a", "/a"));
        assert!(!within("/ab", "/a"));
        assert!(!within("/a", "/a/b"));
    }

    // web/test/deploy.test.mjs '--dev gating and start-up refusals': each refusal's message, in the order parse()
    // checks them
    #[test]
    fn the_refusals_before_the_proxies() {
        let s = Setup::new();
        assert_eq!(
            s.err(&["--no-such-option"], &[]),
            format!(
                "unknown option --no-such-option\noptions: {}",
                "--data --dist --wasm --port --http-port --http-bind --bind --state --tls-cert --tls-key --trusted-proxies --real-ip-header --max-peers \
             --artifacts --lan-impair --host --online --online-trace --roam-hub --vault-gb --spy-udp-ports --spy-relay --behind-proxy --dev --access-log"
            )
        );
        assert_eq!(s.err(&["--http-port"], &[]), "--http-port needs a value");
        assert_eq!(s.err(&["--http-port", "65536"], &[]), "--http-port: a port number (0 = none), not \"65536\"");
        assert_eq!(s.err(&["--port", "x"], &[]), "--port: a port number (0 = none), not \"x\"");
        assert_eq!(s.err(&[], &[("NFSU2_PORT", "")]), "--port: a port number (0 = none), not \"\"");
        assert_eq!(
            s.err(&["--data", &s.p("nowhere")], &[]),
            format!("usage: nfsu2-server --data \"<folder with FlatOut2.exe>\"  (got: {})", s.p("nowhere"))
        );
        let none = parse(&[], &|_| None, &s.p("repo"), &s.p(""), &RealFs).err().unwrap();
        assert_eq!(none, "usage: nfsu2-server --data \"<folder with FlatOut2.exe>\"  (got: nothing)");
        assert_eq!(s.err(&["--tls-cert", "c.pem"], &[]), "--tls-cert and --tls-key go together");
        assert!(s.err(&["--behind-proxy", "--tls-cert", "c", "--tls-key", "k"], &[]).ends_with("not both"));
        assert!(s.err(&["--behind-proxy", "--http-port", "0"], &[]).contains("needs --http-port"));
        assert!(s.err(&["--behind-proxy", "--http-port", "8080"], &[]).starts_with("--behind-proxy needs --host <name>"));
        assert_eq!(s.err(&["--artifacts", "a"], &[]), "--artifacts is a test aid: it needs --dev");
        // options with a value may come from the environment, with the same checks
        assert_eq!(s.err(&[], &[("NFSU2_ARTIFACTS", "b")]), "--artifacts is a test aid: it needs --dev");
        assert_eq!(s.err(&["--lan-impair", "delay=1"], &[]), "--lan-impair is a test aid: it needs --dev");
        assert_eq!(s.err(&["--online", "maybe"], &[]), "--online: on or off");
        assert_eq!(s.err(&["--roam-hub", "no"], &[]), "--roam-hub: on or off");
        assert_eq!(s.err(&["--online-trace", "t.log"], &[]), "--online-trace is a test aid: it needs --dev");
        for v in ["0", "6001", "1.5", "x", "Infinity"] {
            assert_eq!(s.err(&["--max-peers", v], &[]), "--max-peers: 1 to 6000", "{v}");
        }
        for v in ["-1", "100001", "x", "Infinity"] {
            assert_eq!(s.err(&["--vault-gb", v], &[]), "--vault-gb: the gigabytes keyphrase saves may take, 0 (none) to 100000", "{v}");
        }
        assert_eq!(s.err(&["--port", "0", "--tls-cert", "c", "--tls-key", "k"], &[]), "--tls-cert needs --port: the HTTPS port");
        assert_eq!(
            s.err(&["--bind", "0.0.0.0"], &[]),
            "--bind is for the HTTPS port (--tls-cert); use --http-bind for HTTP"
        );
        assert_eq!(s.err(&["--http-port", "0"], &[]), "no port to listen on: --http-port is 0 and there is no --tls-cert");
        // NFSU2_DEV does not turn on the test aids: switches only from the command line
        assert_eq!(s.err(&["--artifacts", "a"], &[("NFSU2_DEV", "1")]), "--artifacts is a test aid: it needs --dev");
    }

    // (these need nfsu2-headers: ProxyTrust::parse and host_name)
    #[test]
    fn the_refusals_after_the_proxies_and_the_folders() {
        let s = Setup::new();
        assert_eq!(
            s.err(&["--behind-proxy", "--http-port", "8080", "--host", "not a name"], &[]),
            "--host: \"not a name\" is not a host name"
        );
        assert!(s.err(&["--trusted-proxies", "example.com"], &[]).contains("not an address"));
        assert_eq!(s.err(&["--real-ip-header", "x-real-ip"], &[]), "--real-ip-header: x-forwarded-for or cf-connecting-ip");
        // the audit's F5 / DEP-6: keys never inside what the server serves
        let e = s.err(&["--state", &s.p("game/GLOBAL/state")], &[]);
        assert_eq!(
            e,
            format!(
                "--state ({}) is inside --data ({}), which this server hands to everyone: put it elsewhere",
                s.p("game/GLOBAL/state"),
                s.p("game")
            )
        );
        let e = s.err(&["--state", &s.p("repo/web/dist/state")], &[]);
        assert!(e.starts_with("--state (") && e.contains("is inside --dist ("), "{e}");
        let e = s.err(&["--state", &s.p("repo/web/dist-dev/x")], &[]);
        assert!(e.contains("is inside the test pages (--dist + \"-dev\")"), "{e}");
        let e = s.err(&["--data", &s.p("game/GLOBAL"), "--state", &s.p("game")], &[]);
        assert!(e.contains("is inside --state") || e.starts_with("usage:"), "{e}");
        std::fs::write(s.p("game/GLOBAL/SPEED2.EXE"), "MZ").unwrap();
        let e = s.err(&["--data", &s.p("game/GLOBAL"), "--state", &s.p("game")], &[]);
        assert_eq!(e, format!("--data ({}) is inside --state ({}), which holds keys: put them apart", s.p("game/GLOBAL"), s.p("game")));
        let e = s.err(&["--tls-cert", "c.pem", "--tls-key", &s.p("game/GLOBAL/k.pem"), "--port", "8443"], &[]);
        assert!(e.starts_with("--tls-key (") && e.contains("is inside --data"), "{e}");
        // the test scripts count only with --dev
        assert!(s.parse(&["--state", &s.p("repo/tests/state")], &[]).is_ok());
        assert!(s.err(&["--dev", "--state", &s.p("repo/tests/state")], &[]).contains("is inside the test scripts"));
    }

    // --spy-relay: bare is the default table, its entries stand in the defaults' place or add to them, the
    // environment names a table too, and the online host's own ports are not the relay's
    #[test]
    fn the_spy_relay_table() {
        let s = Setup::new();
        assert_eq!(
            s.parse(&["--spy-relay"], &[]).unwrap().spy_relay,
            vec![
                (28900, "available.openspy.net:28900".to_string()),
                (28910, "flatout2pc.master.openspy.net:28910".to_string()),
                (29900, "gpcm.openspy.net:29900".to_string()),
                (29901, "gpsp.openspy.net:29901".to_string()),
            ]
        );
        let o = s
            .parse(&["--spy-relay=29900=gp.example.net:29900, 43300=gp.example.net:43300 ,"], &[])
            .unwrap()
            .spy_relay;
        assert_eq!(
            o,
            vec![
                (28900, "available.openspy.net:28900".to_string()),
                (28910, "flatout2pc.master.openspy.net:28910".to_string()),
                (29900, "gp.example.net:29900".to_string()),
                (29901, "gpsp.openspy.net:29901".to_string()),
                (43300, "gp.example.net:43300".to_string()),
            ]
        );
        // the environment names a table of its own (an empty one, as compose passes it when unset, is off)
        let o = s.parse(&[], &[("NFSU2_SPY_RELAY", "43300=gp.example.net:43300")]).unwrap();
        assert!(o.spy_relay.contains(&(43300, "gp.example.net:43300".to_string())));
        assert!(s.parse(&[], &[("NFSU2_SPY_RELAY", "")]).unwrap().spy_relay.is_empty());
        assert!(s.parse(&[], &[]).unwrap().spy_relay.is_empty());
        for e in ["29900host", "29900=host", "=host:1", "0=host:1", "65536=host:1", "29900=host:x", "29900=host:"] {
            assert_eq!(
                s.err(&[format!("--spy-relay={e}").as_str()], &[]),
                format!("--spy-relay: 29900=gpcm.openspy.net:29900 (port=host:port), not \"{e}\"")
            );
        }
        assert_eq!(
            s.err(&["--spy-relay=20922=gp.example.net:29901"], &[]),
            "--spy-relay: port 20922 is the online host's own service's port: the relay cannot take it"
        );
        assert_eq!(s.err(&["--spy-relay", "--online", "off"], &[]), "--spy-relay relays the online mode's connections: it needs --online on");
    }

    // --spy-udp-ports: a range, a single port, empty (ephemeral), and the invalid forms
    #[test]
    fn the_spy_udp_ports_option() {
        let s = Setup::new();
        assert_eq!(s.parse(&["--spy-udp-ports", "28100-28355"], &[]).unwrap().spy_udp_ports, Some((28100, 28355)));
        assert_eq!(s.parse(&[], &[("NFSU2_SPY_UDP_PORTS", "28100-28355")]).unwrap().spy_udp_ports, Some((28100, 28355)));
        assert_eq!(s.parse(&["--spy-udp-ports", "28100"], &[]).unwrap().spy_udp_ports, Some((28100, 28100)));
        assert_eq!(s.parse(&[], &[]).unwrap().spy_udp_ports, None);
        assert_eq!(s.parse(&[], &[("NFSU2_SPY_UDP_PORTS", "")]).unwrap().spy_udp_ports, None);
        for e in ["28355-28100", "0-100", "28100-70000", "abc-def", "28100-", "-28355", "a"] {
            assert!(s.err(&["--spy-udp-ports", e], &[]).contains("--spy-udp-ports: low-high (28100-28355)"), "{e}");
        }
    }

    #[test]
    fn defaults_and_values() {
        let s = Setup::new();
        let o = s.parse(&[], &[]).unwrap();
        assert_eq!(o.dist, s.p("repo/web/dist"));
        assert_eq!(o.dev_dist, s.p("repo/web/dist-dev"));
        assert_eq!(o.wasm, s.p("repo/out/web/nfsu2.wasm"));
        assert_eq!(o.game_json, s.p("repo/out/web/nfsu2.json"));
        assert_eq!((o.https_port, o.http_port, o.max_peers), (8443, 8080, 128));
        assert_eq!(o.http_bind, "127.0.0.1");
        assert_eq!(s.err(&["--http-bind", "0.0.0.0"], &[]), "--http-bind 0.0.0.0 requires --behind-proxy");
        assert_eq!(s.parse(&["--behind-proxy", "--host", "game.example.com"], &[("NFSU2_HTTP_BIND", "0.0.0.0")]).unwrap().http_bind, "0.0.0.0");
        assert_eq!(o.tls, Tls::None);
        assert_eq!(o.bind, "::");
        assert!(!o.bind_set && !o.hsts_ok && o.online && o.roam_hub);
        assert_eq!(o.vault_gb, 50.0);
        // an empty NFSU2_VAULT_GB (compose passes one when .env has none) is the default; 0 is none
        assert_eq!(s.parse(&[], &[("NFSU2_VAULT_GB", "")]).unwrap().vault_gb, 50.0);
        assert_eq!(s.parse(&[], &[("NFSU2_VAULT_GB", "140")]).unwrap().vault_gb, 140.0);
        assert_eq!(s.parse(&["--vault-gb", "0.5"], &[]).unwrap().vault_gb, 0.5);
        assert_eq!(s.parse(&["--vault-gb", "0"], &[("NFSU2_VAULT_GB", "140")]).unwrap().vault_gb, 0.0);
        assert_eq!(o.real_ip, "x-forwarded-for");
        let o = s
            .parse(&["--host", " Game.Example.COM., *.Zone.Test ,", "--max-peers", "0x10", "--online", "OFF", "--wasm", "x/m.wasm"], &[])
            .unwrap();
        assert_eq!(o.hosts, ["game.example.com", "*.zone.test"]);
        assert_eq!(o.max_peers, 16);
        assert!(!o.online);
        assert_eq!(o.game_json, s.p("x/m.json"));
        let o = s.parse(&["--behind-proxy", "--http-port", "9000"], &[("NFSU2_HOST", "nfsu2.test")]).unwrap();
        assert_eq!((o.tls, o.hsts_ok, o.http_port), (Tls::Proxy, true, 9000));
        let o =
            s.parse(&["--tls-cert", "c.pem", "--tls-key", "k.pem", "--bind", "127.0.0.1", "--trusted-proxies", "cloudflare"], &[]).unwrap();
        assert_eq!((o.tls, o.bind.as_str(), o.bind_set), (Tls::Cert, "127.0.0.1", true));
        assert_eq!(o.tls_cert, s.p("c.pem"));
        assert_eq!(o.real_ip, "cf-connecting-ip");
    }
}
